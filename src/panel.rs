//! What every window shares, and the main window with its icons.

use crate::icons::Icon;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use crate::{boot, datetime, display, input, network, printer, region, sound, system, users};

pub const OK: Id = 250;
pub const CANCEL: Id = 251;
pub const APPLY: Id = 252;

/// A change that needs root, run through `rcontrol --helper`.
pub struct Job {
    pub args: Vec<String>,
    /// Secret for the helper's standard input, never on the command line.
    pub secret: Option<String>,
    /// Question asked before the password, for changes that can go wrong.
    pub confirm: Option<String>,
    /// Shown when it worked; nothing is shown when empty.
    pub done: String,
    pub close: bool,
}

pub enum Act {
    None,
    Close,
    /// Open another window of this program.
    Open(&'static str),
    Error(String),
    /// Good news to show in a message box.
    Info(String),
    Root(Job),
}

/// One window of the Control Panel.
pub trait Applet {
    fn icon(&self) -> Icon;
    fn title(&self) -> &'static str;
    fn size(&self) -> (i32, i32);
    fn form(&mut self, x: &X) -> Res<Form>;
    fn event(&mut self, x: &X, f: &mut Form, ev: Event) -> Res<Act>;
    /// A job of this window succeeded.
    fn applied(&mut self, _f: &mut Form) {}
    /// Called every few seconds; windows without live information keep the default.
    fn tick(&mut self, _f: &mut Form) {}
    /// Called like `tick` while no dialog or change is in the way, for news that needs an answer.
    fn poll(&mut self, _f: &mut Form) -> Act {
        Act::None
    }
    fn live(&self) -> bool {
        false
    }
}

pub fn open(name: Option<&str>) -> Option<Box<dyn Applet>> {
    Some(match name {
        None => Box::new(Panel),
        Some("display") => Box::<display::Display>::default(),
        Some("network") => Box::<network::Network>::default(),
        Some("sound") => Box::<sound::Sound>::default(),
        Some("printer") => Box::<printer::Printer>::default(),
        Some("users") => Box::<users::Users>::default(),
        Some("datetime") => Box::<datetime::DateTime>::default(),
        Some("region") => Box::<region::Regional>::default(),
        Some("input") => Box::<input::Input>::default(),
        Some("system") => Box::<system::System>::default(),
        Some("boot") => Box::<boot::Boot>::default(),
        Some(_) => return None,
    })
}

/// OK, Cancel and Apply in the bottom right corner.
pub fn buttons(w: i32, h: i32) -> [Widget; 3] {
    let b = |i: i32, id, text| Widget::new(id, (w - 252 + 82 * i, h - 34, 76, 24), text, Kind::Button);
    [b(0, OK, "OK"), b(1, CANCEL, tr("Batal", "Cancel")), b(2, APPLY, tr("Terapkan", "Apply"))]
}

pub fn label(r: (i32, i32, i32, i32), text: &str) -> Widget {
    Widget::new(crate::ui::NONE, r, text, Kind::Label)
}

pub fn group(r: (i32, i32, i32, i32), text: &str) -> Widget {
    Widget::new(crate::ui::NONE, r, text, Kind::Group)
}

struct Panel;

const ICONS: Id = 1;
const STATUS: Id = 2;

fn items() -> [(&'static str, Icon, &'static str, &'static str); 12] {
    [
        ("display", Icon::Display, tr("Layar", "Display"), tr("Mengatur latar, resolusi, dan matinya layar", "Background, resolution and screen blanking")),
        ("network", Icon::Network, tr("Jaringan", "Network"), tr("Melihat dan mengatur alamat IP", "View and change IP addresses")),
        ("sound", Icon::Sound, tr("Suara", "Sound"), tr("Mengatur volume dan keluaran suara", "Volume and sound output")),
        ("printer", Icon::Printer, "Printer", tr("Memasang printer dan mencetak halaman uji", "Set up a printer and print a test page")),
        ("users", Icon::Users, tr("Pengguna", "Users"), tr("Akun, kata sandi, dan masuk otomatis", "Accounts, passwords and automatic login")),
        ("datetime", Icon::Clock, tr("Waktu", "Date/Time"), tr("Tanggal, jam, dan zona waktu", "Date, time and time zone")),
        ("region", Icon::Region, "Regional", tr("Format angka, mata uang, tanggal, dan jam", "Number, currency, date and time formats")),
        ("input", Icon::Keyboard, tr("Mouse/Keyboard", "Mouse/Keyboard"), tr("Tata letak papan ketik dan kecepatan", "Keyboard layout and speed")),
        ("system", Icon::System, tr("Sistem", "System"), tr("Nama komputer, memori, dan SSH", "Computer name, memory and SSH")),
        ("boot", Icon::Boot, "Boot", tr("Memori grafis, driver video, dan overclock", "Graphics memory, video driver and overclock")),
        ("programs", Icon::Programs, "Programs", tr("Memasang dan menghapus aplikasi (APK Manager)", "Install and remove applications (APK Manager)")),
        ("disk", Icon::Disk, "Disk", tr("Kartu SD, USB, dan partisi (Ruztpi Disk)", "SD card, USB drives and partitions (Ruztpi Disk)")),
    ]
}

impl Applet for Panel {
    fn icon(&self) -> Icon {
        Icon::Panel
    }

    fn title(&self) -> &'static str {
        "Ruztpi Control Panel"
    }

    fn size(&self) -> (i32, i32) {
        (400, 268)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let icons = items().map(|i| (i.1, i.2.to_string())).into();
        Ok(Form::new(
            vec![
                Widget::new(ICONS, (2, 2, 396, 242), "", Kind::Icons { items: icons, sel: None }),
                Widget::new(STATUS, (2, 246, 396, 20), tr("12 objek", "12 objects"), Kind::Status),
            ],
            0,
        ))
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        let all = items();
        let at = all.get(f.selected(ICONS));
        f.set_text(STATUS, at.map_or(tr("12 objek", "12 objects"), |i| i.3));
        Ok(match (ev, at) {
            (Event::Click(ICONS), Some(i)) => Act::Open(i.0),
            (Event::Cancel, _) => Act::Close,
            _ => Act::None,
        })
    }
}
