//! Sound: output device, volume and a test tone. Uses amixer and aplay from alsa-utils.

use crate::helper::boot_file;
use crate::icons::Icon;
use crate::panel::*;
use crate::settings::{self, get_block, read_or_empty, set_block, tr, write_file, Saved};
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};

const LIST: Id = 1;
const LEVEL: Id = 2;
const PERCENT: Id = 3;
const MUTE: Id = 4;
const TEST: Id = 5;
const ENABLE: Id = 6;
const NOTE: Id = 7;

#[derive(Clone, PartialEq, Debug)]
struct Card {
    /// Short name such as "Headphones", which stays the same when card numbers change.
    id: String,
    name: String,
}

#[derive(Clone, PartialEq, Debug)]
struct Volume {
    control: String,
    percent: i32,
    on: bool,
    /// The control has a mute switch.
    switch: bool,
}

#[derive(Default)]
pub struct Sound {
    cards: Vec<Card>,
    /// Card that programs use now.
    default: usize,
    volume: Option<Volume>,
    /// Levels before this window changed them, for Cancel.
    before: Vec<(String, Volume)>,
    tone: Option<Child>,
}

/// Parse /proc/asound/cards: " 0 [Headphones     ]: bcm2835_headpho - bcm2835 Headphones".
fn parse_cards(text: &str) -> Vec<(u32, Card)> {
    text.lines()
        .filter_map(|l| {
            let (n, rest) = l.split_once('[')?;
            let (id, rest) = rest.split_once("]:")?;
            let name = rest.split_once(" - ").map_or(rest, |r| r.1).trim();
            Some((n.trim().parse().ok()?, Card { id: id.trim().into(), name: name.into() }))
        })
        .collect()
}

/// Cards that can play sound.
fn cards() -> Vec<Card> {
    let text = std::fs::read_to_string("/proc/asound/cards").unwrap_or_default();
    let plays = |n: u32| {
        std::fs::read_dir(Path::new("/proc/asound").join(format!("card{n}")))
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.file_name().to_str().is_some_and(|f| f.starts_with("pcm") && f.ends_with('p')))
    };
    parse_cards(&text).into_iter().filter(|c| plays(c.0)).map(|c| c.1).collect()
}

fn title(c: &Card) -> String {
    let s = format!("{} {}", c.id, c.name).to_lowercase();
    if s.contains("headphone") {
        format!("{} ({})", tr("Colokan audio 3,5 mm", "3.5 mm audio jack"), c.name)
    } else if s.contains("hdmi") {
        format!("HDMI ({})", c.name)
    } else {
        c.name.clone()
    }
}

/// Pick the main volume control out of `amixer scontents`.
fn parse_volume(text: &str) -> Option<Volume> {
    let mut found: Vec<Volume> = Vec::new();
    let mut name = String::new();
    for l in text.lines() {
        if let Some(r) = l.strip_prefix("Simple mixer control ") {
            // 'PCM',0
            name = r.rsplit_once(',').map_or(r, |p| p.0).trim_matches('\'').into();
            continue;
        }
        let Some((_, v)) = l.split_once("Playback ") else { continue };
        let Some(pct) = v.split(['[', ']']).find_map(|p| p.strip_suffix('%')?.parse().ok()) else { continue };
        if found.last().is_some_and(|f| f.control == name) {
            continue; // other channels of the same control
        }
        let (on, off) = (v.contains("[on]"), v.contains("[off]"));
        found.push(Volume { control: name.clone(), percent: pct, on: !off, switch: on || off });
    }
    let best = ["Master", "PCM", "Headphone", "HDMI", "Speaker"]
        .iter()
        .find_map(|n| found.iter().position(|f| f.control.starts_with(n)));
    (!found.is_empty()).then(|| found.swap_remove(best.unwrap_or(0)))
}

/// -M makes the percentage match what people hear, as alsamixer does.
fn amixer(card: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new("amixer")
        .args(["-M", "-D", &format!("hw:{card}")])
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("amixer: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn set_volume(card: &str, v: &Volume) -> Result<(), String> {
    let pct = format!("{}%", v.percent);
    let mut args = vec!["-q", "sset", &v.control, &pct];
    if v.switch {
        args.push(if v.on { "unmute" } else { "mute" });
    }
    amixer(card, &args).map(|_| ())
}

/// Apply the saved levels at login.
pub fn restore(s: &Saved) {
    for (card, control, percent, on) in &s.volumes {
        let v = Volume { control: control.clone(), percent: *percent, on: *on, switch: false };
        // Sets the level first; the switch may not exist, which is fine.
        let r = set_volume(card, &v);
        let _ = amixer(card, &["-q", "sset", control, if *on { "unmute" } else { "mute" }]);
        if let Err(e) = r {
            eprintln!("rcontrol: {card}: {e}");
        }
    }
}

fn asoundrc() -> std::io::Result<std::path::PathBuf> {
    Ok(settings::home()?.join(".asoundrc"))
}

fn default_card() -> Option<String> {
    let text = read_or_empty(&asoundrc().ok()?).ok()?;
    get_block(&text, "sound")?.lines().find_map(|l| Some(l.strip_prefix("defaults.pcm.!card ")?.trim_matches('"').into()))
}

/// Half a second of a soft 660 Hz tone as a WAV file.
fn tone() -> Vec<u8> {
    const RATE: u32 = 44100;
    let n = RATE / 2;
    let mut w = Vec::with_capacity(44 + 4 * n as usize);
    w.extend(b"RIFF");
    w.extend((36 + n * 4).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    for v in [1u16, 2] {
        w.extend(v.to_le_bytes());
    }
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 4).to_le_bytes());
    for v in [4u16, 16] {
        w.extend(v.to_le_bytes());
    }
    w.extend(b"data");
    w.extend((n * 4).to_le_bytes());
    for i in 0..n {
        // Fade in and out, so that the speaker does not click.
        let fade = (i.min(n - i) as f32 / 2000.0).min(1.0);
        let s = (i as f32 * 660.0 / RATE as f32 * std::f32::consts::TAU).sin() * 9000.0 * fade;
        for _ in 0..2 {
            w.extend((s as i16).to_le_bytes());
        }
    }
    w
}

impl Applet for Sound {
    fn icon(&self) -> Icon {
        Icon::Sound
    }

    fn title(&self) -> &'static str {
        tr("Suara", "Sound")
    }

    fn size(&self) -> (i32, i32) {
        (380, 286)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        self.cards = cards();
        let id = default_card();
        self.default = self.cards.iter().position(|c| Some(&c.id) == id.as_ref()).unwrap_or(0);
        let mut v = vec![
            group((8, 6, w - 16, 96), tr("Keluaran suara", "Sound output")),
            group((8, 108, w - 16, 134), "Volume"),
            Widget::new(NOTE, (22, 216, w - 44, 16), "", Kind::Label),
        ];
        if self.cards.is_empty() {
            v[1].text = tr("Aktifkan suara", "Turn sound on").into();
            v.push(label(
                (22, 30, w - 44, 60),
                tr(
                    "Tidak ada perangkat suara yang aktif.",
                    "No active sound device was found.",
                ),
            ));
            let boot = boot_file();
            let pi = boot.is_some();
            let asked = boot.and_then(|p| get_block(&read_or_empty(&p).ok()?, "audio")).is_some();
            v.push(label(
                (22, 130, w - 44, 48),
                if asked {
                    tr(
                        "Suara sudah dinyalakan di berkas boot.\nMulai ulang komputer agar berlaku.",
                        "Sound is turned on in the boot file.\nRestart the computer to use it.",
                    )
                } else if pi {
                    tr(
                        "Suara bawaan Raspberry Pi belum dinyalakan di\nberkas boot. Tombol ini menyalakannya.",
                        "The sound chip of the Raspberry Pi is off in the\nboot file. This button turns it on.",
                    )
                } else {
                    tr("Sambungkan perangkat suara, lalu buka lagi jendela ini.", "Connect a sound device and open this window again.")
                },
            ));
            let mut b = Widget::new(ENABLE, (22, 174, 160, 24), tr("Nyalakan suara...", "Turn sound on..."), Kind::Button);
            b.on = pi && !asked;
            v.push(b);
            v.push(Widget::new(CANCEL, (w - 88, h - 34, 76, 24), tr("Tutup", "Close"), Kind::Button));
            return Ok(Form::new(v, CANCEL));
        }
        let items = self.cards.iter().map(title).collect();
        v.extend([
            Widget::new(LIST, (20, 28, w - 40, 62), "", Kind::List { items, sel: self.default, top: 0 }),
            Widget::new(LEVEL, (26, 134, 280, 30), "", Kind::Slider { v: 0 }),
            Widget::new(PERCENT, (318, 138, 44, 16), "", Kind::Label),
            Widget::new(MUTE, (22, 184, 180, 16), tr("Bisukan", "Mute"), Kind::Check { on: false }),
            Widget::new(TEST, (w - 122, 180, 100, 24), tr("Tes suara", "Test"), Kind::Button),
        ]);
        v.extend(buttons(w, h));
        let mut f = Form::new(v, OK);
        self.show(&mut f);
        Ok(f)
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        match ev {
            Event::Change(LIST) => self.show(f),
            Event::Change(LEVEL | MUTE) => {
                let level = f.slider(LEVEL);
                f.set_text(PERCENT, &format!("{level}%"));
                let mute = f.is_on(MUTE);
                let Some(card) = self.cards.get(f.selected(LIST)) else { return Ok(Act::None) };
                if let Some(v) = &mut self.volume {
                    if !self.before.iter().any(|b| b.0 == card.id) {
                        self.before.push((card.id.clone(), v.clone()));
                    }
                    (v.percent, v.on) = (level, !mute);
                    // Heard at once, like the NT volume control.
                    if let Err(e) = set_volume(&card.id, v) {
                        return Ok(Act::Error(e));
                    }
                }
            }
            Event::Click(TEST) => {
                if let Some(e) = self.play(f.selected(LIST)) {
                    return Ok(Act::Error(e));
                }
            }
            Event::Click(ENABLE) => {
                return Ok(Act::Root(Job {
                    args: vec!["audio".into(), "on".into()],
                    secret: None,
                    confirm: None,
                    done: tr("Suara menyala setelah komputer dimulai ulang.", "Sound works after a restart.").into(),
                    close: true,
                }))
            }
            Event::Click(b @ (OK | APPLY)) => {
                if let Err(e) = self.save(f) {
                    return Ok(Act::Error(e.to_string()));
                }
                if b == OK {
                    return Ok(Act::Close);
                }
            }
            Event::Click(CANCEL) | Event::Cancel => {
                for (card, v) in self.before.drain(..) {
                    let _ = set_volume(&card, &v);
                }
                return Ok(Act::Close);
            }
            _ => {}
        }
        Ok(Act::None)
    }
}

impl Sound {
    /// Show the volume of the selected card.
    fn show(&mut self, f: &mut Form) {
        let Some(card) = self.cards.get(f.selected(LIST)) else { return };
        let (volume, note) = match amixer(&card.id, &["scontents"]) {
            Ok(t) => {
                let v = parse_volume(&t);
                let none = tr("Perangkat ini tidak punya pengatur volume.", "This device has no volume control.");
                let note = if v.is_none() { none } else { "" };
                (v, note.to_string())
            }
            Err(e) => (None, e.lines().next().unwrap_or_default().to_string()),
        };
        f.set_text(NOTE, &note);
        f.enable(&[LEVEL], volume.is_some());
        f.enable(&[MUTE], volume.as_ref().is_some_and(|v| v.switch));
        let (level, on) = volume.as_ref().map_or((0, true), |v| (v.percent, v.on));
        f.set_slider(LEVEL, level);
        f.set_on(MUTE, !on);
        f.set_text(PERCENT, &if volume.is_some() { format!("{level}%") } else { "-".into() });
        self.volume = volume;
    }

    fn play(&mut self, sel: usize) -> Option<String> {
        if self.tone.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
            return None;
        }
        let card = self.cards.get(sel)?;
        let child = Command::new("aplay")
            .args(["-q", "-D", &format!("plughw:{}", card.id), "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn();
        match child {
            Err(e) => return Some(format!("aplay: {e}")),
            Ok(mut c) => {
                // aplay takes the data as fast as it plays, so a thread feeds it.
                if let Some(mut pipe) = c.stdin.take() {
                    std::thread::spawn(move || {
                        let _ = pipe.write_all(&tone());
                    });
                }
                self.tone = Some(c);
            }
        }
        None
    }

    fn save(&mut self, f: &Form) -> std::io::Result<()> {
        let sel = f.selected(LIST);
        if sel != self.default {
            let path = asoundrc()?;
            let id = &self.cards[sel].id;
            let body = format!("defaults.pcm.!card \"{id}\"\ndefaults.ctl.!card \"{id}\"");
            write_file(&path, &set_block(&read_or_empty(&path)?, "sound", &body))?;
            self.default = sel;
        }
        if !self.before.is_empty() {
            let mut s = Saved::load();
            for (card, _) in &self.before {
                if let Some(v) = amixer(card, &["scontents"]).ok().and_then(|t| parse_volume(&t)) {
                    s.volumes.retain(|o| o.0 != *card);
                    s.volumes.push((card.clone(), v.control, v.percent, v.on));
                }
            }
            s.save()?;
            self.before.clear();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_are_listed_by_name() {
        let t = " 0 [Headphones     ]: bcm2835_headpho - bcm2835 Headphones\n                      bcm2835 Headphones\n 1 [vc4hdmi        ]: vc4-hdmi - vc4-hdmi\n                      vc4-hdmi\n";
        let c = parse_cards(t);
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].0, &c[0].1.id[..], &c[1].1.name[..]), (0, "Headphones", "vc4-hdmi"));
        assert!(parse_cards("--- no soundcards ---\n").is_empty());
    }

    #[test]
    fn main_control_is_found() {
        let pi = "Simple mixer control 'PCM',0\n  Capabilities: pvolume pvolume-joined pswitch pswitch-joined\n  Playback channels: Mono\n  Limits: Playback -10239 - 400\n  Mono: Playback -2000 [77%] [-20.00dB] [on]\n";
        let v = parse_volume(pi).unwrap();
        assert_eq!(v, Volume { control: "PCM".into(), percent: 77, on: true, switch: true });
        let usb = "Simple mixer control 'Mic',0\n  Front Left: Playback 1 [3%] [off] Capture 2 [5%] [on]\nSimple mixer control 'Speaker',0\n  Front Left: Playback 10 [20%] [-1.00dB] [off]\n  Front Right: Playback 11 [22%] [-1.00dB] [off]\n";
        let v = parse_volume(usb).unwrap();
        assert_eq!((&v.control[..], v.percent, v.on), ("Speaker", 20, false));
        assert_eq!(parse_volume(""), None);
    }

    #[test]
    fn tone_is_a_valid_wav() {
        let t = tone();
        assert_eq!(t.len(), 44 + 44100 / 2 * 4);
        assert_eq!(u32::from_le_bytes(t[4..8].try_into().unwrap()) as usize, t.len() - 8);
    }
}
