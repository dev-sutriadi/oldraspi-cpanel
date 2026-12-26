//! Look for printers on the local network. Some printers do not answer the broadcast search of
//! CUPS, so every address of the local network is asked for a printing port instead. This needs no
//! root rights.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Raw printing, IPP and LPD.
const PORTS: [u16; 3] = [9100, 631, 515];
const WORKERS: usize = 64;
const WAIT: Duration = Duration::from_millis(700);
const SNMP: &str = "/usr/lib/cups/backend/snmp";

#[derive(Clone, PartialEq, Debug)]
pub struct Printer {
    pub ip: Ipv4Addr,
    /// Empty when the printer did not say, or CUPS is not installed yet.
    pub model: String,
    /// The first of `PORTS` that answered.
    port: u16,
}

/// The other addresses of the local networks. A large network is limited to the 254 addresses
/// around our own.
fn targets(own: &[(Ipv4Addr, Ipv4Addr)]) -> Vec<Ipv4Addr> {
    let mut out: Vec<Ipv4Addr> = Vec::new();
    for &(addr, mask) in own {
        if addr.is_loopback() || addr.is_link_local() {
            continue;
        }
        let mask = u32::from(mask) | 0xffff_ff00;
        let base = u32::from(addr) & mask;
        for host in 1..!mask {
            let ip = Ipv4Addr::from(base + host);
            if ip != addr && !out.contains(&ip) {
                out.push(ip);
            }
        }
    }
    out
}

fn open_port(ip: Ipv4Addr) -> Option<u16> {
    PORTS.into_iter().find(|&p| TcpStream::connect_timeout(&SocketAddr::from((ip, p)), WAIT).is_ok())
}

/// The model in the line that the CUPS snmp backend prints: `network URI "model" ...`.
fn model(line: &str) -> Option<&str> {
    line.strip_prefix("network ")?.split('"').nth(1).filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case("unknown"))
}

fn ask_model(ip: Ipv4Addr) -> String {
    let out = Command::new(SNMP).arg(ip.to_string()).stdin(Stdio::null()).stderr(Stdio::null()).output();
    let text = out.map_or_else(|_| String::new(), |o| String::from_utf8_lossy(&o.stdout).into_owned());
    let found = text.lines().find_map(model).unwrap_or_default();
    found.chars().filter(|c| !c.is_control()).take(60).collect()
}

/// Every address with a printing port, the most likely printers first. Takes a few seconds.
pub fn search() -> Vec<Printer> {
    let own: Vec<_> = crate::network::addresses().into_iter().map(|a| (a.1, a.2)).collect();
    let targets = targets(&own);
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..WORKERS.min(targets.len()) {
            let work = || {
                while let Some(&ip) = targets.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Some(port) = open_port(ip) {
                        let p = Printer { ip, model: ask_model(ip), port };
                        if let Ok(mut f) = found.lock() {
                            f.push(p);
                        }
                    }
                }
            };
            // A small stack keeps the memory use low on a Pi 1. A thread that does not start is
            // not missed: the others do its work.
            let _ = std::thread::Builder::new().stack_size(128 * 1024).spawn_scoped(s, work);
        }
    });
    let mut found = found.into_inner().unwrap_or_default();
    order(&mut found);
    found
}

/// Named printers first, then those with the raw port.
fn order(found: &mut [Printer]) {
    found.sort_by_key(|p| (p.model.is_empty(), PORTS.iter().position(|&x| x == p.port), p.ip));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_local_network_is_covered_once() {
        let own = [
            (Ipv4Addr::new(127, 0, 0, 1), Ipv4Addr::new(255, 0, 0, 0)),
            (Ipv4Addr::new(10, 1, 2, 3), Ipv4Addr::new(255, 0, 0, 0)),
            (Ipv4Addr::new(10, 1, 2, 4), Ipv4Addr::new(255, 255, 255, 0)),
        ];
        let t = targets(&own);
        assert_eq!(t.len(), 254);
        assert_eq!((t[0], t[253]), (Ipv4Addr::new(10, 1, 2, 1), Ipv4Addr::new(10, 1, 2, 3)));
    }

    #[test]
    fn named_printers_come_first() {
        assert_eq!(model("network socket://10.0.0.2 \"EPSON L3250 Series\" \"x\""), Some("EPSON L3250 Series"));
        assert_eq!(model("network socket://10.0.0.2 \"Unknown\""), None);
        let p = |n, model: &str, port| Printer { ip: Ipv4Addr::new(10, 0, 0, n), model: model.into(), port };
        let mut f = [p(1, "", 631), p(2, "", 9100), p(3, "EPSON", 515)];
        order(&mut f);
        assert_eq!(f.map(|p| p.ip.octets()[3]), [3, 2, 1]);
    }
}
