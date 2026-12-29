use crate::lang::{self, Lang};
use crate::messages::{self, News, Reason};
use crate::{input::UNTIL_EOF, invalid, pair::Kind as Way, port, shares, storage::Volume};
use nusb::MaybeFuture;
use std::{
    fs,
    io::{self, Write},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Key,
    Printer,
    Usb,
    Mouse,
    Keyboard,
    Drive,
    Power,
    Audio,
}
#[derive(Clone)]
pub struct Row {
    pub volume: Option<Volume>,
    pub title: String,
    pub detail: String,
    pub kind: Kind,
    pub grant: Option<String>,
    pub spec: Vec<String>,
    /// Where a USB device is plugged in, as USB/IP names it. Linux only.
    pub bus: Option<String>,
}
impl Row {
    pub fn damaged(&self) -> bool {
        self.spec.first().is_some_and(|s| s == UNREADABLE)
    }
    pub fn toggle(&self, dir: &Path, language: Lang) -> io::Result<()> {
        if let Some(name) = &self.grant {
            // Do not delete a profile changed by another console since the last scan.
            let current = grants(dir)?;
            if !current
                .iter()
                .any(|g| g.grant.as_ref() == Some(name) && g.spec == self.spec)
            {
                return Err(io::Error::other(lang::CHANGED[language.0]));
            }
            shares::remove(dir, name)
        } else if let [op, v, p] = self.spec.as_slice()
            && op == "fido"
        {
            shares::add(dir, &format!("key-{v}-{p}"), &[op, v, p])
        } else {
            Err(invalid())
        }
    }
}
const UNREADABLE: &str = "Unreadable share file";
/// Reads the shares and opens none of their folders, because a network drive
/// that hangs would never let this return.
pub fn grants(dir: &Path) -> io::Result<Vec<Row>> {
    let mut rows = vec![];
    for entry in fs::read_dir(dir)? {
        let file = entry?;
        let fname = file.file_name();
        let Some(name) = fname
            .to_str()
            .and_then(|s| s.strip_prefix("share-"))
            .and_then(|s| s.strip_suffix(".conf"))
        else {
            continue;
        };
        // One damaged file must not hide the other shares. It serves nothing,
        // so list it as unreadable and let the user remove it.
        let unreadable = |content: String| Row {
            volume: None,
            title: name.into(),
            detail: UNREADABLE.into(),
            kind: Kind::Usb,
            grant: Some(name.into()),
            spec: vec![UNREADABLE.into(), content],
            bus: None,
        };
        let content = match fs::read(file.path()) {
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) if text.ends_with('\n') => text,
                Ok(text) => {
                    rows.push(unreadable(text));
                    continue;
                }
                Err(e) => {
                    rows.push(unreadable(format!("{:?}", e.as_bytes())));
                    continue;
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let active = content.strip_prefix("paused ").unwrap_or(&content);
        if active.starts_with("storage ") {
            let Ok((rw, path)) = crate::storage::detail(active.trim_end()) else {
                rows.push(unreadable(content));
                continue;
            };
            let mode = if rw { "RW" } else { "RO" };
            rows.push(Row {
                title: name.into(),
                detail: format!("{mode}    {}", path.display()),
                kind: Kind::Drive,
                volume: Some(if active == content {
                    Volume::Checking
                } else {
                    Volume::Paused
                }),
                grant: Some(name.into()),
                spec: vec!["storage".into(), content],
                bus: None,
            });
            continue;
        }
        let parts = content.split_whitespace().collect::<Vec<_>>();
        let (kind, detail) = match parts.as_slice() {
            ["ipp", p] => (Kind::Printer, format!("IPP    127.0.0.1:{p}")),
            ["usbip", p, bus, _] | ["usbip", p, bus, _, shares::SWITCHING] => {
                (Kind::Usb, format!("USB/IP    {bus}    127.0.0.1:{p}"))
            }
            ["fido", v, p] => (Kind::Key, format!("FIDO2    {v}:{p}")),
            ["input", v, p] | ["input", v, p, shares::SWITCHING] => {
                (Kind::Mouse, format!("Input    {v}:{p}"))
            }
            _ => {
                rows.push(unreadable(content));
                continue;
            }
        };
        rows.push(Row {
            volume: None,
            title: name.into(),
            detail,
            kind,
            grant: Some(name.into()),
            spec: parts.into_iter().map(String::from).collect(),
            bus: None,
        });
    }
    rows.sort_by(|a, b| a.title.cmp(&b.title));
    Ok(rows)
}
pub fn devices(grants: &[Row]) -> io::Result<Vec<Row>> {
    let mut rows = vec![];
    let api = hidapi::HidApi::new().ok();
    for d in nusb::list_devices().wait().map_err(io::Error::other)? {
        if d.class() == 9 {
            continue;
        }
        let v = d.vendor_id();
        let p = d.product_id();
        let title = d
            .product_string()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("USB {v:04X}:{p:04X}"));
        let lower = title.to_lowercase();
        let primary_hid = d
            .interfaces()
            .filter(|i| i.class() == 3)
            .map(|i| i.protocol())
            .find(|p| matches!(p, 1 | 2));
        let kind = if api.iter().flat_map(|api| api.device_list()).any(|i| {
            i.vendor_id() == v && i.product_id() == p && i.usage_page() == 0xf1d0 && i.usage() == 1
        }) {
            Kind::Key
        } else if lower.contains("ups") {
            Kind::Power
        } else if d.interfaces().any(|i| i.class() == 7) {
            Kind::Printer
        } else if d.interfaces().any(|i| i.class() == 8) {
            Kind::Drive
        } else if d.interfaces().any(|i| i.class() == 1) {
            Kind::Audio
        } else if lower.contains("keyboard") || primary_hid == Some(1) {
            Kind::Keyboard
        } else if primary_hid == Some(2) {
            Kind::Mouse
        } else {
            Kind::Usb
        };
        let spec = if kind == Kind::Key {
            vec!["fido".into(), format!("{v:04x}"), format!("{p:04x}")]
        } else {
            vec![]
        };
        #[cfg(target_os = "linux")]
        let bus = d.sysfs_path().file_name();
        #[cfg(target_os = "linux")]
        let bus = bus.and_then(|n| n.to_str()).map(str::to_owned);
        #[cfg(not(target_os = "linux"))]
        let bus = None::<String>;
        let (vid, pid) = (format!("{v:04x}"), format!("{p:04x}"));
        // Security keys and printers have their own kind of share here.
        let plain = !matches!(kind, Kind::Key | Kind::Printer);
        let shares = |g: &&Row| match &g.spec[..] {
            [op, port, at, pin, ..] if plain && op == "usbip" && port == "3240" => {
                Some(at) == bus.as_ref() && crate::usbip::ids(pin) == Some((&vid, &pid))
            }
            [op, v, p, ..] if op == "input" => *v == vid && *p == pid,
            _ => g.spec == spec,
        };
        let grant = grants.iter().find(shares).and_then(|g| g.grant.clone());
        let detail = format!(
            "{}    {v:04X}:{p:04X}",
            if kind == Kind::Key { "FIDO2" } else { "USB" }
        );
        rows.push(Row {
            volume: None,
            title,
            detail,
            kind,
            spec,
            grant,
            bus,
        });
    }
    rows.sort_by_key(|r| {
        (
            r.kind != Kind::Key,
            r.kind != Kind::Printer,
            r.title.clone(),
        )
    });
    Ok(rows)
}
/// How a connection to another computer is now.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// It has not worked yet.
    Opening,
    Up,
    /// A keyboard and mouse that control another computer now, and why this one
    /// did not get them.
    Away(Option<Reason>),
    /// Since when, and why. It tries again by itself.
    Lost(Instant, Reason),
}
/// What the tunnel process has said so far.
struct Said {
    state: State,
    /// The local port belongs to the process.
    listening: bool,
    /// The computer of a pool that answers.
    host: Option<String>,
    /// Why something failed last.
    last: Reason,
    /// Why the connection is lost now.
    lost: Option<Reason>,
    /// When it last failed to come back.
    tried: Option<Instant>,
    /// It says nothing any more.
    ended: bool,
}
impl Said {
    fn hear(&mut self, line: &str, keeper: &crate::attach::Keeper) {
        let news = News::parse(line);
        if let Some(News::Up | News::Here | News::Active(_)) = news {
            self.lost = None;
        }
        match news {
            Some(News::Listening) => self.listening = true,
            Some(News::Up | News::Here) => self.state = State::Up,
            Some(News::Active(host)) => {
                self.host = Some(host);
                self.state = State::Up;
            }
            Some(News::Away) => self.state = State::Away(None),
            Some(News::Denied) => {
                self.state = State::Away(Some(Reason::said(crate::take::NOT_ALLOWED)));
            }
            Some(News::Closed) => keeper.closed(),
            Some(News::Lost(reason)) => {
                let since = match self.state {
                    State::Lost(since, _) => since,
                    _ => Instant::now(),
                };
                keeper.broke(reason.clone());
                self.tried = Some(Instant::now());
                self.last = reason.clone();
                self.lost = Some(reason.clone());
                self.state = State::Lost(since, reason);
            }
            None if line.is_empty() => {}
            // The words of ssh arrive again as news when they matter.
            None => self.last = Reason::said(&line.chars().take(200).collect::<String>()),
        }
    }
}
/// Whether the driver of the virtual security key of Windows runs. Other
/// systems, and the build without a window, have none.
fn virtual_key() -> Option<bool> {
    #[cfg(all(windows, feature = "desktop"))]
    return Some(crate::hidkey::installed());
    #[cfg(not(all(windows, feature = "desktop")))]
    None
}
pub struct Tunnel {
    /// What the user entered. `label` changes to the host that answers.
    pub host: String,
    pub label: String,
    pub endpoint: String,
    pub kind: Way,
    /// The local port and the bus ID of a USB device that is attached.
    pub attached: Option<(u16, String)>,
    /// Connects that device again after the connection was lost.
    pub keeper: Arc<crate::attach::Keeper>,
    /// Keeps other programs away from the link until all of this has ended.
    pub hold: Option<fs::File>,
    proc: Child,
    /// The process ends by itself when this closes, also if this one crashes.
    until: Option<ChildStdin>,
    said: Arc<(Mutex<Said>, Condvar)>,
}
impl Tunnel {
    /// `back` is for the keyboard and mouse: it takes them only if no other
    /// computer has got them since this one had them.
    pub fn start(host: &str, p: &str, kind: Way, language: Lang, back: bool) -> io::Result<Self> {
        crate::scheduler::Pool::new(host)
            .map_err(|_| io::Error::other(lang::BADALIAS[language.0]))?;
        let mut cmd = Command::new(crate::program()?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        // Ctrl+C at a password question must not end the other connections.
        #[cfg(unix)]
        if crate::menu::OPEN.load(std::sync::atomic::Ordering::Relaxed) {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        let endpoint = if kind == Way::Input {
            cmd.args(["input", host, UNTIL_EOF]);
            if back {
                cmd.arg(crate::input::RETURN_ONLY);
            }
            "Input".to_string()
        } else if kind == Way::Key {
            if cfg!(target_os = "linux") {
                cmd.args(["key", host, UNTIL_EOF]);
                "FIDO2 / UHID".to_string()
            } else {
                match virtual_key() {
                    Some(true) => cmd.args(["hidkey", host, UNTIL_EOF]),
                    Some(false) => {
                        return Err(io::Error::other(lang::NODRIVER[language.0]));
                    }
                    None => return Err(io::Error::other(lang::LINUX[language.0])),
                };
                "FIDO2".to_string()
            }
        } else {
            let n = port(p).map_err(|_| io::Error::other(lang::BADPORT[language.0]))?;
            cmd.args(["client", host, p, UNTIL_EOF]);
            // Nobody else would notice that a printer cannot be reached.
            if kind == Way::Printer {
                cmd.arg(crate::CHECK);
            }
            format!("127.0.0.1:{n}")
        };
        let mut proc = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let until = proc.stdin.take();
        let stderr = proc.stderr.take().unwrap();
        let keeper = Arc::<crate::attach::Keeper>::default();
        let said = Said {
            // A USB device appears here only after it was attached.
            state: match kind {
                Way::Usb => State::Up,
                _ => State::Opening,
            },
            listening: false,
            host: None,
            last: Reason::said(""),
            lost: None,
            tried: None,
            ended: false,
        };
        let said = Arc::new((Mutex::new(said), Condvar::new()));
        let (noted, kept) = (said.clone(), keeper.clone());
        std::thread::spawn(move || {
            messages::lines(stderr, |line| {
                noted.0.lock().unwrap().hear(line, &kept);
                noted.1.notify_all();
            });
            // Another program can get the port now.
            kept.end();
            noted.0.lock().unwrap().ended = true;
            noted.1.notify_all();
        });
        Ok(Self {
            attached: None,
            hold: None,
            keeper,
            until,
            said,
            host: host.to_string(),
            label: host.to_string(),
            endpoint,
            kind,
            proc,
        })
    }
    pub fn alive(&mut self) -> bool {
        let active = self.said().host.take();
        if let Some(active) = active {
            self.label = active;
        }
        self.keeper.over().is_none() && matches!(self.proc.try_wait(), Ok(None))
    }
    fn said(&self) -> MutexGuard<'_, Said> {
        self.said.0.lock().unwrap()
    }
    /// Waits until this becomes true, the process ends or the time is over.
    fn wait(&self, seconds: u64, what: impl Fn(&Said) -> bool) -> MutexGuard<'_, Said> {
        let limit = Duration::from_secs(seconds);
        let until = |said: &mut Said| !said.ended && !what(said);
        let waited = self.said.1.wait_timeout_while(self.said(), limit, until);
        waited.unwrap().0
    }
    /// Waits until the local port belongs to this connection.
    pub fn listening(&mut self) -> io::Result<()> {
        let said = self.wait(2, |said| said.listening);
        // An update can replace the program with one that does not say it.
        if said.ended {
            return Err(said.last.clone().into());
        }
        Ok(())
    }
    /// Waits for the first answer of the other computer.
    pub fn answered(&mut self) -> io::Result<()> {
        let said = self.wait(20, |said| said.state != State::Opening);
        match &said.state {
            State::Lost(_, reason) => Err(reason.clone().into()),
            _ if said.ended => Err(said.last.clone().into()),
            _ => Ok(()),
        }
    }
    /// The words of the other computer instead of the error of a local program,
    /// which only noticed the end.
    pub fn why(&self, e: io::Error) -> io::Error {
        // The connection can also greet or warn, which explains nothing.
        let said = self.wait(1, |said| said.lost.is_some());
        let last = said.ended.then(|| said.last.clone());
        match said.lost.clone().or(last) {
            Some(why) if !why.text.is_empty() => why.into(),
            _ => e,
        }
    }
    pub fn state(&self) -> State {
        match self.keeper.lost() {
            Some((since, reason)) => State::Lost(since, reason),
            None if self.kind == Way::Usb => State::Up,
            None => self.said().state.clone(),
        }
    }
    /// When it last tried to come back.
    #[cfg(feature = "desktop")]
    pub fn tried(&self) -> Option<Instant> {
        self.keeper.tried().or_else(|| self.said().tried)
    }
    /// Tries again at once, if the connection is lost.
    pub fn retry(&mut self) {
        if matches!(self.state(), State::Lost(..)) {
            self.keeper.retry();
            self.tell(messages::AGAIN);
        }
    }
    /// The same because its user wants it, who then also gets the keyboard and
    /// mouse back from another computer.
    pub fn again(&mut self) {
        if self.kind == Way::Input {
            self.tell(messages::USE_HERE);
        } else {
            self.retry();
        }
    }
    fn tell(&mut self, word: u8) {
        if let Some(until) = &mut self.until {
            let _ = until.write_all(&[word]);
        }
    }
    /// Why it ended: the device cannot come back, or the last message of the
    /// tunnel process.
    pub fn reason(&self) -> Reason {
        let over = self.keeper.over();
        over.unwrap_or_else(|| self.wait(1, |_| false).last.clone())
    }
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        if let Some((port, bus)) = self.attached.take() {
            // From here on nothing connects it again.
            let _still = self.keeper.stop();
            crate::attach::detach(port, &bus);
        }
        // An input connection first releases the keys that are down.
        if self.until.take().is_some() {
            for _ in 0..60 {
                if !matches!(self.proc.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let _ = self.proc.kill();
        let _ = self.proc.wait();
    }
}
/// A connection for the tests of the window. Its process sends back what it is
/// told, and has already ended if there is no state.
#[cfg(all(unix, any(all(test, feature = "desktop"), feature = "visual-tests")))]
pub fn fake(
    host: &str,
    kind: Way,
    state: Option<State>,
    last: Reason,
) -> (Tunnel, std::process::ChildStdout) {
    let mut proc = Command::new("cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let out = proc.stdout.take().unwrap();
    let mut until = proc.stdin.take();
    if state.is_none() {
        until = None;
        proc.wait().unwrap();
    }
    let said = Said {
        state: state.unwrap_or(State::Up),
        listening: true,
        host: None,
        last,
        lost: None,
        tried: Some(Instant::now()),
        ended: true,
    };
    let tunnel = Tunnel {
        host: host.into(),
        label: host.into(),
        endpoint: "127.0.0.1:18631".into(),
        kind,
        attached: None,
        keeper: Arc::default(),
        hold: None,
        proc,
        until,
        said: Arc::new((Mutex::new(said), Condvar::new())),
    };
    (tunnel, out)
}
#[test]
fn a_tunnel_tells_how_it_is() {
    let keeper = crate::attach::Keeper::default();
    let mut said = Said {
        state: State::Opening,
        listening: false,
        host: None,
        last: Reason::said(""),
        lost: None,
        tried: None,
        ended: false,
    };
    for line in ["PortRipple/LISTENING", "ssh: some words", ""] {
        said.hear(line, &keeper);
    }
    assert!(said.listening && said.state == State::Opening);
    assert_eq!(said.last, Reason::said("ssh: some words"));
    assert!(said.lost.is_none());
    said.hear("PortRipple/LOST ssh Connection timed out", &keeper);
    let State::Lost(first, reason) = said.state.clone() else {
        panic!("not lost");
    };
    assert_eq!(
        (reason.said, &reason.text[..]),
        (false, "Connection timed out")
    );
    std::thread::sleep(Duration::from_millis(5));
    // It is lost since the first time.
    said.hear("PortRipple/LOST said This share is paused.", &keeper);
    let paused = Reason::said("This share is paused.");
    assert_eq!(said.state, State::Lost(first, paused.clone()));
    assert_eq!(said.last, paused);
    assert_eq!(said.lost, Some(paused));
    said.hear("PortRipple/ACTIVE desk", &keeper);
    assert_eq!(
        (said.state.clone(), said.host.as_deref()),
        (State::Up, Some("desk"))
    );
    said.hear("PortRipple/INPUT away", &keeper);
    assert_eq!(said.state, State::Away(None));
    said.hear("PortRipple/INPUT denied", &keeper);
    let used = Reason::said(crate::take::NOT_ALLOWED);
    assert_eq!(said.state, State::Away(Some(used)));
}
#[test]
fn list_and_revoke() {
    let dir = std::env::temp_dir().join(format!("ys-ui-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    shares::add(&dir, "queue", &["ipp", "631"]).unwrap();
    let r = grants(&dir).unwrap().pop().unwrap();
    assert!(r.kind == Kind::Printer);
    r.toggle(&dir, Lang(2)).unwrap();
    assert!(grants(&dir).unwrap().is_empty());
    shares::add(&dir, "queue", &["ipp", "632"]).unwrap();
    assert!(r.toggle(&dir, Lang(2)).is_err());
    shares::remove(&dir, "queue").unwrap();
    fs::remove_dir(dir).unwrap();
}
#[test]
fn the_list_of_shares_looks_at_no_folder() {
    let t = tempfile::tempdir().unwrap();
    let d = tempfile::tempdir().unwrap();
    for name in ["a", "b"] {
        crate::storage::grant(t.path(), name, "ro", d.path()).unwrap();
    }
    let file = t.path().join("share-b.conf");
    let spec = fs::read_to_string(&file).unwrap();
    fs::write(file, format!("paused {spec}")).unwrap();
    let rows = grants(t.path()).unwrap();
    let states = rows.iter().map(|r| r.volume).collect::<Vec<_>>();
    assert_eq!(states, [Some(Volume::Checking), Some(Volume::Paused)]);
}
