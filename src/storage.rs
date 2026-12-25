//! File operations over a forced SSH command; a client may keep the session
//! open for further requests. Only the local grant selects the root, and the
//! grant is checked again for every request. No raw block access, shell
//! commands, delete or overwrite requests.
use crate::messages::{Messages, Pace, Reason, Since};
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fs,
    io::{self, BufRead, Read, Seek, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        LazyLock, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
const MAGIC: &[u8] = b"PortRipple/Files/1\n";
const PART: &str = ".portripple-part-";
pub const EXISTS: &str = "File already exists";
pub const CHANGED: &str = "Share changed";
fn err(msg: &str) -> io::Error {
    io::Error::other(msg)
}
fn invalid() -> io::Error {
    err("Invalid storage path or permission")
}
#[cfg(target_os = "linux")]
mod identity;
#[cfg(target_os = "macos")]
#[path = "storage/volume.rs"]
mod identity;
/// The numbers that Windows gives a volume and a folder outlive a restart.
#[cfg(windows)]
mod identity {
    pub(super) fn lasting(_: &super::Dir, _: &super::Root) -> Option<String> {
        None
    }
}
/// FAT keeps local time. A time zone or summer time moves it by quarters of an hour.
#[cfg(unix)]
const QUARTER: Duration = Duration::from_secs(15 * 60);
#[derive(Serialize, Deserialize, PartialEq)]
struct Root {
    path: PathBuf,
    device: u64,
    inode: u64,
    mount: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    usb: Option<String>,
    /// What still identifies the folder after a restart. Versions up to 0.4.7
    /// ignore it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<String>,
}
fn mount(dir: &Dir) -> io::Result<String> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let fd = fs::read_to_string(format!("/proc/self/fdinfo/{}", dir.as_raw_fd()))?;
        let id = fd
            .lines()
            .find_map(|l| l.strip_prefix("mnt_id:"))
            .ok_or_else(invalid)?
            .trim();
        Ok(format!(
            "{}-{id}",
            fs::read_to_string("/proc/sys/kernel/random/boot_id")?.trim()
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = dir;
        Ok(String::new())
    }
}
impl Root {
    fn open(path: PathBuf) -> io::Result<(Self, Dir)> {
        if !path.is_absolute()
            || path.parent().is_none() && cfg!(unix)
            || path == std::env::home_dir().unwrap_or_default()
        {
            return Err(invalid());
        }
        let dir = Dir::open_ambient_dir(&path, ambient_authority())?;
        let m = dir.dir_metadata()?;
        Ok((
            Self {
                path,
                device: m.dev(),
                inode: m.ino(),
                mount: mount(&dir)?,
                usb: None,
                identity: None,
            },
            dir,
        ))
    }
    /// Records what identifies this folder, which has just been verified.
    fn identify(&mut self, dir: &Dir) {
        if self.usb.is_none() && self.identity.is_none() {
            self.identity = identity::lasting(dir, self);
        }
    }
    /// Verifies the folder and records what identifies it.
    fn look(&mut self) -> io::Result<()> {
        let dir = self.verify()?;
        self.identify(&dir);
        Ok(())
    }
    fn verify(&self) -> io::Result<Dir> {
        let (now, dir) = Self::open(self.path.clone())?;
        #[cfg(target_os = "linux")]
        if let Some(expected) = &self.usb {
            if identity::capture(&dir, &now).as_ref().ok() == Some(expected) {
                return Ok(dir);
            }
            return Err(err("USB volume or shared directory changed"));
        }
        let same = match &self.identity {
            // The next folder or drive can get the numbers of one that is gone.
            Some(_) => identity::lasting(&dir, &now) == self.identity,
            None => now == *self,
        };
        if !same {
            return Err(err("Volume changed. Verify the device and share it again"));
        }
        Ok(dir)
    }
    fn folder(&self, path: &str) -> io::Result<Dir> {
        let mut d = self.verify()?;
        if !path.is_empty() {
            let device = d.dir_metadata()?.dev();
            let current_mount = mount(&d)?;
            for name in path.split('/') {
                component(name)?;
                d = d.open_dir_nofollow(name)?;
                if d.dir_metadata()?.dev() != device || mount(&d)? != current_mount {
                    return Err(invalid());
                }
            }
        }
        Ok(d)
    }
}
#[cfg(feature = "desktop")]
pub fn safe_name(s: &str) -> bool {
    component(s).is_ok()
}
fn component(s: &str) -> io::Result<()> {
    let upper = s.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("").trim_end();
    if s.is_empty()
        || s.len() > 255
        || s.ends_with(['.', ' '])
        || s.chars()
            .any(|c| c.is_control() || "\\/:*?\"<>|".contains(c))
        || upper.starts_with(".PORTRIPPLE-")
        || matches!(stem, "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|p| {
            stem.strip_prefix(p)
                .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        })
    {
        return Err(invalid());
    }
    Ok(())
}
fn mode(value: &str) -> io::Result<bool> {
    match value {
        "ro" => Ok(false),
        "rw" => Ok(true),
        _ => Err(invalid()),
    }
}
fn decode(spec: &str) -> io::Result<(bool, Root)> {
    let (access, data) = spec
        .strip_prefix("storage ")
        .and_then(|s| s.split_once(' '))
        .ok_or_else(invalid)?;
    Ok((mode(access)?, serde_json::from_str(data)?))
}
fn encode(rw: bool, root: &Root) -> io::Result<String> {
    let access = if rw { "rw" } else { "ro" };
    Ok(format!(
        "storage {access} {}\n",
        serde_json::to_string(root)?
    ))
}
/// Whether this is still the grant that was read before. What identifies the
/// folder can have been added meanwhile.
fn unchanged(now: &str, before: &str) -> bool {
    let plain = |text: &str| {
        let (rw, mut root) = decode(text).ok()?;
        root.identity = None;
        Some((rw, root))
    };
    now == before || plain(now).is_some_and(|grant| Some(grant) == plain(before))
}
/// One line for `shares`, or None when this is not a storage grant.
pub fn summary(spec: &str) -> Option<String> {
    let active = spec.strip_prefix("paused ").unwrap_or(spec);
    let (rw, root) = active
        .starts_with("storage ")
        .then(|| decode(active).ok())??;
    Some(format!(
        "storage {} {}{}",
        if rw { "rw" } else { "ro" },
        root.path.display(),
        if active == spec { "" } else { " (paused)" }
    ))
}
pub fn detail(spec: &str) -> io::Result<(bool, PathBuf)> {
    decode(spec).map(|(rw, root)| (rw, root.path))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Volume {
    /// Nobody has looked at the folder yet.
    Checking,
    Online,
    Offline,
    Verify,
    Paused,
}
/// Opens the folder of a share. A network drive that hangs never lets it end.
#[cfg(feature = "desktop")]
pub fn volume(spec: &str) -> Volume {
    match decode(spec).and_then(|(_, root)| root.verify()) {
        Ok(_) => Volume::Online,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Volume::Offline,
        Err(_) => Volume::Verify,
    }
}
#[cfg(feature = "desktop")]
pub fn change_share(base: &Path, name: &str, expected: &str, remove: bool) -> io::Result<()> {
    let file = crate::shares::path(base, name)?;
    let (_lock, active) = match expected.strip_prefix("paused ") {
        Some(active) if !remove => {
            let (rw, mut root) = decode(active.trim_end())?;
            let lock = lock_after(base, name, || root.look())?;
            (lock, Some(encode(rw, &root)?))
        }
        _ => (lock(base, name)?, None),
    };
    let current = fs::read_to_string(&file)?;
    if !unchanged(&current, expected) {
        return Err(err(CHANGED));
    }
    if remove {
        return fs::remove_file(file);
    }
    let next = active.unwrap_or_else(|| format!("paused {current}"));
    crate::pair::replace(&file, next.as_bytes())
}
pub fn grant(base: &Path, name: &str, access: &str, path: &Path) -> io::Result<()> {
    let rw = mode(access)?;
    if !path.is_absolute() || path.is_symlink() {
        return Err(invalid());
    }
    let path = path.canonicalize()?;
    let state = base.canonicalize()?;
    if state.starts_with(&path) || path.starts_with(&state) {
        return Err(invalid());
    }
    let (mut root, dir) = Root::open(path)?;
    #[cfg(target_os = "linux")]
    {
        root.usb = identity::capture(&dir, &root).ok();
    }
    root.identify(&dir);
    let file = crate::shares::path(base, name)?;
    let mut temp = tempfile::NamedTempFile::new_in(base)?;
    temp.write_all(encode(rw, &root)?.as_bytes())?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(file).map_err(|e| e.error)?;
    Ok(())
}
/// Adds what identifies the folder to a grant of version 0.4.7 or older. Their
/// sessions end when the grant changes, so this is false while others are open.
pub fn complete(base: &Path, name: &str) -> io::Result<bool> {
    let file = crate::shares::path(base, name)?;
    let old = crate::shares::load(file.clone())?;
    let (rw, mut root) = decode(&old)?;
    if root.usb.is_some() || root.identity.is_some() {
        return Ok(true);
    }
    let own = std::process::id();
    let live = crate::sessions::live(base, name);
    if live.iter().any(|(process, _)| *process != own) {
        return Ok(false);
    }
    // A network drive that hangs never answers, and must not keep the lock.
    root.look()?;
    let _lock = lock(base, name)?;
    if root.identity.is_some() && crate::shares::load(file.clone())? == old {
        crate::pair::replace(&file, encode(rw, &root)?.as_bytes())?;
    }
    Ok(true)
}
pub fn access(base: &Path, name: &str, access: &str) -> io::Result<()> {
    let rw = mode(access)?;
    let file = crate::shares::path(base, name)?;
    let current = crate::shares::load(file.clone())?;
    let (_, mut root) = decode(&current)?;
    // Less access is safe while the drive is away.
    let _lock = if rw {
        lock_after(base, name, || root.look())?
    } else {
        lock(base, name)?
    };
    if crate::shares::load(file.clone())? != current {
        return Err(err(CHANGED));
    }
    crate::pair::replace(&file, encode(rw, &root)?.as_bytes())
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
enum Request {
    List(String),
    Get(String),
    Put(String, u64),
    Mkdir(String),
    /// Part of a file. Only for endpoints whose listing says `ranges`.
    Read {
        path: String,
        offset: u64,
        len: u32,
        /// The version seen by the first read. Another version is refused.
        stamp: Option<Stamp>,
    },
    /// Asks the endpoint to confirm it serves more than one request.
    /// Endpoints before 0.3.4 reject it and close.
    Session,
}
/// Identifies one version of a file: modification time and inode.
pub type Stamp = (u64, u64);
#[derive(Serialize, Deserialize, Debug)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub bytes: u64,
    /// Nanoseconds since 1970. Endpoints before 0.3.6 leave it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<u64>,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Listing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<(u64, u64)>,
    pub writable: bool,
    pub entries: Vec<Entry>,
    /// The endpoint answers `Request::Read`.
    #[serde(default)]
    pub ranges: bool,
    /// Entries left out because their names are not Unicode, such as old GBK
    /// or Shift-JIS names on a Linux drive.
    #[serde(default)]
    pub unreadable: u32,
}
#[derive(Serialize, Deserialize, Debug)]
enum Reply {
    List(Listing),
    Data(u64),
    Part { size: u64, stamp: Stamp, len: u32 },
    Ready,
    Done,
    Error(String),
}
fn send(out: &mut impl Write, item: &impl Serialize) -> io::Result<()> {
    let data = serde_json::to_vec(item)?;
    if data.len() > 4 * 1024 * 1024 {
        return Err(err("Directory too large"));
    }
    out.write_all(&(data.len() as u32).to_be_bytes())?;
    out.write_all(&data)?;
    out.flush()
}
fn recv<T: DeserializeOwned>(input: &mut impl Read, max: usize) -> io::Result<T> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    frame(size, input, max)
}
/// Next request of a session, or None when the client closed its input
/// between requests.
fn next<T: DeserializeOwned>(input: &mut impl Read) -> io::Result<Option<T>> {
    use io::ErrorKind::{Interrupted, TimedOut};
    let mut size = [0; 4];
    loop {
        match input.read(&mut size[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            // A client can take its time between requests.
            Err(e) if matches!(e.kind(), Interrupted | TimedOut) => {}
            Err(e) => return Err(e),
        }
    }
    input.read_exact(&mut size[1..])?;
    frame(size, input, 8192).map(Some)
}
fn frame<T: DeserializeOwned>(size: [u8; 4], input: &mut impl Read, max: usize) -> io::Result<T> {
    let size = u32::from_be_bytes(size) as usize;
    if size > max {
        return Err(invalid());
    }
    let mut data = vec![0; size];
    input.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn transfer(input: &mut impl Read, out: &mut impl Write, mut n: u64) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    while n > 0 {
        if crate::sessions::ended() {
            return Err(err(CHANGED));
        }
        let len = n.min(buf.len() as u64) as usize;
        input.read_exact(&mut buf[..len])?;
        hash.update(&buf[..len]);
        out.write_all(&buf[..len])?;
        n -= len as u64;
    }
    Ok(hash.finalize().into())
}
fn receive(input: &mut impl Read, out: &mut impl Write, n: u64) -> io::Result<()> {
    let hash = transfer(input, out, n)?;
    let mut expected = [0; 32];
    input.read_exact(&mut expected)?;
    if expected != hash {
        return Err(err("File checksum mismatch"));
    }
    Ok(())
}
fn publish(dir: &Dir, part: &str, name: &str) -> io::Result<()> {
    #[cfg(unix)]
    {
        use rustix::{
            fs::{RenameFlags, renameat_with},
            io::Errno,
        };
        match renameat_with(dir, part, dir, name, RenameFlags::NOREPLACE) {
            // FAT drives on macOS and some network drives have no such rename.
            // An empty file takes the name first, so no other file is replaced.
            Err(Errno::NOTSUP | Errno::INVAL) => {
                dir.open_with(name, OpenOptions::new().write(true).create_new(true))?;
                dir.rename(part, dir, name)
                    .inspect_err(|_| drop(dir.remove_file(name)))?;
            }
            result => result?,
        }
    }
    #[cfg(windows)]
    {
        dir.hard_link(part, dir, name)?;
        dir.remove_file(part)?;
    }
    Ok(())
}
fn child(path: &str) -> io::Result<(&str, &str)> {
    let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
    if path.starts_with('/') {
        return Err(invalid());
    }
    component(name)?;
    Ok((parent, name))
}

/// Largest answer to one `Request::Read`.
pub const MAX_PART: u32 = 8 << 20;
pub const FULL: &str = "Not enough space on the shared volume";
fn nanos(t: cap_std::time::SystemTime) -> Option<u64> {
    let t = t.into_std().duration_since(std::time::UNIX_EPOCH).ok()?;
    t.as_nanos().try_into().ok()
}
fn readable(root: &Root, path: &str) -> io::Result<(cap_std::fs::File, cap_std::fs::Metadata)> {
    let (parent, name) = child(path)?;
    regular(&root.folder(parent)?, name)
}
/// Opens a regular file inside the share without following links.
fn regular(dir: &Dir, name: &str) -> io::Result<(cap_std::fs::File, cap_std::fs::Metadata)> {
    if !dir.symlink_metadata(name)?.is_file() {
        return Err(invalid());
    }
    let f = dir.open_with(
        name,
        OpenOptions::new().read(true).follow(FollowSymlinks::No),
    )?;
    let meta = f.metadata()?;
    if !meta.is_file() || meta.dev() != dir.dir_metadata()?.dev() || meta.nlink() != 1 {
        return Err(invalid());
    }
    Ok((f, meta))
}
/// The process that wrote a part file.
fn writer(name: &str) -> Option<u32> {
    let (process, time) = name.strip_prefix(PART)?.split_once('-')?;
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    (number(process) && number(time)).then(|| process.parse().ok())?
}
/// An upload that goes on writes to its part much more often.
const STALE: Duration = Duration::from_secs(3600);
fn stale(dir: &Dir, name: &str) -> bool {
    let time = regular(dir, name).and_then(|(_, meta)| meta.modified());
    time.is_ok_and(|time| time.into_std().elapsed().is_ok_and(|age| age > STALE))
}
/// How long a client can be silent in the middle of a request. It sends files
/// that it has, and its ssh gives up after 15 seconds.
const SILENCE: Duration = Duration::from_secs(120);
/// What a client sends. When its network disappears, sshd can keep the session
/// for hours, so a read ends with an error if nothing arrives for a while.
struct Input {
    from: std::sync::mpsc::Receiver<io::Result<Vec<u8>>>,
    data: io::Cursor<Vec<u8>>,
    patience: Duration,
}
impl Input {
    fn new(mut source: impl Read + Send + 'static, patience: Duration) -> Self {
        let (to, from) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            loop {
                let mut data = vec![0; 65536];
                let result = source.read(&mut data).map(|n| {
                    data.truncate(n);
                    data
                });
                let end = match &result {
                    Ok(data) => data.is_empty(),
                    Err(e) => e.kind() != io::ErrorKind::Interrupted,
                };
                if to.send(result).is_err() || end {
                    return;
                }
            }
        });
        Self {
            from,
            data: io::Cursor::default(),
            patience,
        }
    }
}
impl Read for Input {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use std::sync::mpsc::RecvTimeoutError::{Disconnected, Timeout};
        if self.data.fill_buf()?.is_empty() {
            self.data = match self.from.recv_timeout(self.patience) {
                Ok(data) => io::Cursor::new(data?),
                Err(Timeout) => {
                    let text = "The other computer does not answer.";
                    return Err(io::Error::new(io::ErrorKind::TimedOut, text));
                }
                Err(Disconnected) => return Ok(0),
            };
        }
        self.data.read(buf)
    }
}
/// The data of an upload. Its share can be paused or removed meanwhile.
struct Upload<'a, R> {
    input: &'a mut R,
    session: &'a Session<'a>,
    checked: Instant,
}
impl<R: Read> Read for Upload<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.checked.elapsed() >= crate::shares::Grant::BEAT {
            self.session.check()?;
            self.checked = Instant::now();
        }
        self.input.read(buf)
    }
}
struct Session<'a> {
    base: &'a Path,
    name: &'a str,
    spec: &'a str,
    /// The folders without old parts.
    tidy: RefCell<HashSet<String>>,
}
impl<'a> Session<'a> {
    fn new(base: &'a Path, name: &'a str, spec: &'a str) -> Self {
        Self {
            base,
            name,
            spec,
            tidy: RefCell::default(),
        }
    }
    fn check(&self) -> io::Result<()> {
        if crate::sessions::ended() {
            return Err(err(CHANGED));
        }
        use crate::shares::{PAUSED, REMOVED, load, path};
        Err(err(match load(path(self.base, self.name)?) {
            Ok(now) if unchanged(&now, self.spec) => return Ok(()),
            Ok(now) if now.starts_with("paused ") => PAUSED,
            Ok(_) => CHANGED,
            Err(e) if e.kind() == io::ErrorKind::NotFound => REMOVED,
            Err(e) => return Err(e),
        }))
    }
    /// Removes the parts of uploads whose process was killed. Another program can
    /// have its number now, so this looks for the session of the process.
    fn clean(&self, dir: &Dir) {
        let entries = dir.entries().into_iter().flatten().flatten();
        let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
        let parts: Vec<_> = names
            .filter_map(|name| Some((writer(&name)?, name)))
            .collect();
        if parts.is_empty() {
            return;
        }
        let live = crate::sessions::live(self.base, self.name);
        for (process, name) in parts {
            if !live.iter().any(|(id, _)| *id == process) && stale(dir, &name) {
                let _ = dir.remove_file(name);
            }
        }
    }
    fn run(&self, input: &mut impl Read, out: &mut impl Write) -> io::Result<()> {
        let (rw, root) = decode(self.spec)?;
        out.write_all(MAGIC)?;
        out.flush()?;
        let mut old = root.usb.is_none() && root.identity.is_none();
        // A refused request leaves the stream in step, so the session goes on.
        // A failure once file data moves, or a changed grant, ends it.
        while let Some(request) = next(input)? {
            self.check()?;
            // A drive can hang, so this waits for a request that opens the folder too.
            if old && !matches!(request, Request::Session) {
                old = matches!(complete(self.base, self.name), Ok(false));
            }
            let mut moving = false;
            if let Err(e) = self.handle(rw, &root, request, input, out, &mut moving) {
                if moving {
                    return Err(e);
                }
                send(out, &Reply::Error(e.to_string()))?;
            }
        }
        Ok(())
    }
    fn handle(
        &self,
        rw: bool,
        root: &Root,
        request: Request,
        input: &mut impl Read,
        out: &mut impl Write,
        moving: &mut bool,
    ) -> io::Result<()> {
        match request {
            Request::Session => send(out, &Reply::Ready),
            Request::List(path) => {
                let dir = root.folder(&path)?;
                let mut entries = vec![];
                let mut unreadable = 0;
                for entry in dir.entries()? {
                    let entry = entry?;
                    let Ok(name) = entry.file_name().into_string() else {
                        unreadable += 1;
                        continue;
                    };
                    if component(&name).is_err() {
                        continue;
                    }
                    let Ok(meta) = dir.symlink_metadata(&name) else {
                        continue;
                    };
                    if !meta.is_dir() && !meta.is_file() {
                        continue;
                    }
                    if entries.len() >= 10000 {
                        return Err(err("Directory too large"));
                    }
                    entries.push(Entry {
                        name,
                        folder: meta.is_dir(),
                        bytes: meta.len(),
                        modified: meta.modified().ok().and_then(nanos),
                    });
                }
                entries.sort_by(|a, b| b.folder.cmp(&a.folder).then(a.name.cmp(&b.name)));
                send(
                    out,
                    &Reply::List(Listing {
                        #[cfg(unix)]
                        capacity: rustix::fs::fstatvfs(&dir).ok().map(|v| {
                            let unit = v.f_frsize;
                            (
                                unit.saturating_mul(v.f_blocks),
                                unit.saturating_mul(v.f_bavail),
                            )
                        }),
                        #[cfg(not(unix))]
                        capacity: None,
                        writable: rw,
                        entries,
                        ranges: true,
                        unreadable,
                    }),
                )
            }
            Request::Get(path) => {
                let (mut f, meta) = readable(root, &path)?;
                *moving = true;
                send(out, &Reply::Data(meta.len()))?;
                let hash = transfer(&mut f, out, meta.len())?;
                if f.metadata()?.modified()? != meta.modified()? {
                    return Err(err("Source changed during download"));
                }
                out.write_all(&hash)?;
                out.flush()
            }
            Request::Read {
                path,
                offset,
                len,
                stamp,
            } => {
                let (mut f, meta) = readable(root, &path)?;
                let modified = meta.modified()?;
                let now = (nanos(modified).ok_or_else(invalid)?, meta.ino());
                if stamp.is_some_and(|s| s != now) {
                    return Err(err("Source changed during download"));
                }
                let len = meta
                    .len()
                    .saturating_sub(offset)
                    .min(len.min(MAX_PART) as u64);
                f.seek(io::SeekFrom::Start(offset))?;
                *moving = true;
                send(
                    out,
                    &Reply::Part {
                        size: meta.len(),
                        stamp: now,
                        len: len as u32,
                    },
                )?;
                let hash = transfer(&mut f, out, len)?;
                let after = f.metadata()?;
                if after.modified()? != modified || after.len() != meta.len() {
                    return Err(err("Source changed during download"));
                }
                out.write_all(&hash)?;
                out.flush()
            }
            _ if !rw => Err(err("Read-only share")),
            Request::Mkdir(path) => {
                let (parent, name) = child(&path)?;
                let _lock = lock(self.base, self.name)?;
                self.check()?;
                root.folder(parent)?.create_dir(name)?;
                send(out, &Reply::Done)
            }
            Request::Put(path, n) => {
                let (parent, name) = child(&path)?;
                let dir = root.folder(parent)?;
                if dir.symlink_metadata(name).is_ok() {
                    return Err(err(EXISTS));
                }
                if self.tidy.borrow_mut().insert(parent.to_owned()) {
                    self.clean(&dir);
                }
                // Refuse now instead of filling the volume first.
                #[cfg(unix)]
                if rustix::fs::fstatvfs(&dir)
                    .is_ok_and(|v| v.f_blocks > 0 && v.f_frsize.saturating_mul(v.f_bavail) < n)
                {
                    return Err(err(FULL));
                }
                let part = format!(
                    "{PART}{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                );
                let _upload = UPLOAD.read();
                let mut f =
                    dir.open_with(&part, OpenOptions::new().write(true).create_new(true))?;
                *moving = true;
                let result = (|| -> io::Result<()> {
                    send(out, &Reply::Ready)?;
                    let mut upload = Upload {
                        input,
                        session: self,
                        checked: Instant::now(),
                    };
                    receive(&mut upload, &mut f, n)?;
                    f.sync_all()?;
                    let meta = f.metadata()?;
                    drop(f);
                    let _lock = lock(self.base, self.name)?;
                    self.check()?;
                    let again = root.folder(parent)?;
                    if again.dir_metadata()?.ino() != dir.dir_metadata()?.ino()
                        || again.dir_metadata()?.dev() != dir.dir_metadata()?.dev()
                        || mount(&again)? != mount(&dir)?
                    {
                        return Err(invalid());
                    }
                    let temp = dir.open_with(
                        &part,
                        OpenOptions::new().read(true).follow(FollowSymlinks::No),
                    )?;
                    if temp.metadata()?.ino() != meta.ino() {
                        return Err(invalid());
                    }
                    drop(temp);
                    publish(&dir, &part, name)
                })();
                if let Err(e) = result {
                    let _ = dir.remove_file(&part);
                    return Err(e);
                }
                send(out, &Reply::Done)
            }
        }
    }
}
/// Held while a file is not complete, because the end of the process would
/// leave it on the disk.
static UPLOAD: RwLock<()> = RwLock::new(());
pub fn serve(base: &Path, name: &str, spec: &str) -> io::Result<()> {
    std::thread::spawn(|| {
        while !crate::sessions::ended() {
            std::thread::sleep(crate::shares::Grant::BEAT);
        }
        let _upload = UPLOAD.write();
        crate::sessions::leave();
    });
    let mut input = Input::new(io::stdin(), SILENCE);
    let mut out = io::stdout().lock();
    match Session::new(base, name, spec).run(&mut input, &mut out) {
        // Without an answer the client asks again in a new session.
        Err(_) if crate::sessions::ended() => Ok(()),
        // An answer would be final. Without one the client tries again.
        Err(e) if e.kind() != io::ErrorKind::TimedOut => {
            send(&mut out, &Reply::Error(e.to_string()))
        }
        result => result,
    }
}
/// The other computer chose this text, which goes to the window and the log.
fn short(text: &str) -> String {
    text.chars().take(1000).collect()
}
fn reply(input: &mut impl Read) -> io::Result<Reply> {
    match recv(input, 4 * 1024 * 1024)? {
        Reply::Error(e) => Err(err(&short(&e))),
        r => Ok(r),
    }
}
/// How far a request got, which decides whether its connection stays usable.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// Nothing was sent.
    Idle,
    /// The request was sent and no answer arrived.
    Sent,
    /// The endpoint refused the request; the stream is still in step.
    Refused,
    /// The endpoint accepted the request.
    Moving,
}
fn answer(input: &mut impl Read, phase: &mut Phase) -> io::Result<Reply> {
    let r = recv(input, 4 * 1024 * 1024)?;
    *phase = if matches!(r, Reply::Error(_)) {
        Phase::Refused
    } else {
        Phase::Moving
    };
    match r {
        Reply::Error(e) => Err(err(&short(&e))),
        r => Ok(r),
    }
}
/// A running download or upload, for the window that shows it and stops it.
#[derive(Default)]
pub struct Job {
    moved: AtomicU64,
    /// Whether data surely crossed the network since the last lost connection.
    crossed: AtomicBool,
    stopped: AtomicBool,
    /// Why the connection is lost, until the other side answers again.
    lost: Mutex<Option<Reason>>,
}
impl Job {
    fn check(&self) -> io::Result<()> {
        if self.stopped.load(Relaxed) {
            return Err(err("The transfer was stopped"));
        }
        Ok(())
    }
    /// The other side has answered, and data moves from this place on.
    fn start(&self, moved: u64) {
        self.moved.store(moved, Relaxed);
        *self.lost.lock().unwrap() = None;
    }
    /// Counts what the local file took or gave. Only the connection may look
    /// lost, and a disk can fail in the same way.
    fn count(&self, result: io::Result<usize>) -> io::Result<usize> {
        let n = result.map_err(|e| if lost(&e) { err(&e.to_string()) } else { e })?;
        self.moved.fetch_add(n as u64, Relaxed);
        Ok(n)
    }
}
#[cfg(feature = "desktop")]
impl Job {
    /// The transfer ends at its next block.
    pub fn stop(&self) {
        self.stopped.store(true, Relaxed);
    }
    pub fn stopped(&self) -> bool {
        self.stopped.load(Relaxed)
    }
    pub fn moved(&self) -> u64 {
        self.moved.load(Relaxed)
    }
    pub fn lost(&self) -> Option<Reason> {
        self.lost.lock().unwrap().clone()
    }
}
/// So much of an upload can wait in ssh and in the system of this computer. It
/// has not crossed the network. That room is full in much less than `FILLED`, so
/// what is read later takes the place of data that has left.
const WAITING: u64 = 8 << 20;
const FILLED: Duration = Duration::from_secs(10);
/// The file on this computer, and since when it moves. It counts for the job and
/// ends when that stops.
struct Local<'a>(&'a fs::File, &'a Job, Instant);
impl<'a> Local<'a> {
    fn new(file: &'a fs::File, job: &'a Job) -> Self {
        Self(file, job, Instant::now())
    }
}
impl Read for Local<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.1.check()?;
        let n = self.1.count(self.0.read(buf))?;
        if n == 0 {
            return Err(err("Source changed during upload"));
        }
        if self.1.moved.load(Relaxed) > WAITING || self.2.elapsed() > FILLED {
            self.1.crossed.store(true, Relaxed);
        }
        Ok(n)
    }
}
impl Write for Local<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.1.check()?;
        self.1.crossed.store(true, Relaxed);
        self.1.count(self.0.write(data))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
/// Fills a new file, which gets its name only when it is complete.
fn save(local: &Path, job: &Job, fill: impl FnOnce(&fs::File) -> io::Result<()>) -> io::Result<()> {
    if local.try_exists()? {
        return Err(err("Destination already exists"));
    }
    let parent = local
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let f = tempfile::NamedTempFile::new_in(parent)?;
    fill(f.as_file())?;
    f.as_file().sync_all()?;
    job.check()?;
    f.persist_noclobber(local).map_err(|e| e.error)?;
    Ok(())
}
/// Refuses a file that the disk cannot hold before its data arrives. macOS makes
/// room only when it is needed, so what it calls free says too little.
#[cfg(target_os = "linux")]
fn fits(file: &fs::File, size: u64) -> io::Result<()> {
    if rustix::fs::fstatvfs(file)
        .is_ok_and(|v| v.f_blocks > 0 && v.f_frsize.saturating_mul(v.f_bavail) < size)
    {
        return Err(err("Not enough space on this computer"));
    }
    Ok(())
}
fn exchange(
    input: &mut impl Read,
    out: &mut impl Write,
    op: &str,
    remote: &str,
    local: &Path,
    job: &Job,
    phase: &mut Phase,
) -> io::Result<Option<Listing>> {
    match op {
        "list" => {
            *phase = Phase::Sent;
            send(out, &Request::List(remote.into()))?;
            if let Reply::List(list) = answer(input, phase)? {
                return Ok(Some(list));
            }
        }
        "get" => {
            save(local, job, |file| {
                *phase = Phase::Sent;
                send(out, &Request::Get(remote.into()))?;
                let Reply::Data(n) = answer(input, phase)? else {
                    return Err(unexpected());
                };
                #[cfg(target_os = "linux")]
                fits(file, n)?;
                job.start(0);
                receive(input, &mut Local::new(file, job), n)
            })?;
            return Ok(None);
        }
        "put" => {
            if !local.is_file() || local.is_symlink() {
                return Err(invalid());
            }
            let f = fs::File::open(local)?;
            let meta = f.metadata()?;
            *phase = Phase::Sent;
            send(out, &Request::Put(remote.into(), meta.len()))?;
            if let Reply::Ready = answer(input, phase)? {
                job.start(0);
                let mut local = Local::new(&f, job);
                let hash = match transfer(&mut local, out, meta.len()) {
                    // The endpoint stopped reading. It says why before it closes.
                    Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                        return Err(reply(input).err().unwrap_or(e));
                    }
                    hash => hash?,
                };
                if f.metadata()?.modified()? != meta.modified()? {
                    return Err(err("Source changed during upload"));
                }
                job.check()?;
                out.write_all(&hash)?;
                out.flush()?;
                let end = reply(input);
                // ssh ends a dead connection sooner. This one was only slow.
                if local.2.elapsed() > FILLED * 3 {
                    job.crossed.store(true, Relaxed);
                }
                if let Reply::Done = end? {
                    return Ok(None);
                }
            }
        }
        "mkdir" => {
            *phase = Phase::Sent;
            send(out, &Request::Mkdir(remote.into()))?;
            if let Reply::Done = answer(input, phase)? {
                return Ok(None);
            }
        }
        _ => return Err(invalid()),
    }
    Err(unexpected())
}
fn unexpected() -> io::Error {
    err("Unexpected storage response")
}

/// An open SSH session to one storage endpoint.
struct Link {
    proc: std::process::Child,
    input: std::process::ChildStdout,
    out: std::process::ChildStdin,
    since: Since,
    messages: Messages,
}
impl Link {
    fn close(mut self) {
        drop(self.out);
        let _ = self.proc.kill();
        let _ = self.proc.wait();
    }
    fn alive(&mut self) -> bool {
        self.since.elapsed() < IDLE && matches!(self.proc.try_wait(), Ok(None))
    }
}
/// Whether the connection was lost, so that the same request can work later.
pub fn lost(e: &io::Error) -> bool {
    use io::ErrorKind::{BrokenPipe, TimedOut, UnexpectedEof};
    matches!(e.kind(), BrokenPipe | TimedOut | UnexpectedEof)
}
/// Ends a session after an error. One that broke off says why beside the data.
fn explain(mut proc: std::process::Child, messages: &Messages, e: io::Error) -> io::Error {
    if !lost(&e) {
        let _ = proc.kill();
        let _ = proc.wait();
        return e;
    }
    let mut reason = messages.end(proc, Some(&e));
    // 0.4.7 answers with its help text when a folder is paused.
    if reason == Reason::said(crate::take::OLD) {
        reason = Reason::said(crate::shares::PAUSED);
    }
    let kind = if reason.unpaired() || reason.withdrawn() {
        io::ErrorKind::PermissionDenied
    } else {
        e.kind()
    };
    io::Error::new(kind, reason)
}
/// Idle sessions close after this, so a paired host is not held open forever.
const IDLE: Duration = Duration::from_secs(120);
/// Idle sessions kept per host; more run in parallel when needed.
const SPARE: usize = 4;
/// How long to stop offering sessions to an endpoint that refused one.
const LEGACY: Duration = Duration::from_secs(600);
#[derive(Default)]
struct Pool {
    idle: HashMap<String, Vec<Link>>,
    legacy: HashMap<String, Instant>,
    reaper: bool,
}
static POOL: LazyLock<Mutex<Pool>> = LazyLock::new(Default::default);
fn pool() -> std::sync::MutexGuard<'static, Pool> {
    POOL.lock().unwrap_or_else(|e| e.into_inner())
}
fn take(host: &str) -> Option<Link> {
    let mut stale = vec![];
    let found = {
        let mut p = pool();
        let links = p.idle.get_mut(host)?;
        loop {
            match links.pop() {
                Some(mut link) => {
                    if link.alive() {
                        break Some(link);
                    }
                    stale.push(link)
                }
                None => break None,
            }
        }
    };
    stale.into_iter().for_each(|l| l.close());
    found
}
/// Closes the sessions that wait for the next request.
pub fn close_idle(host: &str) {
    let idle = pool().idle.remove(host).unwrap_or_default();
    idle.into_iter().for_each(|l| l.close());
}
fn keep(host: &str, mut link: Link) {
    link.since = Since::now();
    let mut p = pool();
    let links = p.idle.entry(host.to_owned()).or_default();
    if links.len() >= SPARE {
        drop(p);
        link.close();
        return;
    }
    links.push(link);
    if !p.reaper {
        p.reaper = true;
        std::thread::spawn(reap);
    }
}
/// Closes idle sessions; runs only while some are open.
fn reap() {
    loop {
        std::thread::sleep(IDLE / 4);
        let mut stale = vec![];
        let done = {
            let mut p = pool();
            for links in p.idle.values_mut() {
                let (fresh, old): (Vec<_>, Vec<_>) =
                    links.drain(..).partition(|l| l.since.elapsed() < IDLE);
                *links = fresh;
                stale.extend(old);
            }
            p.idle.retain(|_, l| !l.is_empty());
            p.reaper = !p.idle.is_empty();
            !p.reaper
        };
        stale.into_iter().for_each(|l| l.close());
        if done {
            return;
        }
    }
}
/// Opens a session. With `session`, None means the endpoint predates
/// sessions and closed after refusing.
fn connect(host: &str, session: bool) -> io::Result<Option<Link>> {
    let mut proc = crate::ssh(host)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let messages = Messages::read(proc.stderr.take().unwrap(), |_| ());
    let mut input = proc.stdout.take().unwrap();
    let mut out = proc.stdin.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send((|| -> io::Result<_> {
            let mut header = [0; MAGIC.len()];
            input.read_exact(&mut header)?;
            if header != MAGIC {
                return Err(err("Not a PortRipple storage endpoint"));
            }
            let mut ready = true;
            if session {
                send(&mut out, &Request::Session)?;
                ready = matches!(recv(&mut input, 4096)?, Reply::Ready);
            }
            Ok((input, out, ready))
        })());
    });
    let result = rx
        .recv_timeout(Duration::from_secs(15))
        .map_err(|_| {
            let text = "The other computer does not answer.";
            io::Error::new(io::ErrorKind::TimedOut, text)
        })
        .and_then(|r| r);
    match result {
        Ok((input, out, true)) => Ok(Some(Link {
            proc,
            input,
            out,
            since: Since::now(),
            messages,
        })),
        // Too old for sessions.
        Ok(_) => {
            let _ = proc.kill();
            let _ = proc.wait();
            Ok(None)
        }
        Err(e) => Err(explain(proc, &messages, e)),
    }
}
/// One request on its own SSH session, for endpoints before 0.3.4.
fn once(host: &str, op: &str, path: &str, local: &Path, job: &Job) -> io::Result<Option<Listing>> {
    let link = connect(host, false)?.ok_or_else(invalid)?;
    let Link {
        mut proc,
        mut input,
        mut out,
        messages,
        ..
    } = link;
    let phase = &mut Phase::Idle;
    let result = exchange(&mut input, &mut out, op, path, local, job, phase);
    drop(out);
    match result {
        Ok(_) if !proc.wait()?.success() => Err(err("SSH connection failed")),
        Err(e) => Err(explain(proc, &messages, e)),
        done => done,
    }
}
pub fn remote(host: &str, op: &str, path: &str, local: &Path) -> io::Result<Option<Listing>> {
    request(host, op, path, local, &Job::default())
}
fn request(
    host: &str,
    op: &str,
    path: &str,
    local: &Path,
    job: &Job,
) -> io::Result<Option<Listing>> {
    let mut tries = 0;
    let result = with(
        host,
        job,
        |input, out, phase| {
            tries += 1;
            exchange(input, out, op, path, local, job, phase)
        },
        || once(host, op, path, local, job),
    );
    match result {
        // A kept session can create the folder and end before it answers.
        Err(e) if op == "mkdir" && tries > 1 && exists(&e) => Ok(None),
        result => result,
    }
}
/// Creates a folder. `again` says that an earlier try broke off. That one can
/// have created it all the same.
pub fn folder(host: &str, path: &str, again: bool) -> io::Result<()> {
    match remote(host, "mkdir", path, Path::new("")) {
        Err(e) if again && exists(&e) => Ok(()),
        result => result.map(|_| ()),
    }
}
/// Uploads a file. `again` says that an earlier try broke off. It can have
/// arrived all the same, when only the answer was lost.
pub fn put(host: &str, path: &str, local: &Path, again: bool) -> io::Result<()> {
    deliver(host, path, local, again, &Job::default())
}
fn deliver(host: &str, path: &str, local: &Path, again: bool, job: &Job) -> io::Result<()> {
    match request(host, "put", path, local, job) {
        Err(e) if again && exists(&e) && same(host, path, local, job)? => Ok(()),
        result => result.map(|_| ()),
    }
}
/// Uploads a file, over as many connections as that takes. Each starts again
/// from its beginning. `limit` is that of `repeat`.
pub fn upload(
    host: &str,
    path: &str,
    local: &Path,
    job: &Job,
    limit: Option<Duration>,
) -> io::Result<()> {
    repeat(host, job, limit, |again| {
        deliver(host, path, local, again, job)
    })
}
/// Downloads a file in parts. Each has its own hash, so after a lost connection
/// it goes on behind the last part that is complete. `limit` is that of `repeat`.
pub fn download(
    host: &str,
    path: &str,
    local: &Path,
    job: &Job,
    limit: Option<Duration>,
) -> io::Result<()> {
    let (mut done, mut version) = (0, None);
    let mut parts = |file: &fs::File, input: &mut _, out: &mut _, phase: &mut Phase| {
        (&*file).seek(io::SeekFrom::Start(done))?;
        *phase = Phase::Sent;
        ask(out, path, done, MAX_PART, version.map(|(_, stamp)| stamp))?;
        loop {
            let (size, stamp, len) = match head(input, done, MAX_PART, phase) {
                // An endpoint before 0.3.6, or a file dated before 1970.
                Err(_) if version.is_none() && *phase == Phase::Refused => {
                    return Err(io::ErrorKind::Unsupported.into());
                }
                head => head?,
            };
            job.start(done);
            #[cfg(target_os = "linux")]
            if version.is_none() {
                fits(file, size)?;
            }
            if *version.get_or_insert((size, stamp)) != (size, stamp) {
                return Err(err("Source changed during download"));
            }
            let next = done + len;
            // The other side has the next request before it needs it.
            if next < size {
                ask(out, path, next, MAX_PART, Some(stamp))?;
            }
            receive(input, &mut Local::new(file, job), len)?;
            done = next;
            if done >= size {
                return Ok(());
            }
        }
    };
    let result = save(local, job, |file| {
        repeat(host, job, limit, |_| {
            with(
                host,
                job,
                |input, out, phase| parts(file, input, out, phase),
                || Err(io::ErrorKind::Unsupported.into()),
            )
        })
    });
    match result {
        Err(e) if version.is_none() && e.kind() == io::ErrorKind::Unsupported => {
            repeat(host, job, limit, |_| {
                request(host, "get", path, local, job).map(|_| ())
            })
        }
        result => result,
    }
}
/// How long the half file of a broken upload can take the space for the next try.
/// The other computer removes it when it notices the break.
const HELD: Duration = Duration::from_secs(180);
/// Repeats a transfer that lost its connection. `run` gets `true` for a repeat.
/// Without a `limit` only the user ends this. A command has one: a failure
/// before any data ends it at once, and later ones when none has moved so long.
fn repeat(
    host: &str,
    job: &Job,
    limit: Option<Duration>,
    mut run: impl FnMut(bool) -> io::Result<()>,
) -> io::Result<()> {
    let mut pace = Pace::new(Duration::from_secs(1));
    // When a connection broke that had answered, and when one broke that had moved
    // data. Only the second gives the transfer more time, also when it moved the
    // same data again.
    let (mut broken, mut last) = (None::<Instant>, None::<Instant>);
    let (mut furthest, mut ended) = (0, None);
    let mut again = false;
    loop {
        let e = match run(again) {
            Err(e) if lost(&e) => e,
            Err(e) if e.to_string() == FULL && broken.is_some_and(|at| at.elapsed() < HELD) => e,
            result => return result,
        };
        let reason = Reason::of(&e);
        let answered = job.lost.lock().unwrap().replace(reason.clone()).is_none();
        let moved = job.moved.load(Relaxed);
        // The other side ended by itself, and its reason is lost between the data.
        // At the same place again, its disk cannot read the file there.
        if answered && reason.said && ended.replace(moved) == Some(moved) {
            return Err(err("The other computer cannot go on with this file"));
        }
        if answered && moved > 0 {
            broken = Some(Instant::now());
        }
        if job.crossed.swap(false, Relaxed) || moved > furthest {
            furthest = furthest.max(moved);
            last = Some(Instant::now());
            pace.reset();
            if limit.is_some() {
                let reason = crate::printable(&reason.to_string());
                crate::eprint!("Connection lost, trying again: {reason}");
            }
        }
        if limit.is_some_and(|limit| last.is_none_or(|last| last.elapsed() > limit)) {
            return Err(e);
        }
        // The sessions that wait for a request died with this one.
        close_idle(host);
        let (start, wait) = (Instant::now(), pace.after(&reason));
        while start.elapsed() < wait {
            job.check()?;
            std::thread::sleep(Duration::from_millis(50));
        }
        again = true;
    }
}
/// Whether the other side has this file already. The second form comes from its
/// system, when the earlier upload finished there in the meantime.
fn exists(e: &io::Error) -> bool {
    let text = e.to_string();
    let codes = ["(os error 17)", "(os error 80)", "(os error 183)"];
    text == EXISTS || codes.iter().any(|code| text.contains(code))
}
/// Whether the file on the other side has the content of `local`.
fn same(host: &str, path: &str, local: &Path, job: &Job) -> io::Result<bool> {
    let mut file = fs::File::open(local)?;
    let len = file.metadata()?.len();
    let (mut at, mut stamp) = (0, None);
    job.start(0);
    loop {
        job.check()?;
        let part = read(host, path, at, MAX_PART, stamp)?;
        job.moved.fetch_add(part.data.len() as u64, Relaxed);
        job.crossed.store(true, Relaxed);
        let mut mine = vec![0; part.data.len()];
        if part.size != len || file.read_exact(&mut mine).is_err() || mine != part.data {
            return Ok(false);
        }
        at += mine.len() as u64;
        if at == len || mine.is_empty() {
            return Ok(at == len);
        }
        stamp = Some(part.stamp);
    }
}
/// One part of a remote file.
#[derive(Debug)]
pub struct Part {
    pub size: u64,
    pub stamp: Stamp,
    pub data: Vec<u8>,
}
pub fn read(
    host: &str,
    path: &str,
    offset: u64,
    len: u32,
    stamp: Option<Stamp>,
) -> io::Result<Part> {
    with(
        host,
        &Job::default(),
        |input, out, phase| part(input, out, path, offset, len, stamp, phase),
        || Err(io::ErrorKind::Unsupported.into()),
    )
}
fn part(
    input: &mut impl Read,
    out: &mut impl Write,
    path: &str,
    offset: u64,
    max: u32,
    stamp: Option<Stamp>,
    phase: &mut Phase,
) -> io::Result<Part> {
    *phase = Phase::Sent;
    ask(out, path, offset, max, stamp)?;
    let (size, stamp, len) = head(input, offset, max, phase)?;
    let mut data = Vec::with_capacity(len as usize);
    receive(input, &mut data, len)?;
    Ok(Part { size, stamp, data })
}
fn ask(
    out: &mut impl Write,
    path: &str,
    offset: u64,
    len: u32,
    stamp: Option<Stamp>,
) -> io::Result<()> {
    let path = path.into();
    send(
        out,
        &Request::Read {
            path,
            offset,
            len,
            stamp,
        },
    )
}
/// The size and the version of the file, and how many bytes of it follow.
fn head(
    input: &mut impl Read,
    offset: u64,
    max: u32,
    phase: &mut Phase,
) -> io::Result<(u64, Stamp, u64)> {
    let Reply::Part { size, stamp, len } = answer(input, phase)? else {
        return Err(unexpected());
    };
    let len = len as u64;
    if len != size.saturating_sub(offset).min(max as u64) {
        return Err(unexpected());
    }
    Ok((size, stamp, len))
}
/// Runs one request on a kept session, or opens one. `legacy` serves
/// endpoints that answer a single request per connection.
fn with<T>(
    host: &str,
    job: &Job,
    mut run: impl FnMut(
        &mut std::process::ChildStdout,
        &mut std::process::ChildStdin,
        &mut Phase,
    ) -> io::Result<T>,
    legacy: impl Fn() -> io::Result<T>,
) -> io::Result<T> {
    let mut retry = true;
    loop {
        job.check()?;
        let reused = take(host);
        let fresh = reused.is_none();
        let mut link = match reused {
            Some(link) => link,
            None => {
                let old = pool()
                    .legacy
                    .get(host)
                    .is_some_and(|t| t.elapsed() < LEGACY);
                if old {
                    return legacy();
                }
                match connect(host, true)? {
                    Some(link) => link,
                    None => {
                        pool().legacy.insert(host.to_owned(), Instant::now());
                        return legacy();
                    }
                }
            }
        };
        let mut phase = Phase::Idle;
        let result = run(&mut link.input, &mut link.out, &mut phase);
        match phase {
            _ if result.is_ok() => keep(host, link),
            Phase::Idle | Phase::Refused => keep(host, link),
            // A kept session may have died while idle. Reads are safe to
            // repeat, and an upload publishes only after its data arrives.
            Phase::Sent if retry && !fresh => {
                link.close();
                // The others that waited died with it.
                close_idle(host);
                retry = false;
                continue;
            }
            _ => {
                let Link {
                    proc,
                    out,
                    messages,
                    ..
                } = link;
                drop(out);
                return result.map_err(|e| explain(proc, &messages, e));
            }
        }
        return result;
    }
}
/// How long a command waits for a connection that it lost.
const PATIENCE: Duration = Duration::from_secs(300);
pub fn cli(args: &[&str]) -> io::Result<()> {
    let base = crate::profile::default_dir()?;
    let job = Job::default();
    let result = match args {
        ["share", name, perm, path] => {
            crate::private_dir(&base)?;
            return grant(&base, name, perm, Path::new(path));
        }
        #[cfg(target_os = "linux")]
        ["remember", name] => return identity::remember(&base, name),
        ["access", name, perm] => return access(&base, name, perm),
        ["list", host] => once(host, "list", "", Path::new(""), &job)?,
        [op @ ("mkdir" | "list"), host, path] => once(host, op, path, Path::new(""), &job)?,
        [op @ ("get" | "put"), host, path, local] => {
            let run = if *op == "get" { download } else { upload };
            let result = run(host, path, Path::new(local), &job, Some(PATIENCE));
            close_idle(host);
            return result;
        }
        _ => return Err(crate::invalid()),
    };
    if let Some(list) = result {
        crate::console::line(&crate::console::json(&serde_json::to_value(&list)?, false));
    }
    Ok(())
}

pub fn lock(base: &Path, name: &str) -> io::Result<fs::File> {
    let _ = crate::shares::path(base, name)?;
    let f = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(base.join(format!("storage-{name}.lock")))?;
    f.lock()?;
    Ok(f)
}
/// Takes the lock after a look at the folder. A drive that hangs would keep the
/// lock for ever, and nobody could remove the share. When somebody writes the
/// share during the look, that is newer and counts.
fn lock_after(
    base: &Path,
    name: &str,
    look: impl FnOnce() -> io::Result<()>,
) -> io::Result<fs::File> {
    let file = crate::shares::path(base, name)?;
    let written = || fs::metadata(&file)?.modified();
    let before = written()?;
    look()?;
    let lock = lock(base, name)?;
    if written()? != before {
        return Err(err(CHANGED));
    }
    Ok(lock)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_reports_why_the_endpoint_stopped() {
        struct Closed;
        impl Write for Closed {
            fn write(&mut self, data: &[u8]) -> io::Result<usize> {
                // The request passes; file data meets a closed pipe.
                if data.len() == 9 {
                    return Err(io::ErrorKind::BrokenPipe.into());
                }
                Ok(data.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let t = tempfile::tempdir().unwrap();
        let local = t.path().join("f");
        fs::write(&local, b"123456789").unwrap();
        let mut answers = vec![];
        send(&mut answers, &Reply::Ready).unwrap();
        send(&mut answers, &Reply::Error("Volume changed".into())).unwrap();
        let e = exchange(
            &mut answers.as_slice(),
            &mut Closed,
            "put",
            "f",
            &local,
            &Job::default(),
            &mut Phase::Idle,
        )
        .unwrap_err();
        assert_eq!(e.to_string(), "Volume changed");
    }
    #[test]
    fn a_transfer_is_repeated_until_the_limit_or_a_stop() {
        // Shorter than the wait before the next try.
        let limit = Some(Duration::from_millis(300));
        // What the first try does, the limit, and how many tries follow.
        for (first, limit, count) in [(0, limit, 1), (1, limit, 2), (2, None, 1)] {
            let job = Job::default();
            let mut tries = 0;
            let result = repeat("test", &job, limit, |again| {
                tries += 1;
                assert_eq!(again, tries > 1);
                match first {
                    1 if !again => job.start(1),
                    2 => job.stopped.store(true, Relaxed),
                    _ => {}
                }
                Err(io::ErrorKind::UnexpectedEof.into())
            });
            assert_eq!((result.is_err(), tries), (true, count));
        }
    }
    /// The first connection moves data. The later ones answer and break again.
    /// An upload that is slow moves data all the same.
    #[test]
    fn only_moving_data_gives_a_transfer_more_time() {
        let (t, limit) = (tempfile::tempdir().unwrap(), Duration::from_millis(2500));
        let path = t.path().join("film");
        fs::write(&path, vec![7; 200_000]).unwrap();
        for put in [false, true] {
            let (job, start) = (Job::default(), Instant::now());
            let mut tries = 0;
            let result = repeat("test", &job, Some(limit), |again| {
                tries += 1;
                if put {
                    // What this computer reads can still wait here for the network.
                    job.start(0);
                    let file = fs::File::open(&path)?;
                    Local::new(&file, &job).read_exact(&mut [0; 65536])?;
                } else {
                    job.start(if again { 65536 } else { 0 });
                    if !again {
                        let file = fs::File::create(t.path().join("part"))?;
                        Local::new(&file, &job).write_all(&[0; 65536])?;
                    }
                }
                assert!(start.elapsed() < limit * 6, "put {put}: it never ends");
                let text = "Connection reset by 10.0.0.5 port 22".into();
                let reason = Reason { said: false, text };
                Err(io::Error::new(io::ErrorKind::UnexpectedEof, reason))
            });
            assert!(lost(&result.unwrap_err()));
            // After one second, and after two more.
            assert_eq!(tries, 3, "put {put}");
        }
        let (file, job) = (fs::File::open(&path).unwrap(), Job::default());
        let crossed = |local: &mut Local| {
            local.read_exact(&mut [0; 1000]).unwrap();
            job.crossed.swap(false, Relaxed)
        };
        let mut local = Local::new(&file, &job);
        assert!(!crossed(&mut local));
        local.2 -= FILLED;
        assert!(crossed(&mut local));
        job.start(WAITING);
        assert!(crossed(&mut Local::new(&file, &job)));
    }
    #[test]
    fn a_failure_of_this_disk_is_no_lost_connection() {
        let result = Job::default().count(Err(io::ErrorKind::TimedOut.into()));
        assert!(!lost(&result.unwrap_err()));
    }
    #[test]
    fn a_broken_upload_waits_for_the_space_that_it_still_takes() {
        for (broken, end) in [(false, FULL), (true, "The transfer was stopped")] {
            let job = Job::default();
            let result = repeat("test", &job, None, |again| {
                if broken && !again {
                    job.start(1);
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                job.stopped.store(true, Relaxed);
                Err(err(FULL))
            });
            assert_eq!(result.unwrap_err().to_string(), end);
        }
    }
    fn run(dir: &Path, req: &Request, payload: &[u8]) -> io::Result<Vec<u8>> {
        let mut buf = vec![];
        send(&mut buf, req)?;
        buf.extend(payload);
        let mut out = vec![];
        let spec = crate::shares::load(crate::shares::path(dir, "test")?)?;
        Session::new(dir, "test", &spec).run(&mut buf.as_slice(), &mut out)?;
        if let Reply::Error(e) = recv(&mut &out[MAGIC.len()..], 1 << 22)? {
            return Err(err(&e));
        }
        Ok(out)
    }
    #[test]
    fn one_session_serves_many_requests() {
        let state = tempfile::tempdir().unwrap();
        let volume = tempfile::tempdir().unwrap();
        let dir = state.path();
        grant(dir, "test", "rw", volume.path()).unwrap();
        let data = b"hello";
        let mut input = vec![];
        for req in [
            Request::Session,
            Request::Mkdir("a".into()),
            Request::Get("missing".into()),
            Request::Mkdir("a".into()),
            Request::List(String::new()),
            Request::Put("a/f".into(), 5),
        ] {
            send(&mut input, &req).unwrap();
        }
        input.extend(data);
        input.extend(Sha256::digest(data));
        send(&mut input, &Request::Get("a/f".into())).unwrap();
        let spec = crate::shares::load(crate::shares::path(dir, "test").unwrap()).unwrap();
        let session = Session::new(dir, "test", &spec);
        let mut out = vec![];
        session.run(&mut input.as_slice(), &mut out).unwrap();
        let mut r = &out[MAGIC.len()..];
        let mut next = || recv::<Reply>(&mut r, 1 << 22).unwrap();
        assert!(matches!(next(), Reply::Ready));
        assert!(matches!(next(), Reply::Done));
        assert!(matches!(next(), Reply::Error(_)));
        assert!(matches!(next(), Reply::Error(_)));
        assert!(matches!(next(), Reply::List(l) if l.entries.len() == 1 && l.entries[0].folder));
        assert!(matches!(next(), Reply::Ready));
        assert!(matches!(next(), Reply::Done));
        assert!(matches!(next(), Reply::Data(5)));
        assert_eq!(&r[..5], data);
        assert_eq!(&r[5..], Sha256::digest(data).as_slice());
        // A changed grant ends the session instead of serving the old one.
        access(dir, "test", "ro").unwrap();
        let mut input = vec![];
        send(&mut input, &Request::List(String::new())).unwrap();
        assert!(session.run(&mut input.as_slice(), &mut vec![]).is_err());
    }
    #[test]
    fn confinement_and_permissions() {
        let state = tempfile::tempdir().unwrap();
        let volume = tempfile::tempdir().unwrap();
        let root = volume.path().join("测试 文件");
        fs::create_dir(&root).unwrap();
        let dir = state.path();
        grant(dir, "test", "ro", &root).unwrap();
        assert!(run(dir, &Request::Mkdir("new".into()), &[]).is_err());
        assert!(run(dir, &Request::Put("new".into(), 0), &[]).is_err());
        access(dir, "test", "rw").unwrap();
        for bad in [
            "../out",
            "/root",
            "a/..",
            "C:other",
            "a\\b",
            "dir/./file",
            "com1.txt",
            "x.",
            "nul",
            "name:stream",
            "x/",
            "",
        ] {
            assert!(run(dir, &Request::Mkdir(bad.into()), &[]).is_err(), "{bad}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(volume.path(), root.join("escape")).unwrap();
            assert!(run(dir, &Request::Mkdir("escape/other".into()), &[]).is_err());
            assert!(run(dir, &Request::Get("escape".into()), &[]).is_err());
            assert!(!volume.path().join("other").exists());
        }
        run(dir, &Request::Mkdir("新規".into()), &[]).unwrap();
        let moved = volume.path().join("moved");
        fs::rename(&root, moved).unwrap();
        fs::create_dir(&root).unwrap();
        assert!(run(dir, &Request::Mkdir("blocked".into()), &[]).is_err());
    }
    #[test]
    fn interrupted_upload_and_duplicate() {
        let state = tempfile::tempdir().unwrap();
        let volume = tempfile::tempdir().unwrap();
        let dir = state.path();
        grant(dir, "test", "rw", volume.path()).unwrap();
        let req = Request::Put("报告 한글.txt".into(), 5);
        for invalid in [b"ab".as_slice(), &[0u8; 37]] {
            assert!(run(dir, &req, invalid).is_err());
            assert_eq!(fs::read_dir(volume.path()).unwrap().count(), 0);
        }
        let data = b"hello";
        let mut body = data.to_vec();
        body.extend(Sha256::digest(data));
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|s| {
            let write = || {
                barrier.wait();
                run(dir, &req, &body).is_ok()
            };
            let a = s.spawn(write);
            let b = s.spawn(write);
            assert_ne!(a.join().unwrap(), b.join().unwrap());
        });
        assert_eq!(fs::read(volume.path().join("报告 한글.txt")).unwrap(), data);
        assert_eq!(fs::read_dir(volume.path()).unwrap().count(), 1);
        let out = run(dir, &Request::Get("报告 한글.txt".into()), &[]).unwrap();
        assert!(out.ends_with(&body));
    }
    /// The folder can be on a network drive that is slow or hangs.
    #[test]
    fn a_share_can_go_while_an_older_grant_is_completed() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        grant(t.path(), "s", "ro", d.path()).unwrap();
        let file = crate::shares::path(t.path(), "s").unwrap();
        let (rw, mut root) = decode(&fs::read_to_string(&file).unwrap()).unwrap();
        root.identity = None;
        let old = encode(rw, &root).unwrap();
        for _ in 0..20 {
            fs::write(&file, &old).unwrap();
            let held = lock(t.path(), "s").unwrap();
            std::thread::scope(|scope| {
                let job = scope.spawn(|| complete(t.path(), "s"));
                // Too short a time can only hide a fault.
                std::thread::sleep(Duration::from_millis(2));
                fs::remove_file(&file).unwrap();
                drop(held);
                let _ = job.join();
            });
            assert!(!file.exists());
        }
        fs::write(&file, &old).unwrap();
        drop(d);
        // It looks for the folder without the lock.
        let _held = lock(t.path(), "s").unwrap();
        assert!(complete(t.path(), "s").is_err());
    }
    #[test]
    fn a_client_can_be_silent_only_between_requests() {
        let state = tempfile::tempdir().unwrap();
        let volume = tempfile::tempdir().unwrap();
        let dir = state.path();
        grant(dir, "test", "rw", volume.path()).unwrap();
        let spec = crate::shares::load(crate::shares::path(dir, "test").unwrap()).unwrap();
        let (from, mut to) = io::pipe().unwrap();
        let (mut answers, mut out) = io::pipe().unwrap();
        let mut ask = move |request: &Request, data: &[u8]| {
            let mut all = vec![];
            send(&mut all, request).unwrap();
            all.extend(data);
            to.write_all(&all).unwrap();
        };
        let client = std::thread::spawn(move || {
            answers.read_exact(&mut [0; MAGIC.len()]).unwrap();
            for (request, data) in [
                (Request::Session, &b""[..]),
                (Request::Put("new".into(), 5), b"he"),
            ] {
                ask(&request, data);
                let ready = recv(&mut answers, 4096).unwrap();
                assert!(matches!(ready, Reply::Ready));
            }
            // The connection stays open.
            ask
        });
        let mut input = Input::new(from, Duration::ZERO);
        let e = Session::new(dir, "test", &spec)
            .run(&mut input, &mut out)
            .unwrap_err();
        drop(out);
        drop(client.join().unwrap());
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        assert_eq!(fs::read_dir(volume.path()).unwrap().count(), 0);
    }
}

#[cfg(all(test, feature = "desktop"))]
#[test]
fn pause_revalidate_and_remove_without_deleting_files() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let base = t.path().join("profile");
    let path = t.path().join("disk");
    fs::create_dir(&base)?;
    fs::create_dir(&path)?;
    fs::write(path.join("keep"), b"keep")?;
    grant(&base, "lab", "rw", &path)?;
    let file = crate::shares::path(&base, "lab")?;
    let original = fs::read_to_string(&file)?;
    assert_eq!(volume(original.trim_end()), Volume::Online);
    // The window can have read the grant before a session completed it.
    let (rw, mut root) = decode(&original)?;
    root.identity = None;
    let old = encode(rw, &root)?;
    change_share(&base, "lab", &old, false)?;
    let paused = fs::read_to_string(&file)?;
    assert!(decode(paused.trim_end()).is_err());
    assert!(change_share(&base, "lab", &original, true).is_err());
    assert!(crate::shares::serve(&base, "lab").is_err());
    // An older version can have paused it.
    fs::write(&file, format!("paused {old}"))?;
    change_share(&base, "lab", &format!("paused {old}"), false)?;
    assert_eq!(fs::read_to_string(&file)?, original);
    let saved = t.path().join("saved");
    fs::rename(&path, &saved)?;
    assert_eq!(volume(original.trim_end()), Volume::Offline);
    change_share(&base, "lab", &original, false)?;
    fs::create_dir(&path)?;
    assert_eq!(volume(original.trim_end()), Volume::Verify);
    assert!(change_share(&base, "lab", &paused, false).is_err());
    change_share(&base, "lab", &paused, true)?;
    assert!(!file.exists());
    assert_eq!(fs::read(saved.join("keep"))?, b"keep");
    assert!(path.exists());
    Ok(())
}
#[cfg(all(test, feature = "desktop"))]
#[test]
fn a_change_looks_at_the_folder_before_it_takes_the_lock() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let base = t.path().join("profile");
    let path = t.path().join("disk");
    fs::create_dir(&base)?;
    fs::create_dir(&path)?;
    grant(&base, "active", "ro", &path)?;
    let paused = format!(
        "paused {}",
        fs::read_to_string(crate::shares::path(&base, "active")?)?
    );
    fs::write(crate::shares::path(&base, "paused")?, &paused)?;
    fs::remove_dir(path)?;
    let _locks = [lock(&base, "active")?, lock(&base, "paused")?];
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(change_share(&base, "paused", &paused, false));
        let _ = tx.send(access(&base, "active", "rw"));
    });
    for _ in 0..2 {
        let result = rx.recv_timeout(Duration::from_secs(20));
        let e = result.expect("it waits for the lock").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }
    Ok(())
}
#[cfg(all(test, feature = "desktop"))]
#[test]
fn a_change_that_waited_for_its_folder_leaves_a_newer_share_alone() -> io::Result<()> {
    let t = tempfile::tempdir()?;
    let d = tempfile::tempdir()?;
    grant(t.path(), "lab", "ro", d.path())?;
    let file = crate::shares::path(t.path(), "lab")?;
    let text = fs::read_to_string(&file)?;
    let old = std::time::UNIX_EPOCH + Duration::from_secs(1);
    fs::File::options()
        .write(true)
        .open(&file)?
        .set_modified(old)?;
    assert!(lock_after(t.path(), "lab", || Ok(())).is_ok());
    // The user removes the share and shares the same folder again.
    let again = || {
        change_share(t.path(), "lab", &text, true)?;
        grant(t.path(), "lab", "ro", d.path())
    };
    assert!(lock_after(t.path(), "lab", again).is_err());
    assert_eq!(fs::read_to_string(&file)?, text);
    Ok(())
}
