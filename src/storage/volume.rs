//! What identifies a folder on macOS. The next drive with the same name gets the
//! same path, device number and top folder number.
use super::*;
use std::{ffi::CStr, mem::zeroed, os::unix::ffi::OsStrExt};

/// The UUID of a volume, and whether it never uses the number of a file again. The
/// system promises an answer only for the place where the volume is mounted.
fn volume(top: &CStr) -> Option<(u128, bool)> {
    #[repr(C)]
    struct Answer {
        len: u32,
        abilities: libc::vol_capabilities_attr_t,
        uuid: [u8; 16],
    }
    // SAFETY: zero is a valid value for all fields of both.
    let (mut ask, mut answer): (libc::attrlist, Answer) = unsafe { zeroed() };
    ask.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
    ask.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_CAPABILITIES | libc::ATTR_VOL_UUID;
    let size = size_of::<Answer>();
    // SAFETY: the path ends with a zero, and the system writes at most `size` bytes.
    let failed = unsafe {
        let (ask, answer) = ((&raw mut ask).cast(), (&raw mut answer).cast());
        libc::getattrlist(top.as_ptr(), ask, answer, size, 0) != 0
    };
    let uuid = u128::from_be_bytes(answer.uuid);
    if failed || answer.len as usize != size || uuid == 0 {
        return None;
    }
    let format = answer.abilities.capabilities[0] & answer.abilities.valid[0];
    Some((uuid, format & libc::VOL_CAP_FMT_PATH_FROM_ID != 0))
}
/// What still identifies a folder after a restart, or None if the system does not
/// tell enough.
pub(super) fn lasting(dir: &Dir, root: &Root) -> Option<String> {
    let system = rustix::fs::fstatfs(dir).ok()?;
    // SAFETY: the system ends the path with a zero.
    let top = unsafe { CStr::from_ptr(system.f_mntonname.as_ptr()) };
    let (uuid, unique) = volume(top)?;
    let folder = format!("{uuid:032x} {}", root.inode);
    // The number says enough if the volume never uses it again. A program that sets
    // an older time of change moves the birth time there. The top folder of a FAT
    // volume has none.
    if unique || root.path.as_os_str().as_bytes() == top.to_bytes() {
        return Some(folder);
    }
    let birth = nanos(dir.dir_metadata().ok()?.created().ok()?).filter(|time| *time > 0)?;
    Some(format!("{folder} {}", birth % QUARTER.as_nanos() as u64))
}
