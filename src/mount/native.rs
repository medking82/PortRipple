use std::{io, process::Command};

fn run(cmd: &mut Command) -> io::Result<()> {
    if cmd.output()?.status.success() {
        Ok(())
    } else {
        Err(io::Error::other("System WebDAV mount failed"))
    }
}
#[cfg(target_os = "macos")]
pub fn attach(host: &str, url: &str, rw: bool) -> io::Result<std::path::PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let profile = crate::profile::default_dir()?;
    let parent = profile
        .parent()
        .ok_or_else(crate::invalid)?
        .join("PortRipple");
    let first = match std::fs::DirBuilder::new().mode(0o700).create(&parent) {
        Ok(()) => true,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    if parent.is_symlink() {
        return Err(crate::invalid());
    }
    let label = crate::desktop::files::volume_label(&profile, host, rw);

    let path = parent.join(&label);
    // A failed mount or a reboot can leave an empty mount point behind.
    // Never reuse a symlink, a populated folder or an active volume.
    let stamp = profile.join(format!("volume-{host}.id"));
    if path.try_exists()? {
        use std::os::unix::fs::MetadataExt;
        if path.is_symlink()
            || path.metadata()?.dev() != parent.metadata()?.dev()
            || std::fs::read_to_string(&stamp).ok() != Some(path.metadata()?.ino().to_string())
        {
            return Err(io::Error::other("Already mounted or unsafe mount point"));
        }
        std::fs::remove_dir(&path)?;
    }
    std::fs::DirBuilder::new().mode(0o700).create(&path)?;
    {
        use std::os::unix::fs::MetadataExt;
        if stamp.is_symlink() {
            return Err(crate::invalid());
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
    let _ = run(Command::new("/usr/bin/open").arg(&path));
    Ok(path)
}
#[cfg(target_os = "macos")]
pub fn mounted(path: &std::path::Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    if let (Ok(a), Some(b)) = (
        path.metadata(),
        path.parent().and_then(|p| p.metadata().ok()),
    ) && a.dev() == b.dev()
    {
        let _ = std::fs::remove_dir(path);
        return false;
    }
    path.exists()
}
#[cfg(target_os = "linux")]
pub fn attach(_: &str, url: &str, _: bool) -> io::Result<String> {
    let uri = url.replacen("http:", "dav:", 1);
    run(Command::new("gio").args(["mount", &uri]))?;
    let _ = run(Command::new("gio").args(["open", &uri]));
    Ok(uri)
}
#[cfg(target_os = "linux")]
pub fn mounted(uri: &str) -> bool {
    Command::new("gio")
        .args(["mount", "-l"])
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).contains(uri.trim_end_matches('/')))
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
            let _ = Command::new("explorer.exe")
                .arg(format!("{drive}\\"))
                .spawn();
            return Ok(drive);
        }
    }
    Err(io::Error::other(
        "No available drive or Windows WebClient is disabled",
    ))
}
#[cfg(windows)]
pub fn mounted(drive: &str) -> bool {
    use std::os::windows::process::CommandExt;
    run(Command::new("net.exe")
        .creation_flags(0x08000000)
        .args(["use", drive]))
    .is_ok()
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
