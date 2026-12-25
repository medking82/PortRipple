//! Uploads on macOS. The system drops a request that takes longer than a minute
//! or two and tells the program that the file is saved. The file therefore stays
//! here until the other computer has it, also when this process ends.
use super::fs::{Bridge, patient, writable_name};
use crate::storage;
use dav_server::fs::{FsError, FsResult};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
/// The name of the file in the share. It is written last, so a file without it
/// is not complete.
const NAME: &str = "name";

pub(super) fn folder(host: &str) -> io::Result<PathBuf> {
    let profile = crate::profile::default_dir()?;
    Ok(profile.join("unsent").join(host))
}
/// The files in `folder` that wait for the other computer.
fn waiting(folder: &Path) -> Vec<(PathBuf, String)> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let read = |dir: PathBuf| Some((fs::read_to_string(dir.join(NAME)).ok()?, dir));
    let found = entries.filter_map(|e| read(e.path()));
    found.map(|(name, dir)| (dir, name)).collect()
}
pub(super) fn count(host: &str) -> usize {
    folder(host).map_or(0, |folder| waiting(&folder).len())
}
/// Marks a file as complete. From here on it is not lost.
pub(super) fn keep(temp: tempfile::TempDir, name: &str) -> io::Result<PathBuf> {
    fs::write(temp.path().join(NAME), name)?;
    Ok(temp.keep())
}
/// Sends a file. The caller can go away meanwhile.
pub(super) async fn send(bridge: Bridge, dir: PathBuf, name: &str) -> FsResult<()> {
    let Some(sending) = Sending::new(&dir) else {
        // A second upload would need the same space again.
        while super::fs::locked(&SENDING).contains(&dir) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        return Ok(());
    };
    let job = deliver(bridge, sending, name.to_owned(), false);
    tokio::spawn(job).await.map_err(|_| FsError::Forbidden)?
}
/// Sends what an earlier worker left.
pub(super) fn resume(bridge: &Bridge) -> io::Result<()> {
    let folder = folder(&bridge.host)?;
    let waiting = waiting(&folder);
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        if !waiting.iter().any(|(dir, _)| *dir == entry.path()) {
            // The program was still writing this one.
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    for (dir, name) in waiting {
        // The other computer can still keep the part that it got before.
        if let Some(sending) = Sending::new(&dir) {
            tokio::spawn(deliver(bridge.clone(), sending, name, true));
        }
    }
    Ok(())
}
/// The files that are on their way.
static SENDING: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
struct Sending(PathBuf);
impl Sending {
    /// Nothing if it is on its way already.
    fn new(dir: &Path) -> Option<Self> {
        let mut all = super::fs::locked(&SENDING);
        let first = !all.iter().any(|other| other == dir);
        first.then(|| {
            all.push(dir.into());
            Self(dir.into())
        })
    }
}
impl Drop for Sending {
    fn drop(&mut self) {
        super::fs::locked(&SENDING).retain(|dir| *dir != self.0);
    }
}
async fn deliver(bridge: Bridge, sending: Sending, name: String, again: bool) -> FsResult<()> {
    let dir = &sending.0;
    let (host, to, from) = (bridge.host.clone(), name.clone(), dir.join("data"));
    // No program hears of a refusal. The same file is as good as this one, and
    // can be the result of an earlier try.
    let put = move |_| storage::put(&host, &to, &from, true);
    let result = patient(&bridge.host, Duration::MAX, again, put).await;
    bridge.delivered(&name, dir).await;
    let Err(e) = result else {
        let _ = fs::remove_dir_all(dir);
        return Ok(());
    };
    crate::eprint!("PortRipple {}: {name} was not sent: {e}", bridge.host);
    give_up(dir, &name);
    Err(FsError::Forbidden)
}
/// Moves all files that wait to where the user finds them.
pub(super) fn give_up_all(host: &str) -> io::Result<()> {
    for (dir, name) in waiting(&folder(host)?) {
        give_up(&dir, &name);
    }
    Ok(())
}
fn give_up(dir: &Path, name: &str) {
    let place = super::native::unsent().and_then(|to| rescue(dir, name, &to));
    match place {
        Ok((place, first)) => {
            crate::eprint!("PortRipple: it is in {}", place.display());
            if first {
                super::native::reveal(&place);
            }
        }
        Err(e) => crate::eprint!("PortRipple: it stays in {}: {e}", dir.display()),
    }
}
/// The folder with files that were not sent, and their names. It has the name of
/// the language that the user had then.
pub fn refused(profile: &Path) -> Option<(PathBuf, Vec<String>)> {
    let parent = profile.parent()?.join("PortRipple");
    crate::lang::UNSENT.iter().find_map(|name| {
        let folder = parent.join(name);
        let files = fs::read_dir(&folder).ok()?.flatten();
        let mut names: Vec<_> = files
            .filter(|e| e.file_type().is_ok_and(|kind| kind.is_file()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|name| writable_name(name))
            .collect();
        names.sort();
        (!names.is_empty()).then_some((folder, names))
    })
}
/// Moves a file into the folder `to` and tells whether it is the first one.
fn rescue(dir: &Path, name: &str, to: &Path) -> io::Result<(PathBuf, bool)> {
    crate::private_dir(to)?;
    let first = fs::read_dir(to)?.next().is_none();
    let name = Path::new(name.rsplit('/').next().unwrap_or(name));
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let end = name
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()));
    let names = (2..).map(|n| format!("{stem} {n}{}", end.as_deref().unwrap_or_default()));
    let mut places = std::iter::once(to.join(name)).chain(names.map(|n| to.join(n)));
    let place = places.find(|p| !p.exists() && !p.is_symlink());
    let place = place.ok_or(io::ErrorKind::AlreadyExists)?;
    fs::rename(dir.join("data"), &place)?;
    fs::remove_dir_all(dir)?;
    Ok((place, first))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn left(folder: &Path, dir: &str, name: Option<&str>, data: &str) {
        fs::create_dir(folder.join(dir)).unwrap();
        fs::write(folder.join(dir).join("data"), data).unwrap();
        if let Some(name) = name {
            fs::write(folder.join(dir).join(NAME), name).unwrap();
        }
    }
    #[test]
    fn a_file_is_on_its_way_only_once() {
        let dir = Path::new("/no/such/folder");
        let first = Sending::new(dir);
        assert!(first.is_some() && Sending::new(dir).is_none());
        drop(first);
        assert!(Sending::new(dir).is_some());
    }
    #[test]
    fn complete_files_wait_and_are_never_replaced() {
        let temp = tempfile::tempdir().unwrap();
        let (from, to) = (temp.path().join("from"), temp.path().join("to"));
        fs::create_dir(&from).unwrap();
        assert!(waiting(&temp.path().join("none")).is_empty());
        left(&from, "a", Some("sub/film.mov"), "one");
        left(&from, "b", Some("film.mov"), "two");
        left(&from, "c", Some(".profile"), "three");
        left(&from, "d", None, "half");
        let mut files = waiting(&from);
        files.sort();
        assert_eq!(files.len(), 3);
        let moved: Vec<_> = files
            .iter()
            .map(|(dir, name)| rescue(dir, name, &to).unwrap())
            .collect();
        let expected = [
            ("film.mov", true),
            ("film 2.mov", false),
            (".profile", false),
        ];
        assert_eq!(moved, expected.map(|(n, first)| (to.join(n), first)));
        assert_eq!(fs::read(to.join("film.mov")).unwrap(), b"one");
        assert_eq!(fs::read(to.join("film 2.mov")).unwrap(), b"two");
        assert!(waiting(&from).is_empty());
        assert!(from.join("d").exists());
    }
}
