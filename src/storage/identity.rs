//! Removable USB grants do not rely on recycled mount IDs or volatile FAT inodes.
//! This identifies accidental swaps, not malicious firmware or cloned media.
use super::*;
use rustix::fs::{AtFlags, StatxFlags, statx};
use std::os::fd::AsRawFd;

fn fingerprint(properties: &str, mountpoint: &str, directory: &str) -> io::Result<String> {
    let value = |key: &str| {
        properties
            .lines()
            .find_map(|line| line.strip_prefix(key))
            .filter(|s| !s.is_empty())
            .ok_or_else(invalid)
    };
    let serial = value("E:ID_SERIAL_SHORT=")?;
    if value("E:ID_BUS=")? != "usb" || serial.len() < 4 || serial.bytes().all(|c| c == b'0') {
        return Err(invalid());
    }
    let values = [
        "portripple-usb-v1",
        serial,
        value("E:ID_VENDOR_ID=")?,
        value("E:ID_MODEL_ID=")?,
        value("E:ID_FS_UUID=")?,
        value("E:ID_FS_TYPE=")?,
        value("E:ID_PART_ENTRY_NUMBER=")?,
        mountpoint,
        directory,
    ];
    Ok(format!("{:x}", Sha256::digest(values.join("\0"))))
}

pub(super) fn capture(dir: &Dir, root: &Root) -> io::Result<String> {
    let fd = dir.as_raw_fd();
    if fs::read_link(format!("/proc/self/fd/{fd}"))? != root.path {
        return Err(invalid());
    }
    let dev = format!("{}:{}", libc::major(root.device), libc::minor(root.device));
    let properties = fs::read_to_string(format!("/run/udev/data/b{dev}"))?;
    let id = root.mount.rsplit_once('-').ok_or_else(invalid)?.1;
    let mounts = fs::read_to_string("/proc/self/mountinfo")?;
    let point = mounts
        .lines()
        .find_map(|line| {
            let mut f = line.split_ascii_whitespace();
            (f.next()? == id && f.nth(1)? == dev && f.next()? == "/")
                .then(|| f.next())
                .flatten()
        })
        .ok_or_else(invalid)?;
    let info = statx(dir, "", AtFlags::EMPTY_PATH, StatxFlags::BTIME)?;
    let time = info.stx_btime;
    let fat = properties
        .lines()
        .any(|s| matches!(s, "E:ID_FS_TYPE=vfat" | "E:ID_FS_TYPE=exfat"));
    let directory = if fat && root.inode == 1 {
        "volume-root".to_owned()
    } else {
        if info.stx_mask & StatxFlags::BTIME.bits() == 0 || time.tv_sec <= 0 {
            return Err(invalid());
        }
        let ino = if fat { 0 } else { root.inode };
        format!("{ino}:{}:{}", time.tv_sec, time.tv_nsec)
    };
    fingerprint(&properties, point, &directory)
}

pub(super) fn remember(base: &Path, name: &str) -> io::Result<()> {
    let file = crate::shares::path(base, name)?;
    let _lock = lock(base, name)?;
    let (rw, mut root) = decode(&crate::shares::load(file.clone())?)?;
    let dir = root.verify()?;
    if root.usb.is_some() {
        return Ok(());
    }
    root.usb = Some(
        capture(&dir, &root).map_err(|_| err("Cannot identify this USB volume and directory"))?,
    );
    let mut next = tempfile::NamedTempFile::new_in(base)?;
    writeln!(
        next,
        "storage {} {}",
        if rw { "rw" } else { "ro" },
        serde_json::to_string(&root)?
    )?;
    next.as_file().sync_all()?;
    next.persist(file)?;
    Ok(())
}

#[test]
fn usb_identity_rejects_swaps() {
    let data = "E:ID_BUS=usb\nE:ID_SERIAL_SHORT=abcd\nE:ID_VENDOR_ID=1234\nE:ID_MODEL_ID=0203\nE:ID_FS_UUID=9876\nE:ID_FS_TYPE=vfat\nE:ID_PART_ENTRY_NUMBER=1";
    let id = fingerprint(data, "/usb", "123").unwrap();
    for (from, to) in [
        ("abcd", "other"),
        ("9876", "9988"),
        ("NUMBER=1", "NUMBER=2"),
        ("1234", "4321"),
    ] {
        assert_ne!(
            id,
            fingerprint(&data.replace(from, to), "/usb", "123").unwrap()
        );
    }
    assert_ne!(id, fingerprint(data, "/usb", "124").unwrap());
    assert_ne!(id, fingerprint(data, "/other", "123").unwrap());
    assert!(fingerprint(&data.replace("abcd", "0000"), "/usb", "123").is_err());
}
