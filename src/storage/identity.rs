//! What identifies a folder on Linux. Mount IDs and device numbers are recycled,
//! and inodes are volatile on FAT.
//! This identifies accidental swaps, not malicious firmware or cloned media.
use super::*;
use rustix::fs::{AtFlags, StatxFlags, statx};
use std::os::fd::AsRawFd;

/// What udev knows about a block device.
fn properties(device: u64) -> io::Result<String> {
    let (major, minor) = (libc::major(device), libc::minor(device));
    fs::read_to_string(format!("/run/udev/data/b{major}:{minor}"))
}
fn property<'a>(properties: &'a str, key: &str) -> Option<&'a str> {
    let mut found = properties.lines().filter_map(|line| line.strip_prefix(key));
    found.next().filter(|s| !s.is_empty())
}
fn fat(properties: &str) -> bool {
    matches!(
        property(properties, "E:ID_FS_TYPE="),
        Some("vfat" | "exfat")
    )
}
/// The seconds and nanoseconds, if the filesystem keeps them.
fn birth(dir: &Dir) -> Option<(i64, u32)> {
    let info = statx(dir, "", AtFlags::EMPTY_PATH, StatxFlags::BTIME).ok()?;
    let time = info.stx_btime;
    let known = info.stx_mask & StatxFlags::BTIME.bits() != 0 && time.tv_sec > 0;
    known.then_some((time.tv_sec, time.tv_nsec))
}
/// The place of a directory on its volume.
fn directory(inode: u64, birth: Option<(i64, u32)>, fat: bool) -> Option<String> {
    if fat && inode == 1 {
        return Some("volume-root".to_owned());
    }
    let (seconds, rest) = birth?;
    let inode = if fat { 0 } else { inode };
    Some(format!("{inode}:{seconds}:{rest}"))
}
/// What still identifies a folder after a restart, or None if the system does not
/// tell enough.
pub(super) fn lasting(dir: &Dir, root: &Root) -> Option<String> {
    // Without udev, or for a filesystem on several devices, there is none.
    let properties = properties(root.device).unwrap_or_default();
    describe(&properties, root.inode, birth(dir))
}
fn describe(properties: &str, inode: u64, birth: Option<(i64, u32)>) -> Option<String> {
    let fat = fat(properties);
    // Device mapper keeps only this form of the UUID in some states.
    let volume = property(properties, "E:ID_FS_UUID_ENC=");
    if fat && volume.is_none() {
        return None;
    }
    let birth = match birth {
        Some((seconds, rest)) if fat => Some((seconds % QUARTER.as_secs() as i64, rest)),
        birth => birth,
    };
    let directory = directory(inode, birth, fat)?;
    Some(format!("{directory} {}", volume.unwrap_or("-")))
}

fn fingerprint(properties: &str, mountpoint: &str, directory: &str) -> io::Result<String> {
    let value = |key: &str| property(properties, key).ok_or_else(invalid);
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
    let properties = properties(root.device)?;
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
    let directory = directory(root.inode, birth(dir), fat(&properties)).ok_or_else(invalid)?;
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
    // The numbers in the grant can be older than the last restart.
    let (now, _) = Root::open(root.path.clone())?;
    root.usb = capture(&dir, &now).ok();
    root.identify(&dir);
    if root.usb.is_none() && root.identity.is_none() {
        return Err(err("Cannot identify this volume and directory"));
    }
    crate::pair::replace(&file, encode(rw, &root)?.as_bytes())
}

#[test]
fn a_folder_is_known_again_after_a_restart() {
    let ext4 = "E:ID_FS_UUID=a-b\nE:ID_FS_UUID_ENC=a-b\nE:ID_FS_TYPE=ext4\n";
    let birth = Some((1_700_000_000, 5));
    let known = describe(ext4, 7, birth);
    assert!(known.is_some());
    for (properties, inode, birth) in [
        (&ext4.replace("a-b", "a-c")[..], 7, birth),
        (ext4, 8, birth),
        (ext4, 7, Some((1_700_000_000, 6))),
        (ext4, 7, None),
    ] {
        assert_ne!(describe(properties, inode, birth), known);
    }
    // Btrfs has no block device of its own, and Alpine has no udev.
    assert!(describe("", 7, birth).is_some());
    assert_eq!(describe("", 7, None), None);
}
#[test]
fn fat_has_no_lasting_numbers_and_keeps_local_time() {
    let fat = "E:ID_FS_UUID_ENC=12AB-34CD\nE:ID_FS_TYPE=vfat\n";
    let known = describe(fat, 40, Some((1_700_000_000, 5)));
    assert!(known.is_some());
    // Summer time began.
    assert_eq!(describe(fat, 41, Some((1_700_003_600, 5))), known);
    assert_ne!(describe(fat, 40, Some((1_700_000_002, 5))), known);
    let top = describe(fat, 1, None);
    assert!(top.is_some());
    assert_ne!(describe(&fat.replace("12AB", "56EF"), 1, None), top);
    assert_eq!(describe("E:ID_FS_TYPE=vfat\n", 1, None), None);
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
