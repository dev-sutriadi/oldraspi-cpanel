//! Date and time: time zone, synchronisation and, without it, the clock itself.

use crate::helper::{zone_ok, ZONES};
use crate::icons::Icon;
use crate::panel::*;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::path::Path;
use std::process::Command;

const NOW: Id = 1;
const LIST: Id = 2;
const SYNC: Id = 3;
const NOW_SYNC: Id = 4;
const TIME: Id = 5;

#[derive(Default)]
pub struct DateTime {
    zones: Vec<String>,
    zone: String,
    sync: bool,
    /// What the time field showed before the user typed.
    shown: String,
}

/// All time zones, those of Indonesia first, then in alphabetical order.
pub fn zones() -> Vec<String> {
    parse_zones(&std::fs::read_to_string(format!("{ZONES}/zone1970.tab")).unwrap_or_default())
}

fn parse_zones(tab: &str) -> Vec<String> {
    let mut all: Vec<(bool, String)> = tab
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut c = l.split('\t');
            let (codes, name) = (c.next()?, c.nth(1)?);
            Some((!codes.split(',').any(|x| x == "ID"), name.to_string()))
        })
        .collect();
    all.sort();
    let mut all: Vec<String> = all.into_iter().map(|z| z.1).collect();
    all.push("UTC".into());
    all
}

pub fn current_zone() -> String {
    let link = std::fs::read_link("/etc/localtime").unwrap_or_default();
    let name = link.to_str().and_then(|l| l.split_once("zoneinfo/")).map_or("UTC", |p| p.1);
    name.to_string()
}

fn sync_on() -> bool {
    Path::new("/etc/runlevels/default/chronyd").exists()
}

/// Local time as the system tells it now.
fn now() -> String {
    Command::new("date")
        .arg("+%Y-%m-%d %H:%M")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

impl Applet for DateTime {
    fn icon(&self) -> Icon {
        Icon::Clock
    }

    fn title(&self) -> &'static str {
        tr("Tanggal dan Waktu", "Date and Time")
    }

    fn size(&self) -> (i32, i32) {
        (380, 420)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        self.zones = zones();
        self.zone = current_zone();
        self.sync = sync_on();
        self.shown = now();
        let sel = self.zones.iter().position(|z| *z == self.zone).unwrap_or(0);
        let top = sel.saturating_sub(3).min(self.zones.len().saturating_sub(8));
        let mut v = vec![
            Widget::new(NOW, (20, 8, w - 40, 16), "", Kind::Label),
            group((8, 28, w - 16, 168), tr("Zona waktu", "Time zone")),
            Widget::new(LIST, (20, 48, w - 40, 132), "", Kind::List { items: self.zones.clone(), sel, top }),
            group((8, 204, w - 16, 130), tr("Jam", "Clock")),
            Widget::new(SYNC, (22, 224, w - 44, 16), tr("Sinkronkan otomatis dari internet", "Set the time from the internet"), Kind::Check { on: self.sync }),
            Widget::new(NOW_SYNC, (40, 246, 170, 24), tr("Sinkronkan sekarang", "Synchronise now"), Kind::Button),
            label((22, 284, 130, 16), tr("Atur sendiri:", "Set by hand:")),
            Widget::new(TIME, (160, 280, 140, 22), &self.shown, Kind::Edit { cur: 0, all: false, secret: false }),
            label((22, 310, w - 44, 16), tr("Bentuk: TTTT-BB-HH JJ:MM", "Form: YYYY-MM-DD HH:MM")),
        ];
        v.extend(buttons(w, h));
        let mut f = Form::new(v, OK);
        self.shape(&mut f);
        self.tick(&mut f);
        Ok(f)
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        Ok(match ev {
            Event::Change(SYNC) => {
                self.shape(f);
                Act::None
            }
            Event::Click(NOW_SYNC) => Act::Root(Job {
                args: vec!["sync".into()],
                secret: None,
                confirm: None,
                done: tr("Jam disinkronkan bila ada internet.", "The clock is being synchronised if there is internet.").into(),
                close: false,
            }),
            Event::Click(OK) => self.apply(f, true),
            Event::Click(APPLY) => self.apply(f, false),
            Event::Click(CANCEL) | Event::Cancel => Act::Close,
            _ => Act::None,
        })
    }

    fn applied(&mut self, f: &mut Form) {
        self.zone = current_zone();
        self.sync = sync_on();
        self.shown = now();
        f.set_text(TIME, &self.shown);
        self.tick(f);
    }

    fn live(&self) -> bool {
        true
    }

    fn tick(&mut self, f: &mut Form) {
        f.set_text(NOW, &format!("{} {}  ({})", tr("Sekarang:", "Now:"), now(), self.zone));
    }
}

impl DateTime {
    fn shape(&self, f: &mut Form) {
        let sync = f.is_on(SYNC);
        f.enable(&[TIME], !sync);
        f.enable(&[NOW_SYNC], sync && self.sync);
    }

    fn apply(&self, f: &Form, close: bool) -> Act {
        let idle = if close { Act::Close } else { Act::None };
        let zone = self.zones.get(f.selected(LIST)).cloned().unwrap_or_else(|| self.zone.clone());
        let sync = f.is_on(SYNC);
        // Only a value the user changed sets the clock.
        let typed = f.text(TIME).trim();
        let time = if sync || typed == self.shown { "-" } else { typed };
        if zone == self.zone && sync == self.sync && time == "-" {
            return idle;
        }
        let tab = std::fs::read_to_string(format!("{ZONES}/zone1970.tab")).unwrap_or_default();
        if !zone_ok(&zone, &tab) {
            return Act::Error(tr("Zona waktu tidak dikenal.", "Unknown time zone.").into());
        }
        Act::Root(Job {
            args: vec!["datetime".into(), zone, if sync { "on" } else { "off" }.into(), time.into()],
            secret: None,
            confirm: None,
            done: String::new(),
            close,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indonesia_comes_first() {
        let z = parse_zones("# c\nAF\t+34\tAsia/Kabul\nID\t-05\tAsia/Makassar\nAD\t+42\tEurope/Andorra\n");
        assert_eq!(z, ["Asia/Makassar", "Asia/Kabul", "Europe/Andorra", "UTC"]);
    }
}
