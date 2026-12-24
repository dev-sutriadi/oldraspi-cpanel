//! Display: background colour, screen blanking and resolution.

use crate::helper::{boot_file, MODES};
use crate::icons::Icon;
use crate::panel::*;
use crate::settings::{self, get_block, read_or_empty, tr, write_file, Saved};
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};

const COLORS: Id = 1;
const PREVIEW: Id = 2;
const LIST: Id = 3;
const TIMES: Id = 10;
const MINUTES: [u16; 6] = [0, 5, 10, 15, 30, 60];

const PALETTE: [u32; 16] = [
    0x8c1842, 0x000080, 0x3a6ea5, 0x2e3440, 0x000000, 0x404040, 0x808080, 0xc0c0c0, 0x004000, 0x408060, 0x800000,
    0x804040, 0x400040, 0x604080, 0x806020, 0xffffff,
];

/// The state that is in effect, to tell what the user changed.
#[derive(Default)]
pub struct Display {
    color: Option<usize>,
    minutes: Option<usize>,
    mode: usize,
}

fn prefs() -> std::io::Result<std::path::PathBuf> {
    // IceWM reads this file last, so it also wins over the theme.
    Ok(settings::home()?.join(".icewm/prefoverride"))
}

const KEY: &str = "DesktopBackgroundColor";

fn has_key(l: &str) -> bool {
    l.split('=').next().is_some_and(|k| k.trim() == KEY)
}

/// The colour in an IceWM settings file: "rgb:RR/GG/BB" or "#RRGGBB".
fn read_color(text: &str) -> Option<u32> {
    let v = text.lines().rfind(|l| has_key(l))?.split_once('=')?.1.trim().trim_matches('"').to_string();
    let hex = v.strip_prefix("rgb:").map(|s| s.replace('/', "")).or_else(|| v.strip_prefix('#').map(String::from))?;
    (hex.len() == 6).then(|| u32::from_str_radix(&hex, 16).ok())?
}

fn write_color(text: &str, c: u32) -> String {
    let mut out: String = text.lines().filter(|l| !has_key(l)).map(|l| format!("{l}\n")).collect();
    out += &format!("{KEY}=\"rgb:{:02x}/{:02x}/{:02x}\"\n", c >> 16 & 255, c >> 8 & 255, c & 255);
    out
}

fn current_color() -> Option<u32> {
    let dir = settings::home().ok()?.join(".icewm");
    ["prefoverride", "preferences"]
        .iter()
        .find_map(|n| read_color(&read_or_empty(&dir.join(n)).ok()?))
}

/// Position in the resolution list: 0 is automatic, then MODES.
fn current_mode() -> usize {
    let block = boot_file().and_then(|p| get_block(&read_or_empty(&p).ok()?, "display")).unwrap_or_default();
    let mode = block.lines().find_map(|l| l.strip_prefix("hdmi_mode=")).and_then(|m| m.parse::<u8>().ok());
    MODES.iter().position(|m| Some(m.2) == mode).map_or(0, |i| i + 1)
}

impl Applet for Display {
    fn icon(&self) -> Icon {
        Icon::Display
    }

    fn title(&self) -> &'static str {
        tr("Layar", "Display")
    }

    fn size(&self) -> (i32, i32) {
        (380, 374)
    }

    fn form(&mut self, x: &X) -> Res<Form> {
        let (w, h) = self.size();
        let color = current_color();
        self.color = color.and_then(|c| PALETTE.iter().position(|&p| p == c));
        let secs = x.blank_timeout()?;
        self.minutes = MINUTES.iter().position(|m| m * 60 == secs);
        self.mode = current_mode();
        let pi = boot_file().is_some();
        let size = x.screen_size()?;
        let now = format!("{} {} x {}, {} bit", tr("Sekarang:", "Now:"), size.0, size.1, x.depth);
        let mut modes = vec![tr("Otomatis (dari monitor)", "Automatic (from the monitor)").to_string()];
        modes.extend(MODES.iter().map(|m| format!("{} x {}", m.0, m.1)));
        let top = self.mode.saturating_sub(3).min(modes.len() - 4);

        let mut v = vec![
            group((8, 6, w - 16, 104), tr("Warna latar", "Background colour")),
            Widget::new(PREVIEW, (24, 26, 92, 74), "", Kind::Preview { color: color.unwrap_or(PALETTE[0]) }),
            Widget::new(COLORS, (146, 38, 24 * 8, 44), "", Kind::Colors { list: &PALETTE, cols: 8, sel: self.color }),
            group((8, 116, w - 16, 66), tr("Matikan layar bila tidak dipakai", "Turn the screen off when idle")),
        ];
        for (i, m) in MINUTES.iter().enumerate() {
            let text = match m {
                0 => tr("Tidak pernah", "Never").into(),
                m => format!("{m} {}", tr("menit", "minutes")),
            };
            let (cx, cy) = (i as i32 % 3, i as i32 / 3);
            let on = self.minutes == Some(i);
            let r = (22 + cx * 118, 136 + cy * 20, 114, 16);
            v.push(Widget::new(TIMES + i as u8, r, &text, Kind::Radio { group: 1, on }));
        }
        v.extend([
            group((8, 188, w - 16, 142), tr("Resolusi", "Resolution")),
            label((22, 206, w - 44, 16), &now),
            Widget::new(LIST, (22, 224, w - 44, 68), "", Kind::List { items: modes, sel: self.mode, top }),
            label(
                (22, 298, w - 44, 30),
                if pi {
                    tr("Berlaku setelah komputer dimulai ulang.", "Takes effect after a restart.")
                } else {
                    tr("Hanya bisa diubah di Raspberry Pi (/boot/config.txt).", "Can only be changed on a Raspberry Pi.")
                },
            ),
        ]);
        v.extend(buttons(w, h));
        let mut f = Form::new(v, OK);
        f.enable(&[LIST], pi);
        Ok(f)
    }

    fn event(&mut self, x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        match ev {
            Event::Change(COLORS) => {
                if let Some(&c) = PALETTE.get(f.selected(COLORS)) {
                    f.get_mut(PREVIEW).kind = Kind::Preview { color: c };
                }
            }
            Event::Click(OK) => return self.apply(x, f, true),
            Event::Click(APPLY) => return self.apply(x, f, false),
            Event::Click(CANCEL) | Event::Cancel => return Ok(Act::Close),
            _ => {}
        }
        Ok(Act::None)
    }

    fn applied(&mut self, f: &mut Form) {
        self.mode = f.selected(LIST);
    }
}

impl Display {
    fn apply(&mut self, x: &X, f: &Form, close: bool) -> Res<Act> {
        let color = PALETTE.get(f.selected(COLORS)).map(|_| f.selected(COLORS));
        if let Some(i) = color.filter(|_| color != self.color) {
            let path = prefs()?;
            let r = read_or_empty(&path).and_then(|t| write_file(&path, &write_color(&t, PALETTE[i])));
            if let Err(e) = r {
                return Ok(Act::Error(format!("{}: {e}", path.display())));
            }
            x.set_background(PALETTE[i])?;
            let mut s = Saved::load();
            s.background = Some(PALETTE[i]);
            if let Err(e) = s.save() {
                return Ok(Act::Error(e.to_string()));
            }
            self.color = color;
        }
        let minutes = (0..MINUTES.len()).find(|&i| f.is_on(TIMES + i as u8));
        if let Some(i) = minutes.filter(|_| minutes != self.minutes) {
            x.set_blank_timeout(MINUTES[i] * 60)?;
            let mut s = Saved::load();
            s.blank = Some(MINUTES[i] * 60);
            if let Err(e) = s.save() {
                return Ok(Act::Error(e.to_string()));
            }
            self.minutes = minutes;
        }
        let mode = f.selected(LIST);
        if mode != self.mode {
            let arg = if mode == 0 { "auto".into() } else { MODES[mode - 1].2.to_string() };
            let confirm = (mode > 0).then(|| {
                tr(
                    "Pastikan monitor mendukung resolusi ini. Bila layar kosong setelah mulai ulang, buka \
                     kartu SD di komputer lain dan hapus blok \"rcontrol display\" di usercfg.txt.\n\nLanjutkan?",
                    "Make sure your monitor supports this resolution. If the screen stays blank after a \
                     restart, open the SD card on another computer and delete the \"rcontrol display\" \
                     block in usercfg.txt.\n\nContinue?",
                )
                .into()
            });
            return Ok(Act::Root(Job {
                args: vec!["display".into(), arg],
                secret: None,
                confirm,
                done: tr("Resolusi baru berlaku setelah komputer dimulai ulang.", "The new resolution takes effect after a restart.").into(),
                close,
            }));
        }
        Ok(if close { Act::Close } else { Act::None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_replaces_only_its_own_line() {
        let t = write_color("ShowTaskBar=0\nDesktopBackgroundColor=\"rgb:00/80/80\"\n", 0x3a6ea5);
        assert_eq!(t, "ShowTaskBar=0\nDesktopBackgroundColor=\"rgb:3a/6e/a5\"\n");
        assert_eq!(read_color(&t), Some(0x3a6ea5));
        assert_eq!(read_color("DesktopBackgroundColor=\"#2e3440\""), Some(0x2e3440));
        assert_eq!(read_color("# DesktopBackgroundColor=\"#2e3440\""), None);
        assert_eq!(read_color("DesktopBackgroundColor=\"red\""), None);
    }
}
