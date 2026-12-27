//! Boot: graphics memory, video driver, clock speed and screen border of the Raspberry Pi.

use crate::helper::boot::{self, Change, State, Video, CLOCKS, GPU_SIZES};
use crate::helper::{boot_file, boot_text, kms_cmdline_ok, BOOT};
use crate::icons::Icon;
use crate::panel::*;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const GPU: Id = 10;
const VIDEO: Id = 20;
const CLOCK: Id = 30;
const BORDER: Id = 40;
const UNDO: Id = 41;
const NOW: Id = 42;
const EDIT: Id = 50;

#[derive(Default)]
pub struct Boot {
    /// What the boot files say now; None when this is not a Raspberry Pi.
    state: Option<State>,
    /// The boot file open in the text editor.
    editing: Option<Editing>,
}

/// A copy of a boot file that the user changes; only saving it back needs root.
struct Editing {
    name: &'static str,
    copy: PathBuf,
    before: String,
    editor: Child,
}

fn edit(name: &'static str) -> Result<Editing, String> {
    let source = Path::new(BOOT).join(name);
    let before = std::fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let dir = crate::settings::home().map_err(|e| e.to_string())?.join(".cache/rcontrol");
    let copy = dir.join(name);
    std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&copy, &before))
        .map_err(|e| format!("{}: {e}", copy.display()))?;
    // A window of its own, so that the program ends when the user closes it.
    let editor = Command::new("rpad").arg("-n").arg(&copy).stdin(Stdio::null()).spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("rpad {}\nsudo apk add rpad", tr("belum terpasang. Pasang dengan:", "is not installed. Install it with:"))
        } else {
            format!("rpad: {e}")
        }
    })?;
    Ok(Editing { name, copy, before, editor })
}

fn current() -> Option<State> {
    boot_text().map(|t| boot::read(&t))
}

/// Whether this is a board with 256 MB, which cannot spare much for graphics.
fn small_board(gpu_mem: u16) -> bool {
    let info = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let kb = info.lines().find_map(|l| l.strip_prefix("MemTotal:")?.split_whitespace().next()?.parse::<u64>().ok());
    kb.is_some_and(|kb| kb / 1024 + u64::from(gpu_mem) <= 280)
}

fn videos() -> [(Video, &'static str); 2] {
    [
        (Video::Firmware, tr("Firmware (bawaan, ringan)", "Firmware (default, light)")),
        (Video::Kms, tr("KMS vc4 (untuk akselerasi video)", "KMS vc4 (for video acceleration)")),
    ]
}

fn clocks() -> Vec<u16> {
    std::iter::once(0).chain(CLOCKS.iter().map(|c| c.0)).collect()
}

fn warning() -> String {
    tr(
        "Setelan boot yang tidak cocok bisa membuat Pi tidak menyala. Bila itu terjadi, buka kartu SD di \
         komputer lain, lalu salin usercfg.txt.bak menjadi usercfg.txt.\n\nLanjutkan?",
        "A boot setting that does not suit this Pi can keep it from starting. If that happens, open the SD \
         card on another computer and copy usercfg.txt.bak over usercfg.txt.\n\nContinue?",
    )
    .into()
}

fn now_text(gpu_mem: u16) -> String {
    format!("{} {gpu_mem} MB", tr("Sekarang:", "Now:"))
}

fn done() -> String {
    tr("Berlaku setelah komputer dimulai ulang.", "Takes effect after a restart.").into()
}

/// Show a radio button or check box as on or off, without touching the rest of its group.
fn set_mark(f: &mut Form, id: Id, v: bool) {
    if let Kind::Radio { on, .. } | Kind::Check { on } = &mut f.get_mut(id).kind {
        *on = v;
    }
}

impl Boot {
    /// The chosen button of a group, or None when the current value is not among the choices.
    fn chosen(f: &Form, first: Id, n: usize) -> Option<usize> {
        (0..n).find(|&i| f.is_on(first + i as u8))
    }

    fn change(&self, f: &Form) -> Change {
        let Some(s) = &self.state else { return Change::default() };
        Change {
            gpu_mem: Self::chosen(f, GPU, GPU_SIZES.len()).map(|i| GPU_SIZES[i]).filter(|&m| m != s.gpu_mem),
            // KMS chosen by an older version, or by hand, may still lack its cmdline.txt word.
            video: Self::chosen(f, VIDEO, 2)
                .map(|i| videos()[i].0)
                .filter(|&v| v != s.video || (v == Video::Kms && !kms_cmdline_ok())),
            clock: Self::chosen(f, CLOCK, clocks().len()).map(|i| clocks()[i]).filter(|&c| c != s.clock),
            overscan: Some(f.is_on(BORDER)).filter(|&o| o != s.overscan),
        }
    }
}

impl Applet for Boot {
    fn icon(&self) -> Icon {
        Icon::Boot
    }

    fn title(&self) -> &'static str {
        "Boot"
    }

    fn size(&self) -> (i32, i32) {
        (400, 446)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        self.state = current();
        let pi = self.state.is_some();
        let s = self.state.clone().unwrap_or_else(|| boot::read(""));
        let radio = |id: Id, group: u8, r, text: &str, on| Widget::new(id, r, text, Kind::Radio { group, on });
        let mut v = vec![group((8, 6, w - 16, 84), tr("Memori untuk grafis (gpu_mem)", "Graphics memory (gpu_mem)"))];
        for (i, m) in GPU_SIZES.iter().enumerate() {
            let (cx, cy) = (i as i32 % 3, i as i32 / 3);
            let r = (22 + cx * 120, 26 + cy * 20, 114, 16);
            v.push(radio(GPU + i as u8, 1, r, &format!("{m} MB"), pi && s.gpu_mem == *m));
        }
        let now = if pi { now_text(s.gpu_mem) } else { String::new() };
        v.push(Widget::new(NOW, (22, 68, w - 44, 16), &now, Kind::Label));
        v.push(group((8, 94, w - 16, 66), tr("Driver video", "Video driver")));
        for (i, (kind, text)) in videos().iter().enumerate() {
            v.push(radio(VIDEO + i as u8, 2, (22, 114 + i as i32 * 20, w - 44, 16), text, pi && s.video == *kind));
        }
        v.push(group((8, 164, w - 16, 62), "Overclock"));
        for (i, c) in clocks().iter().enumerate() {
            let text = match c {
                0 => tr("Tidak", "Off").to_string(),
                c => format!("{c} MHz"),
            };
            v.push(radio(CLOCK + i as u8, 3, (22 + i as i32 * 120, 184, 114, 16), &text, pi && s.clock == *c));
        }
        v.push(label((22, 204, w - 44, 16), tr("Perlu catu daya yang baik (5 V, 2 A).", "Needs a good power supply (5 V, 2 A).")));
        v.push(Widget::new(BORDER, (22, 236, w - 44, 16), tr("Bingkai hitam di tepi layar (overscan)", "Black border around the screen (overscan)"), Kind::Check { on: s.overscan }));
        let note = if pi {
            tr(
                "Berlaku setelah komputer dimulai ulang.\nDengan KMS, pilihan resolusi di Layar tidak dipakai.",
                "Takes effect after a restart.\nWith KMS, the resolution set in Display is not used.",
            )
        } else {
            tr("Hanya bisa diubah di Raspberry Pi (/boot/config.txt).", "Can only be changed on a Raspberry Pi.")
        };
        v.push(label((22, 262, w - 44, 32), note));
        v.push(Widget::new(UNDO, (22, 302, 210, 24), tr("Kembalikan setelan sebelumnya", "Restore previous settings"), Kind::Button));
        v.push(group((8, 332, w - 16, 66), tr("Edit manual (simpan lalu tutup editor)", "Edit by hand (save, then close the editor)")));
        for (i, name) in boot::FILES.iter().enumerate() {
            v.push(Widget::new(EDIT + i as u8, (22 + i as i32 * 122, 356, 112, 24), name, Kind::Button));
        }
        v.extend(buttons(w, h));
        let small = small_board(s.gpu_mem);
        let mut f = Form::new(v, OK);
        for (i, &m) in GPU_SIZES.iter().enumerate() {
            f.enable(&[GPU + i as u8], pi && !(small && m > 128));
        }
        f.enable(&[VIDEO, VIDEO + 1, CLOCK, CLOCK + 1, CLOCK + 2, BORDER], pi);
        f.enable(&[UNDO], boot_file().is_some_and(|p| boot::backup(&p).exists()));
        f.enable(&[EDIT, EDIT + 1, EDIT + 2], pi);
        Ok(f)
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        // The editor holds a copy, which other changes would make stale.
        if self.editing.is_some() && matches!(ev, Event::Click(_) | Event::Cancel) {
            return Ok(Act::Error(tr("Tutup dulu editor teksnya.", "Close the text editor first.").into()));
        }
        let close = match ev {
            Event::Click(OK) => true,
            Event::Click(APPLY) => false,
            Event::Click(CANCEL) | Event::Cancel => return Ok(Act::Close),
            Event::Click(UNDO) => {
                return Ok(Act::Root(Job {
                    args: vec!["boot-undo".into()],
                    secret: None,
                    confirm: Some(tr(
                        "Kembalikan berkas boot ke keadaan sebelum perubahan terakhir?",
                        "Put the boot file back as it was before the last change?",
                    ).into()),
                    done: done(),
                    close: true,
                }))
            }
            Event::Click(id) if (EDIT..EDIT + 3).contains(&id) => {
                return Ok(match edit(boot::FILES[usize::from(id - EDIT)]) {
                    Ok(e) => {
                        self.editing = Some(e);
                        Act::None
                    }
                    Err(e) => Act::Error(e),
                })
            }
            _ => return Ok(Act::None),
        };
        let change = self.change(f);
        if change == Change::default() {
            return Ok(if close { Act::Close } else { Act::None });
        }
        Ok(Act::Root(Job { args: change.args(), secret: None, confirm: Some(warning()), done: done(), close }))
    }

    fn live(&self) -> bool {
        self.editing.is_some()
    }

    fn poll(&mut self, _f: &mut Form) -> Act {
        if !self.editing.as_mut().is_some_and(|e| !matches!(e.editor.try_wait(), Ok(None))) {
            return Act::None;
        }
        let Some(e) = self.editing.take() else { return Act::None };
        let after = match std::fs::read_to_string(&e.copy) {
            Ok(t) => t,
            Err(err) => return Act::Error(format!("{}: {err}", e.copy.display())),
        };
        if after == e.before {
            return Act::None;
        }
        if std::fs::read_to_string(Path::new(BOOT).join(e.name)).is_ok_and(|now| now != e.before) {
            return Act::Error(format!(
                "{} {}",
                e.name,
                tr("sudah berubah sejak dibuka. Buka lagi lalu ulangi.", "changed since it was opened. Open it again and redo the edit.")
            ));
        }
        if let Err(why) = boot::check_edit(e.name, &after) {
            return Act::Error(why.into());
        }
        let ask = format!(
            "{} {}?\n\n{} {}.bak. {}",
            tr("Simpan perubahan ke", "Save the changes to"),
            e.name,
            tr("Isi lama disimpan sebagai", "The old text is kept as"),
            e.name,
            tr(
                "Baris yang salah bisa membuat Pi tidak menyala.",
                "A wrong line can keep the Pi from starting.",
            ),
        );
        Act::Root(Job {
            args: vec!["boot-file".into(), e.name.into()],
            secret: Some(after),
            confirm: Some(ask),
            done: done(),
            close: false,
        })
    }

    fn applied(&mut self, f: &mut Form) {
        self.state = current();
        if let Some(s) = &self.state {
            // Show what the files say now, which a hand edit may have changed.
            for (i, &m) in GPU_SIZES.iter().enumerate() {
                set_mark(f, GPU + i as u8, s.gpu_mem == m);
            }
            for (i, (v, _)) in videos().iter().enumerate() {
                set_mark(f, VIDEO + i as u8, s.video == *v);
            }
            for (i, c) in clocks().into_iter().enumerate() {
                set_mark(f, CLOCK + i as u8, s.clock == c);
            }
            set_mark(f, BORDER, s.overscan);
            f.set_text(NOW, &now_text(s.gpu_mem));
        }
        f.enable(&[UNDO], boot_file().is_some_and(|p| boot::backup(&p).exists()));
    }
}
