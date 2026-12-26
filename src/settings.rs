//! Interface language, small file helpers, and settings restored at login.

use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Pick the interface language: Indonesian unless the locale is English.
pub fn tr(id: &'static str, en: &'static str) -> &'static str {
    static EN: OnceLock<bool> = OnceLock::new();
    let en_locale = *EN.get_or_init(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
            .is_some_and(|v| v.starts_with("en"))
    });
    if en_locale { en } else { id }
}

pub fn home() -> io::Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("HOME is not set"))
}

/// Replace a file in one step, so that a power cut leaves either the old or the new version.
/// A symbolic link is followed and the permissions of an existing file are kept.
pub fn write_file(path: &Path, text: &str) -> io::Result<()> {
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = path.parent().ok_or_else(|| io::Error::other("bad path"))?;
    fs::create_dir_all(dir)?;
    let mode = fs::metadata(path).map_or(0o644, |m| m.permissions().mode() & 0o7777);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".rcontrol-new");
    let tmp = dir.join(name);
    let write = || {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.set_permissions(fs::Permissions::from_mode(mode))?;
        f.sync_all()?;
        fs::rename(&tmp, path)?;
        fs::File::open(dir)?.sync_all()
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

/// Read a file; a missing one counts as empty.
pub fn read_or_empty(path: &Path) -> io::Result<String> {
    match fs::read_to_string(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        r => r,
    }
}

/// Put `body` in a marked block of a file that people also edit by hand. An empty body removes it.
pub fn set_block(text: &str, name: &str, body: &str) -> String {
    let (begin, end) = marks(name);
    let mut out = String::new();
    let mut inside = false;
    for l in text.lines() {
        if l.trim() == begin {
            inside = true;
        }
        if !inside {
            out.push_str(l);
            out.push('\n');
        }
        if l.trim() == end {
            inside = false;
        }
    }
    if !body.is_empty() {
        out.push_str(&format!("{begin}\n{}\n{end}\n", body.trim_end()));
    }
    out
}

pub fn get_block(text: &str, name: &str) -> Option<String> {
    let (begin, end) = marks(name);
    let body: Vec<_> =
        text.lines().skip_while(|l| l.trim() != begin).skip(1).take_while(|l| l.trim() != end).collect();
    (!body.is_empty()).then(|| body.join("\n"))
}

fn marks(name: &str) -> (String, String) {
    (format!("# rcontrol {name}: begin"), format!("# rcontrol {name}: end"))
}

/// A layout name that is safe to pass to setxkbmap or write into a configuration file.
pub fn layout_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 16 && s.bytes().all(|b| b.is_ascii_lowercase())
}

/// Settings of this user that the system forgets, applied again by `rcontrol --restore`.
#[derive(Default, PartialEq, Debug, Clone)]
pub struct Saved {
    /// Seconds until the screen goes dark; 0 is never.
    pub blank: Option<u16>,
    /// Desktop background colour, 0xRRGGBB.
    pub background: Option<u32>,
    /// XKB keyboard layout, such as "us", or two, such as "us,ara".
    pub layout: Option<String>,
    /// Key repeat delay in ms and rate per second.
    pub repeat: Option<(u16, u16)>,
    /// Pointer speed, 0 to 100.
    pub pointer: Option<i32>,
    pub left_handed: Option<bool>,
    /// Card name, mixer control, percent, and whether sound is on.
    pub volumes: Vec<(String, String, i32, bool)>,
}

impl Saved {
    fn path() -> io::Result<PathBuf> {
        let dir = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty());
        Ok(dir.map_or(home()?.join(".config"), PathBuf::from).join("rcontrol/settings.conf"))
    }

    pub fn load() -> Self {
        Self::path().and_then(|p| read_or_empty(&p)).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    fn parse(text: &str) -> Self {
        let mut s = Saved::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match k.trim() {
                "blank" => s.blank = v.trim().parse().ok().filter(|&b| b <= 32767),
                "background" => {
                    s.background = v.trim().strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()).filter(|&c| c <= 0xffffff)
                }
                "layout" => s.layout = Some(v.trim().to_string()).filter(|l| l.split(',').all(layout_ok)),
                "repeat" => {
                    let mut p = v.split_whitespace().map(str::parse);
                    if let (Some(Ok(d)), Some(Ok(r))) = (p.next(), p.next()) {
                        s.repeat = Some((d, r));
                    }
                }
                "pointer" => s.pointer = v.trim().parse().ok().map(|p: i32| p.clamp(0, 100)),
                "left_handed" => s.left_handed = v.trim().parse().ok(),
                "volume" => {
                    let p: Vec<_> = v.trim().splitn(4, ' ').collect();
                    if let [card, pct, sound, control] = p[..] {
                        if let Ok(n) = pct.parse::<i32>() {
                            s.volumes.push((card.into(), control.into(), n.clamp(0, 100), sound == "on"));
                        }
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn format(&self) -> String {
        let mut t = String::from("# Written by rcontrol, applied at login by: rcontrol --restore\n");
        if let Some(b) = self.blank {
            t += &format!("blank = {b}\n");
        }
        if let Some(c) = self.background {
            t += &format!("background = #{c:06x}\n");
        }
        if let Some(l) = &self.layout {
            t += &format!("layout = {l}\n");
        }
        if let Some((d, r)) = self.repeat {
            t += &format!("repeat = {d} {r}\n");
        }
        if let Some(p) = self.pointer {
            t += &format!("pointer = {p}\n");
        }
        if let Some(l) = self.left_handed {
            t += &format!("left_handed = {l}\n");
        }
        for (card, control, pct, on) in &self.volumes {
            t += &format!("volume = {card} {pct} {} {control}\n", if *on { "on" } else { "off" });
        }
        t
    }

    pub fn save(&self) -> io::Result<()> {
        write_file(&Self::path()?, &self.format())?;
        hook_login()
    }
}

/// IceWM runs ~/.icewm/startup when the user logs in.
fn hook_login() -> io::Result<()> {
    let path = home()?.join(".icewm/startup");
    let mut text = read_or_empty(&path)?;
    if text.lines().any(|l| !l.trim_start().starts_with('#') && l.contains("rcontrol --restore")) {
        return Ok(());
    }
    if text.is_empty() {
        text = "#!/bin/sh\n".into();
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    // First, because an existing script may end with exec or a foreground program.
    let at = if text.starts_with("#!") { text.find('\n').map_or(0, |i| i + 1) } else { 0 };
    text.insert_str(at, "rcontrol --restore &\n");
    write_file(&path, &text)?;
    let mode = fs::metadata(&path)?.permissions().mode() | 0o100;
    fs::set_permissions(&path, fs::Permissions::from_mode(mode))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_leave_other_lines_alone() {
        let hand = "# mine\narm_freq=800\n";
        let a = set_block(hand, "audio", "dtparam=audio=on");
        let b = set_block(&a, "display", "hdmi_group=2\nhdmi_mode=16");
        assert_eq!(get_block(&b, "display").as_deref(), Some("hdmi_group=2\nhdmi_mode=16"));
        let c = set_block(&b, "display", "hdmi_group=2\nhdmi_mode=9");
        assert_eq!(c.matches("hdmi_group").count(), 1);
        assert_eq!(set_block(&c, "display", ""), a);
        assert_eq!(set_block(&a, "audio", ""), hand);
        assert_eq!(get_block(hand, "audio"), None);
    }

    #[test]
    fn settings_survive_a_round_trip() {
        let s = Saved {
            blank: Some(0),
            volumes: vec![("Headphones".into(), "PCM".into(), 70, true), ("b1".into(), "HDMI A".into(), 5, false)],
            background: Some(0x008080),
            layout: Some("us,ara".into()),
            repeat: Some((300, 40)),
            pointer: Some(75),
            left_handed: Some(true),
        };
        assert_eq!(Saved::parse(&s.format()), s);
        assert_eq!(Saved::parse("blank=x\nvolume=1\njunk"), Saved::default());
    }
}
