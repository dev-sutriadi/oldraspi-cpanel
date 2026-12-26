//! The first start: name, password, time zone and keyboard, before anyone has logged in.

use crate::datetime::{current_zone, zones};
use crate::icons::Icon;
use crate::input::{current_layout, LAYOUTS};
use crate::panel::*;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};

const NAME: Id = 1;
const PASS: Id = 2;
const AGAIN: Id = 3;
const ZONE: Id = 4;
const LAYOUT: Id = 5;

struct Welcome {
    user: String,
    /// The password the image ships with. With one, the password fields may stay empty.
    default: Option<String>,
    zones: Vec<String>,
}

/// Show the window until the settings are made. It needs root and works without a window manager.
pub fn run(user: &str, default: Option<&str>) -> Res<()> {
    // SAFETY: plain libc call.
    if unsafe { libc::geteuid() } != 0 {
        return Err("welcome needs root".into());
    }
    if !crate::helper::user_name_ok(user) {
        return Err("bad account name".into());
    }
    let applet = Box::new(Welcome { user: user.into(), default: default.map(Into::into), zones: Vec::new() });
    let mut app = crate::App::new(applet)?;
    app.take_screen()?;
    app.run()?;
    if app.finished() {
        Ok(())
    } else {
        Err("the first start was not completed".into())
    }
}

impl Applet for Welcome {
    fn icon(&self) -> Icon {
        Icon::Users
    }

    fn title(&self) -> &'static str {
        tr("Selamat datang di Ruztpi", "Welcome to Ruztpi")
    }

    fn size(&self) -> (i32, i32) {
        (460, 462)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        self.zones = zones();
        let zone = current_zone();
        // The image keeps UTC until someone chooses.
        let zone = if zone == "UTC" { "Asia/Jakarta".to_string() } else { zone };
        let sel = self.zones.iter().position(|z| *z == zone).unwrap_or(0);
        let top = sel.saturating_sub(2).min(self.zones.len().saturating_sub(6));
        let layouts: Vec<String> = LAYOUTS.iter().map(|l| l.1.to_string()).collect();
        let now = current_layout();
        let layout = LAYOUTS.iter().position(|l| Some(l.0) == now.as_deref()).unwrap_or(0);
        let edit = |id, y, secret| Widget::new(id, (160, y, 280, 22), "", Kind::Edit { cur: 0, all: false, secret });
        let hello = tr(
            "Selamat datang di Ruztpi. Isi data berikut sekali saja,\nsemuanya bisa diubah nanti di Control Panel.",
            "Welcome to Ruztpi. Fill this in once, you can change all\nof it later in the Control Panel.",
        );
        let hint = match &self.default {
            Some(p) => format!(
                "{} \"{p}\".\n{}",
                tr("Kata sandi bawaan:", "Default password:"),
                tr("Kosongkan bila tidak ingin menggantinya.", "Leave empty to keep it."),
            ),
            None => tr("Minimal 6 karakter.", "At least 6 characters.").into(),
        };
        Ok(Form::new(
            vec![
                label((20, 12, w - 40, 32), hello),
                label((20, 58, 130, 16), tr("Nama Anda", "Your name")),
                edit(NAME, 54, false),
                label((20, 86, 130, 16), tr("Kata sandi baru", "New password")),
                edit(PASS, 82, true),
                label((20, 114, 130, 16), tr("Ulangi", "Repeat")),
                edit(AGAIN, 110, true),
                label((160, 137, 280, 32), &hint),
                label((20, 176, 130, 16), tr("Zona waktu", "Time zone")),
                Widget::new(ZONE, (160, 176, 280, 100), "", Kind::List { items: self.zones.clone(), sel, top }),
                label((20, 288, 130, 16), tr("Papan ketik", "Keyboard")),
                Widget::new(LAYOUT, (160, 288, 280, 68), "", Kind::List { items: layouts, sel: layout, top: layout.saturating_sub(2).min(6) }),
                label((20, 370, w - 40, 32), &format!("{} \"{}\".", tr("Nama akun untuk masuk:", "Account name for logging in:"), self.user)),
                Widget::new(OK, (w - 96, h - 34, 76, 24), tr("Selesai", "Finish"), Kind::Button),
            ],
            OK,
        ))
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        if ev != Event::Click(OK) {
            return Ok(Act::None);
        }
        let (name, pass) = (f.text(NAME).trim().to_string(), f.text(PASS).to_string());
        let keep = self.default.is_some() && pass.is_empty() && f.text(AGAIN).is_empty();
        let problem = if name.contains([':', ',']) {
            Some(tr("Nama tidak boleh memakai : atau ,", "The name must not contain : or ,"))
        } else if !keep && pass.len() < 6 {
            Some(tr("Kata sandi minimal 6 karakter.", "The password needs at least 6 characters."))
        } else if pass != f.text(AGAIN) {
            Some(tr("Kedua kata sandi tidak sama.", "The two passwords differ."))
        } else {
            None
        };
        if let Some(e) = problem {
            return Ok(Act::Error(e.into()));
        }
        let zone = self.zones.get(f.selected(ZONE)).cloned().unwrap_or_else(|| "UTC".into());
        let layout = LAYOUTS.get(f.selected(LAYOUT)).map_or("us", |l| l.0);
        Ok(Act::Root(Job {
            args: vec![if keep { "welcome-keep" } else { "welcome" }.into(), self.user.clone(), zone, layout.into(), name],
            secret: (!keep).then_some(pass),
            confirm: None,
            done: String::new(),
            close: true,
        }))
    }
}
