//! Per-mount DAV adapter. Only the paired SSH endpoint sees the exported path.
use crate::storage::{self, Listing};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
type Pending = Arc<Mutex<HashMap<String, Instant>>>;
use bytes::{Buf, Bytes};
use dav_server::{davpath::DavPath, fs::*};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
/// How long a folder listing answers further lookups. File managers ask for
/// the same folder many times in a row, and each question costs a round trip.
const FRESH: Duration = Duration::from_secs(2);
type Slot = Arc<tokio::sync::Mutex<Option<(Instant, Arc<Listing>)>>>;
#[derive(Clone, Default)]
struct Cache(Arc<Mutex<HashMap<String, Slot>>>);
impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Cache")
    }
}
impl Cache {
    fn slot(&self, path: &str) -> Slot {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= 64 && !map.contains_key(path) {
            // A slot in use has another owner or a fresh listing.
            map.retain(|_, s| {
                Arc::strong_count(s) > 1
                    || s.try_lock()
                        .is_ok_and(|v| v.as_ref().is_some_and(|(t, _)| t.elapsed() < FRESH))
            });
        }
        map.entry(path.to_owned()).or_default().clone()
    }
    /// Answers from the last listing. Waiters share one request, so a burst
    /// of lookups asks the server once.
    async fn get<F>(&self, path: &str, fetch: impl FnOnce() -> F) -> FsResult<Arc<Listing>>
    where
        F: Future<Output = FsResult<Listing>>,
    {
        let slot = self.slot(path);
        let mut slot = slot.lock().await;
        if let Some((time, list)) = &*slot
            && time.elapsed() < FRESH
        {
            return Ok(list.clone());
        }
        *slot = None;
        let list = Arc::new(fetch().await?);
        *slot = Some((Instant::now(), list.clone()));
        Ok(list)
    }
    /// Waits for a listing in progress, which may predate the change.
    async fn forget(&self, path: &str) {
        *self.slot(path).lock().await = None;
    }
}
fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

#[derive(Clone, Debug)]
pub(super) struct Bridge {
    host: String,
    writable: bool,
    pending: Pending,
    cache: Cache,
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
fn writable_name(path: &str) -> bool {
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
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> FsResult<T> + Send + 'static,
) -> FsResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| FsError::GeneralFailure)?
}
impl Bridge {
    pub(super) fn new(host: String, writable: bool) -> Self {
        Self {
            host,
            writable,
            pending: Default::default(),
            cache: Default::default(),
        }
    }
    async fn list(&self, path: &str) -> FsResult<Arc<Listing>> {
        let host = self.host.clone();
        let name = path.to_owned();
        let fetch = || {
            blocking(move || {
                storage::remote(&host, "list", &name, Path::new(""))
                    .map_err(|_| FsError::GeneralFailure)?
                    .ok_or(FsError::GeneralFailure)
            })
        };
        self.cache.get(path, fetch).await
    }
    // Finder creates a placeholder and looks it up before sending file data.
    // Keep these probes local: uploading an empty file now would reserve the
    // name permanently on a create-only share.
    fn placeholders(&self, path: &str) -> FsResult<Vec<Item>> {
        let mut pending = self.pending.lock().map_err(|_| FsError::GeneralFailure)?;
        pending.retain(|_, time| time.elapsed().as_secs() < 120);
        Ok(pending
            .keys()
            .map(|p| split(p))
            .filter(|(parent, _)| *parent == path)
            .map(|(_, name)| Item {
                name: name.to_owned(),
                ..Default::default()
            })
            .collect())
    }
    async fn allow_create(&self, path: &str) -> FsResult<()> {
        if !self.writable || !writable_name(path) {
            return Err(FsError::Forbidden);
        }
        let (parent, name) = split(path);
        self.cache.forget(parent).await;
        let list = self.list(parent).await?;
        if !list.writable {
            return Err(FsError::Forbidden);
        }
        if list.entries.iter().any(|e| e.name == name) {
            return Err(FsError::Exists);
        }
        Ok(())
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
            } else {
                let (parent, name) = split(path);
                let list = self.list(parent).await?;
                match list.entries.iter().find(|e| e.name == name) {
                    Some(e) => e.into(),
                    None => self
                        .placeholders(parent)?
                        .into_iter()
                        .find(|e| e.name == name)
                        .ok_or(FsError::NotFound)?,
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
            for item in self.placeholders(path)? {
                if !list.entries.iter().any(|e| e.name == item.name) {
                    items.push(item);
                }
            }
            let entries = items
                .into_iter()
                .map(|e| Ok(Box::new(e) as Box<dyn DavDirEntry>));
            Ok(Box::pin(futures_lite::stream::iter(entries)) as FsStream<Box<dyn DavDirEntry>>)
        })
    }
    fn create_dir<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move {
            let path = relative(path)?.to_owned();
            self.allow_create(&path).await?;
            let host = self.host.clone();
            let parent = split(&path).0.to_owned();
            let result = blocking(move || {
                storage::remote(&host, "mkdir", &path, Path::new(""))
                    .map(|_| ())
                    .map_err(|_| FsError::Forbidden)
            })
            .await;
            self.cache.forget(&parent).await;
            result
        })
    }
    fn open<'a>(
        &'a self,
        path: &'a DavPath,
        options: OpenOptions,
    ) -> FsFuture<'a, Box<dyn DavFile>> {
        Box::pin(async move {
            let name = relative(path)?.to_owned();
            let host = self.host.clone();
            // Refuse a write only once its body has arrived. Answering first
            // closes the connection mid-upload, and the macOS WebDAV client
            // then treats the server as gone and drops the volume.
            let refused = if !options.write {
                None
            } else if options.append {
                Some(FsError::Forbidden)
            } else {
                self.allow_create(&name).await.err()
            };
            if !options.write
                && self.list(split(&name).0).await?.ranges
                && !self
                    .placeholders(split(&name).0)?
                    .iter()
                    .any(|e| e.name == split(&name).1)
            {
                let part = fetch(&host, &name, 0, FIRST, None)
                    .await
                    .map_err(|_| FsError::NotFound)?;
                return Ok(Box::new(Remote {
                    host,
                    name,
                    size: part.size,
                    stamp: part.stamp,
                    pos: 0,
                    start: 0,
                    block: part.data.into(),
                    next: None,
                    step: FIRST,
                }) as Box<dyn DavFile>);
            }
            let pending = self.pending.clone();
            let cache = self.cache.clone();
            blocking(move || {
                let mut builder = tempfile::Builder::new();
                builder.prefix("portripple-");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    builder.permissions(std::fs::Permissions::from_mode(0o700));
                }
                let temp = builder.tempdir().map_err(local_error)?;
                let path = temp.path().join("data");
                let file = if options.write {
                    File::create_new(&path).map_err(local_error)?
                } else {
                    if pending
                        .lock()
                        .map_err(|_| FsError::GeneralFailure)?
                        .get(&name)
                        .is_some_and(|t| t.elapsed().as_secs() < 120)
                    {
                        File::create_new(&path).map_err(local_error)?;
                    } else {
                        storage::remote(&host, "get", &name, &path)
                            .map_err(|_| FsError::NotFound)?;
                    }
                    File::open(path).map_err(local_error)?
                };
                Ok(Box::new(Staged {
                    file,
                    temp,
                    host,
                    name,
                    options,
                    pending,
                    cache,
                    refused,
                }) as Box<dyn DavFile>)
            })
            .await
        })
    }
}

/// First request for a file. It also returns the current size and version, so
/// a small file needs one round trip.
const FIRST: u32 = 64 << 10;
type Fetch = tokio::task::JoinHandle<FsResult<storage::Part>>;
fn fetch(
    host: &str,
    name: &str,
    offset: u64,
    len: u32,
    stamp: Option<storage::Stamp>,
) -> impl Future<Output = FsResult<storage::Part>> + Send + 'static {
    let (host, name) = (host.to_owned(), name.to_owned());
    blocking(move || {
        storage::read(&host, &name, offset, len, stamp).map_err(|_| FsError::GeneralFailure)
    })
}
/// A file read in parts. Nothing is stored on the client's disk.
#[derive(Debug)]
struct Remote {
    host: String,
    name: String,
    size: u64,
    stamp: storage::Stamp,
    pos: u64,
    /// The part in memory and its offset.
    block: Bytes,
    start: u64,
    /// The following part, requested while the current one is being read.
    next: Option<(u64, Fetch)>,
    step: u32,
}
impl Remote {
    fn fetch(
        &self,
        offset: u64,
        len: u32,
    ) -> impl Future<Output = FsResult<storage::Part>> + Send + 'static {
        fetch(&self.host, &self.name, offset, len, Some(self.stamp))
    }
    fn end(&self) -> u64 {
        self.start + self.block.len() as u64
    }
    async fn read(&mut self, count: usize) -> FsResult<Bytes> {
        if self.pos >= self.size || count == 0 {
            return Ok(Bytes::new());
        }
        if !(self.start..self.end()).contains(&self.pos) {
            let part = match self.next.take() {
                Some((offset, job)) if offset == self.pos => {
                    job.await.map_err(|_| FsError::GeneralFailure)??
                }
                // A jump, for example to the index of a video.
                _ => {
                    self.step = FIRST;
                    self.fetch(self.pos, self.step).await?
                }
            };
            if part.data.is_empty() {
                return Err(FsError::GeneralFailure);
            }
            self.start = self.pos;
            self.block = part.data.into();
        }
        let at = (self.pos - self.start) as usize;
        let n = count.min(self.block.len() - at);
        self.pos += n as u64;
        // Past the middle the reader is likely to go on. Fetch ahead in
        // growing steps so that large copies do not wait for round trips.
        if self.next.is_none() && at + n > self.block.len() / 2 && self.end() < self.size {
            self.step = self.step.saturating_mul(4).min(storage::MAX_PART);
            let job = tokio::spawn(self.fetch(self.end(), self.step));
            self.next = Some((self.end(), job));
        }
        Ok(self.block.slice(at..at + n))
    }
}
impl DavFile for Remote {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move {
            Ok(Box::new(Item {
                name: self.name.clone(),
                folder: false,
                size: self.size,
                modified: Some(self.stamp.0),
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
                SeekFrom::End(n) => self.size.checked_add_signed(n),
            }
            .ok_or(FsError::GeneralFailure)?;
            Ok(self.pos)
        })
    }
    fn flush(&mut self) -> FsFuture<'_, ()> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Debug)]
struct Staged {
    file: File,
    temp: tempfile::TempDir,
    host: String,
    name: String,
    options: OpenOptions,
    pending: Pending,
    cache: Cache,
    /// Set when the write is refused; its data is read and dropped.
    refused: Option<FsError>,
}
impl DavFile for Staged {
    fn metadata(&mut self) -> FsFuture<'_, Box<dyn DavMetaData>> {
        Box::pin(async move {
            Ok(Box::new(Item {
                name: self.name.clone(),
                folder: false,
                size: self.file.metadata().map_err(local_error)?.len(),
                modified: None,
            }) as Box<dyn DavMetaData>)
        })
    }
    fn write_buf(&mut self, buf: Box<dyn Buf + Send>) -> FsFuture<'_, ()> {
        Box::pin(async move {
            if self.refused.is_some() {
                return Ok(());
            }
            std::io::copy(&mut buf.reader(), &mut self.file).map_err(local_error)?;
            Ok(())
        })
    }
    fn write_bytes(&mut self, buf: Bytes) -> FsFuture<'_, ()> {
        Box::pin(async move {
            if self.refused.is_some() {
                return Ok(());
            }
            self.file.write_all(&buf).map_err(local_error)?;
            Ok(())
        })
    }
    fn read_bytes(&mut self, count: usize) -> FsFuture<'_, Bytes> {
        Box::pin(async move {
            let mut buf = vec![0; count.min(1024 * 1024)];
            let n = self.file.read(&mut buf).map_err(local_error)?;
            buf.truncate(n);
            Ok(buf.into())
        })
    }
    fn seek(&mut self, pos: SeekFrom) -> FsFuture<'_, u64> {
        Box::pin(async move {
            if self.options.write && pos != SeekFrom::Start(0) {
                return Err(FsError::Forbidden);
            }
            self.file.seek(pos).map_err(local_error)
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
            self.file.flush().map_err(local_error)?;
            let len = self.file.metadata().map_err(local_error)?.len();
            if self.options.size.is_some_and(|n| n != len) {
                return Err(FsError::GeneralFailure);
            }
            // Finder probes a new file with an empty PUT before its actual content.
            if cfg!(target_os = "macos") && len == 0 {
                let mut entries = self.pending.lock().map_err(|_| FsError::GeneralFailure)?;
                entries.retain(|_, time| time.elapsed().as_secs() < 120);
                if entries.len() >= 256 && !entries.contains_key(&self.name) {
                    return Err(FsError::InsufficientStorage);
                }
                entries.insert(self.name.clone(), Instant::now());
                return Ok(());
            }
            self.pending
                .lock()
                .map_err(|_| FsError::GeneralFailure)?
                .remove(&self.name);
            let host = self.host.clone();
            let name = self.name.clone();
            let path = self.temp.path().join("data");
            let result = blocking(move || {
                storage::remote(&host, "put", &name, &path)
                    .map(|_| ())
                    .map_err(|_| FsError::Forbidden)
            })
            .await;
            self.cache.forget(split(&self.name).0).await;
            result
        })
    }
}

fn local_error(err: std::io::Error) -> FsError {
    match err.kind() {
        std::io::ErrorKind::StorageFull => FsError::InsufficientStorage,
        _ => FsError::GeneralFailure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_write_takes_its_body_then_fails() {
        let temp = tempfile::tempdir().unwrap();
        let mut file = Staged {
            file: File::create_new(temp.path().join("data")).unwrap(),
            temp,
            host: "unused".into(),
            name: "exists".into(),
            options: OpenOptions {
                write: true,
                ..Default::default()
            },
            pending: Default::default(),
            cache: Default::default(),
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
