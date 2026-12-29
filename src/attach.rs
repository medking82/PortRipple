//! Connects a USB/IP device through the client that the user installed:
//! usbip-win2 on Windows, the usbip tool on Linux.
use crate::{
    lang::Lang,
    messages::{Pace, Reason, Since},
    model::Tunnel,
    pair::{Kind, Link},
    take::{self, Regain},
    usbip,
};
use std::{
    fs::{File, TryLockError},
    io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    thread,
    time::{Duration, Instant},
};
pub const MISSING: &str = "Install a USB/IP client first: usbip-win2 on Windows, usbip on Linux.";
/// A security key connection ends itself after a refused PIN request.
pub const PIN_STOPPED: &str = "Stopped after a refused PIN request.";
pub const OPEN: &str =
    "This connection is already open in another PortRipple program on this computer.";
#[cfg(unix)]
const LOST: &str = "The connection to the device was lost.";

/// Older versions do not know the low-latency mode, so there is no fallback.
pub fn program() -> Option<PathBuf> {
    find("usbip", MISSING).ok()
}
fn find(name: &str, missing: &str) -> io::Result<PathBuf> {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut places: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(windows) {
        let files = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
        places.push(PathBuf::from(files).join("USBip"));
    } else {
        places.extend(["/usr/sbin".into(), "/sbin".into()]);
    }
    let mut own: Option<PathBuf> = None;
    // `is_absolute` keeps a program in the current folder out.
    for file in places.into_iter().map(|p| p.join(&name)) {
        if !file.is_absolute() || !file.is_file() {
            continue;
        }
        #[cfg(unix)]
        if cfg!(target_os = "linux") && !protected(&file) {
            own = own.or(Some(file));
            continue;
        }
        return Ok(file);
    }
    Err(io::Error::other(match own.take() {
        Some(file) => format!(
            "{} can be changed without administrator rights, so PortRipple does not start it with them. Install it with the package manager.",
            file.display()
        ),
        None => missing.to_owned(),
    }))
}
/// Whether this user cannot replace the program, which runs as root after the
/// password question.
#[cfg(unix)]
fn protected(file: &Path) -> bool {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    // SAFETY: geteuid has no preconditions.
    if unsafe { libc::geteuid() } == 0 {
        return true;
    }
    let fixed = |path: &Path| {
        let name = std::ffi::CString::new(path.as_os_str().as_bytes());
        // SAFETY: the name is a string that ends with zero.
        let writable =
            |name: &std::ffi::CString| unsafe { libc::access(name.as_ptr(), libc::W_OK) };
        path.metadata().is_ok_and(|m| m.uid() == 0) && name.is_ok_and(|name| writable(&name) != 0)
    };
    // The folders of a link count as well, because it is followed again later.
    file.ancestors().all(fixed)
        && file
            .canonicalize()
            .is_ok_and(|file| file.ancestors().all(fixed))
}
#[cfg(unix)]
#[test]
fn only_the_system_provides_programs_for_root() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("usbip");
    std::fs::write(&file, "").unwrap();
    // SAFETY: geteuid has no preconditions.
    let root = unsafe { libc::geteuid() } == 0;
    assert_eq!(protected(&file), root);
    let link = dir.path().join("link");
    std::os::unix::fs::symlink("/bin/ls", &link).unwrap();
    assert_eq!(protected(&link), root);
    assert!(protected("/bin/ls".as_ref()) && !protected("/no/such/usbip".as_ref()) || root);
}
fn run(args: &[&str], change: bool) -> io::Result<String> {
    let program = find("usbip", MISSING)?;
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
            let mut command = Command::new(find(
                "pkexec",
                "Install polkit first. It asks for the password.",
            )?);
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
/// The bus ID of the device that the local end of a tunnel offers. When the
/// tunnel ends, another program can get its port.
fn offered(port: u16, stands: impl Fn() -> bool) -> io::Result<String> {
    let start = Instant::now();
    loop {
        let offered = usbip::offered(port);
        if !stands() {
            return Err(Reason::default().into());
        }
        match offered {
            Err(_) if start.elapsed() < Duration::from_secs(8) => {
                thread::sleep(Duration::from_millis(200));
            }
            done => return done,
        }
    }
}
fn attach(port: u16, bus: &str, stands: impl Fn() -> bool) -> io::Result<()> {
    let number = port.to_string();
    if cfg!(windows) {
        let to = ["-t", &number, "attach", "-r", "127.0.0.1", "-b", bus];
        run(
            &[&to[..], &["--receive-mode", "low-latency", "--once"]].concat(),
            true,
        )?;
    } else {
        let to = ["--tcp-port", &number, "attach", "-r", "127.0.0.1", "-b"];
        run(&[&to[..], &[bus]].concat(), true)?;
    }
    if !stands() {
        detach(port, bus);
        return Err(Reason::default().into());
    }
    Ok(())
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
    keeper: Arc<Keeper>,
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
            return Regain::Never(Reason::said(LOST));
        }
        take::regain(&self.host)
    }
    fn attach(&self) -> io::Result<()> {
        let stands = || !self.keeper.stopped();
        let bus = offered(self.port, stands)?;
        attach(self.port, &bus, stands)
    }
}
/// Connects a USB device again after the network, the other computer or the
/// device was away, until the user stops it.
#[derive(Default)]
pub struct Keeper {
    closed: AtomicBool,
    stopped: AtomicBool,
    again: AtomicBool,
    /// Why the last connection through the tunnel broke.
    broke: Mutex<Option<Reason>>,
    /// Since when the device is away, and why it is not back yet.
    lost: Mutex<Option<(Instant, Reason)>>,
    tried: Mutex<Option<Instant>>,
    over: Mutex<Option<Reason>>,
    /// Held while the device is attached, so that the end can wait for it.
    step: Mutex<()>,
}
impl Keeper {
    pub fn closed(&self) {
        self.closed.store(true, SeqCst);
    }
    pub fn broke(&self, reason: Reason) {
        *self.broke.lock().unwrap() = Some(reason);
    }
    pub fn lost(&self) -> Option<(Instant, Reason)> {
        self.lost.lock().unwrap().clone()
    }
    #[cfg(feature = "desktop")]
    pub fn tried(&self) -> Option<Instant> {
        *self.tried.lock().unwrap()
    }
    /// Why the device does not come back.
    pub fn over(&self) -> Option<Reason> {
        self.over.lock().unwrap().clone()
    }
    /// The tunnel ended, or the user does not want the device any more.
    pub fn end(&self) {
        self.stopped.store(true, SeqCst);
    }
    fn stopped(&self) -> bool {
        self.stopped.load(SeqCst)
    }
    /// Nothing is attached after this returns.
    pub fn stop(&self) -> MutexGuard<'_, ()> {
        self.end();
        self.step.lock().unwrap()
    }
    /// Does not wait any longer before the next try.
    pub fn retry(&self) {
        self.again.store(true, SeqCst);
    }
    /// False when the user stopped it.
    fn nap(&self, time: Duration) -> bool {
        self.wait(time, || false)
    }
    fn wait(&self, time: Duration, enough: impl Fn() -> bool) -> bool {
        let start = Since::now();
        while !self.stopped() {
            let left = time.saturating_sub(start.elapsed());
            if left.is_zero() || enough() {
                return true;
            }
            thread::sleep(left.min(Duration::from_millis(200)));
        }
        false
    }
    /// `beat` is a second, or less in a test.
    fn run(&self, client: &impl Client, beat: Duration) {
        let mut pace = Pace::new(beat);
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
            // Without a reason, the device was perhaps only unplugged.
            let reason = self.broke.lock().unwrap().take();
            let reason = reason.unwrap_or_else(|| Reason::said(""));
            *self.lost.lock().unwrap() = Some((Instant::now(), reason.clone()));
            client.cancel();
            // A device that fails at once must not come and go all the time.
            if since.elapsed() >= beat * 20 {
                pace.reset();
            } else if !self.nap(pace.after(&reason)) {
                return;
            }
            loop {
                self.again.store(false, SeqCst);
                let reason = match client.regain() {
                    Regain::Never(reason) => {
                        *self.over.lock().unwrap() = Some(reason);
                        return;
                    }
                    Regain::Yes => {
                        let _step = self.step.lock().unwrap();
                        if self.stopped() {
                            return;
                        }
                        match client.attach() {
                            Ok(()) => break,
                            Err(e) => Reason::of(&e),
                        }
                    }
                    Regain::Later(reason) => reason,
                };
                let wait = pace.after(&reason);
                *self.tried.lock().unwrap() = Some(Instant::now());
                if let Some(lost) = &mut *self.lost.lock().unwrap() {
                    lost.1 = reason;
                }
                if !self.wait(wait, || self.again.load(SeqCst)) {
                    return;
                }
            }
            since = Instant::now();
            *self.lost.lock().unwrap() = None;
        }
    }
}
fn lock(alias: &str) -> String {
    format!("link-{alias}")
}
/// Two programs that open the same link would take the device from each other.
/// The last program can still be ending, or another one only looks.
fn hold(dir: &Path, alias: &str, wait: Duration) -> io::Result<File> {
    crate::private_dir(dir)?;
    let start = Instant::now();
    loop {
        match crate::lease(dir, &lock(alias)) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if start.elapsed() > wait {
                    return Err(io::Error::other(OPEN));
                }
                thread::sleep(Duration::from_millis(20));
            }
            done => return done,
        }
    }
}
/// Whether another program of this user has the link open.
pub fn elsewhere(alias: &str) -> bool {
    let name = format!("{}.lock", lock(alias));
    let file = crate::profile::default_dir().and_then(|dir| File::open(dir.join(name)));
    file.is_ok_and(|f| matches!(f.try_lock_shared(), Err(TryLockError::WouldBlock)))
}
/// Starts the local end of a link, which connects by itself.
pub fn start(link: &Link, language: Lang) -> io::Result<Tunnel> {
    begin(link, language, Duration::from_millis(500), false)
}
fn begin(link: &Link, language: Lang, wait: Duration, back: bool) -> io::Result<Tunnel> {
    let hold = hold(&crate::profile::default_dir()?, &link.alias, wait)?;
    let mut tunnel = Tunnel::start(
        &link.alias,
        &link.port.to_string(),
        link.kind,
        language,
        back,
    )?;
    tunnel.hold = Some(hold);
    Ok(tunnel)
}
/// Everything between a paired share and its use on this computer. It waits, so
/// a window calls it on another thread.
pub fn open(link: &Link, language: Lang) -> io::Result<Tunnel> {
    if link.kind == Kind::Folder {
        return Err(io::Error::other(
            "Open shared folders in the desktop app or with \"portripple storage\".",
        ));
    }
    if link.kind == Kind::Usb {
        find("usbip", MISSING)?;
    }
    let mut tunnel = start(link, language)?;
    if link.kind == Kind::Usb {
        return usb(link, tunnel, acquire);
    }
    if link.kind == Kind::Printer {
        // One that is off can stay open, and works as soon as it is on.
        tunnel.listening()?;
    } else {
        tunnel.answered()?;
    }
    Ok(tunnel)
}
/// Opens a link that was open before this program restarted. A USB device that
/// another computer took in the meantime stays there.
#[cfg(feature = "desktop")]
pub fn reopen(link: &Link, language: Lang) -> io::Result<Tunnel> {
    // The last window can still be closing its links.
    let tunnel = begin(link, language, Duration::from_secs(10), true)?;
    match link.kind {
        Kind::Usb => usb(link, tunnel, regain),
        // It goes on trying, as it did before.
        _ => Ok(tunnel),
    }
}
/// `ask` asks the other computer for the device.
fn usb(link: &Link, mut tunnel: Tunnel, ask: fn(&str) -> io::Result<()>) -> io::Result<Tunnel> {
    // Another program can hold the port and offer a device of its own.
    tunnel.listening()?;
    // Not before the device can be used here.
    ask(&link.alias)?;
    let keeper = tunnel.keeper.clone();
    let stands = || !keeper.stopped();
    let bus = offered(link.port, stands).map_err(|e| tunnel.why(e))?;
    // After a crash, the driver of Windows still tries to connect it.
    detach(link.port, &bus);
    attach(link.port, &bus, stands).map_err(|e| tunnel.why(e))?;
    tunnel.attached = Some((link.port, bus.clone()));
    let client = Installed {
        host: link.alias.clone(),
        port: link.port,
        bus,
        keeper: keeper.clone(),
    };
    thread::spawn(move || keeper.run(&client, Duration::from_secs(1)));
    Ok(tunnel)
}
/// Takes the device from another computer if the share allows that.
fn acquire(host: &str) -> io::Result<()> {
    match take::take(&[host]) {
        // An older server shares the device but cannot move it.
        Err(e) if e.to_string().ends_with(take::OLD) => Ok(()),
        done => done,
    }
}
/// Never takes the device from another computer.
#[cfg(feature = "desktop")]
fn regain(host: &str) -> io::Result<()> {
    match take::regain(host) {
        Regain::Yes => Ok(()),
        // An older server does not know the question, and lends only a device
        // that is free.
        Regain::Never(reason) if reason == Reason::said(take::OLD) => Ok(()),
        Regain::Never(reason) | Regain::Later(reason) => Err(reason.into()),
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
    use std::sync::atomic::AtomicUsize;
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
            let answer = self.answers.lock().unwrap().pop();
            answer.unwrap_or_else(later)
        }
        fn attach(&self) -> io::Result<()> {
            self.attached.fetch_add(1, SeqCst);
            self.here.store(true, SeqCst);
            Ok(())
        }
    }
    fn later() -> Regain {
        Regain::Later(Reason::default())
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
        let (keeper, fake, job) = start(false, vec![Regain::Yes, later(), later()]);
        keeper.closed();
        until(|| fake.attached.load(SeqCst) == 1 && keeper.lost().is_none());
        assert_eq!(fake.asked.load(SeqCst), 3);
        assert_eq!(fake.cancelled.load(SeqCst), 1);
        assert!(keeper.over().is_none());
        // It comes back a second time as well.
        fake.answers.lock().unwrap().push(Regain::Yes);
        fake.here.store(false, SeqCst);
        keeper.closed();
        until(|| fake.attached.load(SeqCst) == 2 && keeper.lost().is_none());
        drop(keeper.stop());
        job.join().unwrap();
    }
    #[test]
    fn a_device_that_is_still_here_stays() {
        let (keeper, fake, job) = start(true, vec![Regain::Yes]);
        keeper.closed();
        thread::sleep(BEAT * 40);
        assert!(keeper.lost().is_none());
        drop(keeper.stop());
        job.join().unwrap();
        assert_eq!(fake.asked.load(SeqCst), 0);
    }
    #[test]
    fn another_computer_keeps_the_device() {
        let used = Reason::said("used");
        let (keeper, fake, job) = start(false, vec![Regain::Yes, Regain::Never(used.clone())]);
        keeper.closed();
        job.join().unwrap();
        assert_eq!(keeper.over(), Some(used));
        assert_eq!(fake.attached.load(SeqCst), 0);
    }
    #[test]
    fn stopping_ends_the_attempts() {
        let (keeper, fake, job) = start(false, vec![]);
        keeper.closed();
        until(|| keeper.lost().is_some() && fake.asked.load(SeqCst) > 1);
        drop(keeper.stop());
        job.join().unwrap();
        assert_eq!(fake.attached.load(SeqCst), 0);
    }
    #[test]
    fn a_loss_keeps_its_time_and_gets_the_newest_reason() {
        let paused = Reason::said("paused");
        let answers = vec![Regain::Later(paused.clone()), later()];
        let (keeper, fake, job) = start(false, answers);
        let cut = Reason {
            said: false,
            text: "Timeout, server desk not responding.".into(),
        };
        keeper.broke(cut);
        keeper.closed();
        until(|| keeper.lost().is_some());
        let since = keeper.lost().unwrap().0;
        until(|| keeper.lost().is_some_and(|lost| lost.1 == paused));
        assert_eq!(keeper.lost().unwrap().0, since);
        drop(keeper.stop());
        job.join().unwrap();
        assert_eq!(fake.attached.load(SeqCst), 0);
    }
    /// The program `ssh` comes from PATH, so another process does the work.
    #[cfg(all(unix, feature = "desktop"))]
    #[test]
    fn a_restart_takes_the_device_from_nobody() {
        use std::{fs, os::unix::fs::PermissionsExt};
        const THIS: &str = "attach::tests::a_restart_takes_the_device_from_nobody";
        const HOME: &str = "PORTRIPPLE_TEST_HOME";
        if let Some(home) = std::env::var_os(HOME) {
            let error = regain("office").err().map(|e| e.to_string());
            return fs::write(Path::new(&home).join("error"), error.unwrap_or_default()).unwrap();
        }
        let home = tempfile::tempdir().unwrap();
        let ssh = home.path().join("ssh");
        fs::write(&ssh, "#!/bin/sh\ncat >>$HOME/asked; . $HOME/answer\n").unwrap();
        fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
        let path = std::env::join_paths([home.path(), "/bin".as_ref(), "/usr/bin".as_ref()]);
        let path = path.unwrap();
        for (answer, error) in [
            (r"printf 'PRtake\0\004'", take::IN_USE),
            (r"printf 'PRtake\0\002'", ""),
            // An older version does not know the question.
            ("echo 'PortRipple: LAN' >&2; exit 1", ""),
        ] {
            fs::write(home.path().join("answer"), answer).unwrap();
            let mut run = Command::new(crate::program().unwrap());
            run.args(["--exact", THIS]).env("PATH", &path);
            run.env("HOME", home.path()).env(HOME, home.path());
            assert!(run.output().unwrap().status.success());
            let asked = home.path().join("asked");
            assert_eq!(fs::read(&asked).unwrap(), take::REGAIN);
            fs::remove_file(asked).unwrap();
            let text = fs::read_to_string(home.path().join("error")).unwrap();
            assert_eq!(text, error);
        }
    }
    #[test]
    fn a_link_waits_for_the_program_that_had_it() {
        let dir = tempfile::tempdir().unwrap();
        let hold = |wait| hold(dir.path(), "office", Duration::from_millis(wait));
        let last = hold(0).unwrap();
        assert_eq!(hold(40).unwrap_err().to_string(), OPEN);
        // A window that restarts for an update needs a moment to end.
        thread::scope(|s| {
            s.spawn(|| {
                thread::sleep(Duration::from_millis(100));
                drop(last);
            });
            hold(5000).unwrap();
        });
    }
    #[test]
    fn another_try_can_come_at_once() {
        let hour = Duration::from_secs(3600);
        let keeper = Arc::<Keeper>::default();
        let k = keeper.clone();
        let job = thread::spawn(move || k.wait(hour, || k.again.load(SeqCst)));
        keeper.retry();
        assert!(job.join().unwrap());
    }
}
