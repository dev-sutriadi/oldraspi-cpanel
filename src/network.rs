//! Network: adapter status and IPv4 settings.

use crate::helper::{iface_ok, ipv6_off, read_net, Net, INTERFACES};
use crate::icons::Icon;
use crate::panel::*;
use crate::settings::tr;
use crate::ui::{Event, Form, Id, Kind, Widget};
use crate::x::{Res, X};
use std::fs::read_to_string;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::Path;

const LIST: Id = 1;
const INFO: Id = 2;
const DHCP: Id = 3;
const FIXED: Id = 4;
const ADDR: Id = 5;
const MASK: Id = 6;
const GATEWAY: Id = 7;
const DNS1: Id = 8;
const DNS2: Id = 9;
const NOTE: Id = 10;
const NO_IPV6: Id = 11;
const SHOW_IPV6: Id = 12;
const FIELDS: [Id; 5] = [ADDR, MASK, GATEWAY, DNS1, DNS2];

struct Iface {
    name: String,
    up: bool,
    mac: String,
    addr: Option<(Ipv4Addr, Ipv4Addr)>,
    gateway: Option<Ipv4Addr>,
}

#[derive(Default)]
pub struct Network {
    ifaces: Vec<Iface>,
    /// Settings on disk of the adapter that is shown.
    saved: Option<Net>,
}

/// IPv4 address and netmask of every interface.
pub fn addresses() -> Vec<(String, Ipv4Addr, Ipv4Addr)> {
    let mut out = Vec::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs returns a linked list that stays valid until freeifaddrs; addresses are
    // only read as sockaddr_in after checking their family.
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return out;
        }
        let ip = |p: *mut libc::sockaddr| {
            (!p.is_null() && (*p).sa_family == libc::AF_INET as libc::sa_family_t)
                .then(|| Ipv4Addr::from(u32::from_be((*p.cast::<libc::sockaddr_in>()).sin_addr.s_addr)))
        };
        let mut p = list;
        while !p.is_null() {
            if let (Some(a), Some(m)) = (ip((*p).ifa_addr), ip((*p).ifa_netmask)) {
                let name = std::ffi::CStr::from_ptr((*p).ifa_name).to_string_lossy().into_owned();
                out.push((name, a, m));
            }
            p = (*p).ifa_next;
        }
        libc::freeifaddrs(list);
    }
    out
}

/// Default gateway of an interface from /proc/net/route.
fn gateway(routes: &str, iface: &str) -> Option<Ipv4Addr> {
    routes.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).find_map(|w| {
        let hex = |s: &str| u32::from_str_radix(s, 16).ok();
        if w.len() < 4 || w[0] != iface || hex(w[1]) != Some(0) || hex(w[3])? & 2 == 0 {
            return None;
        }
        // The kernel prints the address in memory order.
        Some(Ipv4Addr::from(hex(w[2])?.to_ne_bytes()))
    })
}

fn hex6(s: &str) -> Option<Ipv6Addr> {
    u128::from_str_radix(s, 16).ok().filter(|_| s.len() == 32).map(Ipv6Addr::from)
}

/// IPv6 addresses of an interface with their prefix length, from /proc/net/if_inet6. The ones that
/// reach other networks come first.
fn addresses6(table: &str, iface: &str) -> Vec<(Ipv6Addr, u32)> {
    let mut v: Vec<_> = table
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>())
        .filter(|w| w.len() == 6 && w[5] == iface)
        .filter_map(|w| Some((hex6(w[0])?, u32::from_str_radix(w[2], 16).ok()?)))
        .collect();
    v.sort_by_key(|a| link_local(&a.0));
    v
}

fn link_local(a: &Ipv6Addr) -> bool {
    a.segments()[0] & 0xffc0 == 0xfe80
}

/// Default IPv6 gateway of an interface from /proc/net/ipv6_route.
fn gateway6(routes: &str, iface: &str) -> Option<Ipv6Addr> {
    routes.lines().map(|l| l.split_whitespace().collect::<Vec<_>>()).find_map(|w| {
        let default = w.len() == 10 && w[9] == iface && w[1] == "00" && hex6(w[0])?.is_unspecified();
        hex6(w.get(4)?).filter(|g| default && !g.is_unspecified())
    })
}

/// What the "Show IPv6" button tells about an adapter.
fn info6(name: &str, table: &str, routes: &str) -> String {
    let list = addresses6(table, name);
    if list.is_empty() {
        return format!("{} {name}.", tr("Tidak ada alamat IPv6 di", "There is no IPv6 address on"));
    }
    let mut s = format!("{} {name}:", tr("Alamat IPv6", "IPv6 addresses of"));
    for (a, bits) in &list {
        let note = if link_local(a) { tr(" (hanya jaringan lokal)", " (local network only)") } else { "" };
        s += &format!("\n{a}/{bits}{note}");
    }
    s + &format!("\nGateway: {}", gateway6(routes, name).map_or("-".into(), |g| g.to_string()))
}

fn scan() -> Vec<Iface> {
    let addrs = addresses();
    let routes = read_to_string("/proc/net/route").unwrap_or_default();
    let mut v: Vec<Iface> = std::fs::read_dir("/sys/class/net")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok().filter(|n| iface_ok(n))?;
            let get = |f: &str| read_to_string(e.path().join(f)).unwrap_or_default().trim().to_string();
            // Real adapters have a device behind them; tunnels and bridges do not.
            let real = e.path().join("device").exists() || name.starts_with("eth");
            real.then(|| Iface {
                up: get("carrier") == "1",
                mac: get("address"),
                addr: addrs.iter().find(|a| a.0 == name).map(|a| (a.1, a.2)),
                gateway: gateway(&routes, &name),
                name,
            })
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

fn dns() -> Vec<Ipv4Addr> {
    let text = read_to_string("/etc/resolv.conf").unwrap_or_default();
    text.lines().filter_map(|l| l.strip_prefix("nameserver")?.trim().parse().ok()).take(2).collect()
}

fn kind(name: &str) -> &'static str {
    if Path::new("/sys/class/net").join(name).join("wireless").exists() {
        "WiFi"
    } else if name == "eth0" {
        "Ethernet"
    } else {
        tr("Jaringan USB", "USB network")
    }
}

fn row(i: &Iface) -> String {
    let state = if i.up { tr("tersambung", "connected") } else { tr("tidak tersambung", "not connected") };
    format!("{} ({}) - {state}", kind(&i.name), i.name)
}

fn info(i: Option<&Iface>) -> String {
    let Some(i) = i else { return String::new() };
    let show = |a: Option<Ipv4Addr>| a.map_or("-".to_string(), |a| a.to_string());
    format!(
        "{} {}\n{} {}\n{} {}",
        tr("Alamat IP saat ini:", "Current IP address:"),
        show(i.addr.map(|a| a.0)),
        "Gateway:",
        show(i.gateway),
        tr("Alamat perangkat keras:", "Hardware address:"),
        i.mac
    )
}

impl Applet for Network {
    fn icon(&self) -> Icon {
        Icon::Network
    }

    fn title(&self) -> &'static str {
        tr("Jaringan", "Network")
    }

    fn size(&self) -> (i32, i32) {
        (380, 444)
    }

    fn form(&mut self, _x: &X) -> Res<Form> {
        let (w, h) = self.size();
        self.ifaces = scan();
        let items: Vec<String> = self.ifaces.iter().map(row).collect();
        let sel = self.ifaces.iter().position(|i| i.name == "eth0").unwrap_or(0);
        let radio = |on| Kind::Radio { group: 1, on };
        let mut v = vec![
            group((8, 6, w - 16, 134), tr("Adaptor", "Adapter")),
            Widget::new(LIST, (20, 26, w - 40, 52), "", Kind::List { items, sel, top: 0 }),
            Widget::new(INFO, (22, 88, w - 44, 48), "", Kind::Label),
            group((8, 146, w - 16, 228), tr("Alamat IP", "IP address")),
            Widget::new(DHCP, (22, 166, w - 44, 16), tr("Dapatkan otomatis (DHCP)", "Obtain automatically (DHCP)"), radio(true)),
            Widget::new(FIXED, (22, 188, w - 44, 16), tr("Tentukan sendiri:", "Specify:"), radio(false)),
        ];
        let names = [
            tr("Alamat IP", "IP address"),
            tr("Subnet mask", "Subnet mask"),
            "Gateway",
            tr("Server DNS 1", "DNS server 1"),
            tr("Server DNS 2", "DNS server 2"),
        ];
        for (i, (&id, name)) in FIELDS.iter().zip(names).enumerate() {
            let y = 210 + 25 * i as i32;
            v.push(label((40, y + 4, 120, 16), name));
            let edit = Kind::Edit { cur: 0, all: false, secret: false };
            v.push(Widget::new(id, (170, y, 180, 22), "", edit));
        }
        v.push(Widget::new(NOTE, (22, 342, w - 44, 30), "", Kind::Label));
        let (now, saved) = ipv6_off();
        v.push(Widget::new(NO_IPV6, (22, 382, 200, 16), tr("Matikan IPv6", "Turn off IPv6"), Kind::Check { on: now || saved }));
        v.push(Widget::new(SHOW_IPV6, (w - 118, 378, 110, 24), tr("Lihat IPv6...", "Show IPv6..."), Kind::Button));
        v.extend(buttons(w, h));
        let mut f = Form::new(v, OK);
        self.show(&mut f);
        Ok(f)
    }

    fn event(&mut self, _x: &X, f: &mut Form, ev: Event) -> Res<Act> {
        match ev {
            Event::Change(LIST) => self.show(f),
            Event::Change(DHCP | FIXED) => {
                // Start from the address in use, which is most likely close to the wanted one.
                if f.is_on(FIXED) && f.text(ADDR).is_empty() {
                    self.fill_in_current(f);
                }
                f.enable(&FIELDS, f.is_on(FIXED));
            }
            Event::Click(SHOW_IPV6) => {
                let read = |p| read_to_string(p).unwrap_or_default();
                return Ok(Act::Info(match self.current(f) {
                    _ if ipv6_off().0 => tr("IPv6 sedang dimatikan.", "IPv6 is turned off.").into(),
                    Some(i) => info6(&i.name, &read("/proc/net/if_inet6"), &read("/proc/net/ipv6_route")),
                    None => tr("Tidak ada adaptor jaringan.", "There is no network adapter.").into(),
                }));
            }
            Event::Click(OK) => return Ok(self.apply(f, true)),
            Event::Click(APPLY) => return Ok(self.apply(f, false)),
            Event::Click(CANCEL) | Event::Cancel => return Ok(Act::Close),
            _ => {}
        }
        Ok(Act::None)
    }

    fn applied(&mut self, f: &mut Form) {
        if f.get(DHCP).on {
            self.saved = wanted(f).ok();
        }
        self.tick(f);
    }

    fn live(&self) -> bool {
        true
    }

    fn tick(&mut self, f: &mut Form) {
        let name = self.current(f).map(|i| i.name.clone());
        self.ifaces = scan();
        let at = self.ifaces.iter().position(|i| Some(&i.name) == name.as_ref());
        if let Kind::List { items, sel, top } = &mut f.get_mut(LIST).kind {
            *items = self.ifaces.iter().map(row).collect();
            *sel = at.unwrap_or(0);
            *top = (*top).min(items.len().saturating_sub(1));
        }
        if at.is_none() {
            // The adapter was unplugged, so the fields belong to another one now.
            self.show(f);
        }
        let text = info(self.current(f));
        f.set_text(INFO, &text);
    }
}

impl Network {
    fn current(&self, f: &Form) -> Option<&Iface> {
        self.ifaces.get(f.selected(LIST))
    }

    /// Show the settings of the selected adapter.
    fn show(&mut self, f: &mut Form) {
        let text = info(self.current(f));
        f.set_text(INFO, &text);
        let file = read_to_string(INTERFACES).unwrap_or_default();
        let name = self.current(f).map(|i| i.name.clone());
        let net = name.as_deref().and_then(|n| read_net(&file, n));
        // Other adapters without settings of their own are handled by the image's USB hotplug script.
        let editable = !file.is_empty() && (net.is_some() || name.as_deref() == Some("eth0"));
        for id in FIELDS {
            f.set_text(id, "");
        }
        if let Some(Net::Static { addr, mask, gateway, .. }) = &net {
            f.set_text(ADDR, &addr.to_string());
            f.set_text(MASK, &mask.to_string());
            f.set_text(GATEWAY, &gateway.map_or(String::new(), |g| g.to_string()));
            fill_dns(f);
        }
        let fixed = matches!(net, Some(Net::Static { .. }));
        f.set_on(if fixed { FIXED } else { DHCP }, true);
        f.enable(&[DHCP, FIXED], editable);
        f.enable(&FIELDS, editable && fixed);
        f.set_text(
            NOTE,
            match name {
                None => tr("Tidak ada adaptor jaringan.", "There is no network adapter."),
                Some(_) if !editable => tr("Adaptor ini diatur otomatis oleh sistem.", "This adapter is set up by the system."),
                _ => tr("Jaringan terputus sebentar saat diterapkan.", "The network drops briefly when you apply."),
            },
        );
        self.saved = wanted(f).ok().filter(|_| net.is_some());
    }

    fn fill_in_current(&self, f: &mut Form) {
        if let Some(i) = self.current(f) {
            if let Some((a, m)) = i.addr {
                f.set_text(ADDR, &a.to_string());
                f.set_text(MASK, &m.to_string());
            }
            if let Some(g) = i.gateway {
                f.set_text(GATEWAY, &g.to_string());
            }
            fill_dns(f);
        }
    }

    fn apply(&self, f: &Form, close: bool) -> Act {
        let idle = if close { Act::Close } else { Act::None };
        let off = f.is_on(NO_IPV6);
        let mut args: Vec<String> = Vec::new();
        if ipv6_off() != (off, off) {
            args.extend(["ipv6".into(), if off { "off" } else { "on" }.into()]);
        }
        if let Some(i) = self.current(f).filter(|_| f.get(DHCP).on) {
            match wanted(f) {
                Err(e) => return Act::Error(e),
                Ok(net) if self.saved.as_ref() == Some(&net) => {}
                Ok(net) => {
                    args.extend(["net".into(), i.name.clone()]);
                    args.extend(net.args());
                }
            }
        }
        if args.is_empty() {
            return idle;
        }
        Act::Root(Job { args, secret: None, confirm: None, done: String::new(), close })
    }
}

fn fill_dns(f: &mut Form) {
    for (id, d) in [DNS1, DNS2].into_iter().zip(dns()) {
        f.set_text(id, &d.to_string());
    }
}

/// The settings in the fields, or a message about the first mistake.
fn wanted(f: &Form) -> Result<Net, String> {
    if f.is_on(DHCP) {
        return Ok(Net::Dhcp);
    }
    let bad = |what: &str| format!("{} {what}.", tr("Periksa isian", "Please check the"));
    let name = |id| match id {
        ADDR => tr("Alamat IP", "IP address"),
        MASK => "Subnet mask",
        GATEWAY => "Gateway",
        _ => tr("Server DNS", "DNS server"),
    };
    let need = |id: Id| f.text(id).trim().parse::<Ipv4Addr>().map_err(|_| bad(name(id)));
    let maybe = |id: Id| if f.text(id).trim().is_empty() { Ok(None) } else { need(id).map(Some) };
    let net = Net::Static {
        addr: need(ADDR)?,
        mask: need(MASK)?,
        gateway: maybe(GATEWAY)?,
        dns: [maybe(DNS1)?, maybe(DNS2)?].into_iter().flatten().collect(),
    };
    net.check().map_err(|e| {
        bad(name(match e {
            "gateway" => GATEWAY,
            "subnet mask" => MASK,
            _ => ADDR,
        }))
    })?;
    Ok(net)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv6_tables_are_read() {
        let t = "fe80000000000000ba27ebfffe123456 02 40 20 80     eth0\n00000000000000000000000000000001 01 80 10 80       lo\n20014860000100000000000000000005 02 40 00 00     eth0\n";
        let zero = "0".repeat(32);
        let r = format!(
            "{zero} 00 {zero} 00 {zero} ffffffff 00000001 00000000 00200200       lo\n\
             20014860000100000000000000000000 40 {zero} 00 {zero} 00000100 00000001 00000000 00000001     eth0\n\
             {zero} 00 {zero} 00 fe800000000000000000000000000001 00000400 00000002 00000000 00000003     eth0\n"
        );
        let a: Vec<String> = addresses6(t, "eth0").iter().map(|(a, b)| format!("{a}/{b}")).collect();
        assert_eq!(a, ["2001:4860:1::5/64", "fe80::ba27:ebff:fe12:3456/64"]);
        assert_eq!(gateway6(&r, "eth0"), "fe80::1".parse().ok());
        assert_eq!(gateway6(&r, "lo"), None);
        assert!(addresses6(t, "usb0").is_empty());
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn gateway_comes_from_the_default_route() {
        let t = "Iface Destination Gateway Flags\neth0 0001A8C0 00000000 0001 0\neth0 00000000 0101A8C0 0003 0\n";
        assert_eq!(gateway(t, "eth0"), Some(Ipv4Addr::new(192, 168, 1, 1)));
        assert_eq!(gateway(t, "usb0"), None);
    }
}
