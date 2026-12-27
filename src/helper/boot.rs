//! Boot settings in /boot/usercfg.txt. A wrong line there can keep the Pi from starting, so every
//! change keeps a copy that can be put back from another computer, and lines that are not ours to
//! set stay as they are.

use crate::settings::{get_block, read_or_empty, set_block, write_file};
use std::path::{Path, PathBuf};

pub const GPU_SIZES: [u16; 6] = [32, 48, 64, 96, 128, 192];
/// Clock speeds offered, as (arm_freq, core_freq, sdram_freq, over_voltage).
pub const CLOCKS: [(u16, u16, u16, u8); 2] = [(800, 250, 400, 0), (900, 250, 450, 2)];
/// The boot files that may be edited by hand.
pub const FILES: [&str; 3] = ["usercfg.txt", "config.txt", "cmdline.txt"];
/// Far more than these files ever need.
const MAX_EDIT: usize = 16 * 1024;
/// In front of a line that a newer choice replaced.
const OFF: &str = "#rcontrol# ";
const BLOCK: &str = "boot";
/// With KMS the HDMI sound belongs to vc4; the firmware's own HDMI sound beside it has made a Pi 1
/// switch off while playing.
const HDMI_SOUND: &str = "snd_bcm2835.enable_hdmi=";
const CLOCK_KEYS: [&str; 4] = ["arm_freq", "core_freq", "sdram_freq", "over_voltage"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Video {
    Firmware,
    Kms,
    /// Something set by hand, such as vc4-fkms-v3d.
    Other,
}

/// What the firmware of a Pi 1 reads from the boot files.
#[derive(Clone, PartialEq, Debug)]
pub struct State {
    pub gpu_mem: u16,
    pub video: Video,
    /// 0 is the normal clock, otherwise arm_freq.
    pub clock: u16,
    /// Black border around the picture.
    pub overscan: bool,
}

/// The settings to change; None stays as it is.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Change {
    pub gpu_mem: Option<u16>,
    pub video: Option<Video>,
    pub clock: Option<u16>,
    pub overscan: Option<bool>,
}

impl Change {
    pub fn args(&self) -> Vec<String> {
        let mut v = vec!["boot".to_string()];
        v.extend(self.gpu_mem.map(|m| format!("gpu={m}")));
        v.extend(self.video.map(|m| format!("video={}", if m == Video::Kms { "kms" } else { "firmware" })));
        v.extend(self.clock.map(|c| format!("clock={c}")));
        v.extend(self.overscan.map(|o| format!("overscan={}", if o { "on" } else { "off" })));
        v
    }

    pub fn parse(a: &[&str]) -> Option<Change> {
        let mut c = Change::default();
        for item in a {
            match item.split_once('=')? {
                ("gpu", v) => c.gpu_mem = Some(v.parse().ok().filter(|m| GPU_SIZES.contains(m))?),
                ("video", "kms") => c.video = Some(Video::Kms),
                ("video", "firmware") => c.video = Some(Video::Firmware),
                ("clock", v) => {
                    c.clock = Some(v.parse().ok().filter(|&f| f == 0 || CLOCKS.iter().any(|k| k.0 == f))?)
                }
                ("overscan", "on") => c.overscan = Some(true),
                ("overscan", "off") => c.overscan = Some(false),
                _ => return None,
            }
        }
        (c != Change::default()).then_some(c)
    }
}

fn key_value(line: &str) -> Option<(&str, &str)> {
    let l = line.trim();
    if l.starts_with('#') {
        return None;
    }
    l.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
}

/// Each line with whether a Pi 1 obeys it, going by the section filters.
fn lines(text: &str) -> impl Iterator<Item = (bool, &str)> {
    let mut active = true;
    text.lines().map(move |l| {
        if let Some(name) = l.trim().strip_prefix('[') {
            active = matches!(name.trim_end_matches(']'), "all" | "pi1");
        }
        (active, l)
    })
}

/// The settings in effect in `text`, which has included files already put in place.
pub fn read(text: &str) -> State {
    let mut s = State { gpu_mem: 64, video: Video::Firmware, clock: 0, overscan: true };
    let mut sized = None;
    for (_, l) in lines(text).filter(|l| l.0) {
        match key_value(l) {
            Some(("gpu_mem", v)) => s.gpu_mem = v.parse().unwrap_or(s.gpu_mem),
            // These win over gpu_mem wherever they are. Images for the Pi 1 rarely set them.
            Some(("gpu_mem_256" | "gpu_mem_512", v)) => sized = v.parse().ok(),
            Some(("dtoverlay", v)) if v.starts_with("vc4-kms-v3d") => s.video = Video::Kms,
            Some(("dtoverlay", v)) if v.starts_with("vc4-fkms-v3d") => s.video = Video::Other,
            Some(("arm_freq", v)) => s.clock = v.parse().ok().filter(|&f| f != 700).unwrap_or(0),
            Some(("disable_overscan", v)) => s.overscan = v != "1",
            _ => {}
        }
    }
    s.gpu_mem = sized.unwrap_or(s.gpu_mem);
    s
}

fn replaces(c: &Change, key: &str, value: &str) -> bool {
    match key {
        "gpu_mem" | "gpu_mem_256" | "gpu_mem_512" => c.gpu_mem.is_some(),
        "dtoverlay" => c.video.is_some() && (value.starts_with("vc4-kms-v3d") || value.starts_with("vc4-fkms-v3d")),
        "disable_overscan" => c.overscan.is_some(),
        k => c.clock.is_some() && CLOCK_KEYS.contains(&k),
    }
}

/// usercfg.txt with the change made. Older lines for the same settings are commented out, and the
/// new ones go into a marked block at the end.
pub fn edit(text: &str, c: &Change) -> String {
    let old = read(&get_block(text, BLOCK).unwrap_or_default());
    let block = get_block(text, BLOCK).unwrap_or_default();
    let has = |key: &str| lines(&block).any(|(a, l)| a && key_value(l).is_some_and(|kv| kv.0 == key));
    let gpu_mem = c.gpu_mem.or(has("gpu_mem").then_some(old.gpu_mem));
    let video = c.video.or(has("dtoverlay").then_some(old.video));
    let clock = c.clock.or(has("arm_freq").then_some(old.clock));
    let overscan = c.overscan.or(has("disable_overscan").then_some(old.overscan));

    let rest = set_block(text, BLOCK, "");
    let mut out = String::new();
    for (active, l) in lines(&rest) {
        if active && key_value(l).is_some_and(|(k, v)| replaces(c, k, v)) {
            out += OFF;
        }
        out.push_str(l);
        out.push('\n');
    }

    let mut body = String::from("[all]\n");
    if let Some(m) = gpu_mem {
        body += &format!("gpu_mem={m}\n");
    }
    if let Some(o) = overscan {
        body += &format!("disable_overscan={}\n", u8::from(!o));
    }
    if video == Some(Video::Kms) {
        // The empty dtoverlay keeps later dtparam lines from going to this overlay.
        body += "dtoverlay=vc4-kms-v3d\ndtoverlay=\n";
    }
    if let Some(&(arm, core, sdram, volt)) = CLOCKS.iter().find(|k| Some(k.0) == clock) {
        // Only for a Pi 1, so that the card does not overclock another model.
        body += &format!("[pi1]\narm_freq={arm}\ncore_freq={core}\nsdram_freq={sdram}\nover_voltage={volt}\n[all]\n");
    }
    set_block(&out, BLOCK, if body == "[all]\n" { "" } else { &body })
}

fn first_line(cmdline: &str) -> &str {
    cmdline.lines().next().unwrap_or_default()
}

/// Whether the kernel command line keeps the firmware driver off HDMI sound.
pub fn hdmi_sound_off(cmdline: &str) -> bool {
    first_line(cmdline).split_whitespace().any(|w| w.strip_prefix(HDMI_SOUND) == Some("0"))
}

/// cmdline.txt for the video driver. The kernel reads one line of words separated by spaces.
pub fn edit_cmdline(text: &str, video: Video) -> String {
    let kms = video == Video::Kms;
    if kms == hdmi_sound_off(text) && (kms || !first_line(text).contains(HDMI_SOUND)) {
        return text.to_string();
    }
    // A parameter typed without the space in front of it gets one.
    let line = first_line(text).replace(HDMI_SOUND, &format!(" {HDMI_SOUND}"));
    let mut words: Vec<&str> = line.split_whitespace().filter(|w| !w.starts_with(HDMI_SOUND)).collect();
    let off = format!("{HDMI_SOUND}0");
    if kms {
        words.push(&off);
    }
    let mut out = words.join(" ") + "\n";
    for l in text.lines().skip(1) {
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// Refuse hand edits that are sure to keep the Pi from starting.
pub fn check_edit(name: &str, text: &str) -> Result<(), &'static str> {
    if !FILES.contains(&name) {
        return Err("not a boot file that can be edited");
    }
    if text.len() > MAX_EDIT || text.contains('\0') {
        return Err("this is not a settings file");
    }
    if name == "config.txt" && text.trim().is_empty() {
        return Err("config.txt may not be empty");
    }
    if name == "cmdline.txt" {
        let mut lines = text.lines().filter(|l| !l.trim().is_empty());
        let one = lines.next().is_some() && lines.next().is_none();
        if !one || !first_line(text).split_whitespace().any(|w| w.starts_with("root=")) {
            return Err("cmdline.txt must be a single line, the first one, with root=");
        }
    }
    Ok(())
}

fn sibling(path: &Path, ext: &str) -> PathBuf {
    let mut s = path.as_os_str().to_os_string();
    s.push(ext);
    s.into()
}

/// The copy made before the last change.
pub fn backup(path: &Path) -> PathBuf {
    sibling(path, ".bak")
}

/// Write a boot file, keeping the version before it, and the very first one for good.
pub fn write(path: &Path, text: &str) -> std::io::Result<()> {
    let old = read_or_empty(path)?;
    if old == text {
        return Ok(());
    }
    let first = sibling(path, ".sebelum-rcontrol");
    if !first.exists() {
        write_file(&first, &old)?;
    }
    write_file(&backup(path), &old)?;
    write_file(path, text)
}

/// Swap the file with its backup, so that doing it twice changes nothing.
pub fn undo(path: &Path) -> std::io::Result<()> {
    let before = std::fs::read_to_string(backup(path))?;
    write(path, &before)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAND: &str = "# mine\ngpu_mem=48\ndisable_overscan=1\n#arm_freq=800\ndtoverlay=vc4-kms-v3d,cma-128\ndtoverlay=w1-gpio\n[pi4]\ngpu_mem=256\n";

    #[test]
    fn current_settings_are_read() {
        assert_eq!(read(HAND), State { gpu_mem: 48, video: Video::Kms, clock: 0, overscan: false });
        assert_eq!(read(""), State { gpu_mem: 64, video: Video::Firmware, clock: 0, overscan: true });
    }

    #[test]
    fn only_the_changed_settings_are_replaced() {
        let c = Change { gpu_mem: Some(128), video: Some(Video::Firmware), ..Change::default() };
        let a = edit(HAND, &c);
        assert_eq!(
            a,
            "# mine\n#rcontrol# gpu_mem=48\ndisable_overscan=1\n#arm_freq=800\n#rcontrol# dtoverlay=vc4-kms-v3d,cma-128\n\
             dtoverlay=w1-gpio\n[pi4]\ngpu_mem=256\n# rcontrol boot: begin\n[all]\ngpu_mem=128\n# rcontrol boot: end\n"
        );
        assert_eq!(read(&a), State { gpu_mem: 128, video: Video::Firmware, clock: 0, overscan: false });
    }

    #[test]
    fn choices_add_up_and_can_be_taken_back() {
        let a = edit("", &Change { video: Some(Video::Kms), clock: Some(900), ..Change::default() });
        assert!(a.contains("dtoverlay=vc4-kms-v3d\ndtoverlay=\n[pi1]\narm_freq=900\n"), "{a}");
        let b = edit(&a, &Change { overscan: Some(false), ..Change::default() });
        assert_eq!(read(&b), State { gpu_mem: 64, video: Video::Kms, clock: 900, overscan: false });
        let c = edit(&b, &Change { video: Some(Video::Firmware), clock: Some(0), ..Change::default() });
        assert_eq!(read(&c), State { gpu_mem: 64, video: Video::Firmware, clock: 0, overscan: false });
        assert!(!c.contains("arm_freq") && !c.contains("dtoverlay"), "{c}");
    }

    #[test]
    fn kms_turns_the_firmware_hdmi_sound_off() {
        let plain = "root=LABEL=pi1root rootwait quiet\n";
        let kms = "root=LABEL=pi1root rootwait quiet snd_bcm2835.enable_hdmi=0\n";
        assert_eq!(edit_cmdline(plain, Video::Kms), kms);
        // Never twice, and gone again with the firmware driver.
        assert_eq!(edit_cmdline(kms, Video::Kms), kms);
        assert_eq!(edit_cmdline(kms, Video::Firmware), plain);
        assert_eq!(edit_cmdline(plain, Video::Firmware), plain);
        let glued = "root=LABEL=pi1root rootwait quietsnd_bcm2835.enable_hdmi=0";
        assert_eq!(edit_cmdline(glued, Video::Kms), kms);
        assert_eq!(edit_cmdline("a snd_bcm2835.enable_hdmi=1 b\n", Video::Kms), "a b snd_bcm2835.enable_hdmi=0\n");
        assert!(hdmi_sound_off(kms) && !hdmi_sound_off(plain));
    }

    #[test]
    fn hand_edits_are_checked() {
        assert!(check_edit("usercfg.txt", "").is_ok());
        assert!(check_edit("cmdline.txt", "root=/dev/sda2 rootwait\n").is_ok());
        for bad in ["", "rootwait\n", "root=a\nquiet\n", "\nroot=a\n"] {
            assert!(check_edit("cmdline.txt", bad).is_err(), "{bad:?}");
        }
        assert!(check_edit("config.txt", " \n").is_err());
        assert!(check_edit("../passwd", "x").is_err());
        assert!(check_edit("usercfg.txt", "a\0").is_err());
    }

    #[test]
    fn requests_are_checked() {
        let c = Change { gpu_mem: Some(128), video: Some(Video::Kms), clock: Some(800), overscan: Some(true) };
        let args = c.args();
        let args: Vec<&str> = args[1..].iter().map(String::as_str).collect();
        assert_eq!(Change::parse(&args), Some(c));
        for bad in ["gpu=16", "gpu=1000", "clock=1000", "video=x", "overscan=1", "arm_freq=1000", "gpu=64\nx"] {
            assert_eq!(Change::parse(&[bad]), None, "{bad}");
        }
        assert_eq!(Change::parse(&[]), None);
    }

    #[test]
    fn the_last_change_can_be_undone() {
        let dir = std::env::temp_dir().join(format!("rcontrol-boot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("usercfg.txt");
        std::fs::write(&p, "a\n").unwrap();
        write(&p, "b\n").unwrap();
        write(&p, "c\n").unwrap();
        // Writing the same again must not lose the backup.
        write(&p, "c\n").unwrap();
        undo(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "b\n");
        undo(&p).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "c\n");
        assert_eq!(std::fs::read_to_string(sibling(&p, ".sebelum-rcontrol")).unwrap(), "a\n");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
