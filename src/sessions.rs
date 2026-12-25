//! One lock per serving process. A crashed process cannot leave a live client.
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::Duration,
};

pub const UNKNOWN: &str = "unknown";
/// The address of the computer that OpenSSH serves.
pub fn peer() -> String {
    std::env::var("SSH_CONNECTION").map_or_else(|_| "local".into(), |s| address(&s))
}
fn address(connection: &str) -> String {
    let first = connection.split_whitespace().next().unwrap_or_default();
    // Link-local addresses name the network interface: fe80::1%eth0
    let plain = first.split('%').next().unwrap_or_default();
    plain
        .parse::<IpAddr>()
        .map_or_else(|_| UNKNOWN.into(), |p| p.to_string())
}
#[test]
fn computers_have_different_addresses() {
    assert_eq!(address("192.168.1.9 5 192.168.1.2 22"), "192.168.1.9");
    assert_eq!(address("fe80::2%eth0 5 fe80::1%eth0 22"), "fe80::2");
    assert_eq!(address("UNKNOWN 65535 UNKNOWN 65535"), UNKNOWN);
}
/// The session that this process serves.
static OWN: OnceLock<PathBuf> = OnceLock::new();
/// Ends this process if it does not end by itself after its connection to the
/// device was closed. It would wait for ever for a client that reads nothing,
/// and keep the device.
pub fn leave() {
    if let Some(file) = OWN.get() {
        std::thread::sleep(Duration::from_secs(1));
        let _ = fs::remove_file(file);
        std::process::exit(1);
    }
}
/// Whether `end` took the file of this session away. Nobody else does that.
pub fn ended() -> bool {
    let gone = |file: &PathBuf| matches!(file.try_exists(), Ok(false));
    OWN.get().is_some_and(gone)
}
pub struct Session(PathBuf, Option<File>);
impl Session {
    /// The one session of a process that `leave` can end.
    pub fn own(dir: &Path, share: &str) -> io::Result<Self> {
        let session = Self::start(dir, share)?;
        let _ = OWN.set(session.0.clone());
        Ok(session)
    }
    pub fn start(dir: &Path, share: &str) -> io::Result<Self> {
        let peer = peer().replace(':', "_");
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        sweep(dir);
        let path = dir.join(format!(
            ".client-{}-{ts}-{peer}-{share}",
            std::process::id()
        ));
        let mut file = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&path)?;
        // Before the lock, so `end` never takes this session for an old one.
        let _ = file.write_all(env!("CARGO_PKG_VERSION").as_bytes());
        file.lock()?;
        Ok(Self(path, Some(file)))
    }
}
/// Removes files of sessions that were killed. A new session creates its file
/// just before locking it, so recent files are left alone.
fn sweep(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(".client-"))
            && entry.metadata().is_ok_and(|m| {
                m.is_file()
                    && m.modified()
                        .is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 60))
            });
        if old
            && let Ok(f) = OpenOptions::new().read(true).write(true).open(entry.path())
            && f.try_lock().is_ok()
        {
            drop(f);
            let _ = fs::remove_file(entry.path());
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        drop(self.1.take());
        let _ = fs::remove_file(&self.0);
    }
}
/// The open sessions of a share, oldest first.
fn files(dir: &Path, share: &str) -> Vec<(u128, u32, String, PathBuf)> {
    let mut found = vec![];
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(rest) = name.to_str().and_then(|s| s.strip_prefix(".client-")) else {
            continue;
        };
        if let [pid, since, peer, name] = rest.splitn(4, '-').collect::<Vec<_>>()[..]
            && name == share
            && let (Ok(pid), Ok(since)) = (pid.parse(), since.parse())
            && let Ok(f) = File::open(entry.path())
            && matches!(f.try_lock_shared(), Err(fs::TryLockError::WouldBlock))
        {
            found.push((since, pid, peer.replace('_', ":"), entry.path()));
        }
    }
    found.sort_unstable();
    found
}
/// The processes that serve a share now and their clients, oldest first.
pub fn live(dir: &Path, share: &str) -> Vec<(u32, String)> {
    let files = files(dir, share).into_iter();
    files.map(|(_, pid, peer, _)| (pid, peer)).collect()
}
/// Ends the sessions of a share. False when one goes on.
pub fn end(dir: &Path, share: &str) -> bool {
    let mut all = true;
    for (.., file) in files(dir, share) {
        // Versions up to 0.4.7 write nothing into the file and never look for it.
        let old = file.metadata().is_ok_and(|m| m.len() == 0);
        all &= !old && (fs::remove_file(&file).is_ok() || !file.exists());
    }
    all
}
pub fn clients(
    dir: &Path,
) -> std::collections::BTreeMap<String, std::collections::BTreeSet<String>> {
    let mut by_share = std::collections::BTreeMap::<_, std::collections::BTreeSet<_>>::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let Some(rest) = name.to_str().and_then(|s| s.strip_prefix(".client-")) else {
            continue;
        };
        let mut parts = rest.splitn(4, '-');
        let (Some(_), Some(_), Some(peer), Some(share)) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let peer = peer.replace('_', ":");
        if peer != "local" && peer.parse::<IpAddr>().is_err() {
            continue;
        }
        if !entry.file_type().is_ok_and(|f| f.is_file()) {
            continue;
        }
        if let Ok(f) = OpenOptions::new().read(true).write(true).open(entry.path())
            && matches!(f.try_lock(), Err(fs::TryLockError::WouldBlock))
        {
            by_share.entry(share.to_owned()).or_default().insert(peer);
        }
    }
    by_share
}
#[test]
fn active_sessions_only() {
    let dir = std::env::temp_dir().join(format!("pr-client-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let first = Session::start(&dir, "key-1").unwrap();
    let second = Session::start(&dir, "key-1").unwrap();
    assert_eq!(clients(&dir)["key-1"].len(), 1);
    drop(first);
    assert_eq!(clients(&dir).len(), 1);
    let stale = second.0.clone();
    drop(second);
    fs::write(&stale, b"").unwrap();
    assert!(clients(&dir).is_empty());
    fs::remove_file(stale).unwrap();
    fs::remove_dir(dir).unwrap();
}
