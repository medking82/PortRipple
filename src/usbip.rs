//! USB/IP 1.1.1: select before listing, verify again before forwarding any URBs.
//! https://docs.kernel.org/usb/usbip_protocol.html
use crate::{backend, invalid, lease, relay, shares::Device, take};
use std::{
    io::{self, Read, Write},
    path::Path,
    time::{Duration, Instant},
};
const LIST: [u8; 8] = [1, 17, 128, 5, 0, 0, 0, 0];
const IMPORT: [u8; 8] = [1, 17, 128, 3, 0, 0, 0, 0];
const SIZE: usize = 312;
/// Marks the current form of a fingerprint in a grant.
const NOW: &str = "v2-";
/// After it was plugged in again, a device belongs to its computer until the
/// next `usbip bind`.
pub const UNAVAILABLE: &str = "USB device unavailable. If it was plugged in again, run \"portripple usb on BUS_ID\" on the computer that shares.";
pub const OUTDATED: &str = "This USB share was made by an older version and no longer matches its device. On the computer that shares, remove it and share the device again under the same name. Pairings stay.";

pub const OTHER: &str = "USB device changed, review share";

fn read<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    r.read_exact(&mut bytes)?;
    Ok(bytes)
}
fn response(req: [u8; 8]) -> [u8; 8] {
    let mut head = req;
    head[2] = 0;
    head
}
fn id(d: &[u8]) -> io::Result<&str> {
    let b = &d[256..288];
    let end = b.iter().position(|&x| x == 0).ok_or_else(invalid)?;
    let name = std::str::from_utf8(&b[..end]).map_err(|_| invalid())?;
    if name.is_empty()
        || !name
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b".-_".contains(&x))
        || b[end..].iter().any(|&x| x != 0)
    {
        return Err(invalid());
    }
    Ok(name)
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
/// What stays the same when the device is used or plugged in again: speed,
/// vendor, product, release, class and number of configurations. The device
/// number, active configuration and number of interfaces do not.
fn fingerprint(d: &[u8]) -> String {
    text(&[hex(&d[296..309]), hex(&d[310..311])])
}
/// The fields of a fingerprint in the order of the protocol.
pub fn text(fields: &[String]) -> String {
    format!("{NOW}{}", fields.concat())
}
/// Grants made up to 0.4.4 hold everything from byte 288 on.
fn old_fingerprint(d: &[u8]) -> String {
    hex(&d[288..SIZE])
}
pub fn old(pin: &str) -> bool {
    !pin.starts_with(NOW)
}
/// An old grant whose device differs only in what changes with use.
fn outdated(d: &[u8], pin: &str) -> bool {
    let (now, len) = (old_fingerprint(d), 2 * (SIZE - 288));
    // The same bytes as in `fingerprint`, as places in the old text.
    pin.len() == len
        && pin.is_ascii()
        && pin != now
        && pin[16..42] == now[16..42]
        && pin[44..46] == now[44..46]
}
fn parse(r: &mut impl Read) -> io::Result<Vec<Vec<u8>>> {
    if read::<8>(r)? != response(LIST) {
        return Err(invalid());
    }
    let count = u32::from_be_bytes(read(r)?);
    if count > 1024 {
        return Err(invalid());
    }
    let mut ds = Vec::new();
    for _ in 0..count {
        let mut d = read::<SIZE>(r)?.to_vec();
        id(&d)?;
        d.resize(SIZE + usize::from(d[311]) * 4, 0);
        r.read_exact(&mut d[SIZE..])?;
        ds.push(d);
    }
    Ok(ds)
}
fn devices(port: u16) -> io::Result<Vec<Vec<u8>>> {
    let mut s = backend(port)?;
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.write_all(&LIST)?;
    parse(&mut s)
}
pub fn list(port: u16) -> io::Result<()> {
    for d in devices(port)? {
        crate::print!(
            "{} {:02x}{:02x}:{:02x}{:02x}",
            id(&d)?,
            d[300],
            d[301],
            d[302],
            d[303]
        );
    }
    Ok(())
}
fn select(ds: Vec<Vec<u8>>, bus: &str) -> io::Result<Vec<u8>> {
    let mut found = ds.into_iter().filter(|d| id(d).ok() == Some(bus));
    let d = found.next().ok_or_else(|| io::Error::other(UNAVAILABLE))?;
    if found.next().is_some() {
        return Err(invalid());
    }
    Ok(d)
}
/// The bus ID of the only device that a tunnel offers.
pub fn offered(port: u16) -> io::Result<String> {
    match &devices(port)?[..] {
        [d] => id(d).map(str::to_owned),
        _ => Err(io::Error::other(UNAVAILABLE)),
    }
}
pub fn pin(port: u16, bus: &str) -> io::Result<String> {
    Ok(fingerprint(&select(devices(port)?, bus)?))
}
/// The fingerprint of a device, and whether an existing one stands for the same
/// device.
#[cfg(target_os = "linux")]
pub fn renew(port: u16, bus: &str) -> io::Result<(String, impl Fn(&str) -> bool)> {
    let d = select(devices(port)?, bus)?;
    let bus = bus.to_owned();
    let pin = fingerprint(&d);
    Ok((pin, move |old: &str| {
        matches(&d, &bus, old) || outdated(&d, old)
    }))
}
/// The vendor and product in a fingerprint of either form.
pub fn ids(pin: &str) -> Option<(&str, &str)> {
    let at = pin.strip_prefix(NOW).map_or(24, |_| NOW.len() + 8);
    Some((pin.get(at..at + 4)?, pin.get(at + 4..at + 8)?))
}
fn matches(d: &[u8], bus: &str, pin: &str) -> bool {
    let found = if old(pin) {
        old_fingerprint(d)
    } else {
        fingerprint(d)
    };
    id(d).ok() == Some(bus) && found == pin
}
/// The device is there and is the one that was approved.
fn check(port: u16, bus: &str, pin: &str) -> io::Result<()> {
    let d = select(devices(port)?, bus)?;
    if matches(&d, bus, pin) {
        Ok(())
    } else if outdated(&d, pin) {
        Err(io::Error::other(OUTDATED))
    } else {
        Err(io::Error::other(OTHER))
    }
}
fn listing(ds: Vec<Vec<u8>>, bus: &str, pin: &str) -> Vec<u8> {
    let mut out = response(LIST).to_vec();
    if let Ok(d) = select(ds, bus)
        && matches(&d, bus, pin)
    {
        out.extend(1u32.to_be_bytes());
        out.extend(d)
    } else {
        out.extend(0u32.to_be_bytes())
    }
    out
}
fn import_id(request: [u8; 32], bus: &str) -> io::Result<()> {
    if bus.is_empty()
        || bus.len() >= 32
        || !request.starts_with(bus.as_bytes())
        || request[bus.len()..].iter().any(|&x| x != 0)
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "device not shared",
        ));
    }
    Ok(())
}
/// Waits until the device is back after its last user.
fn settle(port: u16, bus: &str, pin: &str) -> io::Result<()> {
    let start = Instant::now();
    loop {
        match check(port, bus, pin) {
            Err(_) if start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}
pub fn serve(
    port: u16,
    bus: &str,
    pin: &str,
    switching: bool,
    dir: &Path,
    line: Device,
) -> io::Result<()> {
    let device = format!("usb-{port}-{bus}");
    // usbipd does not list a device that is in use.
    let ready = check(port, bus, pin);
    let busy = ready.is_err()
        && matches!(lease(dir, &device), Err(e) if e.kind() == io::ErrorKind::WouldBlock);
    match ready {
        Ok(()) => crate::eprint!("PortRipple/USBIP {bus}"),
        Err(e) if !busy => return Err(e),
        // The scheduler goes on to the next computer at once.
        Err(_) => crate::eprint!("PortRipple/BUSY"),
    }
    let mut input = io::stdin();
    let mut out = io::stdout();
    match read(&mut input)? {
        request @ (take::ASK | take::TAKE) => {
            let allowed = switching || busy && take::own(dir, &device);
            if busy && !allowed {
                return Err(io::Error::other(take::NOT_ALLOWED));
            }
            // Without permission to switch, a free device is not reserved.
            if request == take::TAKE && allowed {
                let _hold = take::request(dir, &device)?;
                settle(port, bus, pin)?;
            }
            out.write_all(&take::YES)?;
            out.flush()
        }
        take::REGAIN => {
            let other = take::reserved(dir, &device)? || busy && !take::own(dir, &device);
            // The old connection of this computer still holds the device.
            if busy && !other {
                let _hold = take::request(dir, &device)?;
                settle(port, bus, pin)?;
            }
            out.write_all(if other { &take::NO } else { &take::YES })?;
            out.flush()
        }
        _ if busy => Err(io::Error::other(take::IN_USE)),
        LIST => out.write_all(&listing(devices(port)?, bus, pin)),
        IMPORT => {
            let requested = read(&mut input)?;
            import_id(requested, bus)?;
            let _hold = lease(dir, &device)?;
            take::admit(dir, &device)?;
            take::sign(dir, &device)?;
            check(port, bus, pin)?;
            let mut s = backend(port)?;
            s.set_read_timeout(Some(Duration::from_secs(5)))?;
            s.write_all(&IMPORT)?;
            s.write_all(&requested)?;
            let head = read::<8>(&mut s)?;
            if head != response(IMPORT) {
                return Err(io::Error::other("import refused"));
            }
            let d = read::<SIZE>(&mut s)?;
            if !matches(&d, bus, pin) {
                return Err(io::Error::other("device changed during import"));
            }
            s.set_read_timeout(None)?;
            line.open(&s)?;
            take::watch(dir, &device, line);
            out.write_all(&head)?;
            out.write_all(&d)?;
            out.flush()?;
            relay(s)
        }
        _ => Err(invalid()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Vec<u8> {
        let mut data = response(LIST).to_vec();
        data.extend(2u32.to_be_bytes());
        for bus in [b"1-1", b"1-2"] {
            let mut d = [0; SIZE + 4];
            d[256..259].copy_from_slice(bus);
            d[311] = 1;
            data.extend(d);
        }
        data
    }
    #[test]
    fn both_forms_of_a_fingerprint_name_the_model() {
        let mut d = [0; SIZE + 4];
        d[299] = 1;
        d[300..304].copy_from_slice(&[0x06, 0x27, 0x00, 0x01]);
        for pin in [fingerprint(&d), old_fingerprint(&d)] {
            assert_eq!(ids(&pin), Some(("0627", "0001")), "{pin}");
        }
        assert_eq!(ids("v2-12"), None);
    }
    #[test]
    fn only_selected_device_visible() {
        let ds = parse(&mut fixture().as_slice()).unwrap();
        let pin = fingerprint(&ds[1]);
        let reply = listing(ds, "1-2", &pin);
        let filtered = parse(&mut reply.as_slice()).unwrap();
        assert_eq!(filtered.len(), 1);
        assert_eq!(id(&filtered[0]).unwrap(), "1-2");
        let mut changed = filtered;
        changed[0][301] = 99;
        assert_eq!(listing(changed, "1-2", &pin).len(), 12);
    }
    /// A mouse as usbipd reports it right after `usbip bind`.
    fn mouse() -> Vec<u8> {
        let mut d = vec![0; SIZE];
        d[256..259].copy_from_slice(b"1-2");
        d[288..].copy_from_slice(&[
            0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1, 6, 0x27, 0, 1, 1, 0, 0, 0, 0, 0, 1, 0,
        ]);
        d
    }
    #[test]
    fn a_grant_survives_use_and_reconnecting() {
        let d = mouse();
        let pin = fingerprint(&d);
        assert_eq!(pin, "v2-0000000106270001010000000001");
        let mut again = d.clone();
        again[295] = 9; // device number
        (again[309], again[311]) = (1, 1); // configured by a client
        assert!(matches(&again, "1-2", &pin));
        assert!(!matches(&again, "1-3", &pin));
        // Speed, vendor, product, release, class, subclass, protocol, configurations.
        for i in [299, 300, 301, 302, 303, 304, 305, 306, 307, 308, 310] {
            let mut other = again.clone();
            other[i] ^= 1;
            assert!(!matches(&other, "1-2", &pin), "byte {i}");
        }
        again[258] = b'3';
        assert!(!matches(&again, "1-2", &pin));
    }
    #[test]
    fn old_grants_stay_strict() {
        let d = mouse();
        let pin = old_fingerprint(&d);
        assert!(matches(&d, "1-2", &pin));
        assert!(!outdated(&d, &pin));
        for i in [291, 295, 309, 311] {
            let mut again = d.clone();
            again[i] ^= 1;
            assert!(!matches(&again, "1-2", &pin), "byte {i}");
            assert!(outdated(&again, &pin), "byte {i}");
        }
        // Another device gets no advice to share it again.
        for i in [299, 301, 303, 305, 308, 310] {
            let mut other = d.clone();
            other[i] ^= 1;
            assert!(!matches(&other, "1-2", &pin), "byte {i}");
            assert!(!outdated(&other, &pin), "byte {i}");
        }
        for bad in ["", "v2-", "é"] {
            assert!(!matches(&d, "1-2", bad) && !outdated(&d, bad));
        }
    }
    #[test]
    fn reject_unlisted_and_ambiguous() {
        let mut b = [0; 32];
        b[..3].copy_from_slice(b"1-1");
        assert!(import_id(b, "1-2").is_err());
        assert!(import_id(b, "1-1").is_ok());
        b[31] = 1;
        assert!(import_id(b, "1-1").is_err());
        let mut wire = fixture();
        wire.pop();
        assert!(parse(&mut wire.as_slice()).is_err());
        let mut ds = parse(&mut fixture().as_slice()).unwrap();
        ds[0][258] = b'2';
        assert!(select(ds, "1-2").is_err());
    }
}
