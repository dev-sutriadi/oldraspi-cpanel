//! Root requests about accounts, the clock, the computer name, SSH and the first start.

use super::run_args;
use crate::settings::{layout_ok, write_file};
use std::io::BufRead;
use std::path::Path;

pub const AUTOLOGIN: &str = "/usr/local/bin/autologin";
pub const ZONES: &str = "/usr/share/zoneinfo";
pub const WELCOME_DONE: &str = "/etc/rcontrol/welcome-done";

/// Groups a desktop account needs for sound, video, input and USB devices.
const GROUPS: [&str; 7] = ["audio", "video", "input", "netdev", "usb", "plugdev", "cdrom"];

#[derive(Clone, PartialEq, Debug)]
pub struct Person {
    pub name: String,
    pub full: String,
    pub uid: u32,
    pub admin: bool,
}

/// Accounts that people log in to, from /etc/passwd and /etc/group.
pub fn people(passwd: &str, group: &str) -> Vec<Person> {
    let wheel: Vec<&str> = group
        .lines()
        .filter_map(|l| l.strip_prefix("wheel:"))
        .flat_map(|l| l.rsplit(':').next().unwrap_or_default().split(','))
        .collect();
    passwd
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let [name, _, uid, _, gecos, _, shell] = f[..] else { return None };
            let uid: u32 = uid.parse().ok()?;
            let login = !shell.ends_with("nologin") && !shell.ends_with("false");
            (1000..60000).contains(&uid).then_some(())?;
            login.then(|| Person {
                name: name.into(),
                full: gecos.split(',').next().unwrap_or_default().into(),
                uid,
                admin: wheel.contains(&name),
            })
        })
        .collect()
}

fn current_people() -> Result<Vec<Person>, String> {
    let read = |p: &str| std::fs::read_to_string(p).map_err(|e| format!("{p}: {e}"));
    Ok(people(&read("/etc/passwd")?, &read("/etc/group")?))
}

pub fn user_name_ok(s: &str) -> bool {
    s.len() <= 32
        && s.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
}

fn full_name_ok(s: &str) -> bool {
    s.len() <= 64 && !s.chars().any(|c| c.is_control() || c == ':' || c == ',')
}

/// The account that automatic login uses, if it is on.
pub fn autologin_user(script: &str) -> Option<&str> {
    script.lines().find_map(|l| l.trim().strip_prefix("exec /bin/login -f ")).map(str::trim)
}

fn autologin_script(user: Option<&str>) -> String {
    let login = user.map_or("exec /bin/login".to_string(), |u| format!("exec /bin/login -f {u}"));
    format!("#!/bin/sh\n{login}\n")
}

fn autologin_now() -> Option<String> {
    let text = std::fs::read_to_string(AUTOLOGIN).ok()?;
    autologin_user(&text).map(String::from)
}

/// Why the account must not be deleted or lose its rights, if there is a reason.
fn refuse(all: &[Person], name: &str, caller: Option<u32>, delete: bool, auto: Option<&str>) -> Option<&'static str> {
    let Some(p) = all.iter().find(|p| p.name == name) else { return Some("no such account") };
    if p.admin && all.iter().filter(|q| q.admin).count() < 2 {
        return Some("this is the only administrator");
    }
    if delete && caller == Some(p.uid) {
        return Some("you cannot delete your own account");
    }
    if delete && auto == Some(name) {
        return Some("turn off automatic login for this account first");
    }
    None
}

fn guard(name: &str, delete: bool) -> Result<(), String> {
    let caller = std::env::var("SUDO_UID").ok().and_then(|u| u.parse().ok());
    match refuse(&current_people()?, name, caller, delete, autologin_now().as_deref()) {
        Some(why) => Err(why.into()),
        None => Ok(()),
    }
}

fn known(name: &str) -> Result<(), String> {
    current_people()?.iter().any(|p| p.name == name).then_some(()).ok_or_else(|| "no such account".into())
}

/// The password from standard input.
fn secret() -> Result<String, String> {
    let mut line = String::new();
    std::io::stdin().lock().read_line(&mut line).map_err(|e| e.to_string())?;
    let line = line.strip_suffix('\n').unwrap_or(&line);
    if line.len() < 6 || line.len() > 64 {
        return Err("the password needs 6 to 64 characters".into());
    }
    Ok(line.into())
}

fn set_password(name: &str, password: &str) -> Result<(), String> {
    use std::io::Write;
    let fail = |e: std::io::Error| format!("chpasswd: {e}");
    let mut c = std::process::Command::new("/usr/sbin/chpasswd")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(fail)?;
    if let Some(mut pipe) = c.stdin.take() {
        pipe.write_all(format!("{name}:{password}\n").as_bytes()).map_err(fail)?;
    }
    c.wait().map_err(fail)?.success().then_some(()).ok_or_else(|| "chpasswd failed".into())
}

fn add_user(name: &str, admin: bool) -> Result<(), String> {
    if !user_name_ok(name) {
        return Err("use small letters, digits, - and _ for the account name".into());
    }
    let taken = std::fs::read_to_string("/etc/passwd").unwrap_or_default();
    if taken.lines().any(|l| l.split(':').next() == Some(name)) {
        return Err("this name is already used".into());
    }
    let password = secret()?;
    run_args("adduser", &["-D", "-s", "/bin/ash", "-G", "users", name])?;
    let set = set_password(name, &password);
    if set.is_err() {
        let _ = run_args("deluser", &["--remove-home", name]);
        return set;
    }
    for g in GROUPS.iter().chain(admin.then_some(&"wheel")) {
        // Not every system has every group.
        let _ = run_args("addgroup", &[name, g]);
    }
    Ok(())
}

pub fn zone_ok(zone: &str, list: &str) -> bool {
    zone == "UTC" || list.lines().any(|l| !l.starts_with('#') && l.split('\t').nth(2) == Some(zone))
}

fn set_zone(zone: &str) -> Result<(), String> {
    let list = std::fs::read_to_string(format!("{ZONES}/zone1970.tab")).unwrap_or_default();
    if !zone_ok(zone, &list) {
        return Err("unknown time zone".into());
    }
    let new = Path::new("/etc/localtime.rcontrol-new");
    let _ = std::fs::remove_file(new);
    std::os::unix::fs::symlink(format!("{ZONES}/{zone}"), new)
        .and_then(|()| std::fs::rename(new, "/etc/localtime"))
        .map_err(|e| format!("/etc/localtime: {e}"))?;
    write_file(Path::new("/etc/timezone"), &format!("{zone}\n")).map_err(|e| format!("/etc/timezone: {e}"))
}

/// "YYYY-MM-DD HH:MM"
fn time_ok(s: &str) -> bool {
    s.len() == 16
        && s.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            10 => b == b' ',
            13 => b == b':',
            _ => b.is_ascii_digit(),
        })
}

/// Turn a service on (now and at boot) or off.
fn service(name: &str, on: bool) -> Result<(), String> {
    if on {
        run_args("rc-update", &["add", name, "default"])?;
        run_args("rc-service", &[name, "restart"])
    } else {
        // It may not be running or registered.
        let _ = run_args("rc-service", &[name, "stop"]);
        let _ = run_args("rc-update", &["del", name, "default"]);
        Ok(())
    }
}

/// The installed SSH server.
pub fn ssh_service() -> Option<&'static str> {
    ["sshd", "dropbear"].into_iter().find(|s| Path::new("/etc/init.d").join(s).exists())
}

pub fn host_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn hosts_with(text: &str, name: &str) -> String {
    let mut out: String = text
        .lines()
        .filter(|l| l.split_whitespace().next() != Some("127.0.1.1"))
        .map(|l| format!("{l}\n"))
        .collect();
    out += &format!("127.0.1.1\t{name}\n");
    out
}

/// Applies at the next start: a new name in a running X session would keep programs from opening.
fn set_host(name: &str) -> Result<(), String> {
    if !host_ok(name) {
        return Err("use letters, digits and - for the computer name".into());
    }
    let err = |p: &str, e: std::io::Error| format!("{p}: {e}");
    write_file(Path::new("/etc/hostname"), &format!("{name}\n")).map_err(|e| err("/etc/hostname", e))?;
    let hosts = std::fs::read_to_string("/etc/hosts").unwrap_or_default();
    write_file(Path::new("/etc/hosts"), &hosts_with(&hosts, name)).map_err(|e| err("/etc/hosts", e))
}

fn set_keyboard(layout: &str) -> Result<(), String> {
    if !layout_ok(layout) {
        return Err("unknown keyboard layout".into());
    }
    let text = format!(
        "Section \"InputClass\"\n\tIdentifier \"rcontrol keyboard\"\n\tMatchIsKeyboard \"on\"\n\tOption \"XkbLayout\" \"{layout}\"\nEndSection\n"
    );
    let p = Path::new("/etc/X11/xorg.conf.d/30-rcontrol-keyboard.conf");
    write_file(p, &text).map_err(|e| format!("{}: {e}", p.display()))
}

fn set_full_name(name: &str, full: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("/etc/passwd: {e}");
    let text = std::fs::read_to_string("/etc/passwd").map_err(err)?;
    let out: String = text
        .lines()
        .map(|l| {
            let mut f: Vec<&str> = l.split(':').collect();
            if f.len() == 7 && f[0] == name {
                f[4] = full;
            }
            f.join(":") + "\n"
        })
        .collect();
    write_file(Path::new("/etc/passwd"), &out).map_err(err)
}

/// Whether the account can log in with a password, from /etc/shadow.
fn has_password(shadow: &str, name: &str) -> bool {
    shadow.lines().any(|l| {
        let mut f = l.split(':');
        f.next() == Some(name) && f.next().is_some_and(|hash| hash.starts_with('$'))
    })
}

/// Everything the welcome window asks, applied in one go. With `keep` the account keeps the
/// password it has, so it must have one.
fn welcome(name: &str, zone: &str, layout: &str, full: &str, keep: bool) -> Result<(), String> {
    known(name)?;
    if !full_name_ok(full) {
        return Err("the name must not contain : or ,".into());
    }
    let password = if !keep {
        Some(secret()?)
    } else if has_password(&std::fs::read_to_string("/etc/shadow").map_err(|e| format!("/etc/shadow: {e}"))?, name) {
        None
    } else {
        return Err("the account has no password yet".into());
    };
    set_zone(zone)?;
    set_keyboard(layout)?;
    set_full_name(name, full)?;
    if let Some(p) = password {
        set_password(name, &p)?;
    }
    let done = Path::new(WELCOME_DONE);
    write_file(done, "").map_err(|e| format!("{WELCOME_DONE}: {e}"))
}

pub fn dispatch(a: &[&str]) -> Result<(), String> {
    let flag = |s: &str| match s {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err("bad request".to_string()),
    };
    match a {
        ["user-add", name, admin] => add_user(name, flag(admin)?),
        ["user-del", name, home] => {
            guard(name, true)?;
            let mut args = vec![*name];
            if flag(home)? {
                args.insert(0, "--remove-home");
            }
            run_args("deluser", &args)
        }
        ["user-pass", name] => {
            known(name)?;
            set_password(name, &secret()?)
        }
        ["user-set", name, admin, auto] => {
            known(name)?;
            if flag(admin)? {
                run_args("addgroup", &[name, "wheel"])?;
            } else if current_people()?.iter().any(|p| p.name == *name && p.admin) {
                guard(name, false)?;
                run_args("delgroup", &[name, "wheel"])?;
            }
            let script = match (flag(auto)?, autologin_now()) {
                (true, _) => Some(autologin_script(Some(name))),
                (false, Some(u)) if u == *name => Some(autologin_script(None)),
                _ => None,
            };
            match script {
                Some(s) => write_file(Path::new(AUTOLOGIN), &s).map_err(|e| format!("{AUTOLOGIN}: {e}")),
                None => Ok(()),
            }
        }
        ["datetime", zone, ntp, time] => {
            set_zone(zone)?;
            service("chronyd", flag(ntp)?)?;
            if *time == "-" {
                Ok(())
            } else if time_ok(time) && !flag(ntp)? {
                run_args("date", &["-s", &format!("{time}:00")])
            } else {
                Err("bad date and time".into())
            }
        }
        ["sync"] => run_args("rc-service", &["chronyd", "restart"]),
        ["system", host, ssh] => {
            if *host != "-" {
                set_host(host)?;
            }
            match (*ssh, ssh_service()) {
                ("keep", _) => Ok(()),
                ("install", _) => {
                    run_args("apk", &["add", "openssh"])?;
                    service("sshd", true)
                }
                (v, Some(s)) => service(s, flag(v)?),
                _ => Err("no SSH server is installed".into()),
            }
        }
        ["welcome", name, zone, layout, full] => welcome(name, zone, layout, full, false),
        ["welcome-keep", name, zone, layout, full] => welcome(name, zone, layout, full, true),
        _ => Err("bad request".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/sh\nmail:x:8:12::/var/mail:/sbin/nologin\npi:x:1000:100:Budi,,,:/home/pi:/bin/ash\nani:x:1001:100::/home/ani:/bin/ash\nnobody:x:65534:65534::/:/sbin/nologin\n";

    #[test]
    fn people_are_login_accounts() {
        let p = people(PASSWD, "wheel:x:10:root,pi\nusers:x:100:\n");
        assert_eq!(p.len(), 2);
        assert!(p[0].admin && p[0].full == "Budi" && !p[1].admin);
    }

    #[test]
    fn the_last_administrator_stays() {
        let mut p = people(PASSWD, "wheel:x:10:root,pi\n");
        assert_eq!(refuse(&p, "pi", None, false, None), Some("this is the only administrator"));
        assert_eq!(refuse(&p, "pi", None, true, None), Some("this is the only administrator"));
        assert_eq!(refuse(&p, "ani", Some(1000), true, None), None);
        assert!(refuse(&p, "ani", Some(1001), true, None).is_some());
        assert!(refuse(&p, "ani", None, true, Some("ani")).is_some());
        assert!(refuse(&p, "root", None, true, None).is_some());
        p[1].admin = true;
        assert_eq!(refuse(&p, "pi", None, false, None), None);
    }

    #[test]
    fn requests_are_checked() {
        for bad in ["", "Ani", "1a", "-a", "a b", "a:b", "a\n", &"a".repeat(33)] {
            assert!(!user_name_ok(bad), "{bad:?}");
        }
        assert!(user_name_ok("ani_2-x"));
        assert!(full_name_ok("Ani Wijaya") && !full_name_ok("a:b") && !full_name_ok("a\nroot"));
        assert!(host_ok("pi-1") && !host_ok("-a") && !host_ok("a.b") && !host_ok(""));
        assert!(time_ok("2026-12-24 21:05") && !time_ok("2026-12-24 9:05") && !time_ok("now"));
        assert!(zone_ok("Asia/Makassar", "# x\nID\t-05+119\tAsia/Makassar\t x\n"));
        assert!(!zone_ok("../etc/shadow", "ID\t-05+119\tAsia/Makassar\n"));
    }

    #[test]
    fn locked_accounts_have_no_password() {
        let shadow = "root:*::0:::::\npi:$6$salt$hash:20000:0:99999:7:::\nani:!:20000:0:99999:7:::\nbudi::20000::::::\n";
        assert!(has_password(shadow, "pi"));
        for name in ["root", "ani", "budi", "p", "none"] {
            assert!(!has_password(shadow, name), "{name}");
        }
    }

    #[test]
    fn files_are_rewritten() {
        assert_eq!(autologin_user(&autologin_script(Some("pi"))), Some("pi"));
        assert_eq!(autologin_user(&autologin_script(None)), None);
        assert_eq!(hosts_with("127.0.0.1 localhost\n127.0.1.1 old\n", "new"), "127.0.0.1 localhost\n127.0.1.1\tnew\n");
    }
}
