use crate::fido::Pause;
use eframe::egui::Context;
use notify::{RecursiveMode, Watcher};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
type Target = std::sync::Arc<std::sync::Mutex<Context>>;
fn remote_keys(dir: &Path) -> Vec<(String, String, bool)> {
    #[cfg(target_os = "linux")]
    {
        let mut keys = crate::remote::keys(dir);
        if !keys.is_empty()
            && !std::fs::read_dir("/sys/class/hidraw")
                .into_iter()
                .flatten()
                .flatten()
                .any(|e| {
                    std::fs::read_to_string(e.path().join("device/uevent")).is_ok_and(|s| {
                        s.lines().any(|l| {
                            matches!(l, "HID_NAME=YubiSwitch FIDO" | "HID_NAME=PortRipple FIDO")
                        })
                    })
                })
        {
            for key in &mut keys {
                key.2 = false;
            }
        }
        keys
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = dir;
        Vec::new()
    }
}
pub struct Live {
    pub remote: Vec<(String, String, bool)>,
    #[cfg(target_os = "linux")]
    target: Target,
    pub clients: BTreeMap<String, BTreeSet<String>>,
    pub paused: Option<Pause>,
    /// A session, a share or a mounted folder just changed.
    pub changed: bool,
    rx: Receiver<bool>,
    _watch: Option<notify::RecommendedWatcher>,
    next: Instant,
    usb: bool,
}
impl Live {
    pub fn new(ctx: &Context, dir: &Path) -> Self {
        let (tx, rx) = mpsc::channel();
        let target = Target::new(std::sync::Mutex::new(ctx.clone()));
        let context = target.clone();
        let files = tx.clone();
        let mut watch = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
            if let Ok(ev) = ev
                && !ev.kind.is_access()
            {
                for p in ev.paths {
                    let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                        continue;
                    };
                    if name.starts_with(".remote-")
                        || name.starts_with(".client-")
                        || name.starts_with("share-")
                        || name == Pause::FILE
                        || (name.starts_with("mount-") && name.ends_with(".state"))
                    {
                        let _ = files.send(name.starts_with("share-"));
                        context.lock().unwrap().request_repaint();
                    }
                }
            }
        })
        .ok();
        if watch
            .as_mut()
            .is_some_and(|w| w.watch(dir, RecursiveMode::NonRecursive).is_err())
        {
            watch = None
        }
        let usb = if let Ok(events) = nusb::watch_devices() {
            let ctx = target.clone();
            std::thread::spawn(move || {
                for _ in futures_lite::stream::block_on(events) {
                    if tx.send(true).is_err() {
                        break;
                    }
                    ctx.lock()
                        .unwrap()
                        .request_repaint_after(Duration::from_millis(180));
                }
            });
            true
        } else {
            false
        };
        Self {
            #[cfg(target_os = "linux")]
            target,
            remote: remote_keys(dir),
            clients: crate::sessions::clients(dir),
            paused: Pause::read(dir),
            changed: false,
            rx,
            _watch: watch,
            next: Instant::now() + Duration::from_secs(4),
            usb,
        }
    }
    #[cfg(target_os = "linux")]
    pub fn rebind(&self, ctx: &Context) {
        *self.target.lock().unwrap() = ctx.clone();
    }
    pub fn changes(&mut self, ctx: &Context, dir: &Path) -> bool {
        let mut scan = false;
        self.changed = false;
        for usb in self.rx.try_iter() {
            scan |= usb;
            self.changed = true;
        }
        let fallback = !self.usb || self._watch.is_none();
        let monitor = fallback || !self.clients.is_empty() || !self.remote.is_empty();
        let now = Instant::now();
        if self.changed || (monitor && now >= self.next) {
            scan |= fallback && now >= self.next;
            self.remote = remote_keys(dir);
            self.clients = crate::sessions::clients(dir);
            self.paused = Pause::read(dir);
            self.next = now + Duration::from_secs(4);
        }
        if fallback || !self.clients.is_empty() || !self.remote.is_empty() {
            ctx.request_repaint_after(self.next.saturating_duration_since(now));
        }
        scan
    }
}

#[test]
fn session_events_update_without_manual_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut live = Live::new(&ctx, dir.path());
    let mut session = Some(crate::sessions::Session::start(dir.path(), "key-1").unwrap());
    for connected in [true, false] {
        let deadline = Instant::now() + Duration::from_secs(3);
        while live.clients.contains_key("key-1") != connected {
            assert!(Instant::now() < deadline, "missing session change");
            std::thread::sleep(Duration::from_millis(40));
            live.changes(&ctx, dir.path());
        }
        if connected {
            drop(session.take());
        }
    }
    drop(session);
}
#[test]
fn a_wrong_pin_shows_without_manual_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut live = Live::new(&ctx, dir.path());
    let marker = dir.path().join("pin-paused");
    for paused in [true, false] {
        if paused {
            std::fs::write(&marker, "PIN verification failed").unwrap();
        } else {
            std::fs::remove_file(&marker).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while live.paused.is_some() != paused {
            assert!(Instant::now() < deadline, "missing change to {paused}");
            std::thread::sleep(Duration::from_millis(40));
            live.changes(&ctx, dir.path());
        }
    }
}
#[test]
fn a_mount_that_changes_is_noticed_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut live = Live::new(&ctx, dir.path());
    let file = dir.path().join("mount-films.state");
    for text in ["{}", "[]"] {
        crate::pair::replace(&file, text.as_bytes()).unwrap();
        let start = Instant::now();
        live.changed = false;
        while !live.changed {
            assert!(start.elapsed() < Duration::from_secs(3), "missing change");
            std::thread::sleep(Duration::from_millis(20));
            live.changes(&ctx, dir.path());
        }
    }
}
