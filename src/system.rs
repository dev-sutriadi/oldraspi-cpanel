//! System: facts about the computer, its name and SSH.

use crate::helper::{host_ok, ssh_service};
use crate::icons::Icon;
use crate::panel::*;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::fs::read_to_string;
use std::path::Path;

const HOST: Id = 1;
const SSH: Id = 2;
const INSTALL: Id = 3;

#[derive(Default)]
pub struct System {
    host: String,
    ssh: Option<bool>,
}

fn first_line(p: &str) -> String {
    read_to_string(p).unwrap_or_default().lines().next().unwrap_or_default().trim_matches('\0').trim().to_string()
}

/// MemTotal and MemAvailable in MB.
fn memory(info: &str) -> (u64, u64) {
    let get = |k: &str| {
        info.lines()
            .find_map(|l| l.strip_prefix(k)?.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
            / 1024
    };
    (get("MemTotal:"), get("MemAvailable:"))
}

/// Size and free space of the root filesystem in MB.
fn disk() -> Option<(u64, u64)> {
    // SAFETY: a zeroed statvfs is a valid out parameter for the call.
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: the path is a valid C string and `s` outlives the call.
    if unsafe { libc::statvfs(c"/".as_ptr(), &mut s) } != 0 {
        return None;
    }
    let mb = |blocks: u64| blocks.saturating_mul(s.f_frsize as u64) >> 20;
    Some((mb(s.f_blocks as u64), mb(s.f_bavail as u64)))
}

/// "Name version" from a release file of the image.
fn release(text: &str) -> Option<String> {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim_matches('"'));
    let v = get("VERSION=")?;
    Some(format!("{} {v}", get("NAME=").unwrap_or("Ruztpi OS")))
}

/// The version of the image, or of Alpine.
fn version() -> String {
    ["/etc/ruztpi-os-release", "/etc/ruztpi-release", "/etc/raspi-lite-release"]
        .iter()
        .find_map(|p| release(&read_to_string(p).unwrap_or_default()))
        .unwrap_or_else(|| format!("Alpine {}", first_line("/etc/alpine-release")))
}

fn facts() -> String {
    let model = first_line("/proc/device-tree/model");
    let (total, free) = memory(&read_to_string("/proc/meminfo").unwrap_or_default());
    let mut s = format!(
        "{} {}\n{} {}\n{} Linux {}\n{} {total} MB, {free} MB {}",
        tr("Komputer:", "Computer:"),
        if model.is_empty() { "-" } else { &model },
        tr("Sistem:", "System:"),
        version(),
        "Kernel:",
        first_line("/proc/sys/kernel/osrelease"),
        tr("Memori:", "Memory:"),
        tr("bebas", "free"),
    );
    if let Some((size, free)) = disk() {
        s += &format!("\n{} {size} MB, {free} MB {}", tr("Penyimpanan:", "Storage:"), tr("bebas", "free"));
    }
    s
}

fn ssh_on() -> Option<bool> {
    ssh_service().map(|s| Path::new("/etc/runlevels/default").join(s).exists())
}

impl Applet for System {
    fn icon(&self) -> Icon {
        Icon::System
    }

    fn title(&self) -> &'static str {
        tr("Sistem", "System")
    }

    fn size(&self) -> (i32, i32) {
        (400, 330)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        self.host = first_line("/etc/hostname");
        self.ssh = ssh_on();
        let mut v = vec![
            group((8, 6, w - 16, 106), tr("Komputer ini", "This computer")),
            label((22, 26, w - 44, 80), &facts()),
            group((8, 118, w - 16, 152), tr("Jaringan", "Network")),
            label((22, 143, 130, 16), tr("Nama komputer", "Computer name")),
            Widget::new(HOST, (160, 139, 200, 22), &self.host, Kind::Edit { cur: 0, all: false, secret: false }),
            label((22, 167, w - 44, 16), tr("Nama baru berlaku setelah mulai ulang.", "A new name takes effect after a restart.")),
        ];
        match self.ssh {
            Some(on) => v.push(Widget::new(SSH, (22, 196, w - 44, 16), tr("Izinkan masuk lewat SSH", "Allow logins over SSH"), Kind::Check { on })),
            None => {
                v.push(label((22, 196, w - 44, 16), tr("SSH (masuk dari komputer lain) belum terpasang.", "SSH (logins from other computers) is not installed.")));
                v.push(Widget::new(INSTALL, (22, 220, 150, 24), tr("Pasang SSH...", "Install SSH..."), Kind::Button));
            }
        }
        v.extend(buttons(w, h));
        Ok(Form::new(v, OK))
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        Ok(match ev {
            Event::Click(INSTALL) => Act::Root(Job {
                args: vec!["system".into(), "-".into(), "install".into()],
                secret: None,
                confirm: Some(tr(
                    "Siapa pun di jaringan yang tahu kata sandi Anda bisa masuk. Ganti dulu bila masih kata sandi bawaan. Perlu internet. Lanjutkan?",
                    "Anyone on the network who knows your password can log in, so change it first if it is still the default one. This needs internet. Continue?",
                ).into()),
                done: tr("SSH sudah terpasang dan menyala.", "SSH is installed and running.").into(),
                close: true,
            }),
            Event::Click(OK) => self.apply(f, true),
            Event::Click(APPLY) => self.apply(f, false),
            Event::Click(CANCEL) | Event::Cancel => Act::Close,
            _ => Act::None,
        })
    }

    fn applied(&mut self, _f: &mut Form) {
        self.host = first_line("/etc/hostname");
        self.ssh = ssh_on();
    }
}

impl System {
    fn apply(&self, f: &Form, close: bool) -> Act {
        let idle = if close { Act::Close } else { Act::None };
        let host = f.text(HOST).trim();
        let ssh = self.ssh.map(|_| f.is_on(SSH));
        let new_host = host != self.host;
        if !new_host && ssh == self.ssh {
            return idle;
        }
        if new_host && !host_ok(host) {
            return Act::Error(tr("Nama komputer hanya huruf, angka, dan -.", "Use letters, digits and - for the name.").into());
        }
        let ssh = match ssh.filter(|_| ssh != self.ssh) {
            Some(true) => "on",
            Some(false) => "off",
            None => "keep",
        };
        let host = if new_host { host } else { "-" };
        Act::Root(Job {
            args: vec!["system".into(), host.into(), ssh.into()],
            secret: None,
            confirm: (ssh == "on").then(|| {
                tr(
                    "Siapa pun di jaringan yang tahu kata sandi Anda bisa masuk. Ganti dulu bila masih kata sandi bawaan. Lanjutkan?",
                    "Anyone on the network who knows your password can log in, so change it first if it is still the default one. Continue?",
                )
                .into()
            }),
            done: String::new(),
            close,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_names_itself() {
        let text = "NAME=\"Ruztpi OS\"\nVERSION=\"v0.3.0-beta3\"\nBASE=\"Alpine Linux 3.25\"\n";
        assert_eq!(release(text).as_deref(), Some("Ruztpi OS v0.3.0-beta3"));
        assert_eq!(release(""), None);
    }

    #[test]
    fn memory_is_read() {
        assert_eq!(memory("MemTotal:  524288 kB\nMemAvailable: 204800 kB\n"), (512, 200));
    }
}
