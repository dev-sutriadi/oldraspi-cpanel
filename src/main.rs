//! rcontrol: a small Control Panel in the style of classic Windows NT, for Raspberry Pi 1.

mod boot;
mod datetime;
mod display;
mod draw;
mod helper;
mod icons;
mod input;
mod network;
mod panel;
mod printer;
mod region;
mod ruztpi;
mod scan;
mod settings;
mod sound;
mod system;
mod ui;
mod users;
mod welcome;
mod x;

use draw::*;
use icons::Icon;
use panel::{label, Act, Applet, Job, CANCEL, OK};
use ruztpi_dialog::{sudo, PasswordDialog, PasswordOutcome, Secret};
use settings::tr;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use ui::{Form, Key, Kind, Widget};
use x::{Res, X};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;

const HELP: &str = "\
rcontrol - Control Panel bergaya Windows NT klasik / classic Windows NT style Control Panel

Usage: rcontrol [display | network | sound | printer | users | datetime | region | input | system | boot]
       rcontrol welcome [USER [PASSWORD]]
                             first start: name, password, time zone (run as root);
                             PASSWORD is the default one, which may then be kept
       rcontrol --restore    apply this user's saved settings (run at login)
       rcontrol --help | --version";

/// How often live windows look for news.
const TICK: Duration = Duration::from_secs(3);

/// A window with its form, and what the X server currently shows of it.
struct Pane {
    win: Window,
    form: Form,
    canvas: Canvas,
    shown: Option<Canvas>,
}

impl Pane {
    fn present(&mut self, x: &X, f: &mut Fonts, password: Option<&mut PasswordDialog>) -> Res<()> {
        match password {
            Some(d) => self.canvas.px.copy_from_slice(d.render()),
            None => self.form.draw(&mut self.canvas, f),
        }
        let c = &self.canvas;
        let mut r = Rect::new(0, 0, c.w, c.h);
        if let Some(old) = &self.shown {
            // Send only the rows that changed.
            let w = c.w as usize;
            let differs = |(a, b): (&[u32], &[u32])| a != b;
            let rows = || c.px.chunks(w).zip(old.px.chunks(w));
            let Some(first) = rows().position(differs) else { return Ok(()) };
            let last = rows().rposition(differs).unwrap_or(first);
            r = Rect::new(0, first as i32, c.w, (last - first + 1) as i32);
        }
        x.put(self.win, c, r)?;
        match &mut self.shown {
            Some(old) => old.px.copy_from_slice(&c.px),
            None => self.shown = Some(c.clone()),
        }
        Ok(())
    }
}

/// The dialog on top of the main window.
enum Modal {
    /// Close the main window afterwards when true.
    Message(bool),
    Confirm(Job),
    /// The shared dialog draws this window and takes its input.
    Password(Job, Box<PasswordDialog>),
}

struct App {
    x: X,
    f: Fonts,
    applet: Box<dyn Applet>,
    main: Pane,
    modal: Option<(Pane, Modal)>,
    running: Option<(Child, Job)>,
    /// Windows opened from the icons.
    children: Vec<(&'static str, Child)>,
    /// Unshifted and shifted keysym of every keycode.
    keys: Vec<[Keysym; 2]>,
    first_key: Keycode,
    quit: bool,
    /// The administrator password, in memory only, when the user asked to keep it while this
    /// window is open.
    remembered: Option<Secret>,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = match args.first().map(String::as_str) {
        Some("--help" | "-h") => return println!("{HELP}"),
        Some("--version" | "-V") => return println!("rcontrol {}", env!("CARGO_PKG_VERSION")),
        Some("--helper") => std::process::exit(helper::main(&args[1..])),
        Some("--restore") => {
            if let Err(e) = restore() {
                eprintln!("rcontrol: {e}");
                std::process::exit(1);
            }
            return;
        }
        Some("welcome") => {
            if let Err(e) = welcome::run(args.get(1).map_or("pi", String::as_str), args.get(2).map(String::as_str)) {
                eprintln!("rcontrol: {e}");
                std::process::exit(1);
            }
            return;
        }
        n => n,
    };
    let Some(applet) = panel::open(name).filter(|_| args.len() < 2) else {
        eprintln!("rcontrol: unknown argument: {}\n\n{HELP}", args.join(" "));
        std::process::exit(2);
    };
    if let Err(e) = App::new(applet).and_then(|mut a| a.run()) {
        eprintln!("rcontrol: {e}");
        std::process::exit(1);
    }
}

fn restore() -> Res<()> {
    let s = settings::Saved::load();
    sound::restore(&s);
    if let Some(b) = s.blank {
        let x = X::open()?;
        x.set_blank_timeout(b)?;
        // Wait until the server has handled it before the connection closes.
        x.blank_timeout()?;
    }
    input::restore(&s);
    if let Some(c) = s.background {
        let x = X::open()?;
        x.set_background(c)?;
        x.blank_timeout()?;
    }
    Ok(())
}

impl App {
    fn new(mut applet: Box<dyn Applet>) -> Res<Self> {
        let f = Fonts::load()?;
        let x = X::open()?;
        let form = applet.form(&x)?;
        let (w, h) = applet.size();
        let win = x.window(w, h, applet.title(), &applet.icon().property(), None)?;
        let main = Pane { win, form, canvas: Canvas::new(w, h), shown: None };
        let mut a = App {
            x,
            f,
            applet,
            main,
            modal: None,
            running: None,
            children: Vec::new(),
            keys: Vec::new(),
            first_key: 0,
            quit: false,
            remembered: None,
        };
        a.load_keys()?;
        Ok(a)
    }

    /// For the first start: centred, with the keyboard, and without a window manager.
    fn take_screen(&mut self) -> Res<()> {
        let (w, h) = self.applet.size();
        self.x.focus_center(self.main.win, w, h)
    }

    fn finished(&self) -> bool {
        self.quit
    }

    fn load_keys(&mut self) -> Res<()> {
        let s = self.x.conn.setup();
        let (min, max) = (s.min_keycode, s.max_keycode);
        let m = self.x.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        let per = m.keysyms_per_keycode.max(1) as usize;
        self.first_key = min;
        self.keys = m.keysyms.chunks(per).map(|c| [c[0], c.get(1).copied().unwrap_or(0)]).collect();
        Ok(())
    }

    fn translate(&self, e: &KeyPressEvent) -> Option<Key> {
        let [plain, shifted] = *self.keys.get(e.detail.checked_sub(self.first_key)? as usize)?;
        let has = |m: ModMask| u16::from(e.state) & u16::from(m) != 0;
        let shift = has(ModMask::SHIFT);
        Some(match plain {
            0xff08 => Key::Backspace,
            0xffff => Key::Delete,
            0xff51 => Key::Left,
            0xff52 => Key::Up,
            0xff53 => Key::Right,
            0xff54 => Key::Down,
            0xff50 => Key::Home,
            0xff57 => Key::End,
            0xff09 | 0xfe20 if shift => Key::BackTab,
            0xff09 => Key::Tab,
            0xff0d | 0xff8d => Key::Enter,
            0xff1b => Key::Escape,
            _ if has(ModMask::CONTROL) || has(ModMask::M1) => return None,
            // Numeric keypad: digits and the decimal point need Num Lock or Shift.
            0xff80..=0xffbf => {
                let sym = if has(ModMask::M2) != shift { shifted } else { plain };
                match sym {
                    0xffaa..=0xffb9 => Key::Char((sym - 0xff80) as u8 as char),
                    0xff95 => Key::Home,
                    0xff96 => Key::Left,
                    0xff97 => Key::Up,
                    0xff98 => Key::Right,
                    0xff99 => Key::Down,
                    0xff9c => Key::End,
                    0xff9f => Key::Delete,
                    _ => return None,
                }
            }
            _ => {
                let letter = (0x61..=0x7a).contains(&plain);
                let upper = shift != (letter && has(ModMask::LOCK));
                let sym = match (upper, shifted) {
                    (true, 0) if letter => plain - 32,
                    (true, s) if s != 0 => s,
                    _ => plain,
                };
                Key::Char(char::from_u32(sym).filter(|c| (' '..='~').contains(c))?)
            }
        })
    }

    fn run(&mut self) -> Res<()> {
        let mut next = None;
        let mut tick = Instant::now() + TICK;
        while !self.quit {
            // Drain everything first so that bursts of changes cost one redraw, and keep only the
            // last of a row of pointer moves.
            let mut moved = None;
            while let Some(ev) = match next.take() {
                Some(ev) => Some(ev),
                None => self.x.conn.poll_for_event()?,
            } {
                if let Event::MotionNotify(e) = ev {
                    moved = Some(e);
                    continue;
                }
                if let Some(e) = moved.take() {
                    self.motion(e)?;
                }
                self.event(ev)?;
            }
            if let Some(e) = moved {
                self.motion(e)?;
            }
            self.reap()?;
            if self.applet.live() && Instant::now() >= tick {
                tick = Instant::now() + TICK;
                if self.running.is_none() {
                    self.applet.tick(&mut self.main.form);
                    if self.modal.is_none() {
                        let act = self.applet.poll(&mut self.main.form);
                        self.perform(act)?;
                    }
                }
            }
            self.main.form.busy = self.running.is_some();
            self.main.present(&self.x, &mut self.f, None)?;
            if let Some((p, m)) = &mut self.modal {
                let password = match m {
                    Modal::Password(_, d) => Some(&mut **d),
                    _ => None,
                };
                p.present(&self.x, &mut self.f, password)?;
            }
            self.x.conn.flush()?;
            // Waiting for replies above may have queued events that poll() cannot see.
            next = self.x.conn.poll_for_event()?;
            if next.is_none() && !self.quit {
                let ms = if self.running.is_some() {
                    100
                } else if self.applet.live() {
                    tick.saturating_duration_since(Instant::now()).as_millis() as i32 + 1
                } else {
                    -1
                };
                self.wait(ms)?;
            }
        }
        Ok(())
    }

    fn wait(&self, ms: i32) -> Res<()> {
        let mut p = libc::pollfd { fd: self.x.conn.stream().as_raw_fd(), events: libc::POLLIN, revents: 0 };
        // SAFETY: one valid pollfd is passed.
        if unsafe { libc::poll(&mut p, 1, ms) } < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() != std::io::ErrorKind::Interrupted {
                return Err(e.into());
            }
        }
        Ok(())
    }

    fn event(&mut self, ev: Event) -> Res<()> {
        match ev {
            Event::Expose(e) if e.count == 0 => {
                for p in std::iter::once(&mut self.main).chain(self.modal.as_mut().map(|m| &mut m.0)) {
                    if p.win == e.window {
                        p.shown = None;
                    }
                }
            }
            Event::MappingNotify(e) if e.request != Mapping::POINTER => self.load_keys()?,
            Event::ClientMessage(e) if e.data.as_data32()[0] == self.x.a.WM_DELETE_WINDOW => {
                // The main window waits for its dialog and for a running change.
                if self.is_top(e.window) && self.running.is_none() {
                    if self.password_box().is_some() {
                        self.password(PasswordOutcome::Cancel)?;
                    } else {
                        self.act(ui::Event::Cancel)?;
                    }
                }
            }
            Event::ButtonPress(e) if self.is_top(e.event) && self.password_box().is_some() => {
                if let (Some(d), 1) = (self.password_box(), e.detail) {
                    d.press(e.event_x as i32, e.event_y as i32);
                }
            }
            Event::ButtonRelease(e) if e.detail == 1 && self.password_box().is_some() => {
                if self.is_top(e.event) {
                    let outcome = self.password_box().map(|d| d.release(e.event_x as i32, e.event_y as i32));
                    if let Some(o) = outcome {
                        self.password(o)?;
                    }
                }
            }
            Event::KeyPress(e) if self.password_box().is_some() => self.password_key(&e)?,
            Event::ButtonPress(e) if self.is_top(e.event) => {
                let ev = self.top().press(e.event_x as i32, e.event_y as i32, e.detail, e.time);
                self.maybe(ev)?;
            }
            Event::ButtonRelease(e) if e.detail == 1 => {
                let ev = self.top().release();
                self.maybe(ev)?;
            }
            Event::KeyPress(e) => {
                if let Some(k) = self.translate(&e) {
                    let ev = self.top().key(k);
                    self.maybe(ev)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn password_box(&mut self) -> Option<&mut PasswordDialog> {
        match &mut self.modal {
            Some((_, Modal::Password(_, d))) => Some(d),
            _ => None,
        }
    }

    fn password_key(&mut self, e: &KeyPressEvent) -> Res<()> {
        let ctrl = u16::from(e.state) & u16::from(ModMask::CONTROL) != 0;
        let symbol = match self.translate(e) {
            Some(Key::Char(c)) => u32::from(c),
            Some(Key::Enter) => 0xff0d,
            Some(Key::Escape) => 0xff1b,
            Some(Key::Backspace) => 0xff08,
            // Ctrl+U empties the field.
            None if ctrl => self.plain_symbol(e),
            _ => return Ok(()),
        };
        match self.password_box().map(|d| d.key(symbol, ctrl)) {
            Some(o) => self.password(o),
            None => Ok(()),
        }
    }

    fn plain_symbol(&self, e: &KeyPressEvent) -> u32 {
        let i = e.detail.checked_sub(self.first_key).map(usize::from);
        i.and_then(|i| self.keys.get(i)).map_or(0, |k| k[0])
    }

    /// Act on what the password dialog was told.
    fn password(&mut self, outcome: PasswordOutcome) -> Res<()> {
        if outcome == PasswordOutcome::Stay {
            return Ok(());
        }
        let Some((pane, Modal::Password(job, dialog))) = self.modal.take() else { return Ok(()) };
        self.x.conn.destroy_window(pane.win)?;
        match outcome {
            PasswordOutcome::Accept(secret) => self.launch(job, Some((secret, dialog.remember()))),
            _ => Ok(()),
        }
    }

    fn motion(&mut self, e: MotionNotifyEvent) -> Res<()> {
        if !self.is_top(e.event) {
            return Ok(());
        }
        let ev = self.top().motion(e.event_x as i32, e.event_y as i32);
        self.maybe(ev)
    }

    /// The form that gets the input.
    fn top(&mut self) -> &mut Form {
        self.modal.as_mut().map_or(&mut self.main.form, |m| &mut m.0.form)
    }

    fn is_top(&self, win: Window) -> bool {
        win == self.modal.as_ref().map_or(self.main.win, |m| m.0.win)
    }

    fn maybe(&mut self, ev: Option<ui::Event>) -> Res<()> {
        ev.map_or(Ok(()), |ev| self.act(ev))
    }

    fn act(&mut self, ev: ui::Event) -> Res<()> {
        if self.modal.is_some() {
            return match ev {
                ui::Event::Change(_) => Ok(()),
                ev => self.answer(ev == ui::Event::Click(OK)),
            };
        }
        let act = self.applet.event(&self.x, &mut self.main.form, ev)?;
        self.perform(act)
    }

    /// Do what the applet asked for.
    fn perform(&mut self, act: Act) -> Res<()> {
        match act {
            Act::None => Ok(()),
            Act::Close => {
                self.quit = true;
                Ok(())
            }
            Act::Open(name) => self.open(name),
            Act::Error(e) => self.message(Icon::Warning, &e, false),
            Act::Info(e) => self.message(Icon::Info, &e, false),
            Act::Root(job) => self.start(job),
        }
    }

    /// Open a window of its own, or raise the one that is already there.
    fn open(&mut self, name: &'static str) -> Res<()> {
        // Two of the icons are applications of their own, in their own packages.
        let other = match name {
            "programs" => Some(("rapk", "APK Manager")),
            "disk" => Some(("rdisk", "Ruztpi Disk")),
            _ => None,
        };
        self.children.retain_mut(|c| matches!(c.1.try_wait(), Ok(None)));
        if let Some((_, c)) = self.children.iter().find(|c| c.0 == name) {
            return self.x.activate(c.id());
        }
        let spawned = match other {
            Some((program, _)) => Command::new(program).stdin(Stdio::null()).spawn(),
            None => std::env::current_exe().and_then(|exe| Command::new(exe).arg(name).stdin(Stdio::null()).spawn()),
        };
        match spawned {
            Ok(c) => {
                self.children.push((name, c));
                Ok(())
            }
            Err(e) => {
                let text = match other {
                    Some((program, title)) if e.kind() == std::io::ErrorKind::NotFound => format!(
                        "{title} {}\nsudo apk add {program}",
                        tr("belum terpasang. Pasang dengan:", "is not installed. Install it with:")
                    ),
                    _ => e.to_string(),
                };
                self.message(Icon::Warning, &text, false)
            }
        }
    }

    /// Continue after a dialog was answered.
    fn answer(&mut self, ok: bool) -> Res<()> {
        let Some((pane, modal)) = self.modal.take() else { return Ok(()) };
        self.x.conn.destroy_window(pane.win)?;
        match modal {
            Modal::Message(close) => self.quit = close,
            Modal::Confirm(job) if ok => return self.ask_password(job),
            _ => {}
        }
        Ok(())
    }

    fn start(&mut self, job: Job) -> Res<()> {
        match &job.confirm {
            Some(q) => {
                let q = q.clone();
                self.dialog(Icon::Warning, &q, tr("Konfirmasi", "Confirm"), Modal::Confirm(job))
            }
            None => self.ask_password(job),
        }
    }

    fn ask_password(&mut self, job: Job) -> Res<()> {
        // SAFETY: plain libc call.
        if unsafe { libc::geteuid() } == 0 {
            return self.launch(job, None);
        }
        if let Some(secret) = self.remembered.take() {
            return self.launch(job, Some((secret, true)));
        }
        self.password_dialog(job, PasswordDialog::new())
    }

    fn password_dialog(&mut self, job: Job, dialog: PasswordDialog) -> Res<()> {
        let (w, h) = dialog.size();
        let win = self.x.window(w, h, dialog.title(), &Icon::Key.property(), Some(self.main.win))?;
        let pane = Pane { win, form: Form::new(Vec::new(), OK), canvas: Canvas::new(w, h), shown: None };
        self.modal = Some((pane, Modal::Password(job, Box::new(dialog))));
        Ok(())
    }

    fn message(&mut self, icon: Icon, text: &str, close: bool) -> Res<()> {
        let title = self.applet.title();
        self.dialog(icon, text, title, Modal::Message(close))
    }

    fn dialog(&mut self, icon: Icon, text: &str, title: &str, modal: Modal) -> Res<()> {
        let lines = self.wrap(text, 330);
        let text_w = lines.iter().map(|l| self.f.width(l, false)).max().unwrap_or(0);
        let w = (text_w + 76).max(250);
        let text_h = (lines.len() as i32 * (LINE_H + 1)).max(32);
        let mut v = vec![
            Widget::new(ui::NONE, (12, 14, 32, 32), "", Kind::Picture(icon)),
            label((56, 16, w - 60, text_h), &lines.join("\n")),
        ];
        let y = 16 + text_h + 10;
        let two = !matches!(modal, Modal::Message(_));
        let x0 = if two { w / 2 - 79 } else { w / 2 - 38 };
        v.push(Widget::new(OK, (x0, y, 76, 24), "OK", Kind::Button));
        if two {
            v.push(Widget::new(CANCEL, (x0 + 82, y, 76, 24), tr("Batal", "Cancel"), Kind::Button));
        }
        let h = y + 34;
        let win = self.x.window(w, h, title, &icon.property(), Some(self.main.win))?;
        let pane = Pane { win, form: Form::new(v, OK), canvas: Canvas::new(w, h), shown: None };
        self.modal = Some((pane, modal));
        Ok(())
    }

    /// Break long lines, such as error messages of other programs.
    fn wrap(&mut self, text: &str, max: i32) -> Vec<String> {
        let mut out = Vec::new();
        for l in text.lines() {
            let mut cur = String::new();
            for w in l.split(' ') {
                let longer = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
                if cur.is_empty() || self.f.width(&longer, false) <= max {
                    cur = longer;
                } else {
                    out.push(std::mem::replace(&mut cur, w.to_string()));
                }
            }
            out.push(self.f.fit(&cur, false, max));
        }
        out.truncate(12);
        out
    }

    /// Run the helper as root, with the password on standard input so that it shows up nowhere.
    /// `password` comes with whether to keep it for the next change.
    fn launch(&mut self, job: Job, password: Option<(Secret, bool)>) -> Res<()> {
        let exe = std::env::current_exe()?;
        let mut c = match password {
            Some(_) => sudo(&exe),
            None => Command::new(exe),
        };
        c.arg("--helper").args(&job.args).env("LC_ALL", "C");
        match c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() {
            Ok(mut child) => {
                if let Some(mut pipe) = child.stdin.take() {
                    // sudo reads exactly one line and leaves the rest to the helper. Writing
                    // fails only when sudo already gave up, which reap() reports.
                    if let Some((secret, _)) = &password {
                        let _ = secret.send(&mut pipe);
                    }
                    if let Some(line) = &job.secret {
                        let _ = pipe.write_all(format!("{line}\n").as_bytes());
                    }
                }
                if let Some((secret, true)) = password {
                    self.remembered = Some(secret);
                }
                self.running = Some((child, job));
                Ok(())
            }
            Err(e) => {
                let who = if password.is_some() { "sudo" } else { "rcontrol" };
                self.message(Icon::Warning, &format!("{who}: {e}"), false)
            }
        }
    }

    /// Report a finished helper.
    fn reap(&mut self) -> Res<()> {
        let Some((child, _)) = &mut self.running else { return Ok(()) };
        let Some(status) = child.try_wait()? else { return Ok(()) };
        let Some((mut child, job)) = self.running.take() else { return Ok(()) };
        self.main.form.busy = false;
        if status.success() {
            self.applet.applied(&mut self.main.form);
            if job.done.is_empty() {
                self.quit = job.close;
                return Ok(());
            }
            return self.message(Icon::Info, &job.done, job.close);
        }
        let mut err = String::new();
        if let Some(e) = child.stderr.take() {
            // The network tools may leave a daemon that keeps the pipe open, so do not wait for its end.
            let mut buf = [0; 2048];
            let n = e.take(2048).read(&mut buf).unwrap_or(0);
            err = String::from_utf8_lossy(&buf[..n]).trim().to_string();
        }
        if status.code() != Some(helper::FAILED) {
            // sudo did not let us in: whatever was remembered is no good.
            self.remembered = None;
            if wrong_password(&err) {
                return self.password_dialog(job, PasswordDialog::wrong());
            }
        }
        let head = if status.code() == Some(helper::FAILED) {
            tr("Perubahan gagal diterapkan.", "The change could not be applied.")
        } else {
            tr("Akun ini tidak boleh memakai sudo.", "This account may not use sudo.")
        };
        self.message(Icon::Warning, &format!("{head}\n\n{err}"), false)
    }
}

/// What sudo-rs and sudo say about a refused password.
fn wrong_password(err: &str) -> bool {
    ["Authentication failed", "incorrect password", "try again"].iter().any(|m| err.contains(m))
}
