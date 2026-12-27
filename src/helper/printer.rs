//! Root requests for printers: install CUPS, find the printer and set it up.

use super::run_args;
use crate::settings::tr;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Installed only when somebody sets up a printer, so that other systems stay small.
const PACKAGES: [&str; 5] = ["cups", "cups-client", "cups-filters", "cups-openrc", "epson-inkjet-printer-escpr"];
const PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// True when everything that printing needs is there.
pub fn installed() -> bool {
    ["/usr/sbin/cupsd", "/etc/init.d/cupsd", "/usr/lib/cups/filter/pdftopdf", "/usr/lib/cups/filter/epson-escpr-wrapper"]
        .iter()
        .all(|p| Path::new(p).exists())
}

/// A queue name that is safe to give to the CUPS tools.
pub fn queue_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('-')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
}

#[derive(Default, PartialEq, Debug)]
struct Found {
    uri: String,
    model: String,
}

fn uri_ok(s: &str) -> bool {
    ["usb://", "socket://", "lpd://", "ipp://", "ipps://"].iter().any(|p| s.starts_with(p))
        && !s.chars().any(|c| c.is_whitespace() || c.is_control())
}

fn known_model(s: &str) -> bool {
    !s.is_empty() && !s.eq_ignore_ascii_case("unknown")
}

/// Printers in the output of `lpinfo -l -v`.
fn parse_lpinfo(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    for l in text.lines() {
        if let Some(uri) = l.strip_prefix("Device: uri = ") {
            out.push(Found { uri: uri.trim().into(), model: String::new() });
        } else if let (Some(last), Some(m)) = (out.last_mut(), l.trim().strip_prefix("make-and-model = ")) {
            last.model = m.trim().into();
        }
    }
    out.retain(|f| uri_ok(&f.uri) && known_model(&f.model));
    out
}

/// The line that the CUPS snmp backend prints for one address: `network URI "model" ...`.
fn parse_snmp(text: &str) -> Option<Found> {
    text.lines().find_map(|l| {
        let mut w = l.splitn(3, ' ');
        let (class, uri, rest) = (w.next()?, w.next()?, w.next()?);
        let model = rest.strip_prefix('"')?.split('"').next()?;
        (class == "network" && uri_ok(uri) && known_model(model)).then(|| Found { uri: uri.into(), model: model.into() })
    })
}

fn plain(s: &str) -> String {
    s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect()
}

/// The Epson driver for a model such as "EPSON L3250 Series", from the output of `lpinfo -m`.
fn epson_driver<'a>(drivers: &'a str, model: &str) -> Option<&'a str> {
    let want = plain(model);
    let want = want.strip_prefix("epson").unwrap_or(&want).trim_end_matches("series");
    drivers.lines().filter_map(|l| l.split_whitespace().next()).find(|d| {
        let file = d.rsplit('/').next().unwrap_or_default();
        file.strip_prefix("Epson-")
            .and_then(|f| f.strip_suffix("-epson-escpr-en.ppd"))
            .is_some_and(|m| plain(m).trim_end_matches("series") == want)
    })
}

fn queue_name(model: &str) -> String {
    let name: String = model.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).take(60).collect();
    let name = name.trim_matches('_');
    if name.is_empty() { "Printer".into() } else { name.into() }
}

/// Standard output of a tool, or nothing when it fails.
fn output(cmd: &str, args: &[&str]) -> String {
    let out = Command::new(cmd).args(args).env("PATH", PATH).stdin(Stdio::null()).stderr(Stdio::null()).output();
    out.ok().map_or_else(String::new, |o| String::from_utf8_lossy(&o.stdout).into_owned())
}

fn open_port(ip: Ipv4Addr, port: u16) -> bool {
    TcpStream::connect_timeout(&SocketAddr::from((ip, port)), Duration::from_secs(3)).is_ok()
}

/// The host of a network URI, when it is an IPv4 address.
fn host(uri: &str) -> Option<Ipv4Addr> {
    let rest = uri.split_once("://")?.1;
    rest.split(['/', ':', '?']).next()?.parse().ok()
}

fn find(address: Option<Ipv4Addr>) -> Result<Found, String> {
    if let Some(ip) = address {
        if let Some(f) = parse_snmp(&output("/usr/lib/cups/backend/snmp", &[&ip.to_string()])) {
            return Ok(f);
        }
        // No answer to SNMP: a printer that speaks IPP needs no model name and no driver.
        if open_port(ip, 631) {
            return Ok(Found { uri: format!("ipp://{ip}/ipp/print"), model: String::new() });
        }
        return Err(format!(
            "{} {ip}.\n{}",
            tr("Tidak ada printer yang menjawab di", "No printer answers at"),
            tr("Periksa alamatnya dan pastikan printer menyala.", "Check the address and that the printer is on.")
        ));
    }
    // A cable is checked first; the network search takes longer.
    for scheme in ["usb", "snmp"] {
        let text = output("lpinfo", &["--timeout", "10", "--include-schemes", scheme, "-l", "-v"]);
        if let Some(f) = parse_lpinfo(&text).into_iter().next() {
            return Ok(f);
        }
    }
    // Not every printer answers a broadcast; ask each address when there is only one printer.
    let near = crate::scan::search();
    if let [only] = &near[..] {
        return find(Some(only.ip));
    }
    Err(tr(
        "Printer tidak ditemukan. Nyalakan printernya, pastikan satu jaringan (atau colok USB), lalu coba lagi. Bisa juga isi alamat IP printer.",
        "No printer was found. Turn it on, make sure it is on the same network (or plug in USB) and try again, or enter its IP address.",
    )
    .into())
}

fn install() -> Result<(), String> {
    if !installed() {
        let mut args = vec!["add", "-U"];
        args.extend(PACKAGES);
        run_args("apk", &args)?;
    }
    // CUPS does not start without this group. Only the first installation of the package creates
    // it, so a damaged /etc/group stays broken. The call fails when the group is already there.
    let made = run_args("addgroup", &["-S", "lpadmin"]);
    let groups = std::fs::read_to_string("/etc/group").unwrap_or_default();
    if !groups.lines().any(|l| l.starts_with("lpadmin:")) {
        made?;
    }
    // CUPS lets members of this group, root included, change printers.
    let _ = run_args("addgroup", &["root", "lpadmin"]);
    run_args("rc-update", &["add", "cupsd", "default"])?;
    run_args("rc-service", &["cupsd", "start"])?;
    for _ in 0..60 {
        if output("lpstat", &["-r"]).contains("is running") {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(tr("Layanan cetak (CUPS) tidak mau menyala.", "The print service (CUPS) does not start.").into())
}

fn setup(address: Option<Ipv4Addr>) -> Result<(), String> {
    install()?;
    let mut f = find(address)?;
    let drivers = output("lpinfo", &["-m"]);
    let epson = plain(&f.model).starts_with("epson");
    let driver = epson.then(|| epson_driver(&drivers, &f.model)).flatten();
    let driver = match driver {
        Some(d) => {
            // ESC/P-R data goes to the raw port; the search may offer IPP, which can refuse it.
            if let Some(ip) = host(&f.uri).filter(|&ip| open_port(ip, 9100)) {
                f.uri = format!("socket://{ip}:9100");
            }
            d.to_string()
        }
        None => match host(&f.uri).filter(|&ip| open_port(ip, 631)) {
            Some(ip) => {
                f.uri = format!("ipp://{ip}/ipp/print");
                "everywhere".into()
            }
            None => {
                return Err(format!(
                    "{}: {}",
                    tr("Belum ada driver untuk printer ini", "There is no driver for this printer yet"),
                    if f.model.is_empty() { &f.uri } else { &f.model }
                ))
            }
        },
    };
    let name = queue_name(&f.model);
    let about = if f.model.is_empty() { &name } else { &f.model };
    run_args("lpadmin", &["-p", &name, "-E", "-v", &f.uri, "-m", &driver, "-D", about, "-o", "PageSize=A4"])?;
    run_args("lpadmin", &["-d", &name])
}

pub fn dispatch(a: &[&str]) -> Option<Result<(), String>> {
    Some(match a {
        ["printer", "setup", "-"] => setup(None),
        ["printer", "setup", ip] => ip.parse().map_err(|_| "bad IP address".to_string()).and_then(|ip| setup(Some(ip))),
        ["printer", "default", name] if queue_ok(name) => run_args("lpadmin", &["-d", name]),
        ["printer", "remove", name] if queue_ok(name) => run_args("lpadmin", &["-x", name]),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRIVERS: &str = "\
lsb/usr/epson-inkjet-printer-escpr/Epson-L3150_Series-epson-escpr-en.ppd EPSON L3150 Series , Epson Inkjet Printer Driver
lsb/usr/epson-inkjet-printer-escpr/Epson-L3250_Series-epson-escpr-en.ppd EPSON L3250 Series , Epson Inkjet Printer Driver
everywhere IPP Everywhere
";

    #[test]
    fn printers_are_read() {
        let t = "Device: uri = socket\n        class = network\n        make-and-model = Unknown\n\
                 Device: uri = usb://EPSON/L3250%20Series?serial=1\n        class = direct\n        info = EPSON\n        make-and-model = EPSON L3250 Series\n";
        let f = parse_lpinfo(t);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].model, "EPSON L3250 Series");
        let s = "network socket://192.168.1.5 \"EPSON L3250 Series\" \"EPSON L3250 Series\" \"MFG:EPSON;\" \"\"\n";
        assert_eq!(parse_snmp(s).unwrap().uri, "socket://192.168.1.5");
        assert_eq!(parse_snmp("network file:///etc/x \"A\"\n"), None);
    }

    #[test]
    fn the_epson_driver_matches_the_model() {
        let d = epson_driver(DRIVERS, "EPSON L3250 Series").unwrap();
        assert!(d.ends_with("Epson-L3250_Series-epson-escpr-en.ppd"));
        assert_eq!(epson_driver(DRIVERS, "EPSON L325"), None);
    }

    #[test]
    fn names_and_addresses_are_checked() {
        assert_eq!(queue_name("EPSON L3250 Series"), "EPSON_L3250_Series");
        assert_eq!(queue_name("--"), "Printer");
        assert!(queue_ok("EPSON_L3250") && !queue_ok("-x") && !queue_ok("a b") && !queue_ok(""));
        assert_eq!(host("lpd://10.0.0.2:515/PASSTHRU"), Some(Ipv4Addr::new(10, 0, 0, 2)));
        assert_eq!(host("usb://EPSON/L3250"), None);
        assert!(dispatch(&["printer", "remove", "-a"]).is_none());
    }
}
