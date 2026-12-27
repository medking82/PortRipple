use std::{io, process::Command};

fn run(cmd: &mut Command) -> io::Result<()> {
    if cmd.output()?.status.success() {
        Ok(())
    } else {
        Err(io::Error::other("System WebDAV mount failed"))
    }
}
fn in_use() -> io::Error {
    io::Error::other("Volume is in use. Close its files and try again.")
}
#[cfg(target_os = "macos")]
pub fn attach(host: &str, url: &str, rw: bool) -> io::Result<std::path::PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    // AlreadyExists marks what a restart cannot fix; the worker stops on it.
    let taken = |msg| io::Error::new(io::ErrorKind::AlreadyExists, msg);
    let profile = crate::profile::default_dir()?;
    let parent = profile
        .parent()
        .ok_or_else(|| taken("No home folder"))?
        .join("PortRipple");
    let first = match std::fs::DirBuilder::new().mode(0o700).create(&parent) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    if parent.is_symlink() {
        return Err(taken("Unsafe mount folder"));
    }
    let label = crate::desktop::files::volume_label(&profile, host, rw);

    let path = parent.join(&label);
    // A failed mount or a reboot can leave an empty mount point behind.
    // Never reuse a symlink, a populated folder or an active volume.
    let stamp = profile.join(format!("volume-{host}.id"));
    // A worker that died leaves its volume mounted. Remove only our own dead
    // loopback volume, never by force: while a program still holds it, wait.
    let mut logged = false;
    while let Some(source) = mount_source(&path)? {
        if !abandoned(&source) {
            return Err(taken("Already mounted"));
        }
        if run(Command::new("/sbin/umount").arg(&path)).is_ok() {
            break;
        }
        if !logged {
            crate::eprint!("PortRipple {host}: the old volume is in use. Waiting for it to close");
            logged = true;
        }
        std::thread::sleep(std::time::Duration::from_secs(10));
    }
    if path.try_exists()? {
        use std::os::unix::fs::MetadataExt;
        if path.is_symlink()
            || path.metadata()?.dev() != parent.metadata()?.dev()
            || std::fs::read_to_string(&stamp).ok() != Some(path.metadata()?.ino().to_string())
        {
            return Err(taken("Already mounted or unsafe mount point"));
        }
        std::fs::remove_dir(&path).map_err(|_| taken("Mount point is not empty"))?;
    }
    std::fs::DirBuilder::new().mode(0o700).create(&path)?;
    {
        use std::os::unix::fs::MetadataExt;
        if stamp.is_symlink() {
            return Err(taken("Unsafe mount record"));
        }
        let mut id = tempfile::NamedTempFile::new_in(&profile)?;
        use std::io::Write;
        write!(id, "{}", path.metadata()?.ino())?;
        id.persist(stamp).map_err(|e| e.error)?;
    }
    let opts = if rw {
        "nodev,nosuid,noexec"
    } else {
        "nodev,nosuid,noexec,rdonly"
    };
    if let Err(e) = run(Command::new("/sbin/mount_webdav")
        .args(["-S", "-v", &label, "-o", opts, url])
        .arg(&path))
    {
        let _ = std::fs::remove_dir(&path);
        return Err(e);
    }
    if first {
        favorite(&parent);
    }
    Ok(path)
}
/// The folder that holds the PortRipple volumes, opened after a mount the
/// user asked for; automatic mounts at login stay silent.
#[cfg(target_os = "macos")]
pub fn reveal(volume: &std::path::Path) {
    if let Some(parent) = volume.parent() {
        let _ = run(Command::new("/usr/bin/open").arg(parent));
    }
}
/// The folder for files that could not be sent. It is beside the volumes.
#[cfg(target_os = "macos")]
pub fn unsent() -> io::Result<std::path::PathBuf> {
    let profile = crate::profile::default_dir()?;
    let parent = profile.parent().ok_or_else(crate::invalid)?;
    let name = crate::lang::UNSENT[crate::lang::Lang::load(&profile).0];
    Ok(parent.join("PortRipple").join(name))
}
/// The mounted volume of a share, from the mount table only.
#[cfg(target_os = "macos")]
pub fn find(profile: &std::path::Path, host: &str) -> io::Result<Option<std::path::PathBuf>> {
    let parent = profile
        .parent()
        .ok_or_else(crate::invalid)?
        .join("PortRipple");
    for rw in [false, true] {
        let path = parent.join(crate::desktop::files::volume_label(profile, host, rw));
        // A dead worker's volume is still listed until its successor removes it.
        if mount_source(&path)?.is_some_and(|source| !abandoned(&source)) {
            return Ok(Some(path));
        }
    }
    Ok(None)
}
#[cfg(target_os = "macos")]
pub fn unmount(path: &std::path::Path) -> io::Result<()> {
    run(Command::new("/sbin/umount").arg(path)).map_err(|_| in_use())?;
    // Only an empty folder goes; anything left inside stays for the user.
    let _ = std::fs::remove_dir(path);
    Ok(())
}
/// Unmounts a volume and waits until its worker ends, which first sends what
/// programs have left to it.
#[cfg(target_os = "macos")]
pub fn retire(path: &std::path::Path) -> io::Result<()> {
    let source = mount_source(path)?.unwrap_or_default();
    unmount(path)?;
    for _ in 0..80 {
        if abandoned(&source) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    Ok(())
}
#[cfg(target_os = "macos")]
fn mount_source(path: &std::path::Path) -> io::Result<Option<String>> {
    use std::{ffi::CStr, os::unix::ffi::OsStrExt};
    // Never stat a network volume to check liveness: this can trigger
    // privacy prompts and block on a disconnected server.
    for _ in 0..3 {
        // SAFETY: a null buffer requests the number of mounts.
        let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        let count = n as usize + 8;
        let bytes = (count * size_of::<libc::statfs>())
            .try_into()
            .map_err(|_| crate::invalid())?;
        let mut entries = Vec::<libc::statfs>::with_capacity(count);
        // SAFETY: bytes covers count writable records. Only inspect the
        // records reported as initialized, retry if the table grew.
        let read = unsafe { libc::getfsstat(entries.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
        if read < 0 {
            return Err(io::Error::last_os_error());
        }
        if read as usize >= count {
            continue;
        }
        unsafe {
            entries.set_len(read as usize);
        }
        return Ok(entries.iter().find_map(|entry| {
            // SAFETY: Darwin supplies NUL-terminated mount names.
            let name = unsafe { CStr::from_ptr(entry.f_mntonname.as_ptr()) };
            let from = unsafe { CStr::from_ptr(entry.f_mntfromname.as_ptr()) };
            (name.to_bytes() == path.as_os_str().as_bytes())
                .then(|| from.to_string_lossy().into_owned())
        }));
    }
    Err(io::Error::other("Mount table changed"))
}
#[cfg(target_os = "macos")]
fn in_mount_table(path: &std::path::Path) -> io::Result<bool> {
    mount_source(path).map(|s| s.is_some())
}
/// A loopback WebDAV volume whose worker no longer answers. Only such a
/// volume is ours to unmount; anything else at the mount point is left alone.
#[cfg(target_os = "macos")]
fn abandoned(source: &str) -> bool {
    source
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.split_once('/'))
        .and_then(|(port, _)| port.parse::<u16>().ok())
        .is_some_and(|port| {
            std::net::TcpStream::connect_timeout(
                &(std::net::Ipv4Addr::LOCALHOST, port).into(),
                std::time::Duration::from_secs(1),
            )
            .is_err_and(|e| e.kind() == io::ErrorKind::ConnectionRefused)
        })
}
#[cfg(target_os = "macos")]
pub fn mounted(path: &std::path::Path) -> bool {
    if in_mount_table(path).unwrap_or(true) {
        return true;
    }
    let _ = std::fs::remove_dir(path);
    false
}
#[cfg(all(test, target_os = "macos"))]
#[test]
fn mount_table_distinguishes_root_from_ordinary_directory() {
    assert!(in_mount_table(std::path::Path::new("/")).unwrap());
    assert!(!in_mount_table(tempfile::tempdir().unwrap().path()).unwrap());
}
#[cfg(target_os = "linux")]
pub fn attach(_: &str, url: &str, _: bool) -> io::Result<String> {
    let uri = url.replacen("http:", "dav:", 1);
    run(Command::new("gio").args(["mount", &uri]))?;
    Ok(uri)
}
#[cfg(target_os = "linux")]
pub fn reveal(uri: &str) {
    let _ = run(Command::new("gio").args(["open", uri]));
}
#[cfg(target_os = "linux")]
pub fn unmount(uri: &str) -> io::Result<()> {
    run(Command::new("gio").args(["mount", "-u", uri])).map_err(|_| in_use())
}
#[cfg(target_os = "linux")]
pub fn mounted(uri: &str) -> bool {
    // Only a completed listing without the volume means it is gone. A failed
    // query would otherwise end the worker under a volume still in use.
    match Command::new("gio").args(["mount", "-l"]).output() {
        Ok(out) if out.status.success() => {
            String::from_utf8_lossy(&out.stdout).contains(uri.trim_end_matches('/'))
        }
        _ => true,
    }
}
#[cfg(windows)]
pub fn attach(_: &str, url: &str, _: bool) -> io::Result<String> {
    use std::os::windows::process::CommandExt;
    let (port, path) = url
        .strip_prefix("http://127.0.0.1:")
        .and_then(|s| s.split_once('/'))
        .ok_or_else(crate::invalid)?;
    let unc = format!(
        r"\\127.0.0.1@{port}\DavWWWRoot\{}",
        path.trim_end_matches('/').replace('/', r"\")
    );
    for letter in ('D'..='Z').rev() {
        let drive = format!("{letter}:");
        if !std::path::Path::new(&format!("{drive}\\")).exists()
            && run(Command::new("net.exe").creation_flags(0x08000000).args([
                "use",
                &drive,
                &unc,
                "/persistent:no",
            ]))
            .is_ok()
        {
            return Ok(drive);
        }
    }
    Err(io::Error::other(
        "No available drive or Windows WebClient is disabled",
    ))
}
#[cfg(windows)]
pub fn reveal(drive: &str) {
    let mut explorer = Command::new("explorer.exe");
    super::detach(&mut explorer);
    let _ = explorer.arg(format!("{drive}\\")).spawn();
}
#[cfg(windows)]
pub fn unmount(drive: &str) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    // Without an answer to its question, net keeps a drive with open files.
    run(Command::new("net.exe")
        .creation_flags(0x08000000)
        .stdin(std::process::Stdio::null())
        .args(["use", drive, "/delete"]))
    .map_err(|_| in_use())
}
#[cfg(windows)]
pub fn mounted(drive: &str) -> bool {
    use std::os::windows::process::CommandExt;
    Command::new("net.exe")
        .creation_flags(0x08000000)
        .args(["use", drive])
        .output()
        .map_or(true, |out| out.status.success())
}

#[cfg(target_os = "macos")]
fn favorite(path: &std::path::Path) {
    // Finder can group all WebDAV volumes under 127.0.0.1. Add one user-visible
    // folder on first use only. A missing legacy sidebar service is non-fatal.
    use std::{ffi::c_void, ptr::null};
    type Ref = *const c_void;
    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        static kLSSharedFileListFavoriteItems: Ref;
        static kLSSharedFileListItemLast: Ref;
        fn LSSharedFileListCreate(a: Ref, t: Ref, o: Ref) -> Ref;
        fn LSSharedFileListInsertItemURL(
            l: Ref,
            after: Ref,
            name: Ref,
            icon: Ref,
            url: Ref,
            set: Ref,
            clear: Ref,
        ) -> Ref;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(a: Ref, p: *const u8, n: isize, dir: u8) -> Ref;
        fn CFRelease(obj: Ref);
    }
    let bytes = path.as_os_str().as_encoded_bytes();
    // SAFETY: CF copies the borrowed path; each successful Create/Insert
    // returns a retained object which is released exactly once.
    unsafe {
        let url = CFURLCreateFromFileSystemRepresentation(
            null(),
            bytes.as_ptr(),
            bytes.len() as isize,
            1,
        );
        if url.is_null() {
            return;
        }
        let list = LSSharedFileListCreate(null(), kLSSharedFileListFavoriteItems, null());
        if !list.is_null() {
            let item = LSSharedFileListInsertItemURL(
                list,
                kLSSharedFileListItemLast,
                null(),
                null(),
                url,
                null(),
                null(),
            );
            if !item.is_null() {
                CFRelease(item);
            }
            CFRelease(list);
        }
        CFRelease(url);
    }
}
#[cfg(all(test, target_os = "macos"))]
#[test]
fn only_dead_loopback_volumes_are_abandoned() {
    let live = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = live.local_addr().unwrap().port();
    let dead = {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        l.local_addr().unwrap().port()
    };
    assert!(!abandoned(&format!("http://127.0.0.1:{port}/x/share/")));
    assert!(abandoned(&format!("http://127.0.0.1:{dead}/x/share/")));
    assert!(!abandoned("http://10.0.0.168:80/share/"));
    assert!(!abandoned("/dev/disk4s1"));
}
