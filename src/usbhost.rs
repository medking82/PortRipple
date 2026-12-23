//! Prepares USB devices of this Linux computer for USB/IP: the kernel module,
//! a firewall rule, usbipd and `usbip bind`. usbipd listens on every address,
//! so it starts only after the rule that keeps other computers out.
use crate::usbip;
use std::{
    fs,
    io::{self, Write},
    net::{Ipv4Addr, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::Duration,
};
pub const PORT: u16 = 3240;
const DEVICES: &str = "/sys/bus/usb/devices";
const RULE: &str = "table inet portripple {}
delete table inet portripple
table inet portripple {
	chain input {
		type filter hook input priority -10; policy accept;
		iifname != \"lo\" tcp dport 3240 drop
	}
}
";
pub struct Device {
    pub bus: String,
    pub id: String,
    pub name: String,
    /// usbipd offers it. It does not work on this computer meanwhile.
    pub ready: bool,
}
fn err(text: String) -> io::Error {
    io::Error::other(text)
}
fn attr(bus: &str, name: &str) -> Option<String> {
    let text = fs::read_to_string(Path::new(DEVICES).join(bus).join(name)).ok()?;
    Some(text.trim().to_owned())
}
fn valid(bus: &str) -> io::Result<()> {
    let good = |b: u8| b.is_ascii_digit() || b == b'-' || b == b'.';
    if bus.is_empty() || bus.len() > 31 || !bus.bytes().all(good) || bus.starts_with(['-', '.']) {
        return Err(crate::invalid());
    }
    Ok(())
}
fn driver(bus: &str) -> Option<String> {
    let link = fs::read_link(Path::new(DEVICES).join(bus).join("driver")).ok()?;
    Some(link.file_name()?.to_str()?.to_owned())
}
/// Drives and hubs stay. A mounted drive that disappears loses data.
fn fixed(bus: &str) -> bool {
    classes(bus).iter().any(|c| c == "08" || c == "09")
}
/// The class of the device and of each interface.
fn classes(bus: &str) -> Vec<String> {
    let mut found: Vec<_> = attr(bus, "bDeviceClass").into_iter().collect();
    for entry in fs::read_dir(DEVICES).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.split_once(':').is_some_and(|(front, _)| front == bus) {
            found.extend(attr(&name, "bInterfaceClass"));
        }
    }
    found
}
pub fn list() -> io::Result<Vec<Device>> {
    let mut found = vec![];
    for entry in fs::read_dir(DEVICES)?.flatten() {
        let bus = entry.file_name().to_string_lossy().into_owned();
        // Interfaces have a colon, and hubs stay with this computer.
        if valid(&bus).is_err() || attr(&bus, "bDeviceClass").as_deref() == Some("09") {
            continue;
        }
        let (Some(vendor), Some(product)) = (attr(&bus, "idVendor"), attr(&bus, "idProduct"))
        else {
            continue;
        };
        let id = format!("{vendor}:{product}");
        let name = attr(&bus, "product").filter(|n| !n.is_empty());
        found.push(Device {
            name: crate::printable(&name.unwrap_or_else(|| format!("USB {id}"))),
            ready: driver(&bus).as_deref() == Some("usbip-host"),
            id,
            bus,
        });
    }
    found.sort_by(|a, b| a.bus.cmp(&b.bus));
    Ok(found)
}
fn run(program: &str, args: &[&str], input: &str) -> io::Result<()> {
    // Cron and SSH commands often have a short PATH.
    let path = std::env::var("PATH").unwrap_or_default();
    let mut child = Command::new(program)
        .args(args)
        .env("PATH", format!("{path}:/usr/sbin:/sbin:/usr/bin:/bin"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => err(match program {
                "nft" => "Install nftables. It keeps other computers away from usbipd.".into(),
                "usbip" | "usbipd" => "Install the USB/IP tools: linux-tools-usbip on Alpine, usbip or linux-tools on others.".into(),
                _ => format!("{program} is missing."),
            }),
            _ => e,
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let out = child.wait_with_output()?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    // Some tools print their whole help after the reason.
    let reason = text.trim().lines().next().unwrap_or_default();
    Err(err(format!("{program}: {}", crate::printable(reason))))
}
fn listening() -> bool {
    TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, PORT).into(), Duration::from_secs(1)).is_ok()
}
/// Whether a process waits on the port. It does not connect, because usbipd
/// writes every connection to the system log.
fn served() -> bool {
    let end = format!(":{PORT:04X}");
    ["/proc/net/tcp", "/proc/net/tcp6"].iter().any(|file| {
        let text = fs::read_to_string(file).unwrap_or_default();
        text.lines().any(|line| {
            let words: Vec<_> = line.split_whitespace().take(4).collect();
            matches!(words[..], [_, at, _, "0A"] if at.ends_with(&end))
        })
    })
}
/// Keeps other computers out. Replaces the rule in one step, without a gap.
fn protect() -> io::Result<()> {
    run("nft", &["-f", "-"], RULE)
}
fn start() -> io::Result<()> {
    run("modprobe", &["usbip-host"], "")?;
    protect()?;
    if !listening() {
        run("usbipd", &["-D"], "")?;
        let ready = (0..20).any(|_| {
            thread::sleep(Duration::from_millis(100));
            listening()
        });
        if !ready {
            return Err(err("usbipd does not answer on 127.0.0.1:3240.".into()));
        }
    }
    Ok(())
}
fn administrator() -> bool {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}
/// Runs `usb on|off BUS` with the rights it needs. The desktop asks the user.
fn elevated(way: &str, bus: &str) -> io::Result<()> {
    let window = ["WAYLAND_DISPLAY", "DISPLAY"];
    if !window.iter().any(|name| std::env::var_os(name).is_some()) {
        return Err(err("Run this as root. It changes USB drivers.".into()));
    }
    let program = crate::pair::program()?;
    let program = program.to_str().ok_or_else(crate::invalid)?;
    run("pkexec", &[program, "usb", way, bus], "")
}
/// Gives the device to usbipd.
pub fn on(bus: &str) -> io::Result<()> {
    valid(bus)?;
    if driver(bus).is_none() {
        return Err(err(format!("No USB device at {bus}.")));
    }
    // Folders have their own share.
    if fixed(bus) {
        return Err(err("Drives and hubs cannot be shared this way.".into()));
    }
    if !administrator() {
        return elevated("on", bus);
    }
    start()?;
    let _ = fs::remove_file(rest(bus));
    if driver(bus).as_deref() != Some("usbip-host") {
        run("usbip", &["bind", "-b", bus], "")?;
    }
    Ok(())
}
/// Tells `usb stay` that the user wants the device back until `usb on` or the
/// next start of the computer.
fn rest(bus: &str) -> PathBuf {
    PathBuf::from(format!("/run/portripple-off-{bus}"))
}
/// Prepares a device and shares it under a free name. An older share of the same
/// device gets a new fingerprint and keeps its pairings. Computers that were
/// paired for another device in this place do not get this one.
pub fn share(dir: &Path, device: &Device) -> io::Result<String> {
    let port = PORT.to_string();
    on(&device.bus)?;
    let (pin, renews) = usbip::renew(PORT, &device.bus)?;
    let same = |g: &crate::model::Row| {
        g.spec.len() >= 4
            && g.spec[0] == "usbip"
            && g.spec[1] == port
            && g.spec[2] == device.bus
            && renews(&g.spec[3])
    };
    let old = crate::model::grants(dir).unwrap_or_default();
    if let Some(grant) = old.into_iter().find(same)
        && let Some(name) = grant.grant
    {
        let file = crate::shares::path(dir, &name)?;
        let mut line = format!("usbip {port} {} {pin}", device.bus);
        // The permission to switch was given for the share and stays with it.
        if grant
            .spec
            .last()
            .is_some_and(|w| w == crate::shares::SWITCHING)
        {
            line = format!("{line} {}", crate::shares::SWITCHING);
        }
        line.push('\n');
        crate::pair::replace(&file, line.as_bytes())?;
        return Ok(name);
    }
    let name = crate::menu::free(dir, &format!("usb-{}", device.id.replace(':', "-")));
    crate::shares::add(dir, &name, &["usbip", &port, &device.bus])?;
    Ok(name)
}
/// Shares a device from the list of the desktop app.
#[cfg(feature = "desktop")]
pub fn share_row(dir: &Path, row: &crate::model::Row, as_input: bool) -> io::Result<String> {
    let gone = || err("USB device unavailable".into());
    let device = list()?
        .into_iter()
        .find(|d| Some(&d.bus) == row.bus.as_ref());
    let device = device.ok_or_else(gone)?;
    if !as_input {
        return share(dir, &device);
    }
    let (v, p) = device.id.split_once(':').ok_or_else(gone)?;
    let old = crate::model::grants(dir)?;
    let same = |g: &crate::model::Row| g.spec.len() >= 3 && g.spec[..3] == ["input", v, p];
    if let Some(name) = old.into_iter().find(same).and_then(|g| g.grant) {
        return Ok(name);
    }
    let name = crate::menu::free(dir, &format!("input-{v}-{p}"));
    crate::shares::add(dir, &name, &["input", v, p])?;
    Ok(name)
}
#[cfg(feature = "desktop")]
pub fn ready(bus: &str) -> bool {
    driver(bus).as_deref() == Some("usbip-host")
}
/// Gives the device of a share to usbipd again after it was plugged in, but not
/// another device in the same place.
#[cfg(feature = "desktop")]
pub fn resume(bus: &str, pin: &str) -> io::Result<()> {
    if usbip::old(pin) {
        return Err(err(usbip::OUTDATED.into()));
    }
    if fingerprint(bus).is_some_and(|f| f != pin) {
        return Err(err(usbip::OTHER.into()));
    }
    on(bus)
}
/// Gives the device back to this computer.
pub fn off(bus: &str) -> io::Result<()> {
    valid(bus)?;
    let bound = driver(bus).as_deref() == Some("usbip-host");
    if !administrator() {
        return if bound { elevated("off", bus) } else { Ok(()) };
    }
    fs::write(rest(bus), "")?;
    if bound {
        run("usbip", &["unbind", "-b", bus], "")?;
    }
    Ok(())
}
/// Call this after a share of the device was removed. Another share may still
/// need it.
pub fn release(dir: &Path, bus: &str) -> io::Result<()> {
    let model = attr(bus, "idVendor").zip(attr(bus, "idProduct"));
    let now = fingerprint(bus);
    // A share of another device that was here before does not count.
    let needs = |pin: &String| {
        if usbip::old(pin) {
            usbip::ids(pin) == model.as_ref().map(|(v, p)| (&v[..], &p[..]))
        } else {
            Some(pin) == now.as_ref()
        }
    };
    if grants(dir).0.iter().any(|g| g.0 == bus && needs(&g.1)) {
        return Ok(());
    }
    off(bus)
}
/// The fingerprint of a grant, from what the kernel knows about the device.
fn fingerprint(bus: &str) -> Option<String> {
    let speed = match attr(bus, "speed")?.as_str() {
        "1.5" => 1,
        "12" => 2,
        "480" => 3,
        "5000" => 5,
        "10000" => 6,
        _ => return None,
    };
    let hex = |name| attr(bus, name);
    let number = |name| hex(name)?.parse::<u8>().ok();
    Some(usbip::text(&[
        format!("{speed:08x}"),
        hex("idVendor")?,
        hex("idProduct")?,
        hex("bcdDevice")?,
        hex("bDeviceClass")?,
        hex("bDeviceSubClass")?,
        hex("bDeviceProtocol")?,
        format!("{:02x}", number("bNumConfigurations")?),
    ]))
}
/// The bus IDs and fingerprints of the USB/IP shares, and whether an input
/// device is shared.
fn grants(dir: &Path) -> (Vec<(String, String)>, bool) {
    let (mut found, mut input) = (vec![], false);
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_str().unwrap_or_default();
        if !name.starts_with("share-") || !name.ends_with(".conf") {
            continue;
        }
        let Ok(spec) = crate::shares::load(entry.path()) else {
            continue;
        };
        match spec.split_whitespace().collect::<Vec<_>>()[..] {
            ["usbip", "3240", bus, pin, ..] => found.push((bus.into(), pin.into())),
            ["input", ..] => input = true,
            _ => {}
        }
    }
    (found, input)
}
/// Keeps the shared devices ready, also after they were plugged in again. Only
/// the approved model at the approved place goes to usbipd.
pub fn stay(dir: &Path) -> io::Result<()> {
    if !administrator() {
        return Err(err("Run this as root. It changes USB drivers.".into()));
    }
    let _one = crate::lease(dir, "usb-stay")?;
    // Closing the terminal that started it must not end it.
    // SAFETY: setsid has no preconditions. It fails if this is already done.
    unsafe { libc::setsid() };
    let (mut input, mut last) = (false, String::new());
    loop {
        let (shared, reads) = grants(dir);
        if reads && !input {
            input = run("modprobe", &["evdev"], "").is_ok();
        }
        let mut result = Ok(());
        // A reload of nftables removes every rule, also ours. Without the rule
        // nobody gets a device.
        let ready: Vec<_> = list().unwrap_or_default();
        let ready: Vec<_> = ready.into_iter().filter(|d| d.ready).collect();
        let safe = if shared.is_empty() && ready.is_empty() {
            false
        } else {
            result = if served() { protect() } else { start() };
            result.is_ok()
        };
        // Also devices without a share, for example before the first one.
        for device in ready.iter().filter(|_| !safe) {
            let _ = run("usbip", &["unbind", "-b", &device.bus], "");
        }
        for (bus, pin) in &shared {
            if safe
                && driver(bus).is_some_and(|d| d != "usbip-host")
                && !rest(bus).exists()
                && !fixed(bus)
                && fingerprint(bus).as_ref() == Some(pin)
            {
                result = result.and(run("usbip", &["bind", "-b", bus], ""));
            }
        }
        // The same problem is one line, not one every two seconds.
        let text = result.err().map(|e| e.to_string()).unwrap_or_default();
        if text != last && !text.is_empty() {
            crate::eprint!("{text}");
        }
        last = text;
        thread::sleep(Duration::from_secs(2));
    }
}
/// Starts `usb stay` with Alpine Linux and saves what a diskless system needs.
/// Returns what the user still has to do.
pub fn keep(dir: &Path) -> io::Result<String> {
    if !Path::new("/etc/alpine-release").exists() {
        return Err(err("Only Alpine Linux is supported here yet.".into()));
    }
    if !administrator() {
        return Err(err("Run this as root.".into()));
    }
    let program = crate::pair::program()?;
    let (p, d) = (crate::pair::quoted(&program)?, crate::pair::quoted(dir)?);
    let script = PathBuf::from("/etc/local.d/portripple.start");
    fs::create_dir_all("/etc/local.d")?;
    let text = format!(
        "#!/bin/sh\n# PortRipple: shared USB devices\n{p} usb stay {d} >/dev/null 2>&1 &\n"
    );
    crate::pair::replace(&script, text.as_bytes())?;
    #[allow(clippy::permissions_set_readonly_false)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
    }
    run("rc-update", &["-q", "add", "local", "default"], "")?;
    // Works from now on, not only after a restart. A second one ends at once.
    run("sh", &[script.to_str().ok_or_else(crate::invalid)?], "")?;
    if !Path::new("/usr/sbin/lbu").exists() && !Path::new("/sbin/lbu").exists() {
        return Ok(String::new());
    }
    let text = |p: &Path| p.to_str().map(str::to_owned).ok_or_else(crate::invalid);
    let ssh = crate::pair::ssh_folder()?;
    run(
        "lbu",
        &["include", &text(&program)?, &text(dir)?, &text(&ssh)?],
        "",
    )?;
    // A system that runs from a disk needs no `lbu commit`, and one without
    // saved settings has no place for it yet.
    Ok(match run("lbu", &["commit"], "") {
        // Without a cache the USB/IP tools and nftables are gone at the next start.
        Ok(()) if !Path::new("/etc/apk/cache").exists() => {
            "Saved, but the packages are not. Run \"setup-apkcache\" and \"apk cache download\", then this again.".into()
        }
        Ok(()) => String::new(),
        Err(e) => format!(
            "Not saved yet. On a diskless system, set LBU_MEDIA in /etc/lbu/lbu.conf and run \"lbu commit\". ({e})"
        ),
    })
}
pub fn cli(args: &[&str]) -> io::Result<()> {
    match args {
        ["list"] => {
            for d in list()? {
                let state = if d.ready { "ready" } else { "-" };
                crate::print!("{} {} {state} {}", d.bus, d.id, d.name);
            }
            Ok(())
        }
        ["on", bus] => on(bus),
        ["off", bus] => off(bus),
        ["stay", dir] => stay(Path::new(dir)),
        ["keep"] => {
            let left = keep(&crate::profile::default_dir()?)?;
            if !left.is_empty() {
                crate::eprint!("{left}");
            }
            Ok(())
        }
        _ => Err(crate::invalid()),
    }
}
#[test]
fn bus_ids_are_not_paths() {
    for good in ["1-2", "3-1.4.2"] {
        assert!(valid(good).is_ok(), "{good}");
    }
    for bad in ["", "-1", "../1", "1-2:1.0", "usb1", "1-2/x", ".."] {
        assert!(valid(bad).is_err(), "{bad}");
    }
}
