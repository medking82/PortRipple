//! File operations over a forced SSH command; a client may keep the session
//! open for further requests. Only the local grant selects the root, and the
//! grant is checked again for every request. No raw block access, shell
//! commands, delete or overwrite requests.
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
const MAGIC: &[u8] = b"PortRipple/Files/1\n";
const PART: &str = ".portripple-part-";
fn err(msg: &str) -> io::Error {
    io::Error::other(msg)
}
fn invalid() -> io::Error {
    err("Invalid storage path or permission")
}
#[cfg(target_os = "linux")]
mod identity;
#[derive(Serialize, Deserialize, PartialEq)]
struct Root {
    path: PathBuf,
    device: u64,
    inode: u64,
    mount: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    usb: Option<String>,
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
            },
            dir,
        ))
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
        if now != *self {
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
#[cfg(feature = "desktop")]
pub fn detail(spec: &str) -> io::Result<(bool, PathBuf)> {
    decode(spec).map(|(rw, root)| (rw, root.path))
}

#[cfg(feature = "desktop")]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Volume {
    Online,
    Offline,
    Verify,
    Paused,
}
#[cfg(feature = "desktop")]
pub fn volume(spec: &str) -> Volume {
    if spec.starts_with("paused ") {
        return Volume::Paused;
    }
    match decode(spec).and_then(|(_, root)| root.verify()) {
        Ok(_) => Volume::Online,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Volume::Offline,
        Err(_) => Volume::Verify,
    }
}
#[cfg(feature = "desktop")]
pub fn change_share(base: &Path, name: &str, expected: &str, remove: bool) -> io::Result<()> {
    let file = crate::shares::path(base, name)?;
    let _lock = lock(base, name)?;
    let current = fs::read_to_string(&file)?;
    if current != expected {
        return Err(err("Share changed"));
    }
    let active = current.strip_prefix("paused ").unwrap_or(&current);
    if remove {
        return fs::remove_file(file);
    }
    let (_, root) = decode(active.trim_end())?;
    let mut next = tempfile::NamedTempFile::new_in(base)?;
    if active == current {
        write!(next, "paused ")?;
    } else {
        root.verify()?;
    }
    next.write_all(active.as_bytes())?;
    next.as_file().sync_all()?;
    next.persist(file)?;
    Ok(())
}
pub fn grant(base: &Path, name: &str, access: &str, path: &Path) -> io::Result<()> {
    mode(access)?;
    if !path.is_absolute() || path.is_symlink() {
        return Err(invalid());
    }
    let path = path.canonicalize()?;
    let state = base.canonicalize()?;
    if state.starts_with(&path) || path.starts_with(&state) {
        return Err(invalid());
    }
    let (root, _dir) = Root::open(path)?;
    #[cfg(target_os = "linux")]
    let root = Root {
        usb: identity::capture(&_dir, &root).ok(),
        ..root
    };
    let file = crate::shares::path(base, name)?;
    let mut temp = tempfile::NamedTempFile::new_in(base)?;
    writeln!(temp, "storage {access} {}", serde_json::to_string(&root)?)?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(file).map_err(|e| e.error)?;
    Ok(())
}
pub fn access(base: &Path, name: &str, access: &str) -> io::Result<()> {
    mode(access)?;
    let file = crate::shares::path(base, name)?;
    let _lock = lock(base, name)?;
    let (_, root) = decode(&crate::shares::load(file.clone())?)?;
    if access == "rw" {
        root.verify()?;
    }
    let mut next = tempfile::NamedTempFile::new_in(base)?;
    writeln!(next, "storage {access} {}", serde_json::to_string(&root)?)?;
    next.as_file().sync_all()?;
    next.persist(file)?;
    Ok(())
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
    let mut size = [0; 4];
    loop {
        match input.read(&mut size[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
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
        use rustix::fs::{RenameFlags, renameat_with};
        renameat_with(dir, part, dir, name, RenameFlags::NOREPLACE)?;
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
fn nanos(t: cap_std::time::SystemTime) -> Option<u64> {
    let t = t.into_std().duration_since(std::time::UNIX_EPOCH).ok()?;
    t.as_nanos().try_into().ok()
}
/// Opens a regular file inside the share without following links.
fn readable(root: &Root, path: &str) -> io::Result<(cap_std::fs::File, cap_std::fs::Metadata)> {
    let (parent, name) = child(path)?;
    let dir = root.folder(parent)?;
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

struct Session<'a> {
    base: &'a Path,
    name: &'a str,
    spec: &'a str,
}
impl Session<'_> {
    fn check(&self) -> io::Result<()> {
        if crate::shares::load(crate::shares::path(self.base, self.name)?)? != self.spec {
            return Err(err("Share changed"));
        }
        Ok(())
    }
    fn run(&self, input: &mut impl Read, out: &mut impl Write) -> io::Result<()> {
        let (rw, root) = decode(self.spec)?;
        out.write_all(MAGIC)?;
        out.flush()?;
        // A refused request leaves the stream in step, so the session goes on.
        // A failure once file data moves, or a changed grant, ends it.
        while let Some(request) = next(input)? {
            self.check()?;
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
                    return Err(err("File already exists"));
                }
                // Refuse now instead of filling the volume first.
                #[cfg(unix)]
                if rustix::fs::fstatvfs(&dir)
                    .is_ok_and(|v| v.f_blocks > 0 && v.f_frsize.saturating_mul(v.f_bavail) < n)
                {
                    return Err(err("Not enough space on the shared volume"));
                }
                let part = format!(
                    "{PART}{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                );
                let mut f =
                    dir.open_with(&part, OpenOptions::new().write(true).create_new(true))?;
                *moving = true;
                let result = (|| -> io::Result<()> {
                    send(out, &Reply::Ready)?;
                    receive(input, &mut f, n)?;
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
pub fn serve(base: &Path, name: &str, spec: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    if let Err(e) = (Session { base, name, spec }).run(&mut io::stdin().lock(), &mut out) {
        send(&mut out, &Reply::Error(e.to_string()))?;
    }
    Ok(())
}
fn reply(input: &mut impl Read) -> io::Result<Reply> {
    match recv(input, 4 * 1024 * 1024)? {
        Reply::Error(e) => Err(err(&e)),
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
        Reply::Error(e) => Err(err(&e)),
        r => Ok(r),
    }
}
fn exchange(
    input: &mut impl Read,
    out: &mut impl Write,
    op: &str,
    remote: &str,
    local: &Path,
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
            if local.try_exists()? {
                return Err(err("Destination already exists"));
            }
            let parent = local
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            let mut f = tempfile::NamedTempFile::new_in(parent)?;
            *phase = Phase::Sent;
            send(out, &Request::Get(remote.into()))?;
            if let Reply::Data(n) = answer(input, phase)? {
                receive(input, &mut f, n)?;
                f.as_file().sync_all()?;
                f.persist_noclobber(local).map_err(|e| e.error)?;
                return Ok(None);
            }
        }
        "put" => {
            if !local.is_file() || local.is_symlink() {
                return Err(invalid());
            }
            let mut f = fs::File::open(local)?;
            let meta = f.metadata()?;
            *phase = Phase::Sent;
            send(out, &Request::Put(remote.into(), meta.len()))?;
            if let Reply::Ready = answer(input, phase)? {
                let hash = match transfer(&mut f, out, meta.len()) {
                    // The endpoint stopped reading. It says why before it closes.
                    Err(e) if e.kind() == io::ErrorKind::BrokenPipe => {
                        return Err(reply(input).err().unwrap_or(e));
                    }
                    hash => hash?,
                };
                if f.metadata()?.modified()? != meta.modified()? {
                    return Err(err("Source changed during upload"));
                }
                out.write_all(&hash)?;
                out.flush()?;
                if let Reply::Done = reply(input)? {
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
    *phase = Phase::Moving;
    Err(err("Unexpected storage response"))
}

/// An open SSH session to one storage endpoint.
struct Link {
    proc: std::process::Child,
    input: std::process::ChildStdout,
    out: std::process::ChildStdin,
    since: Instant,
}
impl Link {
    fn close(self) {
        let Link { mut proc, out, .. } = self;
        drop(out);
        let _ = proc.kill();
        let _ = proc.wait();
    }
    fn alive(&mut self) -> bool {
        self.since.elapsed() < IDLE && matches!(self.proc.try_wait(), Ok(None))
    }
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
    stale.into_iter().for_each(Link::close);
    found
}
/// Closes the sessions that wait for the next request.
#[cfg(feature = "desktop")]
pub fn close_idle(host: &str) {
    let idle = pool().idle.remove(host).unwrap_or_default();
    idle.into_iter().for_each(Link::close);
}
fn keep(host: &str, mut link: Link) {
    link.since = Instant::now();
    let mut p = pool();
    let links = p.idle.entry(host.to_owned()).or_default();
    if links.len() >= SPARE {
        drop(p);
        return link.close();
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
        stale.into_iter().for_each(Link::close);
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
        .spawn()?;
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
        .map_err(|_| err("Storage handshake timed out"))
        .and_then(|r| r);
    match result {
        Ok((input, out, true)) => Ok(Some(Link {
            proc,
            input,
            out,
            since: Instant::now(),
        })),
        failed => {
            let _ = proc.kill();
            let _ = proc.wait();
            failed.map(|_| None)
        }
    }
}
/// One request on its own SSH session, for endpoints before 0.3.4.
fn once(host: &str, op: &str, path: &str, local: &Path) -> io::Result<Option<Listing>> {
    let link = connect(host, false)?.ok_or_else(invalid)?;
    let Link {
        mut proc,
        mut input,
        mut out,
        ..
    } = link;
    let result = exchange(&mut input, &mut out, op, path, local, &mut Phase::Idle);
    drop(out);
    if result.is_err() {
        let _ = proc.kill();
    }
    let status = proc.wait()?;
    if result.is_ok() && !status.success() {
        return Err(err("SSH connection failed"));
    }
    result
}
pub fn remote(host: &str, op: &str, path: &str, local: &Path) -> io::Result<Option<Listing>> {
    // A kept session may have ended without the client noticing yet, and a
    // folder must not be created twice, so mkdir always gets its own session.
    if op == "mkdir" {
        return once(host, op, path, local);
    }
    with(
        host,
        |input, out, phase| exchange(input, out, op, path, local, phase),
        || once(host, op, path, local),
    )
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
    let request = Request::Read {
        path: path.into(),
        offset,
        len: max,
        stamp,
    };
    send(out, &request)?;
    let Reply::Part { size, stamp, len } = answer(input, phase)? else {
        return Err(err("Unexpected storage response"));
    };
    if len as u64 != size.saturating_sub(offset).min(max as u64) {
        return Err(err("Unexpected storage response"));
    }
    let mut data = Vec::with_capacity(len as usize);
    receive(input, &mut data, len as u64)?;
    Ok(Part { size, stamp, data })
}
/// Runs one request on a kept session, or opens one. `legacy` serves
/// endpoints that answer a single request per connection.
fn with<T>(
    host: &str,
    mut run: impl FnMut(
        &mut std::process::ChildStdout,
        &mut std::process::ChildStdin,
        &mut Phase,
    ) -> io::Result<T>,
    legacy: impl Fn() -> io::Result<T>,
) -> io::Result<T> {
    let mut retry = true;
    loop {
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
                retry = false;
                continue;
            }
            _ => link.close(),
        }
        return result;
    }
}
pub fn cli(args: &[&str]) -> io::Result<()> {
    let base = crate::profile::default_dir()?;
    let result = match args {
        ["share", name, perm, path] => {
            crate::private_dir(&base)?;
            return grant(&base, name, perm, Path::new(path));
        }
        #[cfg(target_os = "linux")]
        ["remember", name] => return identity::remember(&base, name),
        ["access", name, perm] => return access(&base, name, perm),
        ["list", host] => once(host, "list", "", Path::new(""))?,
        [op @ ("mkdir" | "list"), host, path] => once(host, op, path, Path::new(""))?,
        [op @ ("get" | "put"), host, path, local] => once(host, op, path, Path::new(local))?,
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
            &mut Phase::Idle,
        )
        .unwrap_err();
        assert_eq!(e.to_string(), "Volume changed");
    }
    fn run(dir: &Path, req: &Request, payload: &[u8]) -> io::Result<Vec<u8>> {
        let mut buf = vec![];
        send(&mut buf, req)?;
        buf.extend(payload);
        let mut out = vec![];
        let spec = crate::shares::load(crate::shares::path(dir, "test")?)?;
        Session {
            base: dir,
            name: "test",
            spec: &spec,
        }
        .run(&mut buf.as_slice(), &mut out)?;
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
        let session = Session {
            base: dir,
            name: "test",
            spec: &spec,
        };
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
    change_share(&base, "lab", &original, false)?;
    let paused = fs::read_to_string(&file)?;
    assert!(decode(paused.trim_end()).is_err());
    assert!(change_share(&base, "lab", &original, true).is_err());
    assert!(crate::shares::serve(&base, "lab").is_err());
    change_share(&base, "lab", &paused, false)?;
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
