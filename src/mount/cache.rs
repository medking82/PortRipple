//! The folder listings of a mounted share.
use super::fs::LOST;
use crate::storage::Listing;
use dav_server::fs::{FsError, FsResult};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
/// How long a listing answers further lookups. File managers ask for the same
/// folder many times in a row, and each question costs a round trip.
const FRESH: Duration = Duration::from_secs(2);
/// How long a lookup waits for a new listing if there is an old one.
const SLOW: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 3000 });
/// How long nobody asks again after the connection was lost.
const PAUSE: Duration = Duration::from_secs(10);
/// How many folders are kept.
const MANY: usize = 64;

#[derive(Default)]
struct Known {
    list: Option<Arc<Listing>>,
    /// When `list` arrived, unless something changed since.
    time: Option<Instant>,
    failed: Option<(Instant, FsError)>,
}
impl Known {
    /// The answer to a lookup, or None if the other side has to be asked.
    fn answer(&self) -> Option<FsResult<Arc<Listing>>> {
        if self.time.is_some_and(|t| t.elapsed() < FRESH) {
            return self.list.clone().map(Ok);
        }
        let (time, e) = self.failed?;
        match &self.list {
            // A file that is known must not look deleted because the network
            // is away.
            Some(list) if e == LOST => (time.elapsed() < PAUSE).then(|| Ok(list.clone())),
            _ => (time.elapsed() < FRESH).then_some(Err(e)),
        }
    }
}
#[derive(Default)]
struct Slot {
    known: Mutex<Known>,
    /// Held while the other side is asked.
    asking: tokio::sync::Mutex<()>,
}
impl Slot {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }
}
#[derive(Clone, Default)]
pub(super) struct Cache(Arc<Mutex<HashMap<String, Arc<Slot>>>>);
impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Cache")
    }
}
impl Cache {
    fn slot(&self, path: &str) -> Arc<Slot> {
        let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() >= MANY && !map.contains_key(path) {
            // A slot in use has another owner.
            let unused = map.iter().filter(|(_, s)| Arc::strong_count(s) == 1);
            let oldest = unused.min_by_key(|(_, s)| s.known().time);
            if let Some(path) = oldest.map(|(path, _)| path.clone()) {
                map.remove(&path);
            }
        }
        map.entry(path.to_owned()).or_default().clone()
    }
    /// Answers from the last listing. Waiters share one question, so a burst of
    /// lookups costs one round trip, also if the other side does not answer.
    pub(super) async fn get<F>(&self, path: &str, ask: F) -> FsResult<Arc<Listing>>
    where
        F: Future<Output = FsResult<Listing>> + Send + 'static,
    {
        let slot = self.slot(path);
        let patience = {
            let known = slot.known();
            if let Some(answer) = known.answer() {
                return answer;
            }
            match (&known.list, known.failed) {
                (None, _) => Duration::MAX,
                (_, Some((_, LOST))) => Duration::ZERO,
                _ => SLOW,
            }
        };
        let question = {
            let slot = slot.clone();
            async move {
                let _turn = slot.asking.lock().await;
                if slot.known().answer().is_some() {
                    return;
                }
                let result = ask.await;
                let mut known = slot.known();
                known.failed = None;
                match result {
                    Ok(list) => {
                        known.list = Some(Arc::new(list));
                        known.time = Some(Instant::now());
                    }
                    Err(e) => known.failed = Some((Instant::now(), e)),
                }
            }
        };
        // It goes on in the background if this lookup cannot wait for it.
        let _ = tokio::time::timeout(patience, tokio::spawn(question)).await;
        let mut known = slot.known();
        if known.answer().is_none() {
            known.failed = Some((Instant::now(), LOST));
        }
        known.answer().unwrap_or(Err(LOST))
    }
    /// The next lookup asks again. Waits for a question in progress, because its
    /// answer can predate the change.
    pub(super) async fn forget(&self, path: &str) {
        let slot = self.slot(path);
        let _turn = slot.asking.lock().await;
        let mut known = slot.known();
        (known.time, known.failed) = (None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn listing(capacity: u64) -> Listing {
        let text = format!(r#"{{"entries":[],"writable":true,"capacity":[{capacity},1]}}"#);
        serde_json::from_str(&text).unwrap()
    }
    #[test]
    fn a_burst_asks_once_and_a_known_folder_outlives_the_connection() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();
        let asked = Arc::new(AtomicUsize::new(0));
        let cache = Cache::default();
        // Each question is answered with its number, or fails.
        let get = |fails: Option<FsError>, delay: u64| {
            let (cache, asked) = (cache.clone(), asked.clone());
            async move {
                let ask = async move {
                    tokio::time::sleep(Duration::from_millis(delay)).await;
                    let number = asked.fetch_add(1, Ordering::SeqCst) as u64 + 1;
                    fails.map_or(Ok(listing(number)), Err)
                };
                let list = cache.get("folder", ask).await?;
                Ok::<_, FsError>(list.capacity.unwrap().0)
            }
        };
        rt.block_on(async {
            // Without a listing a failure is the answer, for all that wait.
            let burst: Vec<_> = (0..8).map(|_| tokio::spawn(get(Some(LOST), 50))).collect();
            for lookup in burst {
                assert_eq!(lookup.await.unwrap(), Err(LOST));
            }
            assert_eq!(asked.load(Ordering::SeqCst), 1);
            cache.forget("folder").await;
            assert_eq!(get(None, 0).await, Ok(2));
            assert_eq!(get(None, 0).await, Ok(2));
            cache.forget("folder").await;
            assert_eq!(get(None, 0).await, Ok(3));
            // The connection is lost: the last listing answers, and nobody asks
            // again for a while.
            cache.forget("folder").await;
            assert_eq!(get(Some(LOST), 0).await, Ok(3));
            assert_eq!(get(None, 0).await, Ok(3));
            assert_eq!(asked.load(Ordering::SeqCst), 4);
            // A refusal is no lost connection.
            cache.forget("folder").await;
            assert_eq!(
                get(Some(FsError::Forbidden), 0).await,
                Err(FsError::Forbidden)
            );
            // An answer that takes too long arrives for the next lookup.
            cache.forget("folder").await;
            let start = Instant::now();
            assert_eq!(get(None, 400).await, Ok(3));
            assert!(start.elapsed() < Duration::from_millis(300));
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert_eq!(get(None, 0).await, Ok(6));
        });
    }
}
