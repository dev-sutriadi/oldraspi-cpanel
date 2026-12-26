//! Regional formats: how numbers, money, dates and times are written. Per user, no root.
//!
//! musl has no number or money formats of its own, so the choice is kept in
//! `~/.config/ruztpi/region.conf` for the Ruztpi applications to read:
//!
//! ```text
//! region = id-ID
//! decimal = comma
//! group = dot
//! date = dmy
//! date_separator = slash
//! hours = 24
//! currency = Rp
//! list_separator = semicolon
//! ```

use crate::icons::Icon;
use crate::panel::*;
use crate::settings::{home, read_or_empty, tr, write_file};
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::io;
use std::path::PathBuf;

const LIST: Id = 1;
const NUMBER: Id = 2;
const MONEY: Id = 3;
const DATE: Id = 4;
const TIME: Id = 5;
const FORMULA: Id = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Order {
    Mdy,
    Dmy,
    Ymd,
}

/// One region. The tags are the ones GridCraft uses.
struct Region {
    tag: &'static str,
    name: &'static str,
    decimal: char,
    group: char,
    /// Indian grouping: three digits, then twos.
    indian: bool,
    order: Order,
    date_sep: char,
    hours12: bool,
    currency: &'static str,
    /// The symbol comes after the number, with a space.
    after: bool,
}

const fn region(
    tag: &'static str,
    name: &'static str,
    (decimal, group): (char, char),
    (order, date_sep): (Order, char),
    currency: &'static str,
) -> Region {
    Region { tag, name, decimal, group, indian: false, order, date_sep, hours12: false, currency, after: false }
}

const fn after(r: Region) -> Region {
    Region { after: true, ..r }
}

const COMMA: (char, char) = (',', '.');
const POINT: (char, char) = ('.', ',');
const SPACE: (char, char) = (',', '\u{a0}');

const REGIONS: [Region; 14] = [
    region("id-ID", "Indonesia", COMMA, (Order::Dmy, '/'), "Rp"),
    Region { hours12: true, ..region("en-US", "English (United States)", POINT, (Order::Mdy, '/'), "$") },
    region("en-GB", "English (United Kingdom)", POINT, (Order::Dmy, '/'), "£"),
    Region { indian: true, hours12: true, ..region("en-IN", "English (India)", POINT, (Order::Dmy, '/'), "₹") },
    after(region("de-DE", "Deutsch (Deutschland)", COMMA, (Order::Dmy, '.'), "€")),
    after(region("fr-FR", "Français (France)", SPACE, (Order::Dmy, '/'), "€")),
    after(region("es-ES", "Español (España)", COMMA, (Order::Dmy, '/'), "€")),
    after(region("it-IT", "Italiano (Italia)", COMMA, (Order::Dmy, '/'), "€")),
    region("nl-NL", "Nederlands (Nederland)", COMMA, (Order::Dmy, '-'), "€"),
    region("pt-BR", "Português (Brasil)", COMMA, (Order::Dmy, '/'), "R$"),
    after(region("pt-PT", "Português (Portugal)", SPACE, (Order::Dmy, '/'), "€")),
    region("ja-JP", "Japanese (Japan)", POINT, (Order::Ymd, '/'), "¥"),
    region("ko-KR", "Korean (Korea)", POINT, (Order::Ymd, '-'), "₩"),
    region("zh-CN", "Chinese (China)", POINT, (Order::Ymd, '/'), "¥"),
];

impl Region {
    /// 1234567.89 as this region writes it.
    fn number(&self) -> String {
        let whole = if self.indian { ["12", "34", "567"] } else { ["1", "234", "567"] };
        format!("{}{}89", whole.join(&self.group.to_string()), self.decimal)
    }

    fn money(&self) -> String {
        if self.after {
            format!("{}\u{a0}{}", self.number(), self.currency)
        } else {
            format!("{}{}", self.currency, self.number())
        }
    }

    /// 31 December 2026, a date in which day and month cannot be mistaken.
    fn date(&self) -> String {
        let parts = match self.order {
            Order::Mdy => ["12", "31", "2026"],
            Order::Dmy => ["31", "12", "2026"],
            Order::Ymd => ["2026", "12", "31"],
        };
        parts.join(&self.date_sep.to_string())
    }

    fn time(&self) -> &'static str {
        if self.hours12 {
            "9:45 PM"
        } else {
            "21:45"
        }
    }

    /// What separates the arguments of a formula: a semicolon where the comma is the decimal mark.
    fn list_separator(&self) -> char {
        if self.decimal == ',' {
            ';'
        } else {
            ','
        }
    }

    fn file_text(&self) -> String {
        let mark = |c| match c {
            ',' => "comma",
            '.' => "dot",
            ';' => "semicolon",
            '/' => "slash",
            '-' => "dash",
            _ => "space",
        };
        let order = match self.order {
            Order::Mdy => "mdy",
            Order::Dmy => "dmy",
            Order::Ymd => "ymd",
        };
        format!(
            "# Written by rcontrol, read by Ruztpi applications\n\
             region = {}\ndecimal = {}\ngroup = {}\ndate = {order}\ndate_separator = {}\nhours = {}\n\
             currency = {}\nlist_separator = {}\n",
            self.tag,
            mark(self.decimal),
            mark(self.group),
            mark(self.date_sep),
            if self.hours12 { 12 } else { 24 },
            self.currency,
            mark(self.list_separator()),
        )
    }
}

fn path() -> io::Result<PathBuf> {
    let dir = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty());
    Ok(dir.map_or(home()?.join(".config"), PathBuf::from).join("ruztpi/region.conf"))
}

/// The row of the region in the file, else of the locale ("en_US.UTF-8"), else Indonesia.
fn chosen(file: &str, locale: &str) -> usize {
    let saved = file.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == "region").map(|(_, v)| v.trim());
    let locale = locale.split(['.', '@']).next().unwrap_or("").replace('_', "-");
    let row = [saved, Some(locale.as_str())]
        .into_iter()
        .flatten()
        .find_map(|tag| REGIONS.iter().position(|r| r.tag == tag))
        .unwrap_or(0);
    row
}

fn examples(f: &mut Form, r: &Region) {
    f.set_text(NUMBER, &r.number());
    f.set_text(MONEY, &r.money());
    f.set_text(DATE, &r.date());
    f.set_text(TIME, r.time());
    f.set_text(FORMULA, &format!("=SUM(A1{} B1)", r.list_separator()));
}

#[derive(Default)]
pub struct Regional {
    /// The row that is saved, or in effect without a file.
    saved: usize,
    has_file: bool,
}

impl Applet for Regional {
    fn icon(&self) -> Icon {
        Icon::Region
    }

    fn title(&self) -> &'static str {
        tr("Format Regional", "Regional Formats")
    }

    fn size(&self) -> (i32, i32) {
        (380, 348)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        let file = path().and_then(|p| read_or_empty(&p)).unwrap_or_default();
        let locale = ["LC_ALL", "LC_NUMERIC", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        self.has_file = !file.is_empty();
        self.saved = chosen(&file, &locale.unwrap_or_default());
        let items: Vec<String> = REGIONS.iter().map(|r| r.name.to_string()).collect();
        let top = self.saved.saturating_sub(2).min(items.len() - 6);
        let mut v = vec![
            group((8, 6, w - 16, 132), tr("Wilayah", "Region")),
            Widget::new(LIST, (22, 26, w - 44, 100), "", Kind::List { items, sel: self.saved, top }),
            group((8, 148, w - 16, 130), tr("Contoh", "Examples")),
        ];
        let rows = [
            (NUMBER, tr("Angka", "Number")),
            (MONEY, tr("Mata uang", "Currency")),
            (DATE, tr("Tanggal", "Date")),
            (TIME, tr("Jam", "Time")),
            (FORMULA, tr("Rumus", "Formula")),
        ];
        for (i, (id, name)) in rows.into_iter().enumerate() {
            let y = 168 + 21 * i as i32;
            v.push(label((22, y, 130, 16), name));
            v.push(Widget::new(id, (160, y, w - 176, 16), "", Kind::Label));
        }
        v.push(label((16, 286, w - 32, 16), tr("Berlaku saat aplikasi dibuka lagi.", "Applies when an application is opened again.")));
        v.extend(buttons(w, h));
        let mut f = Form::new(v, OK);
        examples(&mut f, &REGIONS[self.saved]);
        Ok(f)
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        let row = f.selected(LIST).min(REGIONS.len() - 1);
        match ev {
            Event::Change(LIST) => examples(f, &REGIONS[row]),
            Event::Click(id @ (OK | APPLY)) => {
                if row != self.saved || !self.has_file {
                    if let Err(e) = path().and_then(|p| write_file(&p, &REGIONS[row].file_text())) {
                        return Ok(Act::Error(e.to_string()));
                    }
                    (self.saved, self.has_file) = (row, true);
                }
                if id == OK {
                    return Ok(Act::Close);
                }
            }
            Event::Click(CANCEL) | Event::Cancel => return Ok(Act::Close),
            _ => {}
        }
        Ok(Act::None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_follow_the_region() {
        let by = |tag| &REGIONS[chosen("", tag)];
        assert_eq!(by("id_ID.UTF-8").money(), "Rp1.234.567,89");
        assert_eq!(by("en_US.UTF-8").date(), "12/31/2026");
        assert_eq!(by("en_IN").number(), "12,34,567.89");
        assert_eq!(by("de_DE@euro").money(), "1.234.567,89\u{a0}€");
        assert_eq!(by("C.UTF-8").tag, "id-ID");
    }

    #[test]
    fn the_file_wins_over_the_locale() {
        for (i, r) in REGIONS.iter().enumerate() {
            assert_eq!(chosen(&r.file_text(), "en_US.UTF-8"), i, "{}", r.tag);
        }
        assert!(REGIONS[0].file_text().contains("decimal = comma\ngroup = dot\n"));
        assert!(REGIONS[0].file_text().contains("list_separator = semicolon\n"));
    }
}
