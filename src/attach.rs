//! Connects a USB/IP device through the client that the user installed:
//! usbip-win2 on Windows, the usbip tool on Linux.
use crate::{
    lang::Lang,
    model::Tunnel,
    pair::{Kind, Link},
    take::{self, Regain},
    usbip,
};
use std::{
    io,
    path::PathBuf,
    process::Command,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};
pub const MISSING: &str = "Install a USB/IP client first: usbip-win2 on Windows, usbip on Linux.";

/// The tunnel process says this when a connection through it ends.
pub const CLOSED: &str = "PortRipple/CLOSED";
#[cfg(unix)]
const LOST: &str = "The connection to the device was lost.";

/// Older versions do not know the low-latency mode, so there is no fallback.
pub fn program() -> Option<PathBuf> {
    let name = format!("usbip{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut places: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(windows) {
        let files = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
        places.push(PathBuf::from(files).join("USBip"));
    } else {
        places.extend(["/usr/sbin".into(), "/sbin".into()]);
    }
    let mut files = places.into_iter().map(|p| p.join(&name));
    // `is_absolute` keeps a program in the current folder out.
    files.find(|f| f.is_absolute() && f.is_file())
}
fn run(args: &[&str], change: bool) -> io::Result<String> {
    let program = program().ok_or_else(|| io::Error::other(MISSING))?;
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let _ = change;
        let mut command = Command::new(program);
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(unix)]
    let mut command = {
        // SAFETY: geteuid has no preconditions.
        if change && unsafe { libc::geteuid() } != 0 {
            let mut command = Command::new("pkexec");
            command.arg(program);
            command
        } else {
            Command::new(program)
        }
    };
    let out = command.args(args).output()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(text);
    }
    let error = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let error = if error.is_empty() { text } else { error };
    Err(io::Error::other(crate::printable(error.trim())))
}
/// Attaches the device that the local end of a tunnel offers, and returns its
/// bus ID.
pub fn attach(port: u16) -> io::Result<String> {
    let start = Instant::now();
    let bus = loop {
        match usbip::offered(port) {
            Err(_) if start.elapsed() < Duration::from_secs(8) => {
                thread::sleep(Duration::from_millis(200));
            }
            done => break done?,
        }
    };
    let number = port.to_string();
    if cfg!(windows) {
        let to = ["-t", &number, "attach", "-r", "127.0.0.1", "-b", &bus];
        run(
            &[&to[..], &["--receive-mode", "low-latency", "--once"]].concat(),
            true,
        )?;
    } else {
        let to = ["--tcp-port", &number, "attach", "-r", "127.0.0.1", "-b"];
        run(&[&to[..], &[&bus]].concat(), true)?;
    }
    Ok(bus)
}
/// The hub port in the output of `usbip port` that belongs to this tunnel.
fn hub_port(text: &str, port: u16) -> Option<String> {
    let mark = format!("usbip://127.0.0.1:{port}/");
    let mut found = None;
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("Port ") {
            let digits = rest.split(':').next().unwrap_or_default().trim();
            found = digits.parse::<u16>().ok();
        }
        if line.contains(&mark) {
            return found.map(|n| n.to_string());
        }
    }
    None
}
/// Detaches it again. Windows would otherwise try to reconnect for hours. Other
/// USB/IP devices of the user stay as they are.
pub fn detach(port: u16, bus: &str) {
    if let Some(n) = run(&["port"], false).ok().and_then(|t| hub_port(&t, port)) {
        let _ = run(&["detach", "-p", &n], true);
    }
    cancel(port, bus);
}
/// Ends the attempts of the Windows driver to reconnect. It waits 30 seconds
/// before the first one, and its next ones come later and later.
fn cancel(port: u16, bus: &str) {
    if cfg!(windows) {
        let number = port.to_string();
        let to = ["-t", &number, "attach", "-r", "127.0.0.1", "-b", bus];
        let _ = run(&[&to[..], &["--stop"]].concat(), true);
    }
}
/// What the keeper needs from the computer.
trait Client {
    fn listed(&self) -> io::Result<bool>;
    fn cancel(&self);
    fn regain(&self) -> Regain;
    fn attach(&self) -> io::Result<()>;
}
struct Installed {
    host: String,
    port: u16,
    bus: String,
}
impl Client for Installed {
    fn listed(&self) -> io::Result<bool> {
        run(&["port"], false).map(|t| hub_port(&t, self.port).is_some())
    }
    fn cancel(&self) {
        cancel(self.port, &self.bus);
    }
    fn regain(&self) -> Regain {
        // On Linux every attempt would ask for the password.
        #[cfg(unix)]
        // SAFETY: geteuid has no preconditions.
        if unsafe { libc::geteuid() } != 0 {
            return Regain::Never(LOST.into());
        }
        take::regain(&self.host)
    }
    fn attach(&self) -> io::Result<()> {
        attach(self.port).map(drop)
    }
}
/// Connects a USB device again after the network, the other computer or the
/// device was away, until the user stops it.
#[derive(Default)]
pub struct Keeper {
    closed: AtomicBool,
    lost: AtomicBool,
    stopped: AtomicBool,
    over: Mutex<Option<String>>,
    /// Held while the device is attached, so that the end can wait for it.
    step: Mutex<()>,
}
impl Keeper {
    pub fn closed(&self) {
        self.closed.store(true, SeqCst);
    }
    pub fn lost(&self) -> bool {
        self.lost.load(SeqCst)
    }
    /// Why the device does not come back.
    pub fn over(&self) -> Option<String> {
        self.over.lock().unwrap().clone()
    }
    /// Nothing is attached after this returns.
    pub fn stop(&self) -> MutexGuard<'_, ()> {
        self.stopped.store(true, SeqCst);
        self.step.lock().unwrap()
    }
    /// False when the user stopped it.
    fn nap(&self, time: Duration) -> bool {
        let start = Instant::now();
        while !self.stopped.load(SeqCst) {
            let left = time.saturating_sub(start.elapsed());
            if left.is_zero() {
                return true;
            }
            thread::sleep(left.min(Duration::from_millis(200)));
        }
        false
    }
    /// `beat` is a second, or less in a test.
    fn run(&self, client: &impl Client, beat: Duration) {
        let mut wait = beat;
        let mut since = Instant::now();
        while self.nap(beat / 2) {
            // The client needs a moment to remove a device. Reading the list of
            // devices also ends a connection, and then the device stays.
            if !self.closed.swap(false, SeqCst)
                || !(0..10).any(|i| {
                    (i == 0 || self.nap(beat)) && client.listed().is_ok_and(|listed| !listed)
                })
            {
                continue;
            }
            self.lost.store(true, SeqCst);
            client.cancel();
            // A device that fails at once must not come and go all the time.
            if since.elapsed() >= beat * 20 {
                wait = beat;
            } else if !self.nap(wait) {
                return;
            }
            loop {
                match client.regain() {
                    Regain::Never(text) => {
                        *self.over.lock().unwrap() = Some(text);
                        return;
                    }
                    Regain::Yes => {
                        let _step = self.step.lock().unwrap();
                        if self.stopped.load(SeqCst) {
                            return;
                        }
                        if client.attach().is_ok() {
                            break;
                        }
                    }
                    Regain::Later => {}
                }
                if !self.nap(wait) {
                    return;
                }
                wait = (wait * 2).min(beat * 10);
            }
            wait = (wait * 2).min(beat * 10);
            since = Instant::now();
            self.lost.store(false, SeqCst);
        }
    }
}
/// Everything between a paired share and its use on this computer. It waits, so
/// a window calls it on another thread.
pub fn open(link: &Link, language: Lang) -> io::Result<Tunnel> {
    if link.kind == Kind::Folder {
        return Err(io::Error::other(
            "Open shared folders in the desktop app or with \"portripple storage\".",
        ));
    }
    if link.kind == Kind::Usb && program().is_none() {
        return Err(io::Error::other(MISSING));
    }
    acquire(&link.alias, link.kind)?;
    let mut tunnel = Tunnel::start(&link.alias, &link.port.to_string(), link.kind, language)?;
    if link.kind == Kind::Usb {
        let bus = attach(link.port)?;
        tunnel.attached = Some((link.port, bus.clone()));
        let (keeper, client) = (
            tunnel.keeper.clone(),
            Installed {
                host: link.alias.clone(),
                port: link.port,
                bus,
            },
        );
        thread::spawn(move || keeper.run(&client, Duration::from_secs(1)));
    } else {
        // A wrong key, a used port or a missing permission ends it at once.
        thread::sleep(Duration::from_millis(700));
        if !tunnel.alive() {
            return Err(io::Error::other(tunnel.reason()));
        }
    }
    Ok(tunnel)
}
/// Takes the device from another computer if the share allows that.
fn acquire(host: &str, kind: Kind) -> io::Result<()> {
    if kind != Kind::Usb {
        return Ok(());
    }
    match take::take(&[host]) {
        // An older server shares the device but cannot move it.
        Err(e) if e.to_string().ends_with(take::OLD) => Ok(()),
        done => done,
    }
}
#[test]
fn finds_the_port_of_a_tunnel() {
    let linux = "Imported USB devices\n====================\nPort 00: <Port in Use> at Full Speed(12Mbps)\n       unknown vendor : unknown product (0627:0001)\n       3-1 -> usbip://127.0.0.1:13241/1-2\n           -> remote bus/dev 001/002\nPort 08: <Port in Use> at Low Speed(1.5Mbps)\n       x (1:2)\n       4-1 -> usbip://127.0.0.1:13240/1-3\n";
    assert_eq!(hub_port(linux, 13240).as_deref(), Some("8"));
    assert_eq!(hub_port(linux, 13241).as_deref(), Some("0"));
    assert_eq!(hub_port(linux, 1324), None);
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::AtomicUsize};
    const BEAT: Duration = Duration::from_millis(4);
    #[derive(Default)]
    struct Fake {
        here: AtomicBool,
        answers: Mutex<Vec<Regain>>,
        asked: AtomicUsize,
        attached: AtomicUsize,
        cancelled: AtomicUsize,
    }
    impl Client for Arc<Fake> {
        fn listed(&self) -> io::Result<bool> {
            Ok(self.here.load(SeqCst))
        }
        fn cancel(&self) {
            self.cancelled.fetch_add(1, SeqCst);
        }
        fn regain(&self) -> Regain {
            self.asked.fetch_add(1, SeqCst);
            self.answers.lock().unwrap().pop().unwrap_or(Regain::Later)
        }
        fn attach(&self) -> io::Result<()> {
            self.attached.fetch_add(1, SeqCst);
            self.here.store(true, SeqCst);
            Ok(())
        }
    }
    /// The last answer comes first.
    fn start(here: bool, answers: Vec<Regain>) -> (Arc<Keeper>, Arc<Fake>, thread::JoinHandle<()>) {
        let keeper = Arc::<Keeper>::default();
        let fake = Arc::new(Fake {
            here: here.into(),
            answers: answers.into(),
            ..Default::default()
        });
        let (k, f) = (keeper.clone(), fake.clone());
        let job = thread::spawn(move || k.run(&f, BEAT));
        (keeper, fake, job)
    }
    fn until(what: impl Fn() -> bool) {
        let start = Instant::now();
        while !what() {
            assert!(start.elapsed() < Duration::from_secs(20), "too late");
            thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn a_lost_device_comes_back() {
        let (keeper, fake, job) = start(false, vec![Regain::Yes, Regain::Later, Regain::Later]);
        keeper.closed();
        until(|| fake.attached.load(SeqCst) == 1 && !keeper.lost());
        assert_eq!(fake.asked.load(SeqCst), 3);
        assert_eq!(fake.cancelled.load(SeqCst), 1);
        assert!(keeper.over().is_none());
        // It comes back a second time as well.
        fake.answers.lock().unwrap().push(Regain::Yes);
        fake.here.store(false, SeqCst);
        keeper.closed();
        until(|| fake.attached.load(SeqCst) == 2 && !keeper.lost());
        drop(keeper.stop());
        job.join().unwrap();
    }
    #[test]
    fn a_device_that_is_still_here_stays() {
        let (keeper, fake, job) = start(true, vec![Regain::Yes]);
        keeper.closed();
        thread::sleep(BEAT * 40);
        assert!(!keeper.lost());
        drop(keeper.stop());
        job.join().unwrap();
        assert_eq!(fake.asked.load(SeqCst), 0);
    }
    #[test]
    fn another_computer_keeps_the_device() {
        let (keeper, fake, job) = start(false, vec![Regain::Yes, Regain::Never("used".into())]);
        keeper.closed();
        job.join().unwrap();
        assert_eq!(keeper.over().as_deref(), Some("used"));
        assert_eq!(fake.attached.load(SeqCst), 0);
    }
    #[test]
    fn stopping_ends_the_attempts() {
        let (keeper, fake, job) = start(false, vec![]);
        keeper.closed();
        until(|| keeper.lost() && fake.asked.load(SeqCst) > 1);
        drop(keeper.stop());
        job.join().unwrap();
        assert_eq!(fake.attached.load(SeqCst), 0);
    }
}
