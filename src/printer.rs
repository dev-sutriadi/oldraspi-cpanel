//! Printers: set one up, print a test page, choose the default and empty the queue.

use crate::helper::printer::{installed, queue_ok};
use crate::icons::Icon;
use crate::panel::*;
use crate::scan;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::net::Ipv4Addr;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;

const LIST: Id = 1;
const INFO: Id = 2;
const TEST: Id = 3;
const DEFAULT: Id = 4;
const REMOVE: Id = 5;
const FLUSH: Id = 6;
const ADDR: Id = 7;
const SETUP: Id = 8;
const SCAN: Id = 9;
const FOUND: Id = 10;
const NOTE: Id = 11;
const TEST_PAGE: &str = "/usr/share/cups/data/default-testpage.pdf";

struct Queue {
    name: String,
    uri: String,
}

#[derive(Default)]
pub struct Printer {
    queues: Vec<Queue>,
    default: String,
    /// The running network search.
    search: Option<JoinHandle<Vec<scan::Printer>>>,
    found: Vec<scan::Printer>,
}

/// Run a CUPS tool as this user; the first line of its complaint on failure.
fn tool(cmd: &str, args: &[&str]) -> Result<String, String> {
    let o = Command::new(cmd)
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{cmd}: {e}"))?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
    }
    Err(format!("{cmd}: {}", String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or_default()))
}

/// Queues in the output of `lpstat -v`.
fn queues(text: &str) -> Vec<Queue> {
    text.lines()
        .filter_map(|l| l.strip_prefix("device for ")?.split_once(": "))
        .filter(|(n, _)| queue_ok(n))
        .map(|(n, u)| Queue { name: n.into(), uri: u.into() })
        .collect()
}

/// Jobs of one queue in the output of `lpstat -o`, whose lines start with "queue-number".
fn jobs(text: &str, queue: &str) -> usize {
    text.lines()
        .filter_map(|l| l.split_whitespace().next()?.rsplit_once('-'))
        .filter(|(n, _)| *n == queue)
        .count()
}

fn connection(uri: &str) -> String {
    match uri.split_once("://") {
        Some(("usb", _)) => "USB".into(),
        Some((_, rest)) => format!("{} {}", tr("Jaringan", "Network"), rest.split(['/', ':', '?']).next().unwrap_or_default()),
        None => uri.into(),
    }
}

fn found_row(p: &scan::Printer) -> String {
    let model = if p.model.is_empty() { tr("Printer", "Printer") } else { &p.model };
    format!("{}  -  {model}", p.ip)
}

impl Applet for Printer {
    fn icon(&self) -> Icon {
        Icon::Printer
    }

    fn title(&self) -> &'static str {
        "Printer"
    }

    fn size(&self) -> (i32, i32) {
        (400, 382)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        let button = |id, x, y, bw, text| Widget::new(id, (x, y, bw, 24), text, Kind::Button);
        let list = |id, y| Widget::new(id, (20, y, w - 40, 52), "", Kind::List { items: Vec::new(), sel: 0, top: 0 });
        let v = vec![
            group((8, 6, w - 16, 170), tr("Printer terpasang", "Installed printers")),
            list(LIST, 24),
            Widget::new(INFO, (22, 80, w - 44, 32), "", Kind::Label),
            button(TEST, 22, 114, 170, tr("Cetak halaman uji", "Print test page")),
            button(DEFAULT, 208, 114, 170, tr("Jadikan bawaan", "Make default")),
            button(FLUSH, 22, 144, 170, tr("Batalkan antrean", "Cancel print jobs")),
            button(REMOVE, 208, 144, 170, tr("Hapus printer", "Remove printer")),
            group((8, 182, w - 16, 160), tr("Tambah printer", "Add a printer")),
            button(SCAN, 22, 200, 170, tr("Cari printer", "Search for printers")),
            Widget::new(NOTE, (202, 204, w - 220, 16), tr("Nyalakan printernya.", "Turn the printer on."), Kind::Label),
            list(FOUND, 230),
            label((22, 290, 80, 16), tr("Alamat IP", "IP address")),
            Widget::new(ADDR, (102, 286, 132, 22), "", Kind::Edit { cur: 0, all: false, secret: false }),
            button(SETUP, 244, 285, 134, tr("Pasang", "Set up")),
            label((22, 318, w - 44, 16), tr("Printer USB: biarkan alamat IP kosong.", "USB printer: leave the IP address empty.")),
            button(CANCEL, w - 86, h - 34, 76, tr("Tutup", "Close")),
        ];
        let mut f = Form::new(v, SETUP);
        self.refresh(&mut f);
        self.show_found(&mut f);
        Ok(f)
    }

    fn live(&self) -> bool {
        self.search.is_some()
    }

    fn tick(&mut self, f: &mut Form) {
        if !self.search.as_ref().is_some_and(JoinHandle::is_finished) {
            return;
        }
        self.found = self.search.take().and_then(|s| s.join().ok()).unwrap_or_default();
        self.show_found(f);
        f.enable(&[SCAN], true);
        if let Some(first) = self.found.first() {
            f.set_text(ADDR, &first.ip.to_string());
        }
        let note = match self.found.len() {
            0 => tr("Tidak ketemu.", "None found.").to_string(),
            n => format!("{n} {}", tr("ketemu, pilih lalu Pasang.", "found. Pick, then Set up.")),
        };
        f.set_text(NOTE, &note);
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        let name = self.queues.get(f.selected(LIST)).map(|q| q.name.clone());
        let act = match (ev, name) {
            (Event::Change(LIST), _) => Act::None,
            (Event::Click(SETUP), _) => return Ok(self.setup(f)),
            (Event::Click(SCAN), _) => {
                if self.search.is_none() {
                    self.search = std::thread::Builder::new().spawn(scan::search).ok();
                    f.enable(&[SCAN], self.search.is_none());
                    f.set_text(NOTE, tr("Mencari, tunggu...", "Searching, please wait..."));
                }
                return Ok(Act::None);
            }
            (Event::Change(FOUND), _) => {
                if let Some(p) = self.found.get(f.selected(FOUND)) {
                    f.set_text(ADDR, &p.ip.to_string());
                }
                return Ok(Act::None);
            }
            (Event::Click(TEST), Some(n)) => match tool("lp", &["-d", &n, TEST_PAGE]) {
                Ok(_) => Act::Info(tr("Halaman uji dikirim ke printer.", "The test page was sent to the printer.").into()),
                Err(e) => Act::Error(e),
            },
            (Event::Click(FLUSH), Some(n)) => tool("cancel", &["-a", &n]).map_or_else(Act::Error, |_| Act::None),
            (Event::Click(DEFAULT), Some(n)) => root(vec!["default".into(), n], None),
            (Event::Click(REMOVE), Some(n)) => {
                let q = format!("{} {n}?", tr("Hapus printer", "Remove the printer"));
                root(vec!["remove".into(), n], Some(q))
            }
            (Event::Click(CANCEL) | Event::Cancel, _) => return Ok(Act::Close),
            _ => return Ok(Act::None),
        };
        self.refresh(f);
        Ok(act)
    }

    fn applied(&mut self, f: &mut Form) {
        self.refresh(f);
    }
}

fn root(args: Vec<String>, confirm: Option<String>) -> Act {
    let args = std::iter::once("printer".to_string()).chain(args).collect();
    Act::Root(Job { args, secret: None, confirm, done: String::new(), close: false })
}

impl Printer {
    fn setup(&self, f: &Form) -> Act {
        let ip = f.text(ADDR).trim();
        if !ip.is_empty() && ip.parse::<Ipv4Addr>().is_err() {
            return Act::Error(tr("Alamat IP tidak benar, contoh: 192.168.1.50", "That is not an IP address, e.g. 192.168.1.50").into());
        }
        let confirm = (!installed()).then(|| {
            tr(
                "Dukungan printer akan dipasang dulu (perlu internet, sekitar 150 MB, beberapa menit di Pi 1). Lanjutkan?",
                "Printer support is installed first (needs internet, about 150 MB, a few minutes on a Pi 1). Continue?",
            )
            .into()
        });
        Act::Root(Job {
            args: vec!["printer".into(), "setup".into(), if ip.is_empty() { "-".into() } else { ip.into() }],
            secret: None,
            confirm,
            done: tr(
                "Printer siap dan jadi printer bawaan. Coba Cetak halaman uji.",
                "The printer is ready and is the default. Try a test page.",
            )
            .into(),
            close: false,
        })
    }

    fn show_found(&self, f: &mut Form) {
        if let Kind::List { items, sel, top } = &mut f.get_mut(FOUND).kind {
            *items = self.found.iter().map(found_row).collect();
            (*sel, *top) = (0, 0);
        }
    }

    /// Read the queues again, keeping the selected one.
    fn refresh(&mut self, f: &mut Form) {
        let selected = self.queues.get(f.selected(LIST)).map(|q| q.name.clone());
        let have = installed();
        // lpstat fails when there are no printers, so a failure counts as an empty list.
        let ask = |a: &[&str]| if have { tool("lpstat", a).unwrap_or_default() } else { String::new() };
        self.queues = queues(&ask(&["-v"]));
        self.default = ask(&["-d"]).rsplit_once(": ").map_or(String::new(), |d| d.1.trim().into());
        let waiting = ask(&["-o"]);
        let at = self.queues.iter().position(|q| Some(&q.name) == selected.as_ref().or(Some(&self.default))).unwrap_or(0);
        let rows = self.queues.iter().map(|q| {
            let mark = if q.name == self.default { tr(" (bawaan)", " (default)") } else { "" };
            format!("{}{mark}", q.name)
        });
        if let Kind::List { items, sel, top } = &mut f.get_mut(LIST).kind {
            *items = rows.collect();
            *sel = at;
            *top = (*top).min(at);
        }
        let text = match self.queues.get(at) {
            Some(q) => format!(
                "{}\n{} {}",
                connection(&q.uri),
                tr("Dokumen dalam antrean:", "Documents waiting:"),
                jobs(&waiting, &q.name)
            ),
            None if have => tr("Belum ada printer.", "There is no printer yet.").into(),
            None => tr("Dukungan printer belum terpasang.", "Printer support is not installed yet.").into(),
        };
        f.set_text(INFO, &text);
        f.enable(&[TEST, DEFAULT, REMOVE, FLUSH], !self.queues.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lpstat_is_read() {
        let q = queues("device for EPSON_L3250_Series: socket://192.168.1.5:9100\n");
        assert_eq!((q[0].name.as_str(), connection(&q[0].uri).ends_with("192.168.1.5")), ("EPSON_L3250_Series", true));
        assert_eq!(jobs("A-1 pi 10 x\nA-2 pi 10 x\nB-A-3 pi 1 x\n", "A"), 2);
    }
}
