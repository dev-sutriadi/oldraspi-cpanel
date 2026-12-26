//! Mouse and keyboard: layout, key repeat, pointer speed and the left hand. Per user, no root.

use crate::icons::Icon;
use crate::panel::*;
use crate::settings::{tr, Saved};
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::process::Command;

const LAYOUT: Id = 1;
const DELAY: Id = 2;
const RATE: Id = 3;
const SPEED: Id = 4;
const LEFT: Id = 5;
const TRY: Id = 6;
const SECOND: Id = 7;

/// XKB layouts offered, with a name for people.
pub const LAYOUTS: [(&str, &str); 10] = [
    ("us", "US (Amerika)"),
    ("gb", "UK (Inggris)"),
    ("de", "Deutsch"),
    ("fr", "Francais"),
    ("es", "Espanol"),
    ("it", "Italiano"),
    ("br", "Portugues (Brasil)"),
    ("jp", "Japanese"),
    ("se", "Svenska"),
    ("ch", "Schweiz"),
];

/// Layouts that only make sense as the second one: the first stays Latin, so that passwords and
/// commands can always be typed.
pub const OTHER_SCRIPTS: [(&str, &str); 3] = [("ara", "Arab"), ("ru", "Rusia"), ("gr", "Yunani")];

/// The key combination that switches between the two layouts.
const SWITCH: &str = "grp:alt_shift_toggle";

/// What the list of second layouts offers, after "none".
fn seconds() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    OTHER_SCRIPTS.iter().chain(&LAYOUTS)
}

/// The arguments for setxkbmap: "us", or "us,ara" with the switching keys.
fn xkb_args(layouts: &str) -> Vec<&str> {
    let mut args = vec!["-layout", layouts, "-option", ""];
    if layouts.contains(',') {
        args.extend(["-option", SWITCH]);
    }
    args
}

fn run(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default()
}

/// All layouts in use, such as "us,ara".
fn current_layouts() -> String {
    let q = run("setxkbmap", &["-query"]);
    q.lines().find_map(|l| l.strip_prefix("layout:")).map_or_else(String::new, |l| l.trim().to_string())
}

pub fn current_layout() -> Option<String> {
    current_layouts().split(',').next().filter(|l| !l.is_empty()).map(str::to_string)
}

/// Delay in ms and rate per second from "xset q".
fn parse_repeat(q: &str) -> Option<(u16, u16)> {
    let l = q.lines().find(|l| l.contains("repeat delay:"))?;
    let mut n = l.split_whitespace().filter_map(|w| w.parse().ok());
    Some((n.next()?, n.next()?))
}

// Sliders go from slow on the left to fast on the right.
fn delay_of(v: i32) -> u16 {
    (1000 - v * 17 / 2) as u16
}

fn delay_at(ms: u16) -> i32 {
    ((1000 - i32::from(ms)) * 2 / 17).clamp(0, 100)
}

fn rate_of(v: i32) -> u16 {
    (5 + v * 55 / 100) as u16
}

fn rate_at(r: u16) -> i32 {
    ((i32::from(r) - 5) * 100 / 55).clamp(0, 100)
}

/// Apply what the user saved, at login.
pub fn restore(s: &Saved) {
    if let Some(l) = &s.layout {
        run("setxkbmap", &xkb_args(l));
    }
    if let Some((d, r)) = s.repeat {
        run("xset", &["r", "rate", &d.to_string(), &r.to_string()]);
    }
    if s.pointer.is_none() && s.left_handed.is_none() {
        return;
    }
    let Ok(x) = X::open() else { return };
    let apply = || -> Res<()> {
        if let Some(p) = s.pointer {
            x.set_pointer_speed(p)?;
        }
        if let Some(l) = s.left_handed {
            x.set_left_handed(l)?;
        }
        x.blank_timeout()?;
        Ok(())
    };
    if let Err(e) = apply() {
        eprintln!("rcontrol: {e}");
    }
}

/// What is in effect, to tell what the user changed.
#[derive(Default)]
pub struct Input {
    layout: usize,
    /// Row in the list of second layouts; 0 is none.
    second: usize,
    repeat: (i32, i32),
    speed: Option<i32>,
    left: bool,
}

impl Applet for Input {
    fn icon(&self) -> Icon {
        Icon::Keyboard
    }

    fn title(&self) -> &'static str {
        "Mouse/Keyboard"
    }

    fn size(&self) -> (i32, i32) {
        (380, 440)
    }

    fn form(&mut self, x: &X) -> Res<Form> {
        let (w, h) = self.size();
        let now = current_layout();
        let both = current_layouts();
        let other = both.split(',').nth(1);
        self.second = seconds().position(|l| Some(l.0) == other).map_or(0, |i| i + 1);
        self.layout = LAYOUTS.iter().position(|l| Some(l.0) == now.as_deref()).unwrap_or(usize::MAX);
        let (d, r) = parse_repeat(&run("xset", &["q"])).unwrap_or((660, 25));
        self.repeat = (delay_at(d), rate_at(r));
        self.speed = x.pointer_speed();
        self.left = x.left_handed()?;
        let items: Vec<String> = LAYOUTS.iter().map(|l| l.1.to_string()).collect();
        let sel = if self.layout < items.len() { self.layout } else { 0 };
        let mut others = vec![tr("(tidak ada)", "(none)").to_string()];
        others.extend(seconds().map(|l| l.1.to_string()));
        let slider = |id, y, v: i32| Widget::new(id, (160, y, 190, 30), "", Kind::Slider { v });
        let mut v = vec![
            group((8, 6, w - 16, 222), tr("Papan ketik", "Keyboard")),
            label((22, 26, 160, 16), tr("Tata letak", "Layout")),
            Widget::new(LAYOUT, (22, 44, 162, 68), "", Kind::List { items, sel, top: sel.saturating_sub(2).min(6) }),
            label((196, 26, 160, 16), tr("Kedua (Alt+Shift)", "Second (Alt+Shift)")),
            Widget::new(SECOND, (196, 44, 162, 68), "", Kind::List { items: others, sel: self.second, top: self.second.saturating_sub(2).min(10) }),
            label((22, 124, 130, 30), tr("Jeda sebelum\nmengulang", "Repeat delay")),
            slider(DELAY, 120, self.repeat.0),
            label((22, 162, 130, 16), tr("Kecepatan ulang", "Repeat rate")),
            slider(RATE, 158, self.repeat.1),
            label((22, 200, 130, 16), tr("Coba di sini", "Try it here")),
            Widget::new(TRY, (160, 196, 190, 22), "", Kind::Edit { cur: 0, all: false, secret: false }),
            group((8, 238, w - 16, 112), "Mouse"),
            label((22, 262, 130, 16), tr("Kecepatan", "Pointer speed")),
            slider(SPEED, 258, self.speed.unwrap_or(50)),
            Widget::new(LEFT, (22, 300, w - 44, 16), tr("Untuk tangan kiri (tukar tombol)", "Left-handed (swap buttons)"), Kind::Check { on: self.left }),
        ];
        if self.speed.is_none() {
            v.push(label((22, 324, w - 44, 16), tr("Kecepatan mouse ini tidak bisa diubah.", "This mouse speed cannot be changed.")));
        }
        v.extend(buttons(w, h));
        let mut f = Form::new(v, OK);
        f.enable(&[SPEED], self.speed.is_some());
        Ok(f)
    }

    fn event(&mut self, x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        match ev {
            Event::Click(OK) => self.apply(x, f, true),
            Event::Click(APPLY) => self.apply(x, f, false),
            Event::Click(CANCEL) | Event::Cancel => Ok(Act::Close),
            _ => Ok(Act::None),
        }
    }
}

impl Input {
    fn apply(&mut self, x: &X, f: &Form, close: bool) -> Res<Act> {
        let layout = f.selected(LAYOUT);
        let repeat = (f.slider(DELAY), f.slider(RATE));
        let speed = self.speed.map(|_| f.slider(SPEED));
        let left = f.is_on(LEFT);
        // An unknown layout stays as it is unless another one is picked.
        let second = f.selected(SECOND);
        let new_layout = second != self.second || (layout != self.layout && (self.layout != usize::MAX || layout != 0));
        if !new_layout && repeat == self.repeat && speed == self.speed && left == self.left {
            return Ok(if close { Act::Close } else { Act::None });
        }
        let mut s = Saved::load();
        if new_layout {
            let first = LAYOUTS[layout].0;
            let other = second.checked_sub(1).and_then(|i| seconds().nth(i)).filter(|l| l.0 != first);
            s.layout = Some(other.map_or_else(|| first.into(), |l| format!("{first},{}", l.0)));
        }
        if repeat != self.repeat {
            s.repeat = Some((delay_of(repeat.0), rate_of(repeat.1)));
        }
        if speed != self.speed {
            s.pointer = speed;
        }
        if left != self.left {
            s.left_handed = Some(left);
        }
        restore(&s);
        x.blank_timeout()?;
        if let Err(e) = s.save() {
            return Ok(Act::Error(e.to_string()));
        }
        if new_layout {
            (self.layout, self.second) = (layout, second);
        }
        (self.repeat, self.speed, self.left) = (repeat, speed, left);
        Ok(if close { Act::Close } else { Act::None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_layouts_get_switching_keys() {
        assert_eq!(xkb_args("us"), ["-layout", "us", "-option", ""]);
        assert_eq!(xkb_args("us,ara"), ["-layout", "us,ara", "-option", "", "-option", SWITCH]);
    }

    #[test]
    fn repeat_is_read_and_scaled() {
        let q = "Keyboard Control:\n  auto repeat delay:  660    repeat rate:  25\n";
        assert_eq!(parse_repeat(q), Some((660, 25)));
        assert_eq!((delay_of(0), delay_of(100), rate_of(0), rate_of(100)), (1000, 150, 5, 60));
        assert!((delay_at(660) - 40).abs() <= 1 && (rate_at(25) - 36).abs() <= 1);
    }
}
