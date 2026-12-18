//! One file operation per forced SSH command. Only the local grant selects
//! the root. No raw block access, shell commands, delete or overwrite requests.
use cap_fs_ext::{DirExt, FollowSymlinks, MetadataExt, OpenOptionsFollowExt};
use cap_std::{
    ambient_authority,
    fs::{Dir, OpenOptions},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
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
    let (_, root) = decode(active.trim_end())?;
    if remove {
        return fs::remove_file(file);
    }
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
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Entry {
    pub name: String,
    pub folder: bool,
    pub bytes: u64,
}
#[derive(Serialize, Deserialize, Debug)]
pub struct Listing {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<(u64, u64)>,
    pub writable: bool,
    pub entries: Vec<Entry>,
}
#[derive(Serialize, Deserialize, Debug)]
enum Reply {
    List(Listing),
    Data(u64),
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
        let request: Request = recv(input, 8192)?;
        self.check()?;
        match request {
            Request::List(path) => {
                let dir = root.folder(&path)?;
                let mut entries = vec![];
                for entry in dir.entries()? {
                    let entry = entry?;
                    let Ok(name) = entry.file_name().into_string() else {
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
                    }),
                )
            }
            Request::Get(path) => {
                let (parent, name) = child(&path)?;
                let dir = root.folder(parent)?;
                if !dir.symlink_metadata(name)?.is_file() {
                    return Err(invalid());
                }
                let mut f = dir.open_with(
                    name,
                    OpenOptions::new().read(true).follow(FollowSymlinks::No),
                )?;
                let meta = f.metadata()?;
                if !meta.is_file() || meta.dev() != dir.dir_metadata()?.dev() || meta.nlink() != 1 {
                    return Err(invalid());
                }
                send(out, &Reply::Data(meta.len()))?;
                let hash = transfer(&mut f, out, meta.len())?;
                if f.metadata()?.modified()? != meta.modified()? {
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
fn exchange(
    input: &mut impl Read,
    out: &mut impl Write,
    op: &str,
    remote: &str,
    local: &Path,
) -> io::Result<Option<Listing>> {
    match op {
        "list" => {
            send(out, &Request::List(remote.into()))?;
            if let Reply::List(list) = reply(input)? {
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
            send(out, &Request::Get(remote.into()))?;
            if let Reply::Data(n) = reply(input)? {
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
            send(out, &Request::Put(remote.into(), meta.len()))?;
            if let Reply::Ready = reply(input)? {
                let hash = transfer(&mut f, out, meta.len())?;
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
            send(out, &Request::Mkdir(remote.into()))?;
            if let Reply::Done = reply(input)? {
                return Ok(None);
            }
        }
        _ => return Err(invalid()),
    }
    Err(err("Unexpected storage response"))
}
pub fn remote(host: &str, op: &str, path: &str, local: &Path) -> io::Result<Option<Listing>> {
    let mut proc = crate::ssh(host)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = proc.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let _ = tx.send((|| -> io::Result<_> {
            let mut header = [0; MAGIC.len()];
            input.read_exact(&mut header)?;
            if header != MAGIC {
                return Err(err("Not a PortRipple storage endpoint"));
            }
            Ok(input)
        })());
    });
    let result = rx
        .recv_timeout(std::time::Duration::from_secs(15))
        .map_err(|_| err("Storage handshake timed out"))
        .and_then(|stream| {
            exchange(
                &mut stream?,
                &mut proc.stdin.take().unwrap(),
                op,
                path,
                local,
            )
        });
    if result.is_err() {
        let _ = proc.kill();
    }
    let status = proc.wait()?;
    if result.is_ok() && !status.success() {
        return Err(err("SSH connection failed"));
    }
    result
}
pub fn cli(args: &[&str]) -> io::Result<()> {
    let base = crate::profile::default_dir()?;
    let result = match args {
        ["share", name, perm, path] => {
            let mut b = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(0o700);
            }
            b.recursive(true).create(&base)?;
            return grant(&base, name, perm, Path::new(path));
        }
        #[cfg(target_os = "linux")]
        ["remember", name] => return identity::remember(&base, name),
        ["access", name, perm] => return access(&base, name, perm),
        ["list", host] => remote(host, "list", "", Path::new(""))?,
        [op @ ("mkdir" | "list"), host, path] => remote(host, op, path, Path::new(""))?,
        [op @ ("get" | "put"), host, path, local] => remote(host, op, path, Path::new(local))?,
        _ => return Err(crate::invalid()),
    };
    if let Some(list) = result {
        println!("{}", serde_json::to_string(&list)?);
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
        Ok(out)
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
