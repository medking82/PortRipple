use crate::lang::{self, Lang};
use crate::{invalid, pair::Kind as Way, port, shares};
use nusb::MaybeFuture;
use std::{
    fs, io,
    path::Path,
    process::{Child, Command, Stdio},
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
    pub volume: Option<crate::storage::Volume>,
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
                volume: Some(crate::storage::volume(content.trim_end())),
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
pub struct Tunnel {
    /// What the user entered. `label` changes to the host that answers.
    pub host: String,
    pub label: String,
    pub endpoint: String,
    /// The local port and the bus ID of a USB device that is attached.
    pub attached: Option<(u16, String)>,
    /// Connects that device again after the connection was lost.
    pub keeper: std::sync::Arc<crate::attach::Keeper>,
    proc: Child,
    /// The process ends by itself when this closes, also if this one crashes.
    until: Option<std::process::ChildStdin>,
    status: std::sync::mpsc::Receiver<String>,
    last: std::sync::Arc<std::sync::Mutex<String>>,
}
impl Tunnel {
    pub fn start(host: &str, p: &str, kind: Way, language: Lang) -> io::Result<Self> {
        crate::scheduler::Pool::new(host)
            .map_err(|_| io::Error::other(lang::BADALIAS[language.0]))?;
        let mut cmd = Command::new(std::env::current_exe()?);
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
            cmd.args(["input", host, crate::input::UNTIL_EOF]);
            "Input".to_string()
        } else if kind == Way::Key {
            if !cfg!(target_os = "linux") {
                return Err(io::Error::other(lang::LINUX[language.0]));
            }
            cmd.args(["key", host]);
            "FIDO2 / UHID".to_string()
        } else {
            let n = port(p).map_err(|_| io::Error::other(lang::BADPORT[language.0]))?;
            cmd.args(["client", host, p]);
            format!("127.0.0.1:{n}")
        };
        let mut proc = cmd
            .stdin(if kind == Way::Input {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()?;
        let until = proc.stdin.take();
        let (tx, status) = std::sync::mpsc::sync_channel(4);
        let stderr = proc.stderr.take().unwrap();
        let last = std::sync::Arc::<std::sync::Mutex<String>>::default();
        let note = last.clone();
        let keeper = std::sync::Arc::<crate::attach::Keeper>::default();
        let closed = keeper.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            for line in io::BufReader::new(stderr).lines().map_while(Result::ok) {
                if let Some(h) = line.strip_prefix("PortRipple/ACTIVE ")
                    && crate::alias(h).is_ok()
                {
                    let _ = tx.try_send(h.to_owned());
                } else if line == crate::attach::CLOSED {
                    closed.closed();
                } else if !line.trim().is_empty() {
                    *note.lock().unwrap() = line.chars().take(200).collect();
                }
            }
        });
        Ok(Self {
            attached: None,
            keeper,
            until,
            status,
            last,
            host: host.to_string(),
            label: host.to_string(),
            endpoint,
            proc,
        })
    }
    pub fn alive(&mut self) -> bool {
        if let Some(active) = self.status.try_iter().last() {
            self.label = active;
        }
        self.keeper.over().is_none() && matches!(self.proc.try_wait(), Ok(None))
    }
    /// The device is away, and this computer tries to get it back.
    pub fn reconnecting(&self) -> bool {
        self.keeper.lost()
    }
    /// Why it ended: the device cannot come back, or the last message of the
    /// tunnel process.
    pub fn reason(&self) -> String {
        if let Some(text) = self.keeper.over() {
            return crate::printable(&text);
        }
        crate::printable(&self.last.lock().unwrap())
    }
}
impl Drop for Tunnel {
    fn drop(&mut self) {
        if let Some((port, bus)) = self.attached.take() {
            // From here on nothing connects it again.
            let _still = self.keeper.stop();
            crate::attach::detach(port, &bus);
        }
        // It first releases the keys that are down.
        if self.until.take().is_some() {
            for _ in 0..60 {
                if !matches!(self.proc.try_wait(), Ok(None)) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        let _ = self.proc.kill();
        let _ = self.proc.wait();
    }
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
