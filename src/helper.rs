//! Changes that need root. The window runs `sudo rcontrol --helper ...`, so only this file runs with
//! root rights. It accepts nothing but the few checked requests below.

use crate::settings::{read_or_empty, set_block, write_file};
use std::io::{Read, Seek};
use std::net::Ipv4Addr;
use std::os::fd::FromRawFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod admin;
pub mod boot;
pub mod printer;
pub use admin::{autologin_user, host_ok, people, ssh_service, user_name_ok, zone_ok, Person, AUTOLOGIN, ZONES};

/// Exit status of a request that failed after sudo accepted the password.
pub const FAILED: i32 = 3;
pub const INTERFACES: &str = "/etc/network/interfaces";
/// Read when the ipv6 module loads, so it holds for adapters that are plugged in later too.
const IPV6_CONF: &str = "/etc/modprobe.d/ruztpi-ipv6.conf";
const IPV6_OFF: &str = "options ipv6 disable_ipv6=1";
pub const BOOT: &str = "/boot";

/// Screen modes of the Pi firmware (hdmi_group=2), common monitor sizes only.
pub const MODES: [(u16, u16, u8); 10] = [
    (640, 480, 4),
    (800, 600, 9),
    (1024, 768, 16),
    (1280, 720, 85),
    (1280, 1024, 35),
    (1366, 768, 81),
    (1440, 900, 47),
    (1600, 900, 83),
    (1680, 1050, 58),
    (1920, 1080, 82),
];

#[derive(Clone, PartialEq, Debug)]
pub enum Net {
    Dhcp,
    Static { addr: Ipv4Addr, mask: Ipv4Addr, gateway: Option<Ipv4Addr>, dns: Vec<Ipv4Addr> },
}

pub fn mask_ok(m: Ipv4Addr) -> bool {
    let b = u32::from(m);
    b != 0 && b.leading_ones() + b.trailing_zeros() == 32
}

impl Net {
    /// Check that the numbers make sense together.
    pub fn check(&self) -> Result<(), &'static str> {
        let Net::Static { addr, mask, gateway, .. } = self else { return Ok(()) };
        if !mask_ok(*mask) {
            return Err("subnet mask");
        }
        let (a, m) = (u32::from(*addr), u32::from(*mask));
        let host = a & !m;
        let edge = m.count_ones() < 31 && (host == 0 || host == !m);
        if addr.is_unspecified() || addr.is_loopback() || addr.is_multicast() || addr.is_broadcast() || edge {
            return Err("IP address");
        }
        match gateway {
            Some(g) if u32::from(*g) & m != a & m || g == addr => Err("gateway"),
            _ => Ok(()),
        }
    }

    pub fn args(&self) -> Vec<String> {
        match self {
            Net::Dhcp => vec!["dhcp".into()],
            Net::Static { addr, mask, gateway, dns } => {
                let gw = gateway.map_or("-".into(), |g| g.to_string());
                let mut v = vec!["static".into(), addr.to_string(), mask.to_string(), gw];
                v.extend(dns.iter().map(|d| d.to_string()));
                v
            }
        }
    }

    fn parse(a: &[String]) -> Option<Net> {
        match a {
            [k] if k == "dhcp" => Some(Net::Dhcp),
            [k, addr, mask, gw, dns @ ..] if k == "static" && dns.len() <= 2 => Some(Net::Static {
                addr: addr.parse().ok()?,
                mask: mask.parse().ok()?,
                gateway: if gw == "-" { None } else { Some(gw.parse().ok()?) },
                dns: dns.iter().map(|d| d.parse().ok()).collect::<Option<_>>()?,
            }),
            _ => None,
        }
    }

    fn stanza(&self, iface: &str) -> String {
        match self {
            Net::Dhcp => format!("iface {iface} inet dhcp\n"),
            Net::Static { addr, mask, gateway, .. } => {
                let mut s = format!("iface {iface} inet static\n\taddress {addr}\n\tnetmask {mask}\n");
                if let Some(g) = gateway {
                    s += &format!("\tgateway {g}\n");
                }
                s
            }
        }
    }
}

pub fn iface_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 16
        && s != "lo"
        && !s.starts_with(['-', '.'])
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
}

fn words(l: &str) -> Vec<&str> {
    l.split_whitespace().collect()
}

/// The stanza of an interface in /etc/network/interfaces, if it has one we understand.
pub fn read_net(text: &str, iface: &str) -> Option<Net> {
    let mut lines = text.lines().map(words).skip_while(|w| !is_inet(w, iface));
    let head = lines.next()?;
    let opt = |keys: &[&str]| {
        let body = lines.clone().take_while(|w| !starts_stanza(w));
        body.filter(|w| w.len() > 1 && keys.contains(&w[0])).map(|w| w[1].to_string()).next()
    };
    if head.get(3) != Some(&"static") {
        return Some(Net::Dhcp);
    }
    let addr = opt(&["address"])?;
    let (addr, bits) = addr.split_once('/').map_or((&addr[..], None), |(a, b)| (a, b.parse::<u32>().ok()));
    let mask = match bits {
        Some(b @ 1..=32) => Ipv4Addr::from(u32::MAX << (32 - b)),
        _ => opt(&["netmask"])?.parse().ok()?,
    };
    let gateway = opt(&["gateway"]).and_then(|g| g.parse().ok());
    Some(Net::Static { addr: addr.parse().ok()?, mask, gateway, dns: Vec::new() })
}

fn is_inet(w: &[&str], iface: &str) -> bool {
    w.len() >= 2 && w[0] == "iface" && w[1] == iface && w.get(2).is_none_or(|f| *f == "inet")
}

fn starts_stanza(w: &[&str]) -> bool {
    w.first().is_some_and(|k| {
        ["iface", "auto", "mapping", "source", "source-directory", "template"].contains(k) || k.starts_with("allow-")
    })
}

/// Options that belong to the address settings and are replaced with them.
const OWNED: [&str; 6] = ["address", "netmask", "gateway", "broadcast", "network", "dns-nameservers"];

/// Replace the IPv4 stanza of `iface`; everything else in the file stays as it is.
fn edit_interfaces(text: &str, iface: &str, net: &Net) -> String {
    let (mut out, mut inside, mut done, mut auto) = (String::new(), false, false, false);
    for l in text.lines() {
        let w = words(l);
        auto |= w.first() == Some(&"auto") && w[1..].contains(&iface);
        if starts_stanza(&w) {
            inside = is_inet(&w, iface);
            if inside {
                if !done {
                    out += &net.stanza(iface);
                }
                done = true;
                continue;
            }
        }
        if !(inside && w.first().is_some_and(|k| OWNED.contains(k))) {
            out.push_str(l);
            out.push('\n');
        }
    }
    if !auto && !done {
        out += &format!("\nauto {iface}\n");
    }
    if !done {
        out += &net.stanza(iface);
    }
    out
}

/// Run a system tool and return its messages when it fails.
fn run(cmd: &str, arg: &str) -> Result<(), String> {
    run_args(cmd, &[arg])
}

fn run_args(cmd: &str, args: &[&str]) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{cmd}: {e}");
    // Messages go to a file in memory: ifup leaves a DHCP client running that would hold a pipe open.
    // SAFETY: the name is a valid C string, and the new descriptor is owned by nobody else.
    let mut log = unsafe {
        let fd = libc::memfd_create(c"log".as_ptr(), libc::MFD_CLOEXEC);
        if fd < 0 {
            return Err(err(std::io::Error::last_os_error()));
        }
        std::fs::File::from_raw_fd(fd)
    };
    let status = Command::new(cmd)
        .args(args)
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(log.try_clone().map_err(err)?)
        .status()
        .map_err(err)?;
    if status.success() {
        return Ok(());
    }
    let mut text = Vec::new();
    log.rewind().and_then(|()| log.read_to_end(&mut text)).map_err(err)?;
    let text = String::from_utf8_lossy(&text).trim().to_string();
    Err(if text.is_empty() { format!("{cmd}: {status}") } else { text })
}

fn set_net(iface: &str, net: &Net) -> Result<(), String> {
    let path = Path::new(INTERFACES);
    let err = |e: std::io::Error| format!("{INTERFACES}: {e}");
    let old = std::fs::read_to_string(path).map_err(err)?;
    let new = edit_interfaces(&old, iface, net);
    // Keep the first version for people who want their own file back.
    let backup = Path::new("/etc/network/interfaces.sebelum-rcontrol");
    if !backup.exists() {
        write_file(backup, &old).map_err(|e| format!("{}: {e}", backup.display()))?;
    }
    // The old settings must still be in place while the interface goes down. It may be down already.
    let _ = run("ifdown", iface);
    let result = write_file(path, &new).map_err(err).and_then(|()| run("ifup", iface));
    if let Err(e) = result {
        let _ = run("ifdown", iface);
        write_file(path, &old).map_err(err)?;
        let _ = run("ifup", iface);
        return Err(e);
    }
    if let Net::Static { dns, .. } = net {
        if !dns.is_empty() {
            let text: String = dns.iter().map(|d| format!("nameserver {d}\n")).collect();
            write_file(Path::new("/etc/resolv.conf"), &text).map_err(|e| format!("/etc/resolv.conf: {e}"))?;
        }
    }
    Ok(())
}

/// Whether IPv6 is off now and stays off after a restart, as (now, saved).
pub fn ipv6_off() -> (bool, bool) {
    let is = |path: &str, line: &str| std::fs::read_to_string(path).is_ok_and(|t| t.lines().any(|l| l.trim() == line));
    let saved = is(IPV6_CONF, IPV6_OFF);
    // Not "all": the module option leaves that at 0. Writing "all" changes "default" as well.
    let live = "/proc/sys/net/ipv6/conf/default/disable_ipv6";
    (if Path::new(live).exists() { is(live, "1") } else { saved }, saved)
}

fn set_ipv6(off: bool) -> Result<(), String> {
    let conf = Path::new(IPV6_CONF);
    let result = if off {
        write_file(conf, &format!("# Ruztpi Control Panel, Network\n{IPV6_OFF}\n"))
    } else {
        match std::fs::remove_file(conf) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    };
    result.map_err(|e| format!("{IPV6_CONF}: {e}"))?;
    // "default" is for adapters that appear later. Without the module there is nothing to switch.
    for which in ["default", "all"] {
        let path = format!("/proc/sys/net/ipv6/conf/{which}/disable_ipv6");
        if Path::new(&path).exists() {
            std::fs::write(&path, if off { "1" } else { "0" }).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    Ok(())
}

/// The boot file for our settings, or None when this is not a Raspberry Pi image.
pub fn boot_file() -> Option<PathBuf> {
    let main = Path::new(BOOT).join("config.txt");
    let text = std::fs::read_to_string(&main).ok()?;
    let includes = text.lines().map(words).any(|w| w == ["include", "usercfg.txt"]);
    Some(if includes { Path::new(BOOT).join("usercfg.txt") } else { main })
}

fn set_boot(name: &str, body: &str) -> Result<(), String> {
    let path = boot_file().ok_or("/boot/config.txt not found")?;
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    let old = read_or_empty(&path).map_err(err)?;
    boot::write(&path, &set_block(&old, name, body)).map_err(err)
}

/// config.txt with usercfg.txt in the place where it is included.
pub fn boot_text() -> Option<String> {
    let text = std::fs::read_to_string(Path::new(BOOT).join("config.txt")).ok()?;
    let user = std::fs::read_to_string(Path::new(BOOT).join("usercfg.txt")).unwrap_or_default();
    Some(with_include(&text, &user))
}

fn with_include(main: &str, user: &str) -> String {
    main.lines()
        .map(|l| if words(l) == ["include", "usercfg.txt"] { format!("{user}\n") } else { format!("{l}\n") })
        .collect()
}

fn set_boot_options(change: &boot::Change) -> Result<(), String> {
    let path = boot_file().ok_or("/boot/config.txt not found")?;
    if change.video == Some(boot::Video::Kms) && !Path::new(BOOT).join("overlays/vc4-kms-v3d.dtbo").exists() {
        return Err("/boot/overlays/vc4-kms-v3d.dtbo not found".into());
    }
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    let old = read_or_empty(&path).map_err(err)?;
    let new = boot::edit(&old, change);
    // A line in config.txt itself may still win; say so instead of claiming success.
    let main = std::fs::read_to_string(Path::new(BOOT).join("config.txt")).map_err(err)?;
    let after = boot::read(&if path.ends_with("usercfg.txt") { with_include(&main, &new) } else { new.clone() });
    let kept = change.gpu_mem.is_none_or(|v| v == after.gpu_mem)
        && change.video.is_none_or(|v| v == after.video)
        && change.clock.is_none_or(|v| v == after.clock)
        && change.overscan.is_none_or(|v| v == after.overscan);
    if !kept {
        return Err("config.txt has its own line for this setting; change it there".into());
    }
    let save = || boot::write(&path, &new).map_err(err);
    // The extra word on the command line does no harm without KMS, so it goes in first and comes
    // out last.
    match change.video {
        Some(video @ boot::Video::Kms) => set_cmdline(video).and_then(|()| save()),
        Some(video) => save().and_then(|()| set_cmdline(video)),
        None => save(),
    }
}

/// Save a boot file edited by hand; the new text comes on standard input.
fn save_boot_file(name: &str) -> Result<(), String> {
    let mut text = String::new();
    std::io::stdin().take(64 * 1024).read_to_string(&mut text).map_err(|e| e.to_string())?;
    // The sender ends what it sends with one line break of its own.
    if text.ends_with('\n') {
        text.pop();
    }
    boot::check_edit(name, &text)?;
    let path = Path::new(BOOT).join(name);
    boot::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))
}

fn cmdline_path() -> PathBuf {
    Path::new(BOOT).join("cmdline.txt")
}

fn set_cmdline(video: boot::Video) -> Result<(), String> {
    let path = cmdline_path();
    let err = |e: std::io::Error| format!("{}: {e}", path.display());
    let old = std::fs::read_to_string(&path).map_err(err)?;
    boot::write(&path, &boot::edit_cmdline(&old, video)).map_err(err)
}

/// Whether cmdline.txt already has what KMS needs; true when there is no such file to fix.
pub fn kms_cmdline_ok() -> bool {
    std::fs::read_to_string(cmdline_path()).map_or(true, |t| boot::hdmi_sound_off(&t))
}

fn undo_boot() -> Result<(), String> {
    let path = boot_file().ok_or("/boot/config.txt not found")?;
    let video = || boot_text().map(|t| boot::read(&t).video);
    let before = video();
    boot::undo(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // cmdline.txt follows the restored driver rather than its own backup, which may be older.
    match video() {
        Some(v) if Some(v) != before => set_cmdline(v),
        _ => Ok(()),
    }
}

fn dispatch(a: &[String]) -> Result<(), String> {
    let s: Vec<&str> = a.iter().map(String::as_str).collect();
    match s[..] {
        ["net", iface, ..] if iface_ok(iface) => {
            let net = Net::parse(&a[2..]).ok_or("bad network settings")?;
            net.check().map_err(|e| format!("invalid {e}"))?;
            set_net(iface, &net)
        }
        // Both settings of the network window in one request.
        ["ipv6", v @ ("on" | "off"), ..] if a.len() == 2 || a[2] == "net" => {
            set_ipv6(v == "off")?;
            if a.len() > 2 {
                dispatch(&a[2..])?;
            }
            Ok(())
        }
        ["display", "auto"] => set_boot("display", ""),
        ["display", mode] => {
            let m = MODES.iter().find(|m| m.2.to_string() == mode).ok_or("unknown screen mode")?;
            // [all] ends any model-specific section above the block.
            set_boot("display", &format!("[all]\n# {}x{}\nhdmi_force_hotplug=1\nhdmi_group=2\nhdmi_mode={}", m.0, m.1, m.2))
        }
        ["boot", ref items @ ..] => set_boot_options(&boot::Change::parse(items).ok_or("bad boot settings")?),
        ["boot-undo"] => undo_boot(),
        ["boot-file", name] => save_boot_file(name),
        ["audio", "on"] => set_boot("audio", "[all]\ndtparam=audio=on"),
        _ => printer::dispatch(&s).unwrap_or_else(|| admin::dispatch(&s)),
    }
}

/// The busybox account tools write a new file as `<name>+` first and refuse to run while it exists.
/// A power cut leaves it behind, and then no account or group can be changed.
const ACCOUNT_FILES: [&str; 4] = ["passwd", "shadow", "group", "gshadow"];
const ACCOUNT_TOOLS: [&str; 7] = ["adduser", "addgroup", "deluser", "delgroup", "passwd", "chpasswd", "vipw"];

fn account_tool_running() -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|p| {
        std::fs::read_to_string(p.path().join("comm")).is_ok_and(|c| ACCOUNT_TOOLS.contains(&c.trim()))
    })
}

/// Move leftovers out of the way. They are kept, with their permissions, next to the real file.
/// The clock of a Pi may be wrong after a power cut, so their age says nothing.
fn move_leftovers(etc: &Path) {
    for name in ACCOUNT_FILES {
        let left = etc.join(format!("{name}+"));
        if left.symlink_metadata().is_ok() {
            // If this fails, the account tool reports the file itself.
            let _ = std::fs::rename(&left, etc.join(format!("{name}+.sisa")));
        }
    }
}

pub fn main(args: &[String]) -> i32 {
    // SAFETY: plain libc call.
    if unsafe { libc::geteuid() } != 0 {
        eprintln!("rcontrol: --helper needs root");
        return FAILED;
    }
    if !account_tool_running() {
        move_leftovers(Path::new("/etc"));
    }
    match dispatch(args) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            FAILED
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(gw: Option<&str>) -> Net {
        Net::Static {
            addr: "192.168.1.20".parse().unwrap(),
            mask: "255.255.255.0".parse().unwrap(),
            gateway: gw.map(|g| g.parse().unwrap()),
            dns: vec!["1.1.1.1".parse().unwrap()],
        }
    }

    const FILE: &str = "auto lo\niface lo inet loopback\n\nauto eth0\niface eth0 inet dhcp\n\thostname pi1\n\n# usb\niface usb0 inet dhcp\n";

    #[test]
    fn only_the_chosen_interface_changes() {
        let a = edit_interfaces(FILE, "eth0", &fixed(Some("192.168.1.1")));
        assert_eq!(
            a,
            "auto lo\niface lo inet loopback\n\nauto eth0\niface eth0 inet static\n\taddress 192.168.1.20\n\tnetmask 255.255.255.0\n\tgateway 192.168.1.1\n\thostname pi1\n\n# usb\niface usb0 inet dhcp\n"
        );
        // And back again.
        assert_eq!(edit_interfaces(&a, "eth0", &Net::Dhcp), FILE);
    }

    #[test]
    fn a_new_interface_is_added() {
        let a = edit_interfaces("auto lo\niface lo inet loopback\n", "eth0", &Net::Dhcp);
        assert!(a.ends_with("\nauto eth0\niface eth0 inet dhcp\n"));
    }

    #[test]
    fn stanzas_are_read_back() {
        let a = edit_interfaces(FILE, "eth0", &fixed(None));
        let Some(Net::Static { addr, gateway: None, .. }) = read_net(&a, "eth0") else { panic!() };
        assert_eq!(addr.to_string(), "192.168.1.20");
        assert_eq!(read_net(&a, "usb0"), Some(Net::Dhcp));
        assert_eq!(read_net(&a, "eth1"), None);
        let cidr = "iface eth0 inet static\n address 10.0.0.2/8\n gateway 10.0.0.1\n";
        assert!(matches!(read_net(cidr, "eth0"), Some(Net::Static { mask, .. }) if mask.to_string() == "255.0.0.0"));
    }

    #[test]
    fn leftovers_of_a_power_cut_are_moved_aside() {
        let dir = std::env::temp_dir().join(format!("rcontrol-leftovers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for f in ["group", "group+", "shadow+"] {
            std::fs::write(dir.join(f), f).unwrap();
        }
        move_leftovers(&dir);
        assert!(!dir.join("group+").exists() && !dir.join("shadow+").exists());
        assert_eq!(std::fs::read_to_string(dir.join("group")).unwrap(), "group");
        assert_eq!(std::fs::read_to_string(dir.join("group+.sisa")).unwrap(), "group+");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn requests_are_checked() {
        assert!(fixed(Some("192.168.1.1")).check().is_ok());
        assert_eq!(fixed(Some("10.0.0.1")).check(), Err("gateway"));
        assert_eq!(fixed(Some("192.168.1.20")).check(), Err("gateway"));
        let n = |a: &str, m: &str| Net::parse(&["static", a, m, "-"].map(String::from)).map(|n| n.check());
        assert_eq!(n("192.168.1.0", "255.255.255.0"), Some(Err("IP address")));
        assert_eq!(n("192.168.1.255", "255.255.255.0"), Some(Err("IP address")));
        assert_eq!(n("192.168.1.2", "255.0.255.0"), Some(Err("subnet mask")));
        assert_eq!(n("192.168.1.2\nup sh", "255.255.255.0"), None);
        let net = fixed(Some("192.168.1.1"));
        assert_eq!(Net::parse(&net.args()), Some(net));
        for bad in ["", "lo", "-a", "eth0;x", "eth0 x", "../x", "averyveryverylongname"] {
            assert!(!iface_ok(bad), "{bad}");
        }
        assert!(iface_ok("eth0") && iface_ok("enx00e04c"));
    }
}
