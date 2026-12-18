//! Per-mount DAV adapter. Only the paired SSH endpoint sees the exported path.
use crate::storage::{self, Listing};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};
type Pending = Arc<Mutex<HashMap<String, Instant>>>;
use bytes::{Buf, Bytes};
use dav_server::{davpath::DavPath, fs::*};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    time::SystemTime,
};

#[derive(Clone, Debug)]
pub(super) struct Bridge {
    host: String,
    writable: bool,
    pending: Pending,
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
        }
    }
    async fn list(&self, path: &str) -> FsResult<Listing> {
        let host = self.host.clone();
        let path = path.to_owned();
        blocking(move || {
            storage::remote(&host, "list", &path, Path::new(""))
                .map_err(|_| FsError::GeneralFailure)?
                .ok_or(FsError::GeneralFailure)
        })
        .await
    }
    // Finder creates a placeholder and looks it up before sending file data.
    // Keep these probes local: uploading an empty file now would reserve the
    // name permanently on a create-only share.
    async fn visible(&self, path: &str) -> FsResult<Listing> {
        let mut list = self.list(path).await?;
        let mut pending = self.pending.lock().map_err(|_| FsError::GeneralFailure)?;
        pending.retain(|_, time| time.elapsed().as_secs() < 120);
        for entry in pending.keys() {
            let (parent, name) = entry.rsplit_once('/').unwrap_or(("", entry));
            if parent == path && !list.entries.iter().any(|e| e.name == name) {
                list.entries.push(storage::Entry {
                    name: name.to_owned(),
                    folder: false,
                    bytes: 0,
                });
            }
        }
        Ok(list)
    }
    async fn allow_create(&self, path: &str) -> FsResult<()> {
        if !self.writable || !writable_name(path) {
            return Err(FsError::Forbidden);
        }
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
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

#[derive(Clone, Debug)]
struct Item {
    name: String,
    folder: bool,
    size: u64,
}
impl From<storage::Entry> for Item {
    fn from(e: storage::Entry) -> Self {
        Self {
            name: e.name,
            folder: e.folder,
            size: e.bytes,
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
        Err(FsError::NotImplemented)
    }
    fn etag(&self) -> Option<String> {
        None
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
                    name: String::new(),
                    folder: true,
                    size: 0,
                }
            } else {
                let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
                self.visible(parent)
                    .await?
                    .entries
                    .into_iter()
                    .find(|e| e.name == name)
                    .ok_or(FsError::NotFound)?
                    .into()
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
            let entries = self
                .visible(relative(path)?)
                .await?
                .entries
                .into_iter()
                .map(|e| Ok(Box::new(Item::from(e)) as Box<dyn DavDirEntry>));
            Ok(Box::pin(futures_lite::stream::iter(entries)) as FsStream<Box<dyn DavDirEntry>>)
        })
    }
    fn create_dir<'a>(&'a self, path: &'a DavPath) -> FsFuture<'a, ()> {
        Box::pin(async move {
            let path = relative(path)?.to_owned();
            self.allow_create(&path).await?;
            let host = self.host.clone();
            blocking(move || {
                storage::remote(&host, "mkdir", &path, Path::new(""))
                    .map(|_| ())
                    .map_err(|_| FsError::Forbidden)
            })
            .await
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
            let pending = self.pending.clone();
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
                    refused,
                }) as Box<dyn DavFile>)
            })
            .await
        })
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
            blocking(move || {
                storage::remote(&host, "put", &name, &path)
                    .map(|_| ())
                    .map_err(|_| FsError::Forbidden)
            })
            .await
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
