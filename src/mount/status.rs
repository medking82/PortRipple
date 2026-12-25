//! What the worker of a mounted share tells the window and the menu. It keeps a
//! small file beside its lock.
use super::fs::locked;
use crate::{
    desktop::update::version,
    lang::{self, Lang},
    messages::Reason,
    model::State,
    storage,
    take::now,
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, UNIX_EPOCH},
};
use tokio::sync::Notify;

/// The content of the file. Another version can have written it, so a field can
/// be missing.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    version: String,
    pid: u32,
    /// The volume is not there yet. The other computer has to answer first.
    opening: bool,
    /// Since when it does not answer, in seconds since 1970, and why.
    lost: Option<(u64, Reason)>,
    /// So many files are not on the other computer yet.
    waiting: usize,
}
/// The file of this process, if it is a worker, and what it says.
static OWN: Mutex<Option<(PathBuf, Note)>> = Mutex::new(None);
/// The connection was lost.
pub(super) static LOST: Notify = Notify::const_new();

/// What the window and the menu show about a mounted share.
#[derive(Clone, Default)]
pub struct Mounted {
    /// None if it only works again after another pairing.
    pub state: Option<State>,
    /// Why it does not work yet, or not any more.
    pub ended: Option<Reason>,
    /// So many files are only on this computer.
    pub waiting: usize,
    /// An older version serves it. An update does not reach a worker that runs.
    pub old: bool,
}
impl Mounted {
    /// What the person has to know besides the state.
    pub fn notes(&self, l: Lang) -> Vec<String> {
        let mut notes = vec![];
        if self.waiting > 0 {
            let files = self.waiting.to_string();
            notes.push(lang::FILES_WAITING[l.0].replace("{}", &files));
        }
        if self.old {
            notes.push(lang::FILES_RENEW[l.0].into());
        }
        notes
    }
    /// Everything, with the state in the first line.
    pub fn words(&self, l: Lang) -> String {
        let (state, reason) = match &self.state {
            Some(state @ State::Lost(_, reason)) => (lang::state(state, l), Some(reason)),
            Some(state) => (lang::state(state, l), self.ended.as_ref()),
            None => (lang::OFFLINE[l.0].into(), self.ended.as_ref()),
        };
        let mut words = vec![state];
        words.extend(reason.map(|reason| lang::reason(reason, l)));
        words.extend(self.notes(l));
        words.join("\n")
    }
}
/// None if no worker serves this share now.
pub fn of(dir: &Path, host: &str) -> Option<Mounted> {
    let Some(note) = read(dir, host) else {
        // A worker of 0.4.7 says nothing.
        return super::active(dir, host).then(|| Mounted {
            state: Some(State::Up),
            old: true,
            ..Default::default()
        });
    };
    let (state, ended) = match note.lost {
        Some((_, reason)) if reason.unpaired() => (None, Some(reason)),
        lost if note.opening => (Some(State::Opening), lost.map(|lost| lost.1)),
        Some((since, reason)) => {
            let age = UNIX_EPOCH.elapsed().unwrap_or_default();
            let age = age.saturating_sub(Duration::from_secs(since));
            let since = Instant::now().checked_sub(age);
            let since = since.unwrap_or_else(Instant::now);
            (Some(State::Lost(since, reason)), None)
        }
        None => (Some(State::Up), None),
    };
    Some(Mounted {
        state,
        ended,
        waiting: note.waiting,
        old: older(&note.version),
    })
}
fn older(other: &str) -> bool {
    let this = version(env!("CARGO_PKG_VERSION"));
    version(other).is_some_and(|other| Some(other) < this)
}
/// The words of a worker that still runs.
fn read(dir: &Path, host: &str) -> Option<Note> {
    let text = fs::read(file(dir, host)).ok()?;
    super::runs(dir, host).then(|| serde_json::from_slice(&text).unwrap_or_default())
}
fn file(dir: &Path, host: &str) -> PathBuf {
    dir.join(format!("mount-{host}.state"))
}
/// The file exists as long as this value.
pub(super) struct StateFile(());
impl Drop for StateFile {
    fn drop(&mut self) {
        if let Some((file, _)) = locked(&OWN).take() {
            let _ = fs::remove_file(file);
        }
    }
}
pub(super) fn begin(dir: &Path, host: &str) -> StateFile {
    *locked(&OWN) = Some((file(dir, host), Note::default()));
    change(|note| {
        note.version = env!("CARGO_PKG_VERSION").into();
        note.pid = std::process::id();
        note.opening = true;
    });
    StateFile(())
}
fn change(edit: impl FnOnce(&mut Note)) {
    let mut own = locked(&OWN);
    let Some((file, note)) = &mut *own else {
        return;
    };
    let mut next = note.clone();
    edit(&mut next);
    if next == *note {
        return;
    }
    // What a full disk refuses is still a change the next time.
    let text = serde_json::to_vec(&next).unwrap_or_default();
    if crate::pair::replace(file, &text).is_ok() {
        *note = next;
    }
}
/// The volume is there.
pub(super) fn opened() {
    change(|note| note.opening = false);
}
/// So many files are only on this computer.
#[cfg(target_os = "macos")]
pub(super) fn waiting(files: usize) {
    change(|note| note.waiting = files);
}
/// Notes whether the other computer answered. If it refuses one request, that
/// says nothing about the others, unless nothing has worked yet.
pub(super) fn heard<T>(result: &io::Result<T>) {
    change(|note| match result {
        Ok(_) => note.lost = None,
        Err(e) => {
            let reason = Reason::of(e);
            if note.opening || storage::lost(e) || reason.unpaired() || reason.withdrawn() {
                let since = note.lost.as_ref().map(|lost| lost.0);
                note.lost = Some((since.unwrap_or_else(now), reason));
                if since.is_none() {
                    LOST.notify_one();
                }
            }
        }
    });
}
/// Why the other computer does not answer now.
pub(super) fn lost() -> Option<Reason> {
    let own = locked(&OWN);
    let (_, note) = own.as_ref()?;
    note.lost.as_ref().map(|lost| lost.1.clone())
}
#[test]
fn only_an_older_worker_is_old() {
    assert!(older("0.0.1"));
    for other in [env!("CARGO_PKG_VERSION"), "999.0.0", "", "0.0.1-beta"] {
        assert!(!older(other), "{other}");
    }
}
