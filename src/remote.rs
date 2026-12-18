// SSH stderr carries only the readiness notice. CTAPHID stays on stdin/stdout.
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    path::Path,
    process::{ExitStatus, Stdio},
};

pub fn publish(dir: &Path, host: &str, id: &str) -> io::Result<File> {
    crate::alias(host)?;
    let (v, p) = id.split_once(':').ok_or_else(crate::invalid)?;
    if [v, p]
        .iter()
        .any(|s| s.len() != 4 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err(crate::invalid());
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(dir.join(format!(".remote-{host}")))?;
    file.try_lock()?;
    file.set_len(0)?;
    file.write_all(id.as_bytes())?;
    Ok(file)
}

pub fn run(host: &str) -> io::Result<ExitStatus> {
    use std::io::{BufRead, BufReader};
    let mut child = crate::ssh(host)?.stderr(Stdio::piped()).spawn()?;
    let mut reader = BufReader::new(child.stderr.take().unwrap());
    let mut line = Vec::new();
    let mut guard = None;
    while let Ok(n) = reader.by_ref().take(4096).read_until(b'\n', &mut line) {
        if n == 0 {
            break;
        }
        if let Some(id) = std::str::from_utf8(&line)
            .ok()
            .and_then(|s| s.trim_end().strip_prefix("PortRipple/FIDO "))
        {
            if guard.is_none()
                && let Some(home) = std::env::var_os("HOME")
            {
                guard = publish(&crate::profile::resolve(Path::new(&home)), host, id).ok();
            }
        } else {
            let _ = io::stderr().write_all(&line);
        }
        line.clear();
    }
    let result = child.wait();
    drop(guard);
    result
}

#[cfg(any(feature = "desktop", test))]
pub fn keys(dir: &Path) -> Vec<(String, String, bool)> {
    let mut keys = vec![];
    for item in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = item.file_name();
        let Some(host) = name.to_str().and_then(|n| n.strip_prefix(".remote-")) else {
            continue;
        };
        if crate::alias(host).is_err() || !item.file_type().is_ok_and(|f| f.is_file()) {
            continue;
        }
        let Ok(file) = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(item.path())
        else {
            continue;
        };
        let connected = matches!(
            file.try_lock_shared(),
            Err(std::fs::TryLockError::WouldBlock)
        );
        if !connected {
            let _ = file.unlock();
        }
        let mut id = String::new();
        if file.take(10).read_to_string(&mut id).is_ok() && id.len() == 9 {
            keys.push((host.to_owned(), id, connected));
        }
    }
    keys.sort();
    keys
}

#[cfg(all(test, feature = "desktop"))]
#[test]
fn ready_until_relay_exits() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    assert!(publish(d, "../wrong", "1050:0406").is_err());
    assert!(publish(d, "server", "wrong").is_err());
    let guard = publish(d, "server", "1050:0406").unwrap();
    assert_eq!(keys(d), [("server".into(), "1050:0406".into(), true)]);
    drop(guard);
    assert!(!keys(d)[0].2);
}
