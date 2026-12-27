//! Per-mount DAV adapter. Only the paired SSH endpoint sees the exported path.
use super::cache::Cache;
use crate::storage::{self, Listing};
use bytes::{Buf, Bytes};
use dav_server::{davpath::DavPath, fs::*};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, Weak},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
/// How long a request waits for a lost connection before it fails. macOS drops
/// a volume that gives no answer for 75 seconds, and Windows gives up after 60.
const PATIENCE: Duration = Duration::from_secs(if cfg!(windows) { 50 } else { 60 });
/// The same for the rest of a file, once a program has read or written a part.
const REST: Duration = Duration::from_secs(if cfg!(windows) { 50 } else { 300 });
/// How long the half file of a broken upload can take the space for the next try.
/// The other computer removes it after two minutes.
/// Windows gives up before that.
const HELD: Duration = Duration::from_secs(if cfg!(windows) { 0 } else { 180 });
/// This error stands for a lost connection and for nothing else.
pub(super) const LOST: FsError = FsError::GeneralFailure;
/// When a client last went away without the answer it waited for.
static GONE: Mutex<Option<Instant>> = Mutex::new(None);
/// Whether that was a moment ago. The volume that disappears then was dropped
/// by the system and not by the person.
#[cfg(target_os = "macos")]
pub(super) fn gave_up() -> bool {
    locked(&GONE).is_some_and(|t| t.elapsed() < Duration::from_secs(20))
}
/// Waits for something that a client needs.
pub(super) async fn needed<F: Future>(work: F) -> F::Output {
    struct Waiting;
    impl Drop for Waiting {
        fn drop(&mut self) {
            *locked(&GONE) = Some(Instant::now());
        }
    }
    let waiting = Waiting;
    let result = work.await;
    std::mem::forget(waiting);
    result
}
pub(super) fn locked<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
/// Runs a request in the background. If the connection is lost, it runs again
/// until `limit` is over, with `true` for a repeat. `again` tells that an earlier
/// process has already tried.
pub(super) async fn patient<T: Send + 'static>(
    host: &str,
    limit: Duration,
    mut again: bool,
    run: impl Fn(bool) -> io::Result<T> + Send + Sync + 'static,
) -> io::Result<T> {
    let run = Arc::new(run);
    let mut start = Instant::now();
    let mut full = None;
    let mut wait = Duration::from_millis(500);
    let mut lost = false;
    loop {
        let (host, run) = (host.to_owned(), run.clone());
        let job = move || {
            let result = run(again);
            super::status::heard(&result);
            if result.as_ref().is_err_and(storage::lost) {
                // Sessions that wait for a request died with this one.
                storage::close_idle(&host);
            }
            result
        };
        let result = tokio::task::spawn_blocking(job).await;
        let result = result.map_err(io::Error::other)?;
        // The time that a large file was on its way does not count. Windows
        // counts it.
        if !cfg!(windows) && limit >= REST && !lost && result.as_ref().is_err_and(storage::lost) {
            (start, lost) = (Instant::now(), true);
        }
        match result {
            Err(e) if storage::lost(&e) && start.elapsed() < limit => {}
            Err(e)
                if again
                    && e.to_string() == storage::FULL
                    && full.get_or_insert_with(Instant::now).elapsed() < HELD => {}
            result => return result,
        }
        tokio::time::sleep(wait).await;
        let most = if start.elapsed() < REST { 5 } else { 30 };
        wait = (wait * 2).min(Duration::from_secs(most));
        again = true;
    }
}
/// The answer to a request that failed. LOST stands for a lost connection only.
fn failed(e: &io::Error, refused: FsError) -> FsError {
    if storage::lost(e) { LOST } else { refused }
}
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}
fn name(uri: &hyper::Uri, prefix: &str) -> Option<String> {
    let mut path = DavPath::new(uri.path()).ok()?;
    path.set_prefix(prefix).ok()?;
    relative(&path).ok().map(str::to_owned)
}
/// macOS and Windows first send a new file without content.
const EMPTY_FIRST: bool = cfg!(any(target_os = "macos", windows));
/// How long a new file can stay empty before it is sent like that. A program
/// may create a file first and open it again to fill it.
const EMPTY: Duration = Duration::from_secs(if cfg!(windows) { 10 } else { 120 });
/// Windows sets the attributes of a file that it copied once more, just after
/// the file has arrived.
const JUST_SENT: Duration = Duration::from_secs(5);

/// A new file that the other computer does not have yet.
#[derive(Clone, Debug)]
struct New {
    /// When a program last opened or closed it.
    time: Instant,
    open: bool,
    /// Its content did not arrive, and the program knows. It must not arrive
    /// empty later.
    failed: bool,
    /// The folder with what programs have written so far.
    data: Option<PathBuf>,
}
impl New {
    fn empty() -> Self {
        Self {
            time: Instant::now(),
            open: false,
            failed: false,
            data: None,
        }
    }
    fn item(&self, name: &str) -> Item {
        let file = self.data.as_ref().map(|dir| dir.join("data"));
        let meta = file.and_then(|file| file.metadata().ok());
        let time = meta.as_ref().and_then(|m| m.modified().ok());
        let time = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
        Item {
            name: name.to_owned(),
            folder: false,
            size: meta.map_or(0, |m| m.len()),
            modified: time.map(|t| t.as_nanos() as u64),
        }
    }
}
/// Attributes that macOS keeps in a second file. Without them it does not copy
/// the first one. They stay in memory, and only for as long as the volume.
#[derive(Debug, Default)]
struct Notes(VecDeque<(String, Bytes, SystemTime)>);
impl Notes {
    const ONE: u64 = 4 << 20;
    const ALL: usize = 32 << 20;
    /// Whether the name is one of theirs.
    fn has(name: &str) -> bool {
        cfg!(target_os = "macos") && split(name).1.starts_with("._")
    }
    fn get(&self, name: &str) -> Option<(Bytes, Item)> {
        let note = self.0.iter().find(|n| n.0 == name)?;
        Some((note.1.clone(), Self::item(note)))
    }
    fn item((name, data, time): &(String, Bytes, SystemTime)) -> Item {
        let time = time.duration_since(UNIX_EPOCH).unwrap_or_default();
        Item {
            name: split(name).1.to_owned(),
            folder: false,
            size: data.len() as u64,
            modified: Some(time.as_nanos() as u64),
        }
    }
    /// macOS forgets a file that is missing in the list of its folder.
    fn list(&self, folder: &str) -> Vec<Item> {
        let here = |n: &&(String, Bytes, SystemTime)| split(&n.0).0 == folder;
        self.0.iter().filter(here).map(Self::item).collect()
    }
    fn set(&mut self, name: &str, data: Bytes) {
        self.0.retain(|n| n.0 != name);
        self.0.push_back((name.to_owned(), data, SystemTime::now()));
        while self.0.iter().map(|n| n.1.len()).sum::<usize>() > Self::ALL {
            self.0.pop_front();
        }
    }
}
#[derive(Clone, Debug)]
pub(super) struct Bridge {
    pub(super) host: String,
    pub(super) writable: bool,
    /// New files on macOS. A program can still have one of them open.
    pending: Arc<Mutex<HashMap<String, New>>>,
    /// New files that have just arrived at the other computer.
    sent: Arc<Mutex<HashMap<String, Instant>>>,
    notes: Arc<Mutex<Notes>>,
    cache: Cache,
    /// The files that are being read.
    open: Arc<Mutex<HashMap<String, Weak<Source>>>>,
}

fn relative(path: &DavPath) -> FsResult<&str> {
    let name = std::str::from_utf8(path.as_bytes())
        .map_err(|_| FsError::Forbidden)?
        .trim_matches('/');
    if name.rsplit('/').next() == Some("._.") {
        return Err(FsError::NotFound);
    }
    if !name.is_empty() && !name.split('/').all(storage::safe_name) {
        return Err(FsError::Forbidden);
    }
    Ok(name)
}
pub(super) fn writable_name(path: &str) -> bool {
    !path.is_empty()
        && !path.split('/').any(|p| {
            p.starts_with("._")
                || matches!(
                    p.to_ascii_lowercase().as_str(),
                    ".ds_store"
                        | ".spotlight-v100"
                        | ".trashes"
                        | ".fseventsd"
                        | "desktop.ini"
                        | "thumbs.db"
                        | ".temporaryitems"
                        | ".documentrevisions-v100"
                        | ".trash"
                )
                || p.starts_with(".Trash-")
        })
}
impl Bridge {
    pub(super) fn new(host: String, writable: bool) -> Self {
        Self {
            host,
            writable,
            pending: Default::default(),
            sent: Default::default(),
            notes: Default::default(),
            cache: Default::default(),
            open: Default::default(),
        }
    }
    async fn list(&self, path: &str) -> FsResult<Arc<Listing>> {
        let (host, name) = (self.host.clone(), path.to_owned());
        let ask = async move {
            let at = host.clone();
            let list = move |_| storage::remote(&at, "list", &name, Path::new(""));
            let list = patient(&host, Duration::ZERO, false, list).await;
            let list = list.map_err(|e| failed(&e, FsError::Forbidden))?;
            list.ok_or(FsError::Forbidden)
        };
        self.cache.get(path, ask).await
    }
    /// Whether a file must not be opened for writing. macOS asks for a lock
    /// first. It reports a write that is refused later as done, and `mv` then
    /// deletes the original.
    pub(super) async fn refuses(&self, uri: &hyper::Uri, prefix: &str) -> bool {
        let Some(name) = name(uri, prefix) else {
            return false;
        };
        // Only the metadata files of the system get past this without a refusal.
        if !writable_name(&name) || self.touch(&name, true) {
            return false;
        }
        let result = self.allow_create(&name).await;
        result.is_err_and(|e| e != LOST)
    }
    /// A program closed a file that it wrote. It is complete now.
    pub(super) async fn closed(&self, uri: &hyper::Uri, prefix: &str) {
        let Some(name) = name(uri, prefix) else {
            return;
        };
        self.touch(&name, false);
        #[cfg(target_os = "macos")]
        if let Some(dir) = self.written(&name) {
            let _ = super::unsent::send(self.clone(), dir, &name).await;
        }
    }
    fn touch(&self, name: &str, open: bool) -> bool {
        let mut pending = locked(&self.pending);
        let new = pending.get_mut(name).map(|new| {
            (new.time, new.open) = (Instant::now(), open);
        });
        new.is_some()
    }
    fn written(&self, name: &str) -> Option<PathBuf> {
        locked(&self.pending).get(name)?.data.clone()
    }
    /// Keeps what a program has written, until the file is on its way. A program
    /// can write the start of a file, make sure that it is stored, and go on.
    /// Returns whether the program is still writing.
    #[cfg(target_os = "macos")]
    fn hold(&self, name: &str, dir: PathBuf) -> bool {
        let mut pending = locked(&self.pending);
        let new = pending.entry(name.to_owned()).or_insert_with(New::empty);
        if let Some(old) = new.data.replace(dir)
            && new.open
        {
            let _ = std::fs::remove_dir_all(old);
        }
        new.open
    }
    /// The other computer has the file, or does not take it.
    #[cfg(target_os = "macos")]
    pub(super) async fn delivered(&self, name: &str, dir: &Path) {
        self.changed(name).await;
        let mut pending = locked(&self.pending);
        if pending.get(name).and_then(|new| new.data.as_deref()) == Some(dir) {
            pending.remove(name);
        }
    }
    /// The change of a file or folder has arrived.
    pub(super) async fn changed(&self, path: &str) {
        self.cache.forget(split(path).0).await;
    }
    // Finder creates a placeholder and looks it up before sending file data.
    // Keep these probes local: uploading an empty file now would reserve the
    // name permanently on a create-only share.
    fn placeholders(&self, path: &str) -> Vec<Item> {
        locked(&self.pending)
            .iter()
            .map(|(name, new)| (split(name), new))
            .filter(|((parent, _), _)| *parent == path)
            .map(|((_, name), new)| new.item(name))
            .collect()
    }
    fn placeholder(&self, path: &str) -> Option<Item> {
        let pending = locked(&self.pending);
        pending.get(path).map(|new| new.item(split(path).1))
    }
    /// Whether this is a new file that the other computer does not have.
    pub(super) fn new_here(&self, uri: &hyper::Uri, prefix: &str) -> bool {
        name(uri, prefix).is_some_and(|name| locked(&self.pending).contains_key(&name))
    }
    /// Whether a program here still makes this file, or finished a moment ago.
    pub(super) fn made_here(&self, uri: &hyper::Uri, prefix: &str) -> bool {
        name(uri, prefix).is_some_and(|name| {
            locked(&self.pending).contains_key(&name)
                || locked(&self.sent)
                    .get(&name)
                    .is_some_and(|time| time.elapsed() < JUST_SENT)
        })
    }
    /// Sends a new file that stays empty.
    async fn settle(self, name: String) {
        let new = || locked(&self.pending).get(&name).cloned();
        while let Some(new) = new() {
            if new.data.is_none() && !new.open && new.time.elapsed() >= EMPTY {
                return self.send_empty(&name).await;
            }
            tokio::time::sleep(EMPTY / 20).await;
        }
    }
    async fn send_empty(&self, name: &str) {
        let failed = |new: &New| new.failed;
        if locked(&self.pending).get(name).is_some_and(failed) {
            locked(&self.pending).remove(name);
            return;
        }
        let empty = || {
            let temp = super::stage(&self.host)?;
            File::create_new(temp.path().join("data"))?;
            Ok::<_, io::Error>(temp)
        };
        if let Ok(temp) = empty() {
            let _ = self.send(name, temp).await;
        }
    }
    /// Sends a file that is complete. On macOS it stays on this computer until
    /// it has arrived. Elsewhere the program waits, and hears of a failure.
    async fn send(&self, name: &str, temp: tempfile::TempDir) -> FsResult<()> {
        #[cfg(target_os = "macos")]
        {
            let dir = super::unsent::keep(temp, name).map_err(|e| local_error(&e))?;
            if self.hold(name, dir.clone()) {
                return Ok(());
            }
            super::unsent::send(self.clone(), dir, name).await
        }
        #[cfg(not(target_os = "macos"))]
        {
            if let Some(new) = locked(&self.pending).get_mut(name) {
                new.failed = true;
            }
            let (at, to) = (self.host.clone(), name.to_owned());
            let from = temp.path().join("data");
            let put = move |again| storage::put(&at, &to, &from, again);
            let result = patient(&self.host, REST, false, put).await;
            self.changed(name).await;
            if result.is_ok() {
                locked(&self.pending).remove(name);
                let mut sent = locked(&self.sent);
                sent.retain(|_, time| time.elapsed() < JUST_SENT);
                sent.insert(name.to_owned(), Instant::now());
            }
            result.map_err(|e| failed(&e, FsError::Forbidden))
        }
    }
    /// Sends all that nobody has closed, because the volume is gone.
    #[cfg(not(target_os = "linux"))]
    pub(super) async fn finish(&self) {
        let names: Vec<_> = locked(&self.pending).keys().cloned().collect();
        for name in names {
            self.touch(&name, false);
            #[cfg(target_os = "macos")]
            if let Some(dir) = self.written(&name) {
                let _ = super::unsent::send(self.clone(), dir, &name).await;
                continue;
            }
            self.send_empty(&name).await;
        }
    }
    async fn allow_create(&self, path: &str) -> FsResult<()> {
        if !self.writable || !writable_name(path) {
            return Err(FsError::Forbidden);
        }
        let (parent, name) = split(path);
        let check = |list: &Listing| {
            if !list.writable {
                Err(FsError::Forbidden)
            } else if list.entries.iter().any(|e| e.name == name) {
                Err(FsError::Exists)
            } else {
                Ok(())
            }
        };
        // The other side decides in the end. Only a refusal needs a new listing.
        if check(&*self.list(parent).await?).is_ok() {
            return Ok(());
        }
        self.cache.forget(parent).await;
        check(&*self.list(parent).await?)
    }
    /// Opens a file to read all of it, or the bytes that a request asks for.
    async fn read(&self, name: &str, range: Option<(u64, Option<u64>)>) -> FsResult<Remote> {
        let (from, end) = range.unwrap_or((0, None));
        let len = end.map_or(FIRST as u64, |end| end - from);
        let first = len.min(storage::MAX_PART as u64) as u32;
        let list = self.list(split(name).0).await?;
        let entry = list.entries.iter().find(|e| e.name == split(name).1);
        let now = entry.map(|e| (e.bytes, e.modified.unwrap_or(0)));
        let known = locked(&self.open).get(name).and_then(Weak::upgrade);
        // A program that reads one version must not get a piece of another one.
        let same = |s: &Source| range.is_some() || now == Some((s.size, s.stamp.0));
        let source = match known {
            Some(source) if same(&source) => source,
            _ => {
                let part = fetch(&self.host, name, from, first, None, PATIENCE).await?;
                let mut open = locked(&self.open);
                open.retain(|_, source| source.strong_count() > 0);
                let known = open.get(name).and_then(Weak::upgrade);
                let version = (part.size, part.stamp);
                let source = known.filter(|s| (s.size, s.stamp) == version);
                let source = source.unwrap_or_else(|| {
                    let source = Arc::new(Source {
                        host: self.host.clone(),
                        name: name.to_owned(),
                        size: part.size,
                        stamp: part.stamp,
                        parts: Default::default(),
                    });
                    open.insert(name.to_owned(), Arc::downgrade(&source));
                    source
                });
                source.add(from, part.data.into());
                source
            }
        };
        Ok(Remote {
            limit: end.unwrap_or(u64::MAX).min(source.size),
            source,
            pos: 0,
            start: 0,
            block: Bytes::new(),
            next: None,
            first,
            step: first,
        })
    }
}

#[derive(Clone, Debug, Default)]
struct Item {
    name: String,
    folder: bool,
    size: u64,
    modified: Option<u64>,
}
impl From<&storage::Entry> for Item {
    fn from(e: &storage::Entry) -> Self {
        Self {
            name: e.name.clone(),
            folder: e.folder,
            size: e.bytes,
            modified: e.modified,
        }
    }
}
impl DavMetaData for Item {
    fn len(&self) -> u64 {
        self.size
    }
    fn is_dir(&self) -> bool {
        self.folder
    }
    fn modified(&self) -> FsResult<SystemTime> {
        self.modified
            .map(|n| UNIX_EPOCH + Duration::from_nanos(n))
            .ok_or(FsError::NotImplemented)
    }
    fn etag(&self) -> Option<String> {
        let time = self.modified.filter(|_| !self.folder)?;
        Some(format!("{time:x}-{:x}", self.size))
    }
}
impl DavDirEntry for Item {
    fn name(&self) -> Vec<u8> {
        self.name.as_bytes().to_vec()
    }
    fn metadata(&self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move { Ok(Box::new(self.clone()) as Box<dyn DavMetaData>) })
    }
}

impl DavFileSystem for Bridge {
    fn get_quota(&self) -> FsFuture<'_, (u64, Option<u64>)> {
        Box::pin(async move {
            let (total, free) = self
                .list("")
                .await?
                .capacity
                .ok_or(FsError::NotImplemented)?;
            Ok((total.saturating_sub(free), Some(total)))
        })
    }
    fn metadata<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, Box<dyn DavMetaData>> {
        Box::pin(async move {
            let path = relative(path)?;
            let item = if path.is_empty() {
                self.list("").await?;
                Item {
                    folder: true,
                    ..Default::default()
                }
            } else if let Some((_, item)) = locked(&self.notes).get(path) {
                item
            } else {
                let (parent, name) = split(path);
                let list = self.list(parent).await?;
                match list.entries.iter().find(|e| e.name == name) {
                    Some(e) => e.into(),
                    None => self.placeholder(path).ok_or(FsError::NotFound)?,
                }
            };
            Ok(Box::new(item) as Box<dyn DavMetaData>)
        })
    }
    fn read_dir<'a>(
        &'a self,
        path: &'a DavPath,
        _: ReadDirMeta,
    ) -> FsFuture<'a, FsStream<Box<dyn DavDirEntry>>> {
        Box::pin(async move {
            let path = relative(path)?;
            let list = self.list(path).await?;
            let mut items: Vec<Item> = list.entries.iter().map(Item::from).collect();
            for item in self.placeholders(path) {
                if !list.entries.iter().any(|e| e.name == item.name) {
                    items.push(item);
                }
            }
            items.extend(locked(&self.notes).list(path));
            let entries = items
                .into_iter()
                .map(|e| Ok(Box::new(e) as Box<dyn DavDirEntry>));
            Ok(Box::pin(futures_lite::stream::iter(entries)) as FsStream<Box<dyn DavDirEntry>>)
        })
    }
    fn create_dir<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move {
            let path = relative(path)?;
            self.allow_create(path).await?;
            let (host, name) = (self.host.clone(), path.to_owned());
            let create = move |again| storage::folder(&host, &name, again);
            let result = patient(&self.host, PATIENCE, false, create).await;
            self.changed(path).await;
            result.map_err(|e| failed(&e, FsError::Forbidden))
        })
    }
    /// Windows deletes a new file again if its copy was stopped.
    fn remove_file<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move {
            let gone = locked(&self.pending).remove(relative(path)?);
            gone.map(drop).ok_or(FsError::Forbidden)
        })
    }
    fn open<'a>(
        &'a self,
        path: &'a DavPath,
        options: OpenOptions,
    ) -> FsFuture<'a, Box<dyn DavFile>> {
        Box::pin(async move {
            let name = relative(path)?;
            // Refuse a write only once its body has arrived. Answering first
            // closes the connection mid-upload, and the macOS WebDAV client
            // then treats the server as gone and drops the volume.
            let note = Notes::has(name);
            let refused = if !options.write {
                None
            } else if options.append || !self.writable || !note && !writable_name(name) {
                Some(FsError::Forbidden)
            } else if cfg!(target_os = "macos") {
                // The lock was refused if need be. The program does not learn
                // of a refusal now, so the other side has to see the file.
                None
            } else {
                // If nobody can tell now, the other side decides at the end.
                self.allow_create(name).await.err().filter(|e| *e != LOST)
            };
            let known = locked(&self.notes).get(name).map(|(data, _)| data);
            let local = known.is_some() || self.placeholder(name).is_some();
            if !options.write && !local && self.list(split(name).0).await?.ranges {
                let range = RANGE.try_with(|r| *r).ok().flatten();
                return Ok(Box::new(self.read(name, range).await?) as Box<dyn DavFile>);
            }
            let temp = super::stage(&self.host).map_err(|e| local_error(&e))?;
            let path = temp.path().join("data");
            let written = self.written(name).filter(|_| !options.write);
            let file = if options.write {
                File::create_new(&path)
            } else if let Some(dir) = written {
                File::open(dir.join("data"))
            } else if local {
                std::fs::write(&path, known.unwrap_or_default()).and_then(|()| File::open(path))
            } else {
                let (at, from, to) = (self.host.clone(), name.to_owned(), path.clone());
                let get = move |_| storage::remote(&at, "get", &from, &to);
                let result = patient(&self.host, REST, false, get).await;
                result.map_err(|e| failed(&e, FsError::NotFound))?;
                File::open(path)
            };
            Ok(Box::new(Staged {
                file: file.map_err(|e| local_error(&e))?,
                temp: Some(temp),
                bridge: self.clone(),
                name: name.to_owned(),
                options,
                refused,
            }) as Box<dyn DavFile>)
        })
    }
}

tokio::task_local! {
    /// The bytes that a request asks for. "The rest" has no end.
    pub(super) static RANGE: Option<(u64, Option<u64>)>;
}
/// First request for a file. It also returns the current size and version, so
/// a small file needs one round trip.
const FIRST: u32 = 64 << 10;
/// How many bytes of a file stay in memory while it is being read.
const KEPT: u64 = 32 << 20;
/// The stamp makes a repeat safe: it gives the same version of the file.
async fn fetch(
    host: &str,
    name: &str,
    offset: u64,
    len: u32,
    stamp: Option<storage::Stamp>,
    limit: Duration,
) -> FsResult<storage::Part> {
    let (at, name) = (host.to_owned(), name.to_owned());
    let read = move |_| storage::read(&at, &name, offset, len, stamp);
    let part = patient(host, limit, false, read).await;
    part.map_err(|e| failed(&e, FsError::NotFound))
}
/// One version of a file that is being read. macOS asks for a whole file and
/// for pieces of it at the same time, so all requests share what has arrived.
#[derive(Debug)]
struct Source {
    host: String,
    name: String,
    size: u64,
    stamp: storage::Stamp,
    parts: Mutex<VecDeque<Arc<Piece>>>,
}
#[derive(Debug)]
struct Piece {
    start: u64,
    end: u64,
    data: tokio::sync::OnceCell<FsResult<Bytes>>,
}
impl Piece {
    fn has(&self, pos: u64) -> bool {
        (self.start..self.end).contains(&pos)
    }
}
impl Source {
    /// The part with the byte at `pos`. A new one gets at most `len` bytes and
    /// ends where a known one begins.
    fn piece(&self, pos: u64, len: u32) -> Arc<Piece> {
        let mut parts = locked(&self.parts);
        parts.retain(|p| !matches!(p.data.get(), Some(Err(_))));
        if let Some(piece) = parts.iter().find(|p| p.has(pos)) {
            return piece.clone();
        }
        let known = parts.iter().map(|p| p.start).filter(|start| *start > pos);
        let end = known.min().unwrap_or(self.size).min(pos + len as u64);
        Self::insert(&mut parts, pos, end, Default::default())
    }
    /// Keeps a part that is there already.
    fn add(&self, start: u64, data: Bytes) {
        let end = start + data.len() as u64;
        if end > start {
            let data = tokio::sync::OnceCell::new_with(Some(Ok(data)));
            Self::insert(&mut locked(&self.parts), start, end, data);
        }
    }
    fn insert(
        parts: &mut VecDeque<Arc<Piece>>,
        start: u64,
        end: u64,
        data: tokio::sync::OnceCell<FsResult<Bytes>>,
    ) -> Arc<Piece> {
        let piece = Arc::new(Piece { start, end, data });
        parts.push_back(piece.clone());
        while parts.iter().map(|p| p.end - p.start).sum::<u64>() > KEPT {
            parts.pop_front();
        }
        piece
    }
    /// All readers of a part wait for the same request. If the one that started
    /// it goes away, another one goes on.
    async fn load(&self, piece: &Piece) -> FsResult<Bytes> {
        let ask = || async {
            let (start, len) = (piece.start, (piece.end - piece.start) as u32);
            let stamp = Some(self.stamp);
            let part = fetch(&self.host, &self.name, start, len, stamp, REST).await?;
            Ok(part.data.into())
        };
        piece.data.get_or_init(ask).await.clone()
    }
}
/// A part that is fetched ahead, unless its reader goes away.
#[derive(Debug)]
struct Ahead {
    piece: Arc<Piece>,
    job: tokio::task::JoinHandle<()>,
}
impl Drop for Ahead {
    fn drop(&mut self) {
        self.job.abort();
    }
}
/// A request that reads a file in parts. Nothing is stored on this disk.
#[derive(Debug)]
struct Remote {
    source: Arc<Source>,
    pos: u64,
    /// The end of what this request asks for.
    limit: u64,
    /// The part in memory and its offset.
    block: Bytes,
    start: u64,
    /// The following part, requested while the current one is being read.
    next: Option<Ahead>,
    first: u32,
    step: u32,
}
impl Remote {
    fn end(&self) -> u64 {
        self.start + self.block.len() as u64
    }
    async fn read(&mut self, count: usize) -> FsResult<Bytes> {
        if self.pos >= self.source.size || count == 0 {
            return Ok(Bytes::new());
        }
        if !(self.start..self.end()).contains(&self.pos) {
            let ahead = self.next.take().filter(|ahead| ahead.piece.has(self.pos));
            let piece = match &ahead {
                Some(ahead) => ahead.piece.clone(),
                // The start, or a jump, for example to the index of a video.
                None => {
                    self.step = self.first;
                    self.source.piece(self.pos, self.step)
                }
            };
            let block = needed(async {
                let block = self.source.load(&piece).await;
                let end = |b: &Bytes| piece.start + b.len() as u64;
                let block = block.ok().filter(|b| self.pos < end(b));
                match block {
                    // macOS takes the end of the answer for the end of the file,
                    // and a copy looks complete. Without an end it reports an
                    // error, and drops the volume, after 75 seconds.
                    None if cfg!(target_os = "macos") => std::future::pending().await,
                    block => block.ok_or(FsError::Forbidden),
                }
            });
            (self.start, self.block) = (piece.start, block.await?);
        }
        let at = (self.pos - self.start) as usize;
        let n = count.min(self.block.len() - at);
        self.pos += n as u64;
        // Past the middle the reader is likely to go on. Fetch ahead in
        // growing steps so that large copies do not wait for round trips.
        let end = self.end();
        if self.next.is_none() && at + n > self.block.len() / 2 && end < self.limit {
            self.step = self.step.saturating_mul(4).min(storage::MAX_PART);
            let len = (self.limit - end).min(self.step as u64) as u32;
            let piece = self.source.piece(end, len);
            let (source, part) = (self.source.clone(), piece.clone());
            let job = tokio::spawn(async move {
                let _ = source.load(&part).await;
            });
            self.next = Some(Ahead { piece, job });
        }
        Ok(self.block.slice(at..at + n))
    }
}
impl DavFile for Remote {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move {
            Ok(Box::new(Item {
                name: self.source.name.clone(),
                folder: false,
                size: self.source.size,
                modified: Some(self.source.stamp.0),
            }) as Box<dyn DavMetaData>)
        })
    }
    fn write_buf(&mut self, _: Box<dyn Buf + Send>) -> FsFuture<'_, ()> {
        Box::pin(async { Err(FsError::Forbidden) })
    }
    fn write_bytes(&mut self, _: Bytes) -> FsFuture<'_, ()> {
        Box::pin(async { Err(FsError::Forbidden) })
    }
    fn read_bytes(&mut self, count: usize) -> FsFuture<'_, Bytes> {
        Box::pin(self.read(count))
    }
    fn seek(&mut self, pos: SeekFrom) -> FsFuture<'_, u64> {
        Box::pin(async move {
            self.pos = match pos {
                SeekFrom::Start(n) => Some(n),
                SeekFrom::Current(n) => self.pos.checked_add_signed(n),
                SeekFrom::End(n) => self.source.size.checked_add_signed(n),
            }
            .ok_or(FsError::Forbidden)?;
            Ok(self.pos)
        })
    }
    fn flush(&mut self) -> FsFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

/// A file on this disk: an upload, or a download from an older endpoint.
#[derive(Debug)]
struct Staged {
    file: File,
    /// None once the upload began.
    temp: Option<tempfile::TempDir>,
    bridge: Bridge,
    name: String,
    options: OpenOptions,
    /// Set when the write is refused; its data is read and dropped.
    refused: Option<FsError>,
}
impl DavFile for Staged {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move {
            Ok(Box::new(Item {
                name: self.name.clone(),
                folder: false,
                size: self.file.metadata().map_err(|e| local_error(&e))?.len(),
                modified: None,
            }) as Box<dyn DavMetaData>)
        })
    }
    fn write_buf(&mut self, buf: Box<dyn Buf + Send>) -> FsFuture<'_, ()> {
        Box::pin(async move {
            if self.refused.is_none() {
                io::copy(&mut buf.reader(), &mut self.file).map_err(|e| local_error(&e))?;
            }
            Ok(())
        })
    }
    fn write_bytes(&mut self, buf: Bytes) -> FsFuture<'_, ()> {
        Box::pin(async move {
            if self.refused.is_none() {
                self.file.write_all(&buf).map_err(|e| local_error(&e))?;
            }
            Ok(())
        })
    }
    fn read_bytes(&mut self, count: usize) -> FsFuture<'_, Bytes> {
        Box::pin(async move {
            let mut buf = vec![0; count.min(1024 * 1024)];
            let n = self.file.read(&mut buf).map_err(|e| local_error(&e))?;
            buf.truncate(n);
            Ok(buf.into())
        })
    }
    fn seek(&mut self, pos: SeekFrom) -> FsFuture<'_, u64> {
        Box::pin(async move {
            if self.options.write && pos != SeekFrom::Start(0) {
                return Err(FsError::Forbidden);
            }
            self.file.seek(pos).map_err(|e| local_error(&e))
        })
    }
    fn flush(&mut self) -> FsFuture<'_, ()> {
        Box::pin(async move {
            if let Some(e) = self.refused {
                return Err(e);
            }
            if !self.options.write {
                return Ok(());
            }
            self.file.flush().map_err(|e| local_error(&e))?;
            let len = self.file.metadata().map_err(|e| local_error(&e))?.len();
            if self.options.size.is_some_and(|n| n != len) {
                return Err(FsError::Forbidden);
            }
            let note = Notes::has(&self.name);
            if EMPTY_FIRST && len == 0 && !note && self.bridge.written(&self.name).is_none() {
                let mut pending = locked(&self.bridge.pending);
                if pending.insert(self.name.clone(), New::empty()).is_none() {
                    tokio::spawn(self.bridge.clone().settle(self.name.clone()));
                }
                return Ok(());
            }
            let temp = self.temp.take().ok_or(FsError::Forbidden)?;
            if note {
                if len > Notes::ONE {
                    return Err(FsError::Forbidden);
                }
                let data = std::fs::read(temp.path().join("data")).map_err(|e| local_error(&e))?;
                locked(&self.bridge.notes).set(&self.name, data.into());
                return Ok(());
            }
            self.bridge.send(&self.name, temp).await
        })
    }
}

fn local_error(e: &io::Error) -> FsError {
    match e.kind() {
        io::ErrorKind::StorageFull => FsError::InsufficientStorage,
        _ => FsError::Forbidden,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// macOS and Windows first send a new file without content. On a share
    /// that only takes new files, its name must stay free for the content.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn a_new_file_waits_for_its_content() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let bridge = Bridge::new("unused".into(), true);
        let empty = Listing {
            capacity: None,
            writable: true,
            entries: vec![storage::Entry {
                name: "old".into(),
                folder: false,
                bytes: 1,
                modified: None,
            }],
            ranges: true,
            unreadable: 0,
        };
        let known = rt.block_on(bridge.cache.get("", async { Ok(empty) }));
        assert!(known.is_ok());
        let handler = crate::mount::handler(&bridge, "/t").unwrap();
        let serve = crate::mount::connections(
            listener,
            handler,
            bridge.clone(),
            "/t".into(),
            port,
            Duration::from_secs(5),
        );
        rt.spawn(serve);
        let ask = |method: &str, name: &str, body: &str| {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            let len = body.len();
            let head = format!("{method} /t/{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}");
            let request = format!("{head}\r\nContent-Length: {len}\r\n\r\n{body}");
            stream.write_all(request.as_bytes()).unwrap();
            let mut answer = [0; 12];
            stream.read_exact(&mut answer).unwrap();
            let status = str::from_utf8(&answer[9..]).unwrap();
            status.parse::<u16>().unwrap()
        };
        let lock = r#"<?xml version="1.0"?><D:lockinfo xmlns:D="DAV:"><D:lockscope><D:exclusive/></D:lockscope><D:locktype><D:write/></D:locktype></D:lockinfo>"#;
        assert_eq!(ask("HEAD", "film", ""), 404);
        assert_eq!(ask("PUT", "film", ""), 201);
        assert_eq!(ask("HEAD", "film", ""), 200);
        assert_eq!(bridge.placeholders("").len(), 1);
        assert_eq!(ask("LOCK", "film", lock), 200);
        // Windows deletes a file again if its copy was stopped, and reports a
        // copy as failed if nobody takes the times.
        let or = |windows, other| if cfg!(windows) { windows } else { other };
        let times = r#"<?xml version="1.0"?><D:propertyupdate xmlns:D="DAV:" xmlns:Z="urn:schemas-microsoft-com:"><D:set><D:prop><Z:Win32LastModifiedTime>Fri, 25 Dec 2026 05:00:00 GMT</Z:Win32LastModifiedTime></D:prop></D:set></D:propertyupdate>"#;
        assert_eq!(ask("PUT", "other", ""), 201);
        assert_eq!(ask("PROPPATCH", "other", times), or(207, 405));
        assert_eq!(ask("DELETE", "other", ""), or(204, 405));
        assert_eq!(ask("DELETE", "none", ""), or(403, 405));
        assert_eq!(bridge.placeholders("").len(), or(1, 2) as usize);
        // Windows may not take the read-only bit away from a file that is
        // already there. New files and the times of old ones still pass.
        if cfg!(windows) {
            let attributes = times.replace(
                "<Z:Win32LastModifiedTime>Fri, 25 Dec 2026 05:00:00 GMT</Z:Win32LastModifiedTime>",
                "<Z:Win32FileAttributes>00000020</Z:Win32FileAttributes>",
            );
            assert_eq!(ask("PROPPATCH", "old", &attributes), 403);
            // "film" is locked above.
            assert_eq!(ask("PUT", "fresh", ""), 201);
            assert_eq!(ask("PROPPATCH", "fresh", &attributes), 207);
            assert_ne!(ask("PROPPATCH", "old", times), 403);
        }
        // Windows learns which files it must not change: not the one that
        // still waits for its content.
        if cfg!(windows) {
            let body = r#"<?xml version="1.0"?><D:propfind xmlns:D="DAV:" xmlns:Z="urn:schemas-microsoft-com:"><D:prop><Z:Win32FileAttributes/></D:prop></D:propfind>"#;
            let attributes = |name: &str| {
                let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
                let len = body.len();
                let head = format!("PROPFIND /t/{name} HTTP/1.1\r\nHost: 127.0.0.1:{port}");
                let request = format!(
                    "{head}\r\nDepth: 0\r\nConnection: close\r\nContent-Length: {len}\r\n\r\n{body}"
                );
                stream.write_all(request.as_bytes()).unwrap();
                let mut answer = String::new();
                stream.read_to_string(&mut answer).unwrap();
                answer
            };
            assert!(attributes("old").contains(">00000021<"));
            assert!(attributes("film").contains(">00000020<"));
        }
    }
    #[test]
    fn refused_write_takes_its_body_then_fails() {
        let temp = tempfile::tempdir().unwrap();
        let mut file = Staged {
            file: File::create_new(temp.path().join("data")).unwrap(),
            temp: Some(temp),
            bridge: Bridge::new("unused".into(), true),
            name: "exists".into(),
            options: OpenOptions {
                write: true,
                ..Default::default()
            },
            refused: Some(FsError::Exists),
        };
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(async {
            file.write_bytes(Bytes::from(vec![0; 1 << 20]))
                .await
                .unwrap();
            file.write_buf(Box::new(Bytes::from_static(b"more")))
                .await
                .unwrap();
            assert!(matches!(file.flush().await, Err(FsError::Exists)));
        });
        assert_eq!(file.file.metadata().unwrap().len(), 0);
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_stays_here_until_its_program_closes_it() {
        let temp = tempfile::tempdir().unwrap();
        let bridge = Bridge::new("unused".into(), true);
        let part = |name: &str, len: usize| {
            let dir = temp.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join("data"), vec![0; len]).unwrap();
            dir
        };
        let size = || bridge.placeholder("sub/film").map(|item| item.size);
        locked(&bridge.pending).insert("sub/film".into(), New::empty());
        assert_eq!(size(), Some(0));
        assert!(bridge.touch("sub/film", true));
        // The start of the file, and then all of it.
        let (start, all) = (part("start", 3), part("all", 6));
        assert!(bridge.hold("sub/film", start.clone()));
        assert_eq!(size(), Some(3));
        assert!(bridge.hold("sub/film", all.clone()));
        assert_eq!((size(), start.exists()), (Some(6), false));
        assert_eq!(bridge.placeholders("sub")[0].name, "film");
        assert!(bridge.touch("sub/film", false));
        assert_eq!(bridge.written("sub/film"), Some(all.clone()));
        // Another file with this name is on its way. That one is not over.
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(bridge.delivered("sub/film", &start));
        assert_eq!(size(), Some(6));
        rt.block_on(bridge.delivered("sub/film", &all));
        assert_eq!(size(), None);
    }
    #[cfg(not(windows))]
    #[test]
    fn a_broken_upload_waits_for_the_space_that_it_still_holds() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let send = |again, answers: Vec<io::Result<()>>| {
            let answers = Mutex::new(answers.into_iter());
            let next = move |_| locked(&answers).next().unwrap();
            rt.block_on(patient("unused", REST, again, next))
        };
        let full = || Err(io::Error::other(storage::FULL));
        let lost = Err(io::ErrorKind::UnexpectedEof.into());
        assert!(send(false, vec![full(), Ok(())]).is_err());
        assert!(send(false, vec![lost, full(), Ok(())]).is_ok());
        // An earlier process can have left the part.
        assert!(send(true, vec![full(), Ok(())]).is_ok());
    }
    #[test]
    fn attributes_stay_in_memory() {
        let mut notes = Notes::default();
        notes.set("sub/._film", "old".into());
        notes.set("sub/._film", "new".into());
        notes.set("._other", "x".into());
        assert_eq!(notes.get("sub/._film").unwrap().0, "new");
        assert_eq!(notes.get("sub/._film").unwrap().1.size, 3);
        assert!(notes.get("._film").is_none());
        let names = |folder| notes.list(folder).into_iter().map(|item| item.name);
        assert_eq!(names("sub").collect::<Vec<_>>(), ["._film"]);
        assert_eq!(names("").collect::<Vec<_>>(), ["._other"]);
        // The oldest go first.
        for n in 0..Notes::ALL / Notes::ONE as usize {
            let data = vec![0; Notes::ONE as usize];
            notes.set(&format!("._{n}"), data.into());
        }
        assert!(notes.get("._other").is_none());
        assert!(notes.get("._0").is_some());
        assert_eq!(Notes::has("a/._b"), cfg!(target_os = "macos"));
        assert!(!Notes::has("._a/b"));
    }
    #[test]
    fn validates_dav_components_and_rejects_system_writes() {
        let mut p = DavPath::new("/token/disk/one%20two/%E7%9B%AE/").unwrap();
        p.set_prefix("/token/disk").unwrap();
        assert_eq!(relative(&p).unwrap(), "one two/目");
        assert!(writable_name("one two/目"));
        assert!(matches!(
            relative(&DavPath::new("/._.").unwrap()),
            Err(FsError::NotFound)
        ));
        assert!(relative(&DavPath::new("/a/CON.txt").unwrap()).is_err());
        for name in [
            "",
            "a/.DS_Store",
            "a/._test",
            ".Trash-1000/new",
            "desktop.ini",
            "Thumbs.db",
            ".Spotlight-V100/x",
        ] {
            assert!(!writable_name(name));
        }
    }
}
