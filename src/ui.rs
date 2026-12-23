//! A handful of NT-style widgets on one canvas.

use crate::draw::*;
use crate::icons::{self, Icon};

pub type Id = u8;
/// Widgets that never report anything use this id.
pub const NONE: Id = 0;
const ROW: i32 = 16;
const BAR: i32 = 16;
/// Milliseconds between the clicks of a double click.
const DOUBLE: u32 = 400;

pub enum Kind {
    Label,
    /// Label in the status bar style.
    Status,
    Group,
    Button,
    /// Only one radio button per `group` is on.
    Radio { group: u8, on: bool },
    Check { on: bool },
    Edit { cur: usize, all: bool, secret: bool },
    Slider { v: i32 },
    List { items: Vec<String>, sel: usize, top: usize },
    /// Palette of colours, `cols` per row.
    Colors { list: &'static [u32], cols: usize, sel: Option<usize> },
    /// Monitor that shows the chosen background colour.
    Preview { color: u32 },
    /// White area with large icons.
    Icons { items: Vec<(Icon, String)>, sel: Option<usize> },
    Picture(Icon),
}

pub struct Widget {
    pub id: Id,
    pub r: Rect,
    pub text: String,
    pub on: bool,
    pub kind: Kind,
}

impl Widget {
    pub fn new(id: Id, r: (i32, i32, i32, i32), text: &str, kind: Kind) -> Self {
        Widget { id, r: Rect::new(r.0, r.1, r.2, r.3), text: text.into(), on: true, kind }
    }

    fn takes_focus(&self) -> bool {
        use Kind::*;
        self.on
            && match self.kind {
                Label | Status | Group | Preview { .. } | Picture(_) => false,
                // Tab goes to the chosen button of a group; the arrows move inside it.
                Radio { on, .. } => on,
                _ => true,
            }
    }

    fn icon_cell(&self, i: usize) -> Rect {
        let cols = ((self.r.w - 8) / 92).max(1);
        let i = i as i32;
        Rect::new(self.r.x + 6 + i % cols * 92, self.r.y + 8 + i / cols * 68, 88, 62)
    }

    fn color_cell(&self, i: usize, cols: usize) -> Rect {
        let i = i as i32;
        let cols = cols as i32;
        Rect::new(self.r.x + i % cols * 24, self.r.y + i / cols * 22, 21, 19)
    }

    fn rows(&self) -> usize {
        ((self.r.h - 4) / ROW).max(1) as usize
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Key {
    Char(char),
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Tab,
    BackTab,
    Enter,
    Escape,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    /// A button was pressed or an icon opened.
    Click(Id),
    /// The value of a widget changed.
    Change(Id),
    Cancel,
}

pub struct Form {
    pub widgets: Vec<Widget>,
    /// Button for the Enter key.
    pub default: Id,
    /// Ignore input, for example while a command is running.
    pub busy: bool,
    focus: usize,
    /// Pressed button, and whether the pointer is over it.
    held: Option<(usize, bool)>,
    last: (u32, usize),
}

impl Form {
    pub fn new(widgets: Vec<Widget>, default: Id) -> Self {
        let mut f = Form { widgets, default, busy: false, focus: 0, held: None, last: (0, usize::MAX) };
        f.focus = f.widgets.iter().position(|w| w.takes_focus()).unwrap_or(0);
        f.select_all();
        f
    }

    pub fn get(&self, id: Id) -> &Widget {
        self.widgets.iter().find(|w| w.id == id).expect("unknown widget")
    }

    pub fn get_mut(&mut self, id: Id) -> &mut Widget {
        self.widgets.iter_mut().find(|w| w.id == id).expect("unknown widget")
    }

    pub fn text(&self, id: Id) -> &str {
        &self.get(id).text
    }

    pub fn set_text(&mut self, id: Id, s: &str) {
        let w = self.get_mut(id);
        if w.text != s {
            w.text = s.into();
            if let Kind::Edit { cur, all, .. } = &mut w.kind {
                (*cur, *all) = (s.len(), false);
            }
        }
    }

    pub fn enable(&mut self, ids: &[Id], on: bool) {
        for w in self.widgets.iter_mut().filter(|w| ids.contains(&w.id)) {
            w.on = on;
        }
    }

    pub fn is_on(&self, id: Id) -> bool {
        matches!(self.get(id).kind, Kind::Radio { on: true, .. } | Kind::Check { on: true })
    }

    /// Turn a radio button or check box on (or a check box off).
    pub fn set_on(&mut self, id: Id, v: bool) {
        if let Some(i) = self.widgets.iter().position(|w| w.id == id) {
            match &mut self.widgets[i].kind {
                Kind::Check { on } => *on = v,
                Kind::Radio { .. } if v => self.choose(i),
                _ => {}
            }
        }
    }

    pub fn selected(&self, id: Id) -> usize {
        match self.get(id).kind {
            Kind::List { sel, .. } => sel,
            Kind::Icons { sel, .. } | Kind::Colors { sel, .. } => sel.unwrap_or(usize::MAX),
            _ => usize::MAX,
        }
    }

    pub fn slider(&self, id: Id) -> i32 {
        if let Kind::Slider { v } = self.get(id).kind { v } else { 0 }
    }

    pub fn set_slider(&mut self, id: Id, val: i32) {
        if let Kind::Slider { v } = &mut self.get_mut(id).kind {
            *v = val.clamp(0, 100);
        }
    }

    fn choose(&mut self, i: usize) {
        let Kind::Radio { group: g, .. } = self.widgets[i].kind else { return };
        for (j, w) in self.widgets.iter_mut().enumerate() {
            if let Kind::Radio { group, on } = &mut w.kind {
                if *group == g {
                    *on = i == j;
                }
            }
        }
    }

    fn select_all(&mut self) {
        if let Some(Widget { kind: Kind::Edit { cur, all, .. }, text, .. }) = self.widgets.get_mut(self.focus) {
            (*cur, *all) = (text.len(), !text.is_empty());
        }
    }

    fn focusable(&self, i: usize) -> bool {
        let w = &self.widgets[i];
        let group = |w: &Widget| if let Kind::Radio { group, on } = w.kind { Some((group, on)) } else { None };
        match group(w) {
            // A group without a chosen button is entered at its first one.
            Some((g, false)) if w.on => {
                !self.widgets.iter().any(|o| group(o) == Some((g, true)))
                    && !self.widgets[..i].iter().any(|o| group(o) == Some((g, false)))
            }
            _ => w.takes_focus(),
        }
    }

    fn step_focus(&mut self, back: bool) {
        let n = self.widgets.len();
        for k in 1..=n {
            let i = if back { self.focus + n - k } else { self.focus + k } % n;
            if self.focusable(i) {
                self.focus = i;
                break;
            }
        }
        self.select_all();
    }

    pub fn press(&mut self, x: i32, y: i32, button: u8, time: u32) -> Option<Event> {
        if self.busy {
            return None;
        }
        let i = self.widgets.iter().rposition(|w| {
            w.on && w.r.contains(x, y) && !matches!(w.kind, Kind::Group | Kind::Label | Kind::Status)
        })?;
        if button == 4 || button == 5 {
            return self.wheel(i, button == 4);
        }
        if button != 1 {
            return None;
        }
        let double = self.last.1 == i && time.wrapping_sub(self.last.0) < DOUBLE;
        self.last = (time, i);
        if let Kind::Radio { .. } = self.widgets[i].kind {
            self.choose(i);
        }
        if self.widgets[i].takes_focus() {
            self.focus = i;
        }
        let w = &mut self.widgets[i];
        let (id, r, rows) = (w.id, w.r, w.rows());
        let hit = match &w.kind {
            Kind::Icons { items, .. } => (0..items.len()).find(|&k| w.icon_cell(k).contains(x, y)),
            Kind::Colors { list, cols, .. } => (0..list.len()).find(|&k| w.color_cell(k, *cols).contains(x, y)),
            _ => None,
        };
        match &mut w.kind {
            Kind::Button => {
                self.held = Some((i, true));
                return None;
            }
            Kind::Radio { .. } => {}
            Kind::Check { on } => *on = !*on,
            Kind::Slider { v } => {
                self.held = Some((i, true));
                *v = slider_at(r, x);
            }
            Kind::Edit { cur, all, .. } => {
                (*cur, *all) = (w.text.len(), double);
                return None;
            }
            Kind::List { items, sel, top } => {
                if items.len() > rows && x >= r.x + r.w - 2 - BAR {
                    let max = items.len() - rows;
                    let page = rows.saturating_sub(1).max(1);
                    let (thumb, _) = thumb(r, *top, rows, items.len());
                    *top = match y {
                        _ if y < r.y + 2 + BAR => top.saturating_sub(1),
                        _ if y >= r.y + r.h - 2 - BAR => *top + 1,
                        _ if y < thumb => top.saturating_sub(page),
                        _ => *top + page,
                    }
                    .min(max);
                    return None;
                }
                let k = *top + ((y - r.y - 2).max(0) / ROW) as usize;
                if k >= items.len() || k == *sel {
                    return None;
                }
                *sel = k;
            }
            Kind::Colors { sel, .. } => {
                hit?;
                *sel = hit;
            }
            Kind::Icons { sel, .. } => {
                let same = *sel == hit;
                *sel = hit;
                if hit.is_some() && same && double {
                    self.last.1 = usize::MAX;
                    return Some(Event::Click(id));
                }
            }
            _ => return None,
        }
        Some(Event::Change(id))
    }

    fn wheel(&mut self, i: usize, up: bool) -> Option<Event> {
        let w = &mut self.widgets[i];
        let rows = w.rows();
        match &mut w.kind {
            Kind::List { items, top, .. } => {
                *top = if up { top.saturating_sub(1) } else { (*top + 1).min(items.len().saturating_sub(rows)) };
                None
            }
            Kind::Slider { v } => {
                *v = (*v + if up { 5 } else { -5 }).clamp(0, 100);
                Some(Event::Change(w.id))
            }
            _ => None,
        }
    }

    pub fn motion(&mut self, x: i32, y: i32) -> Option<Event> {
        let (i, over) = self.held.as_mut()?;
        let w = &mut self.widgets[*i];
        if let Kind::Slider { v } = &mut w.kind {
            let new = slider_at(w.r, x);
            let changed = new != *v;
            *v = new;
            return changed.then_some(Event::Change(w.id));
        }
        *over = w.r.contains(x, y);
        None
    }

    pub fn release(&mut self) -> Option<Event> {
        let (i, over) = self.held.take()?;
        let w = &self.widgets[i];
        (over && matches!(w.kind, Kind::Button)).then_some(Event::Click(w.id))
    }

    pub fn key(&mut self, k: Key) -> Option<Event> {
        if self.busy {
            return None;
        }
        match k {
            Key::Tab | Key::BackTab => {
                self.step_focus(k == Key::BackTab);
                return None;
            }
            Key::Escape => return Some(Event::Cancel),
            _ => {}
        }
        let i = self.focus;
        let w = self.widgets.get_mut(i)?;
        let (id, rows) = (w.id, w.rows());
        let back = matches!(k, Key::Left | Key::Up);
        let arrow = back || matches!(k, Key::Right | Key::Down);
        match &mut w.kind {
            Kind::Button if matches!(k, Key::Enter | Key::Char(' ')) => return Some(Event::Click(id)),
            Kind::Check { on } if k == Key::Char(' ') => {
                *on = !*on;
                return Some(Event::Change(id));
            }
            Kind::Radio { group, .. } if arrow => {
                let g = *group;
                let all: Vec<usize> = (0..self.widgets.len())
                    .filter(|&j| self.widgets[j].on && matches!(self.widgets[j].kind, Kind::Radio { group, .. } if group == g))
                    .collect();
                let at = all.iter().position(|&j| j == i)?;
                let to = all[(at + if back { all.len() - 1 } else { 1 }) % all.len()];
                self.choose(to);
                self.focus = to;
                return Some(Event::Change(self.widgets[to].id));
            }
            Kind::Slider { v } => {
                let old = *v;
                *v = match k {
                    Key::Left | Key::Down => old - 5,
                    Key::Right | Key::Up => old + 5,
                    Key::Home => 0,
                    Key::End => 100,
                    _ => old,
                }
                .clamp(0, 100);
                if *v != old {
                    return Some(Event::Change(id));
                }
            }
            Kind::List { items, sel, top } if !items.is_empty() => {
                let old = *sel;
                *sel = step(old, items.len(), 1, k);
                *top = (*top).clamp((*sel + 1).saturating_sub(rows), *sel);
                if *sel != old {
                    return Some(Event::Change(id));
                }
            }
            Kind::Colors { list, cols, sel } if arrow => {
                *sel = Some(sel.map_or(0, |s| step(s, list.len(), *cols, k)));
                return Some(Event::Change(id));
            }
            Kind::Icons { items, sel } => {
                if k == Key::Enter && sel.is_some() {
                    return Some(Event::Click(id));
                }
                if arrow || matches!(k, Key::Home | Key::End) {
                    let cols = ((w.r.w - 8) / 92).max(1) as usize;
                    *sel = Some(sel.map_or(0, |s| step(s, items.len(), cols, k)));
                    return Some(Event::Change(id));
                }
            }
            Kind::Edit { cur, all, .. } => {
                let t = &mut w.text;
                // Only ASCII gets in, so byte positions are character positions.
                let whole = std::mem::take(all);
                let edits = matches!(k, Key::Char(_) | Key::Backspace | Key::Delete);
                if whole && edits {
                    t.clear();
                    *cur = 0;
                }
                match k {
                    Key::Char(c) if c.is_ascii() && t.len() < 64 => {
                        t.insert(*cur, c);
                        *cur += 1;
                    }
                    Key::Backspace if *cur > 0 => {
                        *cur -= 1;
                        t.remove(*cur);
                    }
                    Key::Delete if *cur < t.len() => {
                        t.remove(*cur);
                    }
                    Key::Left => *cur = cur.saturating_sub(1),
                    Key::Right => *cur = (*cur + 1).min(t.len()),
                    Key::Home => *cur = 0,
                    Key::End => *cur = t.len(),
                    _ => {}
                }
                if edits {
                    return Some(Event::Change(id));
                }
            }
            _ => {}
        }
        let d = self.widgets.iter().find(|w| w.id == self.default)?;
        (k == Key::Enter && d.on && d.id != NONE).then_some(Event::Click(self.default))
    }

    pub fn draw(&self, c: &mut Canvas, f: &mut Fonts) {
        c.fill(Rect::new(0, 0, c.w, c.h), FACE);
        for (i, w) in self.widgets.iter().enumerate() {
            self.draw_widget(c, f, w, i == self.focus, matches!(self.held, Some((h, true)) if h == i));
        }
    }

    fn draw_widget(&self, c: &mut Canvas, f: &mut Fonts, w: &Widget, focus: bool, held: bool) {
        let r = w.r;
        let on = w.on && !self.busy;
        let label = |c: &mut Canvas, f: &mut Fonts, x: i32, y: i32, s: &str| {
            if !on {
                f.text(c, x + 1, y + 1, s, false, LIGHT);
            }
            f.text(c, x, y, s, false, if on { DARK } else { SHADOW });
        };
        match &w.kind {
            Kind::Label => {
                for (i, l) in w.text.lines().enumerate() {
                    let l = f.fit(l, false, r.w);
                    // Labels stay readable while a command runs.
                    if w.on {
                        f.text(c, r.x, r.y + i as i32 * (LINE_H + 1), &l, false, DARK);
                    } else {
                        label(c, f, r.x, r.y + i as i32 * (LINE_H + 1), &l);
                    }
                }
            }
            Kind::Status => {
                c.sunken(r);
                let s = f.fit(&w.text, false, r.w - 12);
                f.text(c, r.x + 6, r.y + (r.h - LINE_H) / 2, &s, false, DARK);
            }
            Kind::Group => {
                c.etched(Rect::new(r.x, r.y + 7, r.w, r.h - 7));
                let tw = f.width(&w.text, false);
                c.fill(Rect::new(r.x + 8, r.y, tw + 6, LINE_H), FACE);
                f.text(c, r.x + 11, r.y, &w.text, false, DARK);
            }
            Kind::Button => {
                let mut b = r;
                if focus || (w.id == self.default && !matches!(self.widgets[self.focus].kind, Kind::Button)) {
                    c.fill(r, DARK);
                    b = Rect::new(r.x + 1, r.y + 1, r.w - 2, r.h - 2);
                }
                c.fill(b, FACE);
                if held {
                    c.pressed(b);
                } else {
                    c.raised(b);
                }
                let (tw, d) = (f.width(&w.text, false), held as i32);
                label(c, f, r.x + (r.w - tw) / 2 + d, r.y + (r.h - LINE_H) / 2 + d, &w.text);
                if focus {
                    c.focus(Rect::new(b.x + 3, b.y + 3, b.w - 6, b.h - 6), DARK);
                }
            }
            Kind::Radio { on: sel, .. } => {
                const ART: [&str; 12] = [
                    "    gggg    ",
                    "  gg####gg  ",
                    " g##wwww##w ",
                    " g#wwwwwwcw ",
                    "g#wwwwwwwwcw",
                    "g#wwwwwwwwcw",
                    "g#wwwwwwwwcw",
                    "g#wwwwwwwwcw",
                    " g#wwwwwwcw ",
                    " gccwwwwccw ",
                    "  wwccccww  ",
                    "    wwww    ",
                ];
                let inside = if on { LIGHT } else { FACE };
                c.art(r.x, r.y + 2, &ART, &[(b'g', SHADOW), (b'#', DARK), (b'w', inside), (b'c', FACE)]);
                if *sel {
                    let dot = if on { DARK } else { SHADOW };
                    c.fill(Rect::new(r.x + 5, r.y + 6, 2, 4), dot);
                    c.fill(Rect::new(r.x + 4, r.y + 7, 4, 2), dot);
                }
                label(c, f, r.x + 18, r.y + 1, &w.text);
                if focus {
                    c.focus(Rect::new(r.x + 16, r.y, f.width(&w.text, false) + 4, 16), DARK);
                }
            }
            Kind::Check { on: sel } => {
                c.field(Rect::new(r.x, r.y + 1, 13, 13), if on { LIGHT } else { FACE });
                if *sel {
                    let ink = if on { DARK } else { SHADOW };
                    for i in 0..7 {
                        let y = if i < 3 { 6 + i } else { 10 - i };
                        c.fill(Rect::new(r.x + 3 + i, r.y + y - 1, 1, 3), ink);
                    }
                }
                label(c, f, r.x + 18, r.y + 1, &w.text);
                if focus {
                    c.focus(Rect::new(r.x + 16, r.y, f.width(&w.text, false) + 4, 16), DARK);
                }
            }
            Kind::Edit { cur, all, secret } => {
                c.field(r, if on { LIGHT } else { FACE });
                let shown = if *secret { "*".repeat(w.text.len()) } else { w.text.clone() };
                let (x, y) = (r.x + 5, r.y + (r.h - LINE_H) / 2);
                // Keep the end of the text before the cursor in view.
                let mut from = 0;
                while f.width(&shown[from..*cur], false) > r.w - 12 {
                    from += 1;
                }
                let part = f.fit_plain(&shown[from..], r.w - 10);
                if *all && focus {
                    let tw = f.width(&part, false);
                    c.fill(Rect::new(x, y, tw, LINE_H), HILITE);
                    f.text(c, x, y, &part, false, LIGHT);
                } else {
                    f.text(c, x, y, &part, false, if on { DARK } else { SHADOW });
                    if focus && on {
                        let cx = x + f.width(&shown[from..*cur], false);
                        c.fill(Rect::new(cx, y, 1, LINE_H), DARK);
                    }
                }
            }
            Kind::Slider { v } => {
                let y = r.y + 9;
                c.field(Rect::new(r.x + 5, y, r.w - 10, 4), DARK);
                for i in 0..=10 {
                    let x = r.x + 5 + i * (r.w - 11) / 10;
                    c.fill(Rect::new(x, r.y + 24, 1, if i % 5 == 0 { 5 } else { 3 }), if on { DARK } else { SHADOW });
                }
                let t = Rect::new(r.x + v * (r.w - 11) / 100, r.y + 1, 11, 20);
                c.fill(t, FACE);
                c.raised(t);
                if focus {
                    c.focus(Rect::new(r.x - 3, r.y - 2, r.w + 6, r.h + 4), DARK);
                }
            }
            Kind::List { items, sel, top } => {
                c.field(r, if on { LIGHT } else { FACE });
                let rows = w.rows();
                let bar = items.len() > rows;
                let iw = r.w - 4 - if bar { BAR } else { 0 };
                for (k, s) in items.iter().enumerate().skip(*top).take(rows) {
                    let row = Rect::new(r.x + 2, r.y + 2 + (k - top) as i32 * ROW, iw, ROW);
                    let hot = k == *sel && on;
                    if hot {
                        c.fill(row, HILITE);
                        if focus {
                            c.focus(row, 0xffff80);
                        }
                    }
                    let ink = if hot { LIGHT } else if on { DARK } else { SHADOW };
                    let s = f.fit(s, false, iw - 8);
                    f.text(c, row.x + 4, row.y + 1, &s, false, ink);
                }
                if bar {
                    draw_bar(c, r, *top, rows, items.len(), on);
                }
            }
            Kind::Colors { list, cols, sel } => {
                for (k, &p) in list.iter().enumerate() {
                    let q = w.color_cell(k, *cols);
                    c.field(q, p);
                    if *sel == Some(k) {
                        let o = Rect::new(q.x - 1, q.y - 1, q.w + 2, q.h + 2);
                        for e in [
                            Rect::new(o.x, o.y, o.w, 2),
                            Rect::new(o.x, o.y + o.h - 2, o.w, 2),
                            Rect::new(o.x, o.y, 2, o.h),
                            Rect::new(o.x + o.w - 2, o.y, 2, o.h),
                        ] {
                            c.fill(e, DARK);
                        }
                        if focus {
                            c.focus(Rect::new(q.x + 2, q.y + 2, q.w - 4, q.h - 4), !p & 0xffffff);
                        }
                    }
                }
            }
            Kind::Preview { color } => icons::monitor(c, r, *color),
            Kind::Icons { items, sel } => {
                c.field(r, LIGHT);
                for (k, (icon, name)) in items.iter().enumerate() {
                    let q = w.icon_cell(k);
                    icon.draw(c, q.x + (q.w - 32) / 2, q.y);
                    let hot = *sel == Some(k);
                    let tw = f.width(name, false);
                    let t = Rect::new(q.x + (q.w - tw) / 2 - 2, q.y + 38, tw + 4, 16);
                    if hot {
                        c.fill(t, HILITE);
                        c.focus(t, 0xffff80);
                    }
                    f.text(c, t.x + 2, t.y + 1, name, false, if hot { LIGHT } else { DARK });
                }
            }
            Kind::Picture(i) => i.draw(c, r.x, r.y),
        }
    }
}

fn slider_at(r: Rect, x: i32) -> i32 {
    ((x - r.x - 5) * 100 / (r.w - 11)).clamp(0, 100)
}

/// New position after a navigation key in `n` items laid out in rows of `cols`.
fn step(at: usize, n: usize, cols: usize, k: Key) -> usize {
    let to = match k {
        Key::Left => at.checked_sub(1),
        Key::Right => Some(at + 1),
        Key::Up => at.checked_sub(cols),
        Key::Down => Some(at + cols),
        Key::Home => Some(0),
        Key::End => Some(n - 1),
        _ => None,
    };
    to.filter(|&t| t < n).unwrap_or(at)
}

/// Top and height of the scroll bar thumb.
fn thumb(r: Rect, top: usize, rows: usize, n: usize) -> (i32, i32) {
    let track = r.h - 4 - 2 * BAR;
    let h = (track * rows as i32 / n as i32).max(8).min(track);
    let max = (n - rows).max(1) as i32;
    (r.y + 2 + BAR + (track - h) * top as i32 / max, h)
}

fn draw_bar(c: &mut Canvas, r: Rect, top: usize, rows: usize, n: usize, on: bool) {
    let x = r.x + r.w - 2 - BAR;
    c.fill(Rect::new(x, r.y + 2, BAR, r.h - 4), 0xe0e0e0);
    let (ty, th) = thumb(r, top, rows, n);
    let ink = if on { DARK } else { SHADOW };
    for (y, h, dir) in [(r.y + 2, BAR, 1), (r.y + r.h - 2 - BAR, BAR, -1), (ty, th, 0)] {
        let b = Rect::new(x, y, BAR, h);
        c.fill(b, FACE);
        c.raised(b);
        for i in 0..4 {
            let y = if dir > 0 { y + 6 + i } else { y + 9 - i };
            if dir != 0 {
                c.fill(Rect::new(x + 7 - i, y, 1 + 2 * i, 1), ink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Form {
        let radio = |on| Kind::Radio { group: 1, on };
        Form::new(
            vec![
                Widget::new(1, (0, 0, 100, 16), "a", radio(true)),
                Widget::new(2, (0, 20, 100, 16), "b", radio(false)),
                Widget::new(3, (0, 40, 100, 20), "10", Kind::Edit { cur: 0, all: false, secret: false }),
                Widget::new(4, (0, 70, 80, 24), "OK", Kind::Button),
                Widget::new(
                    5,
                    (0, 100, 100, 36),
                    "",
                    Kind::List { items: (0..5).map(|i| i.to_string()).collect(), sel: 0, top: 0 },
                ),
            ],
            4,
        )
    }

    #[test]
    fn keyboard_reaches_everything() {
        let mut f = form();
        assert_eq!(f.key(Key::Down), Some(Event::Change(2)));
        assert!(f.is_on(2) && !f.is_on(1));
        f.key(Key::Tab);
        // Tabbing into a field selects its text, so typing replaces it.
        f.key(Key::Char('7'));
        f.key(Key::Char('8'));
        f.key(Key::Left);
        f.key(Key::Backspace);
        assert_eq!(f.text(3), "8");
        assert_eq!(f.key(Key::Enter), Some(Event::Click(4)));
        f.key(Key::Tab);
        assert_eq!(f.key(Key::Char(' ')), Some(Event::Click(4)));
        f.key(Key::Tab);
        f.key(Key::End);
        assert_eq!(f.selected(5), 4);
        assert!(matches!(f.get(5).kind, Kind::List { top: 3, .. }));
        assert_eq!(f.key(Key::Escape), Some(Event::Cancel));
    }

    #[test]
    fn a_button_released_elsewhere_does_nothing() {
        let mut f = form();
        assert_eq!(f.press(10, 80, 1, 0), None);
        f.motion(300, 80);
        assert_eq!(f.release(), None);
        f.press(10, 80, 1, 0);
        assert_eq!(f.release(), Some(Event::Click(4)));
    }

    #[test]
    fn busy_and_disabled_widgets_ignore_input() {
        let mut f = form();
        f.enable(&[4], false);
        f.press(10, 80, 1, 0);
        assert_eq!(f.release(), None);
        f.busy = true;
        assert_eq!(f.key(Key::Escape), None);
    }
}
