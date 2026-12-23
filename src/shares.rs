//! Server-side policy. Only the local operator writes profiles. SSH client
//! input is binary device traffic and can never select a profile or backend.
use crate::{backend, fido, invalid, port, relay, state_dir, usbip};
use nusb::MaybeFuture;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub fn inventory() -> io::Result<()> {
    for d in nusb::list_devices().wait().map_err(io::Error::other)? {
        crate::print!(
            "USB {:04x}:{:04x} bus {:?} ports {:?} {:?}",
            d.vendor_id(),
            d.product_id(),
            d.bus_id(),
            d.port_chain(),
            crate::printable(d.product_string().unwrap_or(""))
        );
    }
    fido::devices()
}
pub(crate) fn check_name(name: &str) -> io::Result<()> {
    if name.is_empty()
        || name.len() > 48
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(invalid());
    }
    Ok(())
}
pub(crate) fn path(dir: &Path, name: &str) -> io::Result<PathBuf> {
    state_dir(dir)?;
    check_name(name)?;
    Ok(dir.join(format!("share-{name}.conf")))
}
fn hex(s: &str) -> io::Result<u16> {
    if s.len() != 4 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(invalid());
    }
    u16::from_str_radix(s, 16).map_err(|_| invalid())
}
fn prepare(dir: &Path, name: &str, args: &[&str], apply: bool) -> io::Result<String> {
    check_name(name)?;
    if dir.exists() && path(dir, name)?.try_exists()? {
        return Err(io::Error::other("Grant already exists"));
    }
    let spec = match args {
        ["ipp", p] => format!("ipp {}", port(p)?),
        ["fido", v, p] => {
            let (vid, pid) = (hex(v)?, hex(p)?);
            if apply {
                fido::check(vid, pid)?;
            } else if (vid, pid) == (0xf00d, 1) {
                return Err(invalid());
            }
            format!("fido {vid:04x} {pid:04x}")
        }
        ["usbip", p, bus] => {
            let p = port(p)?;
            if bus.len() >= 32
                || bus.is_empty()
                || !bus
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            {
                return Err(invalid());
            }
            if apply {
                format!("usbip {p} {bus} {}", usbip::pin(p, bus)?)
            } else {
                format!("usbip {p} {bus}")
            }
        }
        ["input", v, p] => {
            let (vid, pid) = (hex(v)?, hex(p)?);
            if apply {
                #[cfg(target_os = "linux")]
                crate::input::check(vid, pid)?;
                #[cfg(not(target_os = "linux"))]
                return Err(io::Error::other(
                    "Only Linux can share a keyboard and mouse as input yet.",
                ));
            }
            format!("input {vid:04x} {pid:04x}")
        }
        _ => return Err(invalid()),
    };
    Ok(spec)
}
pub fn preview(dir: &Path, name: &str, args: &[&str]) -> io::Result<String> {
    prepare(dir, name, args, false)
}
pub fn add(dir: &Path, name: &str, args: &[&str]) -> io::Result<()> {
    state_dir(dir)?;
    let spec = prepare(dir, name, args, true)?;
    let file = path(dir, name)?;
    // Never silently replace an existing grant. An incomplete file fails closed.
    let mut f = fs::File::create_new(file)?;
    writeln!(f, "{spec}")?;
    f.sync_all()
}
pub(crate) fn load(file: PathBuf) -> io::Result<String> {
    let text = fs::read_to_string(file)?;
    text.strip_suffix('\n')
        .map(str::to_owned)
        .ok_or_else(invalid)
}
/// The last word of a grant that lets paired computers take the device from
/// each other.
pub(crate) const SWITCHING: &str = "switching";
pub fn set_switching(dir: &Path, name: &str, on: bool) -> io::Result<()> {
    let file = path(dir, name)?;
    let spec = load(file.clone())?;
    let mut words: Vec<_> = spec.split_whitespace().collect();
    if words.last() == Some(&SWITCHING) {
        words.pop();
    }
    if !matches!(words[..], ["usbip", _, _, _] | ["input", _, _]) {
        return Err(io::Error::other(
            "Only a USB device or an input device can be switched.",
        ));
    }
    if on {
        words.push(SWITCHING);
    }
    crate::pair::replace(&file, format!("{}\n", words.join(" ")).as_bytes())
}
/// Whether the user allows switching now, also for connections that are open.
#[cfg(target_os = "linux")]
pub fn switching(dir: &Path, name: &str) -> bool {
    let spec = path(dir, name).and_then(load).unwrap_or_default();
    spec.split_whitespace().last() == Some(SWITCHING)
}
pub fn remove(dir: &Path, name: &str) -> io::Result<()> {
    // Read bytes: a damaged grant must still be removable.
    let content = fs::read(path(dir, name)?)?;
    let active = content.strip_prefix(b"paused ").unwrap_or(&content);
    let _lock = if active.starts_with(b"storage ") {
        Some(crate::storage::lock(dir, name)?)
    } else {
        None
    };
    fs::remove_file(path(dir, name)?)
}
pub fn list(dir: &Path) -> io::Result<()> {
    state_dir(dir)?;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let filename = entry.file_name();
        if let Some(name) = filename
            .to_str()
            .and_then(|s| s.strip_prefix("share-"))
            .and_then(|s| s.strip_suffix(".conf"))
        {
            let summary = match load(path(dir, name)?) {
                Ok(spec) => crate::storage::summary(&spec).unwrap_or_else(|| {
                    let words: Vec<_> = spec.split_whitespace().collect();
                    let note = match words[..] {
                        ["usbip", _, _, pin, ..] if usbip::old(pin) => {
                            " (old form, share it again)"
                        }
                        _ => "",
                    };
                    words[..words.len().min(3)].join(" ") + note
                }),
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(_) => "unreadable".into(),
            };
            crate::print!("{name} {}", crate::printable(&summary));
        }
    }
    Ok(())
}
pub fn serve(dir: &Path, name: &str) -> io::Result<()> {
    let spec = load(path(dir, name)?)?;
    let _session = crate::sessions::Session::start(dir, name)?;
    if spec.starts_with("storage ") {
        return crate::storage::serve(dir, name, &spec);
    }
    match spec.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["ipp", p] => {
            let s = backend(port(p)?)?;
            crate::eprint!("PortRipple/IPP");
            relay(s)
        }
        ["usbip", p, bus, pin] => usbip::serve(port(p)?, bus, pin, false, dir),
        ["usbip", p, bus, pin, SWITCHING] => usbip::serve(port(p)?, bus, pin, true, dir),
        ["fido", v, p] => fido::serve(hex(v)?, hex(p)?, dir),
        #[cfg(target_os = "linux")]
        ["input", v, p] | ["input", v, p, SWITCHING] => {
            crate::input::serve(hex(v)?, hex(p)?, dir, name)
        }
        _ => Err(invalid()),
    }
}
#[test]
fn explicit_grants() {
    let dir = std::env::temp_dir().join(format!("ys-policy-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for bad in ["", "../other", "x/y", "UPPER", "x.conf", "a b", "*"] {
        assert!(path(&dir, bad).is_err());
    }
    assert!(serve(&dir, "office").is_err());
    add(&dir, "office", &["ipp", "8631"]).unwrap();
    assert!(add(&dir, "office", &["ipp", "631"]).is_err());
    assert_eq!(load(path(&dir, "office").unwrap()).unwrap(), "ipp 8631");
    remove(&dir, "office").unwrap();
    assert!(serve(&dir, "office").is_err());
    fs::remove_dir(dir).unwrap();
}
