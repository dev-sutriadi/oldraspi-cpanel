//! 32x32 icons, drawn with rectangles so that no image files are needed.

use crate::draw::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Icon {
    Panel,
    Display,
    Network,
    Sound,
    Printer,
    Users,
    Clock,
    Region,
    Keyboard,
    System,
    Boot,
    Programs,
    Disk,
    Key,
    Info,
    Warning,
}

const TEAL: u32 = 0x8c1842;
const YELLOW: u32 = 0xffff00;
const NAVY: u32 = 0x296931;

impl Icon {
    pub fn draw(self, c: &mut Canvas, x: i32, y: i32) {
        let mut b = |bx: i32, by: i32, w: i32, h: i32, col: u32| c.fill(Rect::new(x + bx, y + by, w, h), col);
        match self {
            Icon::Display => {
                monitor(c, Rect::new(x + 1, y + 1, 30, 29), TEAL);
            }
            Icon::Network => {
                // Two computers joined by a cable.
                for (px, py) in [(0, 0), (14, 13)] {
                    b(px, py, 18, 13, DARK);
                    b(px + 1, py + 1, 16, 11, FACE);
                    b(px + 1, py + 1, 16, 1, LIGHT);
                    b(px + 1, py + 1, 1, 11, LIGHT);
                    b(px + 3, py + 3, 12, 7, DARK);
                    b(px + 4, py + 4, 10, 5, 0x00a0a0);
                    b(px, py + 13, 18, 5, DARK);
                    b(px + 1, py + 14, 16, 3, FACE);
                    b(px + 11, py + 15, 4, 1, 0x00c000);
                }
                for (px, py, w, h) in [(5, 18, 2, 9), (5, 25, 9, 2)] {
                    b(px, py, w, h, 0xc0a000);
                }
            }
            Icon::Sound => {
                b(3, 11, 7, 10, DARK);
                b(4, 12, 6, 8, YELLOW);
                b(4, 18, 6, 2, 0xc0a000);
                for i in 0..8 {
                    b(10 + i, 11 - i, 1, 10 + 2 * i, DARK);
                    b(10 + i, 12 - i, 1, 8 + 2 * i, YELLOW);
                    b(10 + i, 18 + i / 2, 1, 2 + i / 2, 0xc0a000);
                }
                b(18, 3, 1, 26, DARK);
                // Sound waves.
                for (r, col) in [(4, NAVY), (8, NAVY), (12, NAVY)] {
                    b(17 + r, 16 - r / 2, 2, r, col);
                    b(16 + r, 16 - r / 2 - 2, 2, 2, col);
                    b(16 + r, 16 + r / 2, 2, 2, col);
                }
            }
            Icon::Printer => {
                // Paper going in, the machine, and a printed page coming out.
                b(9, 2, 14, 10, DARK);
                b(10, 3, 12, 9, LIGHT);
                b(2, 11, 28, 13, DARK);
                b(3, 12, 26, 11, FACE);
                b(3, 12, 26, 1, LIGHT);
                b(23, 15, 3, 2, 0x00c000);
                b(8, 19, 16, 11, DARK);
                b(9, 20, 14, 9, LIGHT);
                for (row, col) in [(22, TEAL), (25, NAVY)] {
                    b(11, row, 10, 1, col);
                }
            }
            Icon::Users => {
                for (dx, shirt) in [(12, NAVY), (0, TEAL)] {
                    b(dx + 5, 3, 8, 3, DARK);
                    b(dx + 4, 5, 10, 10, DARK);
                    b(dx + 5, 6, 8, 8, 0xf0c090);
                    b(dx + 2, 15, 14, 2, DARK);
                    b(dx + 1, 17, 16, 12, DARK);
                    b(dx + 2, 17, 14, 11, shirt);
                }
            }
            Icon::Clock => {
                disc(c, x + 16, y + 16, 15, DARK);
                disc(c, x + 16, y + 16, 13, LIGHT);
                c.fill(Rect::new(x + 15, y + 6, 2, 11), DARK);
                c.fill(Rect::new(x + 16, y + 15, 8, 2), DARK);
                for (px, py) in [(15, 4), (26, 15), (15, 26), (4, 15)] {
                    c.fill(Rect::new(x + px, y + py, 2, 2), NAVY);
                }
            }
            Icon::Region => {
                // A globe: sea, a little land, and the lines of the map.
                disc(c, x + 16, y + 16, 15, DARK);
                disc(c, x + 16, y + 16, 13, 0x3070c0);
                for (px, py, w, h) in [(7, 8, 8, 5), (10, 13, 6, 3), (18, 17, 8, 4), (20, 21, 4, 4)] {
                    c.fill(Rect::new(x + px, y + py, w, h), 0x40a040);
                }
                for (px, py, w, h) in [(3, 16, 27, 1), (16, 3, 1, 27), (7, 9, 19, 1), (7, 23, 19, 1)] {
                    c.fill(Rect::new(x + px, y + py, w, h), LIGHT);
                }
            }
            Icon::Keyboard => {
                b(1, 4, 8, 12, DARK);
                b(2, 5, 6, 10, LIGHT);
                b(4, 5, 1, 5, SHADOW);
                b(9, 9, 8, 2, DARK);
                b(0, 17, 32, 12, DARK);
                b(1, 18, 30, 10, FACE);
                for row in 0..2 {
                    for k in 0..6 {
                        b(3 + 5 * k, 19 + 4 * row, 3, 3, LIGHT);
                    }
                }
                b(9, 26, 14, 2, LIGHT);
            }
            Icon::System => {
                b(3, 2, 18, 28, DARK);
                b(4, 3, 16, 26, FACE);
                b(4, 3, 16, 1, LIGHT);
                for i in 0..3 {
                    b(6, 6 + 4 * i, 12, 2, SHADOW);
                }
                b(6, 24, 3, 3, 0x00c000);
                b(17, 12, 14, 14, DARK);
                b(18, 13, 12, 12, YELLOW);
                b(22, 15, 4, 2, DARK);
                b(23, 18, 2, 5, DARK);
            }
            Icon::Boot => {
                // A chip with its pins and a lightning bolt.
                for i in 0..4 {
                    let at = 8 + 5 * i;
                    for (px, py, w, h) in [(at, 2, 2, 5), (at, 25, 2, 5), (2, at, 5, 2), (25, at, 5, 2)] {
                        b(px, py, w, h, SHADOW);
                    }
                }
                b(6, 6, 20, 20, DARK);
                b(7, 7, 18, 18, NAVY);
                for i in 0..6 {
                    b(18 - i, 9 + i, 3, 1, YELLOW);
                    b(16 - i, 17 + i, 3, 1, YELLOW);
                }
                b(12, 15, 9, 2, YELLOW);
            }
            Icon::Programs => {
                // A parcel: lid, box and tape.
                b(3, 8, 26, 7, DARK);
                b(4, 9, 24, 5, 0xe0b060);
                b(5, 15, 22, 15, DARK);
                b(6, 15, 20, 14, 0xc08840);
                b(14, 9, 4, 20, YELLOW);
                b(10, 3, 5, 5, DARK);
                b(17, 3, 5, 5, DARK);
                b(11, 4, 3, 3, YELLOW);
                b(18, 4, 3, 3, YELLOW);
            }
            Icon::Disk => {
                // A drive seen from the front, with its light.
                b(2, 9, 28, 15, DARK);
                b(3, 10, 26, 13, FACE);
                b(3, 10, 26, 1, LIGHT);
                b(5, 13, 22, 2, SHADOW);
                b(3, 18, 26, 5, SHADOW);
                b(6, 19, 3, 3, 0x00c000);
                b(20, 20, 7, 1, DARK);
            }
            Icon::Panel => {
                b(1, 4, 30, 24, DARK);
                b(2, 5, 28, 22, FACE);
                b(2, 5, 28, 1, LIGHT);
                b(2, 5, 1, 22, LIGHT);
                b(3, 6, 26, 4, NAVY);
                for (i, (at, col)) in [(6, 0xc00000), (12, 0x00a000), (3, 0x0000c0)].into_iter().enumerate() {
                    let px = 6 + 8 * i as i32;
                    b(px + 1, 12, 2, 13, SHADOW);
                    b(px - 1, 12 + at, 6, 3, DARK);
                    b(px, 12 + at, 4, 2, col);
                }
            }
            Icon::Key => {
                b(2, 9, 13, 13, DARK);
                b(3, 10, 11, 11, YELLOW);
                b(6, 13, 5, 5, DARK);
                b(7, 14, 3, 3, FACE);
                b(15, 13, 15, 5, DARK);
                b(14, 14, 15, 3, YELLOW);
                for px in [21, 26] {
                    b(px - 1, 17, 4, 5, DARK);
                    b(px, 16, 2, 5, YELLOW);
                }
            }
            Icon::Info => {
                disc(c, x + 16, y + 16, 14, DARK);
                disc(c, x + 16, y + 16, 13, LIGHT);
                c.fill(Rect::new(x + 14, y + 8, 4, 4), 0x0000c0);
                c.fill(Rect::new(x + 14, y + 14, 4, 10), 0x0000c0);
            }
            Icon::Warning => {
                for i in 0..28 {
                    b(16 - i / 2 - 1, 2 + i, i / 2 * 2 + 2, 1, DARK);
                    if i > 1 && i < 27 {
                        b(16 - i / 2, 2 + i, i / 2 * 2, 1, YELLOW);
                    }
                }
                b(15, 11, 2, 10, DARK);
                b(15, 23, 2, 3, DARK);
            }
        }
    }

    /// The icon as a _NET_WM_ICON property.
    pub fn property(self) -> Vec<u32> {
        if self == Icon::Panel {
            return crate::ruztpi::net_wm_icon();
        }
        // A colour that no icon uses marks the transparent pixels.
        const CLEAR: u32 = 0xff00ff;
        let mut c = Canvas::new(32, 32);
        c.fill(Rect::new(0, 0, 32, 32), CLEAR);
        self.draw(&mut c, 0, 0);
        let px = c.px.iter().map(|&p| if p == CLEAR { 0 } else { p | 0xff000000 });
        [32, 32].into_iter().chain(px).collect()
    }
}

fn disc(c: &mut Canvas, cx: i32, cy: i32, r: i32, col: u32) {
    for y in -r..=r {
        for x in -r..=r {
            if x * x + y * y <= r * r {
                c.set(cx + x, cy + y, col);
            }
        }
    }
}

/// A monitor on its stand, filling `r`, with `screen` as the picture.
pub fn monitor(c: &mut Canvas, r: Rect, screen: u32) {
    let foot = (r.h / 7).max(4);
    let body = Rect::new(r.x, r.y, r.w, r.h - foot);
    c.fill(body, FACE);
    c.raised(body);
    let e = (r.w / 12).max(3);
    c.field(Rect::new(body.x + e, body.y + e, body.w - 2 * e, body.h - 2 * e - 1), screen);
    c.fill(Rect::new(body.x + body.w - e - 4, body.y + body.h - e + 1, 3, 1), 0x00a000);
    let stand = Rect::new(r.x + r.w / 5, r.y + r.h - foot, r.w * 3 / 5, foot);
    c.fill(stand, FACE);
    c.raised(stand);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_stay_inside_their_square() {
        use Icon::*;
        for i in [Panel, Display, Network, Sound, Printer, Users, Clock, Region, Keyboard, System, Boot, Programs, Disk, Key, Info, Warning] {
            let mut c = Canvas::new(48, 48);
            i.draw(&mut c, 8, 8);
            let square = Rect::new(8, 8, 32, 32);
            for y in 0..48 {
                for x in 0..48 {
                    assert!(square.contains(x, y) || c.px[(y * 48 + x) as usize] == FACE, "{i:?} {x},{y}");
                }
            }
            let small = if i == Panel { 2 + 16 * 16 } else { 0 };
            assert_eq!(i.property().len(), small + 2 + 32 * 32);
        }
    }
}
