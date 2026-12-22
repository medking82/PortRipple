//! USB/IP 1.1.1: select before listing, verify again before forwarding any URBs.
//! https://docs.kernel.org/usb/usbip_protocol.html
use crate::{backend, invalid, lease, relay};
use std::{
    io::{self, Read, Write},
    path::Path,
    time::Duration,
};
const LIST: [u8; 8] = [1, 17, 128, 5, 0, 0, 0, 0];
const IMPORT: [u8; 8] = [1, 17, 128, 3, 0, 0, 0, 0];
const SIZE: usize = 312;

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
fn fingerprint(d: &[u8]) -> String {
    d[288..SIZE].iter().map(|b| format!("{b:02x}")).collect()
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
    let d = found
        .next()
        .ok_or_else(|| io::Error::other("device unavailable"))?;
    if found.next().is_some() {
        return Err(invalid());
    }
    Ok(d)
}
pub fn pin(port: u16, bus: &str) -> io::Result<String> {
    Ok(fingerprint(&select(devices(port)?, bus)?))
}
fn matches(d: &[u8], bus: &str, pin: &str) -> bool {
    id(d).ok() == Some(bus) && fingerprint(d) == pin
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
pub fn serve(port: u16, bus: &str, pin: &str, dir: &Path) -> io::Result<()> {
    if self::pin(port, bus)? != pin {
        return Err(io::Error::other("USB device unavailable or changed"));
    }
    crate::eprint!("PortRipple/USBIP {bus}");
    let mut input = io::stdin();
    let mut out = io::stdout();
    match read(&mut input)? {
        LIST => out.write_all(&listing(devices(port)?, bus, pin)),
        IMPORT => {
            let requested = read(&mut input)?;
            import_id(requested, bus)?;
            let _hold = lease(dir, &format!("usb-{port}-{bus}"))?;
            if self::pin(port, bus)? != pin {
                return Err(io::Error::other("device changed, review share"));
            }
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
