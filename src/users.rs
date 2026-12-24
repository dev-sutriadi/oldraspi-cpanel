//! Users: accounts, passwords, administrator rights and automatic login.

use crate::helper::{autologin_user, people, user_name_ok, Person, AUTOLOGIN};
use crate::icons::Icon;
use crate::panel::*;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::fs::read_to_string;
use std::io::Write;
use std::process::{Command, Stdio};

const LIST: Id = 1;
const ADMIN: Id = 2;
const AUTO: Id = 3;
const SAVE: Id = 4;
const DELETE: Id = 5;
const FILES: Id = 6;
const OLD: Id = 7;
const NEW: Id = 8;
const AGAIN: Id = 9;
const CHANGE: Id = 10;
const NAME: Id = 11;
const PASS: Id = 12;
const NEW_ADMIN: Id = 13;
const ADD: Id = 14;
const OLD_LABEL: Id = 15;

#[derive(Default)]
pub struct Users {
    all: Vec<Person>,
    auto: Option<String>,
}

fn edit(id: Id, r: (i32, i32, i32, i32), secret: bool) -> Widget {
    Widget::new(id, r, "", Kind::Edit { cur: 0, all: false, secret })
}

fn button(id: Id, r: (i32, i32, i32, i32), text: &str) -> Widget {
    Widget::new(id, r, text, Kind::Button)
}

fn check(id: Id, r: (i32, i32, i32, i32), text: &str) -> Widget {
    Widget::new(id, r, text, Kind::Check { on: false })
}

fn my_uid() -> u32 {
    // SAFETY: plain libc call.
    unsafe { libc::getuid() }
}

/// Change the own password with the system's passwd, which needs no administrator rights.
fn passwd(old: &str, new: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("passwd: {e}");
    let mut c = Command::new("passwd")
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(fail)?;
    if let Some(mut pipe) = c.stdin.take() {
        // A wrong old password ends passwd before it reads the rest.
        let _ = pipe.write_all(format!("{old}\n{new}\n{new}\n").as_bytes());
    }
    let out = c.wait_with_output().map_err(fail)?;
    if out.status.success() {
        return Ok(());
    }
    let text = [out.stdout, out.stderr].concat();
    let text = String::from_utf8_lossy(&text);
    Err(text.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("passwd").to_string())
}

fn password_problem(new: &str, again: &str) -> Option<&'static str> {
    if new.len() < 6 {
        Some(tr("Kata sandi minimal 6 karakter.", "The password needs at least 6 characters."))
    } else if new != again {
        Some(tr("Kedua kata sandi baru tidak sama.", "The two new passwords differ."))
    } else {
        None
    }
}

fn last_admin() -> &'static str {
    tr("Ini satu-satunya administrator. Jadikan akun lain administrator dulu.", "This is the only administrator. Make another account one first.")
}

fn root(args: &[&str], secret: Option<&str>, confirm: Option<String>, done: &str) -> Act {
    Act::Root(Job {
        args: args.iter().map(|s| s.to_string()).collect(),
        secret: secret.map(String::from),
        confirm,
        done: done.into(),
        close: false,
    })
}

fn on_off(v: bool) -> &'static str {
    if v { "on" } else { "off" }
}

impl Users {
    fn scan(&mut self) {
        let read = |p: &str| read_to_string(p).unwrap_or_default();
        self.all = people(&read("/etc/passwd"), &read("/etc/group"));
        self.auto = autologin_user(&read(AUTOLOGIN)).map(String::from);
    }

    fn rows(&self) -> Vec<String> {
        self.all
            .iter()
            .map(|p| {
                let mut s = p.name.clone();
                if !p.full.is_empty() {
                    s += &format!(" ({})", p.full);
                }
                if p.admin {
                    s += " - administrator";
                }
                if self.auto.as_deref() == Some(&p.name) {
                    s += tr(" - masuk otomatis", " - automatic login");
                }
                s
            })
            .collect()
    }

    /// The helper refuses these too; this only says it in the user's language.
    fn only_admin(&self, p: &Person) -> bool {
        p.admin && self.all.iter().filter(|q| q.admin).count() < 2
    }

    fn current(&self, f: &Form) -> Option<&Person> {
        self.all.get(f.selected(LIST))
    }

    /// Show the rights of the selected account.
    fn show(&self, f: &mut Form) {
        let p = self.current(f);
        let (admin, auto, own) = p.map_or((false, false, false), |p| {
            (p.admin, self.auto.as_deref() == Some(&p.name), p.uid == my_uid())
        });
        f.set_on(ADMIN, admin);
        f.set_on(AUTO, auto);
        f.enable(&[OLD, OLD_LABEL], own);
        f.enable(&[ADMIN, AUTO, SAVE, CHANGE], p.is_some());
        f.enable(&[DELETE, FILES], p.is_some() && !own);
    }
}

impl Applet for Users {
    fn icon(&self) -> Icon {
        Icon::Users
    }

    fn title(&self) -> &'static str {
        tr("Pengguna", "Users")
    }

    fn size(&self) -> (i32, i32) {
        (470, 448)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        self.scan();
        let sel = self.all.iter().position(|p| p.uid == my_uid()).unwrap_or(0);
        let mut f = Form::new(
            vec![
                group((8, 6, w - 16, 160), tr("Akun", "Accounts")),
                Widget::new(LIST, (20, 26, w - 40, 68), "", Kind::List { items: self.rows(), sel, top: 0 }),
                check(ADMIN, (22, 102, 190, 16), "Administrator"),
                check(AUTO, (22, 122, 270, 16), tr("Masuk otomatis tanpa kata sandi", "Log in automatically")),
                button(SAVE, (w - 148, 108, 128, 24), tr("Simpan akun", "Save account")),
                check(FILES, (22, 142, 250, 16), tr("Hapus juga semua berkasnya", "Delete its files too")),
                button(DELETE, (w - 148, 136, 128, 24), tr("Hapus akun", "Delete account")),
                group((8, 170, w - 16, 116), tr("Kata sandi akun terpilih", "Password of the selected account")),
                Widget::new(OLD_LABEL, (22, 193, 130, 16), tr("Kata sandi lama", "Old password"), Kind::Label),
                edit(OLD, (160, 189, 160, 22), true),
                label((22, 219, 130, 16), tr("Kata sandi baru", "New password")),
                edit(NEW, (160, 215, 160, 22), true),
                label((22, 245, 130, 16), tr("Ulangi", "Repeat")),
                edit(AGAIN, (160, 241, 160, 22), true),
                button(CHANGE, (w - 138, 240, 118, 24), tr("Ganti", "Change")),
                group((8, 292, w - 16, 108), tr("Akun baru", "New account")),
                label((22, 315, 130, 16), tr("Nama akun", "Account name")),
                edit(NAME, (160, 311, 160, 22), false),
                label((22, 341, 130, 16), tr("Kata sandi", "Password")),
                edit(PASS, (160, 337, 160, 22), true),
                check(NEW_ADMIN, (22, 369, 200, 16), "Administrator"),
                button(ADD, (w - 138, 336, 118, 24), tr("Tambah", "Add")),
                button(CANCEL, (w - 88, h - 34, 76, 24), tr("Tutup", "Close")),
            ],
            CANCEL,
        );
        self.show(&mut f);
        Ok(f)
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        let chosen = self.current(f).cloned();
        let act = match (ev, chosen) {
            (Event::Change(LIST), _) => {
                for id in [OLD, NEW, AGAIN] {
                    f.set_text(id, "");
                }
                self.show(f);
                Act::None
            }
            (Event::Click(SAVE), Some(p)) if !f.is_on(ADMIN) && self.only_admin(&p) => {
                f.set_on(ADMIN, true);
                Act::Error(last_admin().into())
            }
            (Event::Click(DELETE), Some(p)) if self.only_admin(&p) => Act::Error(last_admin().into()),
            (Event::Click(DELETE), Some(p)) if self.auto.as_deref() == Some(&p.name) => Act::Error(
                tr("Matikan dulu masuk otomatis untuk akun ini.", "Turn off automatic login for this account first.").into(),
            ),
            (Event::Click(SAVE), Some(p)) => {
                root(&["user-set", &p.name, on_off(f.is_on(ADMIN)), on_off(f.is_on(AUTO))], None, None, "")
            }
            (Event::Click(DELETE), Some(p)) => {
                let q = format!("{} \"{}\"?", tr("Hapus akun", "Delete the account"), p.name);
                root(&["user-del", &p.name, on_off(f.is_on(FILES))], None, Some(q), "")
            }
            (Event::Click(CHANGE), Some(p)) => {
                let (new, again) = (f.text(NEW).to_string(), f.text(AGAIN).to_string());
                let done = tr("Kata sandi sudah diganti.", "The password was changed.");
                match password_problem(&new, &again) {
                    Some(e) => Act::Error(e.into()),
                    None if p.uid == my_uid() => match passwd(f.text(OLD), &new) {
                        Ok(()) => {
                            self.applied(f);
                            Act::Info(done.into())
                        }
                        Err(e) => Act::Error(e),
                    },
                    None => root(&["user-pass", &p.name], Some(&new), None, done),
                }
            }
            (Event::Click(ADD), _) => {
                let name = f.text(NAME).to_string();
                let pass = f.text(PASS).to_string();
                if !user_name_ok(&name) {
                    Act::Error(tr("Nama akun hanya huruf kecil, angka, - dan _.", "Use small letters, digits, - and _.").into())
                } else if let Some(e) = password_problem(&pass, &pass) {
                    Act::Error(e.into())
                } else {
                    root(&["user-add", &name, on_off(f.is_on(NEW_ADMIN))], Some(&pass), None, "")
                }
            }
            (Event::Click(CANCEL) | Event::Cancel, _) => Act::Close,
            _ => Act::None,
        };
        Ok(act)
    }

    fn applied(&mut self, f: &mut Form) {
        for id in [OLD, NEW, AGAIN, NAME, PASS] {
            f.set_text(id, "");
        }
        f.set_on(NEW_ADMIN, false);
        f.set_on(FILES, false);
        self.refresh(f);
        self.show(f);
    }

    fn live(&self) -> bool {
        true
    }

    fn tick(&mut self, f: &mut Form) {
        // Another program may add or remove accounts; the check boxes are left as the user set them.
        let before = (self.all.clone(), self.auto.clone());
        self.scan();
        if before != (self.all.clone(), self.auto.clone()) {
            self.refresh(f);
            self.show(f);
        }
    }
}

impl Users {
    fn refresh(&mut self, f: &mut Form) {
        self.scan();
        let rows = self.rows();
        if let Kind::List { items, sel, top } = &mut f.get_mut(LIST).kind {
            *items = rows;
            *sel = (*sel).min(items.len().saturating_sub(1));
            *top = (*top).min(*sel);
        }
    }
}
