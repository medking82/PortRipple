// SSH stderr carries only the readiness notice. CTAPHID stays on stdin/stdout.
use crate::messages::{Messages, show};
use std::os::unix::fs::OpenOptionsExt;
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
    crate::private_dir(dir)?;
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .custom_flags(libc::O_NOFOLLOW)
        .mode(0o600)
        .open(dir.join(format!(".remote-{host}")))?;
    // A console reading the state holds a shared lock for a moment. Losing to
    // it would show this key as disconnected for the whole session.
    let mut tries = 0;
    while let Err(e) = file.try_lock() {
        tries += 1;
        if tries > 20 {
            return Err(e.into());
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    file.set_len(0)?;
    file.write_all(id.as_bytes())?;
    Ok(file)
}

pub fn run(host: &str) -> io::Result<ExitStatus> {
    let mut child = crate::ssh(host)?.stderr(Stdio::piped()).spawn()?;
    let (alias, mut guard) = (host.to_owned(), None);
    let messages = Messages::read(child.stderr.take().unwrap(), move |line| {
        match line.strip_prefix("PortRipple/FIDO ") {
            Some(id) if guard.is_none() => {
                if let Some(home) = std::env::var_os("HOME") {
                    guard = publish(&crate::profile::resolve(Path::new(&home)), &alias, id).ok();
                }
            }
            _ => show(line),
        }
    });
    let status = child.wait();
    messages.finish();
    status
}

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
fn publishing_waits_for_a_reader() {
    let dir = tempfile::tempdir().unwrap();
    drop(publish(dir.path(), "server", "1050:0406").unwrap());
    let reader = File::open(dir.path().join(".remote-server")).unwrap();
    reader.lock_shared().unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(80));
            reader.unlock().unwrap();
        });
        assert!(publish(dir.path(), "server", "1050:0406").is_ok());
    });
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
    // Another test may be starting a process, which holds a copy of the lock
    // until its program runs.
    let released = (0..100).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(10));
        !keys(d)[0].2
    });
    assert!(released);
}
