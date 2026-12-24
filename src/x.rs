//! Thin helpers over the X11 connection.

use crate::draw::{Canvas, Rect, FACE};
use x11rb::connection::{Connection, RequestConnection};
use x11rb::properties::{WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::dpms::ConnectionExt as _;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        UTF8_STRING,
        WM_DELETE_WINDOW,
        WM_PROTOCOLS,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_WM_ICON,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
    }
}

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    pub a: Atoms,
    gc: Gcontext,
    pub depth: u8,
    bytes: usize,
    masks: [u32; 3],
}

impl X {
    pub fn open() -> Res<Self> {
        let (conn, n) = RustConnection::connect(None)?;
        let s = &conn.setup().roots[n];
        let (root, depth, visual) = (s.root, s.root_depth, s.root_visual);
        let masks = s
            .allowed_depths
            .iter()
            .flat_map(|d| &d.visuals)
            .find(|v| v.visual_id == visual && v.class == VisualClass::TRUE_COLOR)
            .map(|v| [v.red_mask, v.green_mask, v.blue_mask])
            .ok_or("a TrueColor display is required")?;
        let bytes = conn
            .setup()
            .pixmap_formats
            .iter()
            .find(|f| f.depth == depth)
            .map_or(4, |f| f.bits_per_pixel as usize / 8);
        if bytes != 2 && bytes != 4 {
            return Err(format!("unsupported display depth: {depth}").into());
        }
        let a = Atoms::new(&conn)?.reply()?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, root, &CreateGCAux::new().graphics_exposures(0))?;
        Ok(X { conn, root, a, gc, depth, bytes, masks })
    }

    pub fn screen_size(&self) -> Res<(i32, i32)> {
        let g = self.conn.get_geometry(self.root)?.reply()?;
        Ok((g.width as i32, g.height as i32))
    }

    /// Create and show a fixed-size window. With a parent it becomes a dialog centred on it.
    pub fn window(&self, w: i32, h: i32, title: &str, icon: &[u32], parent: Option<Window>) -> Res<Window> {
        let win = self.conn.generate_id()?;
        let mut hints = WmSizeHints { min_size: Some((w, h)), max_size: Some((w, h)), ..Default::default() };
        let (mut px, mut py) = (0, 0);
        if let Some(p) = parent {
            let g = self.conn.get_geometry(p)?.reply()?;
            let o = self.conn.translate_coordinates(p, self.root, 0, 0)?.reply()?;
            let s = self.screen_size()?;
            px = (o.dst_x as i32 + (g.width as i32 - w) / 2).clamp(0, (s.0 - w).max(0));
            py = (o.dst_y as i32 + (g.height as i32 - h) / 2).clamp(0, (s.1 - h).max(0));
            hints.position = Some((WmSizeHintsSpecification::ProgramSpecified, px, py));
        }
        self.conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            win,
            self.root,
            px as i16,
            py as i16,
            w as u16,
            h as u16,
            // Keeps a dialog apart from its window where no window manager draws a frame.
            u16::from(parent.is_some()),
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().background_pixel(self.pixel(FACE)).border_pixel(self.pixel(0)).event_mask(
                EventMask::EXPOSURE
                    | EventMask::KEY_PRESS
                    | EventMask::BUTTON_PRESS
                    | EventMask::BUTTON_RELEASE
                    | EventMask::BUTTON1_MOTION,
            ),
        )?;
        let (c, a) = (&self.conn, &self.a);
        let set8 = |p: Atom, t: Atom, v: &[u8]| c.change_property8(PropMode::REPLACE, win, p, t, v);
        set8(AtomEnum::WM_CLASS.into(), AtomEnum::STRING.into(), b"rcontrol\0Rcontrol\0")?;
        set8(a._NET_WM_NAME, a.UTF8_STRING, title.as_bytes())?;
        set8(AtomEnum::WM_NAME.into(), AtomEnum::STRING.into(), title.as_bytes())?;
        let set32 = |p: Atom, t: AtomEnum, v: &[u32]| c.change_property32(PropMode::REPLACE, win, p, t, v);
        set32(a.WM_PROTOCOLS, AtomEnum::ATOM, &[a.WM_DELETE_WINDOW])?;
        set32(a._NET_WM_PID, AtomEnum::CARDINAL, &[std::process::id()])?;
        set32(a._NET_WM_ICON, AtomEnum::CARDINAL, icon)?;
        if let Some(p) = parent {
            set32(AtomEnum::WM_TRANSIENT_FOR.into(), AtomEnum::WINDOW, &[p])?;
            set32(a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[a._NET_WM_WINDOW_TYPE_DIALOG])?;
        }
        hints.set_normal_hints(c, win)?;
        c.map_window(win)?;
        Ok(win)
    }

    /// Send part of a canvas to a window.
    pub fn put(&self, win: Window, c: &Canvas, r: Rect) -> Res<()> {
        let stride = (r.w as usize * self.bytes).div_ceil(4) * 4;
        // Stay below the 256 KiB core request limit.
        let max_rows = (65536 / stride).max(1) as i32;
        let mut y = r.y;
        while y < r.y + r.h {
            let rows = max_rows.min(r.y + r.h - y);
            let mut buf = Vec::with_capacity(stride * rows as usize);
            for j in y..y + rows {
                let i = (j * c.w + r.x) as usize;
                for &p in &c.px[i..i + r.w as usize] {
                    let v = self.pixel(p).to_le_bytes();
                    buf.extend_from_slice(&v[..self.bytes]);
                }
                buf.resize(buf.len().div_ceil(4) * 4, 0);
            }
            self.conn.put_image(
                ImageFormat::Z_PIXMAP,
                win,
                self.gc,
                r.w as u16,
                rows as u16,
                r.x as i16,
                y as i16,
                0,
                self.depth,
                &buf,
            )?;
            y += rows;
        }
        Ok(())
    }

    fn pixel(&self, p: u32) -> u32 {
        if self.masks == [0xff0000, 0xff00, 0xff] {
            return p;
        }
        let ch = |v: u32, m: u32| (v >> (8 - m.count_ones().min(8))) << m.trailing_zeros();
        ch(p >> 16 & 255, self.masks[0]) | ch(p >> 8 & 255, self.masks[1]) | ch(p & 255, self.masks[2])
    }

    /// Ask the window manager to raise the window of process `pid`.
    pub fn activate(&self, pid: u32) -> Res<()> {
        let cards = |w, p, len| -> Res<Vec<u32>> {
            let r = self.conn.get_property(false, w, p, AtomEnum::ANY, 0, len)?.reply()?;
            Ok(r.value32().map(|v| v.collect()).unwrap_or_default())
        };
        for w in cards(self.root, self.a._NET_CLIENT_LIST, 1024)? {
            // Windows can vanish while we look at them.
            if cards(w, self.a._NET_WM_PID, 1).is_ok_and(|v| v == [pid]) {
                let ev = ClientMessageEvent::new(32, w, self.a._NET_ACTIVE_WINDOW, [2, 0, 0, 0, 0]);
                let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
                self.conn.send_event(false, self.root, mask, ev)?;
            }
        }
        Ok(())
    }

    pub fn set_background(&self, rgb: u32) -> Res<()> {
        let aux = ChangeWindowAttributesAux::new().background_pixel(self.pixel(rgb));
        self.conn.change_window_attributes(self.root, &aux)?;
        self.conn.clear_area(false, self.root, 0, 0, 0, 0)?;
        Ok(())
    }

    fn has_dpms(&self) -> Res<bool> {
        Ok(self.conn.extension_information(x11rb::protocol::dpms::X11_EXTENSION_NAME)?.is_some()
            && self.conn.dpms_capable()?.reply()?.capable)
    }

    /// Seconds without input before the screen goes dark; 0 means never.
    pub fn blank_timeout(&self) -> Res<u16> {
        Ok(self.conn.get_screen_saver()?.reply()?.timeout)
    }

    pub fn set_blank_timeout(&self, secs: u16) -> Res<()> {
        self.conn.set_screen_saver(secs as i16, 0, Blanking::PREFERRED, Exposures::DEFAULT)?;
        if self.has_dpms()? {
            self.conn.dpms_set_timeouts(secs, secs, secs)?;
            if secs == 0 {
                self.conn.dpms_disable()?;
            } else {
                self.conn.dpms_enable()?;
            }
        }
        Ok(())
    }

    /// Put a window in the middle and give it the keyboard, for screens without a window manager.
    pub fn focus_center(&self, win: Window, w: i32, h: i32) -> Res<()> {
        let s = self.screen_size()?;
        let at = ConfigureWindowAux::new().x(((s.0 - w) / 2).max(0)).y(((s.1 - h) / 2).max(0));
        self.conn.configure_window(win, &at)?;
        // The window must be shown before it can take the focus.
        self.conn.get_input_focus()?.reply()?;
        self.conn.set_input_focus(InputFocus::POINTER_ROOT, win, x11rb::CURRENT_TIME)?;
        Ok(())
    }

    /// Devices driven by libinput, with their speed from -1 to 1.
    fn pointers(&self) -> Res<Vec<(u16, f32)>> {
        self.conn.xinput_xi_query_version(2, 2)?.reply()?;
        let prop = self.atom("libinput Accel Speed")?;
        let mut out = Vec::new();
        for d in self.conn.xinput_xi_query_device(0u16)?.reply()?.infos {
            if d.type_ != xinput::DeviceType::SLAVE_POINTER {
                continue;
            }
            let r = self.conn.xinput_xi_get_property(d.deviceid, false, prop, AtomEnum::ANY.into(), 0, 1)?.reply()?;
            if let Some(&v) = r.items.as_data32().and_then(|v| v.first()) {
                out.push((d.deviceid, f32::from_bits(v)));
            }
        }
        Ok(out)
    }

    fn atom(&self, name: &str) -> Res<Atom> {
        Ok(self.conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }

    /// Pointer speed from 0 to 100, or None when no device lets us change it.
    pub fn pointer_speed(&self) -> Option<i32> {
        let v = self.pointers().ok()?.first()?.1;
        Some(((v + 1.0) * 50.0).round().clamp(0.0, 100.0) as i32)
    }

    pub fn set_pointer_speed(&self, percent: i32) -> Res<()> {
        let v = (percent as f32 / 50.0 - 1.0).clamp(-1.0, 1.0);
        let (prop, float) = (self.atom("libinput Accel Speed")?, self.atom("FLOAT")?);
        for (id, _) in self.pointers()? {
            let data = xinput::XIChangePropertyAux::Data32(vec![v.to_bits()]);
            self.conn.xinput_xi_change_property(id, PropMode::REPLACE, prop, float, 1, &data)?;
        }
        Ok(())
    }

    pub fn left_handed(&self) -> Res<bool> {
        Ok(self.conn.get_pointer_mapping()?.reply()?.map.first() == Some(&3))
    }

    /// Swap the outer mouse buttons for the left hand.
    pub fn set_left_handed(&self, left: bool) -> Res<()> {
        let mut map = self.conn.get_pointer_mapping()?.reply()?.map;
        if map.len() >= 3 {
            (map[0], map[2]) = if left { (3, 1) } else { (1, 3) };
            self.conn.set_pointer_mapping(&map)?.reply()?;
        }
        Ok(())
    }

}
