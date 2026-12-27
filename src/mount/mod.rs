//! Per-mount loopback WebDAV adapter. All file operations still go through the
//! paired, forced SSH command; never export the local filesystem.
mod cache;
mod fs;
mod native;
pub mod status;
#[cfg(target_os = "macos")]
mod unsent;
use crate::messages::Pace;
use dav_server::{DavHandler, DavMethodSet, body::Body, memls::MemLs};
use hyper::{
    Request, Response,
    body::{Frame, Incoming, SizeHint},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    io,
    path::Path,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::{Duration, Instant},
};
#[cfg(target_os = "macos")]
pub use {native::reveal, unsent::refused};

/// Mounts a share, or shows the volume that a worker already serves. One of an
/// older version gives way, unless a program uses its volume.
#[cfg(not(target_os = "macos"))]
pub fn start(host: &str) -> io::Result<()> {
    let host = checked(host)?;
    if outdated(host)? {
        let _ = stop(host);
    }
    let volume = match running(host)? {
        Some(volume) => volume,
        None => launch(host)?,
    };
    native::reveal(&volume);
    Ok(())
}
/// Puts a worker of this version in the place of an older one. Nothing changes
/// if a program uses the volume.
#[cfg(not(target_os = "macos"))]
pub fn renew(host: &str) -> io::Result<()> {
    let host = checked(host)?;
    // Unlike on macOS, the new worker does not wait for the other computer.
    crate::storage::remote(host, "list", "", Path::new(""))?;
    if outdated(host)? {
        stop(host)?;
        launch(host)?;
    }
    Ok(())
}
/// Starts a worker and returns its volume.
#[cfg(not(target_os = "macos"))]
fn launch(host: &str) -> io::Result<String> {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    let mut cmd = Command::new(crate::program()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
        detach(&mut cmd);
    }
    let mut child = cmd
        .args(["storage", "mount-worker", host])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut line = String::new();
    io::BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    if line.trim() == "READY" {
        std::fs::read_to_string(record(host)?)
    } else {
        Err(io::Error::other(
            "Cannot mount share. Check SSH pairing and the system WebDAV client.",
        ))
    }
}
/// Prepares a program that goes on after this command ends, the worker or the
/// file manager. If it held the output of this command, a reader would wait
/// until that program ends too.
#[cfg(windows)]
fn detach(cmd: &mut std::process::Command) {
    use std::process::Stdio;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetStdHandle(which: u32) -> *mut core::ffi::c_void;
        fn SetHandleInformation(handle: *mut core::ffi::c_void, mask: u32, flags: u32) -> i32;
    }
    const INHERIT: u32 = 1;
    // Windows gives a child every handle that may be inherited, also those it
    // does not use. Input, output and error.
    for which in [-10i32, -11, -12] {
        // SAFETY: plain numbers and a handle of this process. A missing handle
        // makes the second call fail, which changes nothing.
        unsafe { SetHandleInformation(GetStdHandle(which as u32), INHERIT, 0) };
    }
    // And a command takes from this process what it does not name.
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
}
#[cfg(not(target_os = "macos"))]
fn record(host: &str) -> io::Result<std::path::PathBuf> {
    Ok(crate::profile::default_dir()?.join(format!("mount-{host}.url")))
}
/// Whether an older version serves this share.
fn outdated(host: &str) -> io::Result<bool> {
    let dir = crate::profile::default_dir()?;
    Ok(status::of(&dir, host).is_some_and(|mounted| mounted.old))
}
/// Whether a worker holds the lock of this share. One of 0.4.7 has none on macOS.
fn runs(dir: &Path, host: &str) -> bool {
    std::fs::File::open(dir.join(format!("mount-{host}.lock")))
        .is_ok_and(|f| matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))
}
/// Whether the volume of this share is there and has a worker.
#[cfg(not(target_os = "macos"))]
fn active(dir: &Path, host: &str) -> bool {
    dir.join(format!("mount-{host}.url")).is_file() && runs(dir, host)
}
#[cfg(target_os = "macos")]
fn active(dir: &Path, host: &str) -> bool {
    native::find(dir, host).is_ok_and(|volume| volume.is_some())
}
/// The volume that a worker already serves, so mounting twice does not add a
/// second one. None when a new worker should start.
#[cfg(not(target_os = "macos"))]
fn running(host: &str) -> io::Result<Option<String>> {
    let dir = crate::profile::default_dir()?;
    crate::private_dir(&dir)?;
    // A worker takes a few seconds to notice that its volume was ejected.
    for _ in 0..24 {
        match crate::lease(&dir, &format!("mount-{host}")) {
            Ok(_) => return Ok(None),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if let Ok(volume) = std::fs::read_to_string(record(host)?)
            && native::mounted(&volume)
        {
            return Ok(Some(volume));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(io::Error::other(
        "This share is still being mounted. Try again.",
    ))
}
/// On macOS a mount is a per-user LaunchAgent: launchd starts it at login and
/// restarts its worker after a failure. Ejecting the volume stops it until
/// the next login; `storage unmount` removes it.
#[cfg(target_os = "macos")]
pub fn start(host: &str) -> io::Result<()> {
    let host = checked(host)?;
    // Save a login item only for a share that answered once, so a mistyped
    // alias does not keep retrying at every login.
    if !agent::saved(host)? {
        crate::storage::remote(host, "list", "", Path::new(""))?;
    }
    agent::save(host)?;
    let dir = crate::profile::default_dir()?;
    let mut volume = native::find(&dir, host)?;
    if let Some(path) = &volume
        && outdated(host)?
        && native::retire(path).is_ok()
    {
        volume = None;
    }
    if volume.is_none() {
        // A worker that waits for the other computer tries again at once.
        agent::restart(host)?;
    }
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        if let Some(volume) = native::find(&dir, host)? {
            native::reveal(&volume);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(io::Error::other(agent::last_log(host).unwrap_or_else(
        || "Saved. The share appears when its server is reachable.".into(),
    )))
}
#[cfg(target_os = "macos")]
pub fn renew(host: &str) -> io::Result<()> {
    let host = checked(host)?;
    let dir = crate::profile::default_dir()?;
    if let Some(volume) = native::find(&dir, host)?
        && outdated(host)?
        && agent::ours(host)
    {
        native::retire(&volume)?;
        // Meanwhile the user can have removed the share or mounted it again.
        if agent::ours(host) && native::find(&dir, host)?.is_none() {
            agent::save(host)?;
            agent::restart(host)?;
        }
    }
    Ok(())
}
/// Ejects the volume and waits for its worker to end.
#[cfg(not(target_os = "macos"))]
pub fn stop(host: &str) -> io::Result<()> {
    let host = checked(host)?;
    let dir = crate::profile::default_dir()?;
    if !active(&dir, host) {
        return Ok(());
    }
    native::unmount(&std::fs::read_to_string(record(host)?)?)?;
    for _ in 0..40 {
        if !active(&dir, host) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err(io::Error::other("The share is still mounted. Try again."))
}
#[cfg(target_os = "macos")]
pub fn stop(host: &str) -> io::Result<()> {
    let host = checked(host)?;
    if let Some(volume) = native::find(&crate::profile::default_dir()?, host)? {
        native::unmount(&volume)?;
    }
    agent::remove(host)?;
    unsent::give_up_all(host)
}
#[cfg(target_os = "macos")]
mod agent {
    use std::{
        fs, io,
        io::{Read, Seek, SeekFrom, Write},
        path::{Path, PathBuf},
        process::Command,
    };
    fn label(host: &str) -> String {
        format!("io.github.medking82.PortRipple.mount.{host}")
    }
    fn domain() -> String {
        // SAFETY: getuid has no preconditions.
        format!("gui/{}", unsafe { libc::getuid() })
    }
    fn file(host: &str) -> io::Result<PathBuf> {
        let home = std::env::home_dir().ok_or_else(crate::invalid)?;
        Ok(home.join(format!("Library/LaunchAgents/{}.plist", label(host))))
    }
    fn log(host: &str) -> io::Result<PathBuf> {
        let home = std::env::home_dir().ok_or_else(crate::invalid)?;
        Ok(home.join(format!("Library/Logs/PortRipple-mount-{host}.log")))
    }
    pub(super) fn saved(host: &str) -> io::Result<bool> {
        file(host)?.try_exists()
    }
    /// The worker's latest message, shown when the volume does not appear.
    pub(super) fn last_log(host: &str) -> Option<String> {
        last_line(&log(host).ok()?)
    }
    pub(super) fn last_line(log: &Path) -> Option<String> {
        let end = tail(log, 16 << 10).ok()?;
        let text = String::from_utf8_lossy(&end);
        let line = text.lines().rev().find(|l| !l.trim().is_empty())?;
        Some(crate::printable(line).chars().take(300).collect())
    }
    fn tail(log: &Path, most: u64) -> io::Result<Vec<u8>> {
        let mut file = fs::File::open(log)?;
        let start = file.metadata()?.len().saturating_sub(most);
        file.seek(SeekFrom::Start(start))?;
        let mut end = vec![];
        file.take(most).read_to_end(&mut end)?;
        Ok(end)
    }
    /// Keeps only the end of a large log. launchd appends to this same file.
    pub(super) fn shorten_log(host: &str) -> io::Result<()> {
        let log = log(host)?;
        if fs::metadata(&log)?.len() > 1 << 20 {
            fs::write(&log, tail(&log, 64 << 10)?)?;
        }
        Ok(())
    }
    fn launchctl(args: &[&str]) -> io::Result<()> {
        let out = Command::new("/bin/launchctl").args(args).output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(io::Error::other(format!(
                "launchctl {}: {}",
                args[0],
                String::from_utf8_lossy(&out.stderr).trim()
            )))
        }
    }
    fn xml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    }
    fn program() -> io::Result<String> {
        let exe = crate::program()?.canonicalize()?;
        Ok(xml(exe.to_str().ok_or_else(crate::invalid)?))
    }
    /// Whether the login item starts this program. One that starts a copy in
    /// another folder only changes when the user mounts the share again.
    pub(super) fn ours(host: &str) -> bool {
        let Ok((file, program)) = file(host).and_then(|file| Ok((file, program()?))) else {
            return false;
        };
        let line = format!("<string>{program}</string>");
        fs::read_to_string(file).is_ok_and(|body| body.contains(&line))
    }
    /// Writes the login item. A worker that runs keeps running.
    pub(super) fn save(host: &str) -> io::Result<()> {
        let exe = program()?;
        let log = log(host)?;
        let log = xml(log.to_str().ok_or_else(crate::invalid)?);
        let label = label(host);
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{label}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{exe}</string>
		<string>storage</string>
		<string>mount-worker</string>
		<string>{host}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<dict>
		<key>SuccessfulExit</key>
		<false/>
	</dict>
	<key>ThrottleInterval</key>
	<integer>30</integer>
	<key>LimitLoadToSessionType</key>
	<string>Aqua</string>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#
        );
        let path = file(host)?;
        if fs::read_to_string(&path).is_ok_and(|s| s == body) {
            return Ok(());
        }
        let dir = path.parent().ok_or_else(crate::invalid)?;
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(body.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(&path).map_err(|e| e.error)?;
        Ok(())
    }
    /// Starts the worker anew. "kickstart" does nothing for one that runs, and
    /// launchd refuses it once an update has replaced the program.
    pub(super) fn restart(host: &str) -> io::Result<()> {
        let _ = launchctl(&["bootout", &format!("{}/{}", domain(), label(host))]);
        let path = file(host)?;
        let path = path.to_str().ok_or_else(crate::invalid)?;
        // bootout finishes asynchronously; a quick bootstrap can still collide.
        let mut result = launchctl(&["bootstrap", &domain(), path]);
        for _ in 0..10 {
            if result.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
            result = launchctl(&["bootstrap", &domain(), path]);
        }
        result
    }
    pub(super) fn remove(host: &str) -> io::Result<()> {
        // Most connections were never mounted.
        if !saved(host)? {
            return Ok(());
        }
        let _ = launchctl(&["bootout", &format!("{}/{}", domain(), label(host))]);
        fs::remove_file(file(host)?)
    }
}
/// Exit 0 for what a restart cannot fix, so launchd stops trying.
pub fn worker(host: &str) -> io::Result<()> {
    match serve(host) {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::AlreadyExists | io::ErrorKind::InvalidInput
            ) =>
        {
            crate::eprint!("PortRipple {host}: {e}");
            Ok(())
        }
        result => result,
    }
}
fn checked(host: &str) -> io::Result<&str> {
    match crate::alias(host) {
        Ok(host) if host.len() <= 64 && !matches!(host, "." | "..") => Ok(host),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid share alias",
        )),
    }
}
fn serve(host: &str) -> io::Result<()> {
    let host = checked(host)?;
    let dir = crate::profile::default_dir()?;
    crate::private_dir(&dir)?;
    let _owner = crate::lease(&dir, &format!("mount-{host}"))?;
    let _state = status::begin(&dir, host);
    #[cfg(target_os = "macos")]
    {
        status::waiting(unsent::count(host));
        let _ = agent::shorten_log(host);
    }
    // One that an older version wrote. It counts from the next login on.
    #[cfg(target_os = "macos")]
    if agent::saved(host)? {
        agent::save(host)?;
    }
    let mut wait = Duration::from_secs(5);
    let mut reason = String::new();
    let writable = loop {
        let list = crate::storage::remote(host, "list", "", Path::new(""));
        status::heard(&list);
        match list {
            Ok(list) => break list.ok_or_else(crate::invalid)?.writable,
            // At login the network or the server may not be up yet.
            Err(e) if cfg!(target_os = "macos") => {
                // Nobody empties the log, so it gets each reason once.
                if reason != e.to_string() {
                    reason = e.to_string();
                    #[cfg(target_os = "macos")]
                    let _ = agent::shorten_log(host);
                    crate::eprint!("PortRipple {host}: {reason}. Trying again.");
                }
                std::thread::sleep(wait);
                // A refusal can last, and a server can block who asks too often.
                let most = if crate::storage::lost(&e) { 30 } else { 300 };
                wait = (wait * 2).min(Duration::from_secs(most));
            }
            Err(e) => return Err(e),
        }
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let mut nonce = [0u8; 16];
    getrandom::fill(&mut nonce).map_err(|_| io::Error::other("OS randomness unavailable"))?;
    let prefix = format!("/{:032x}/{host}", u128::from_le_bytes(nonce));
    let url = format!("http://127.0.0.1:{port}{prefix}/");
    let bridge = fs::Bridge::new(host.into(), writable);
    let handler = handler(&bridge, &prefix)?;
    #[cfg(target_os = "macos")]
    {
        let _context = rt.enter();
        unsent::resume(&bridge)?;
    }
    rt.spawn(connections(
        listener,
        handler,
        bridge.clone(),
        prefix,
        port,
        IDLE,
    ));
    rt.spawn(recover(host.to_owned()));
    let volume = native::attach(host, &url, writable)?;
    #[cfg(not(target_os = "macos"))]
    {
        use std::io::Write;
        // The mount address is a capability. NamedTempFile keeps it private.
        let file = record(host)?;
        let mut next = tempfile::NamedTempFile::new_in(file.parent().ok_or_else(crate::invalid)?)?;
        write!(next, "{volume}")?;
        next.persist(file).map_err(|e| e.error)?;
    }
    status::opened();
    crate::print!("READY");
    // Only macOS can look without another program.
    let pause = Duration::from_secs(if cfg!(target_os = "macos") { 2 } else { 8 });
    loop {
        std::thread::sleep(pause);
        #[cfg(target_os = "macos")]
        status::waiting(unsent::count(host));
        if !native::mounted(&volume) {
            break;
        }
    }
    #[cfg(not(target_os = "linux"))]
    rt.block_on(async {
        let _ = tokio::time::timeout(Duration::from_secs(10), bridge.finish()).await;
    });
    // Do not wait for requests that nobody reads any more.
    rt.shutdown_background();
    #[cfg(target_os = "macos")]
    if fs::gave_up() || unsent::count(host) > 0 {
        // The system drops a volume that does not answer. launchd starts this
        // worker again, which sends the rest and brings the volume back.
        return Err(io::Error::other("The other computer did not answer."));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = std::fs::remove_file(record(host)?);
    Ok(())
}
fn handler(bridge: &fs::Bridge, prefix: &str) -> io::Result<DavHandler> {
    let mut methods = vec!["options", "propfind", "head", "get"];
    if bridge.writable {
        methods.extend(["put", "mkcol", "lock", "unlock"]);
        if cfg!(windows) {
            methods.extend(["proppatch", "delete"]);
        }
    }
    let mut builder = DavHandler::builder()
        .strip_prefix(prefix)
        .read_buf_size(256 << 10)
        .methods(DavMethodSet::from_vec(methods).map_err(io::Error::other)?)
        .filesystem(Box::new(bridge.clone()));
    if bridge.writable {
        builder = builder.locksystem(MemLs::new());
    }
    Ok(builder.build_handler())
}
/// Asks again while the other computer does not answer. No program may use the
/// folder at that time.
async fn recover(host: String) {
    let lost = || status::lost().filter(|reason| !reason.unpaired());
    loop {
        status::LOST.notified().await;
        let mut pace = Pace::new(Duration::from_secs(3));
        while let Some(reason) = lost() {
            tokio::time::sleep(pace.after(&reason)).await;
            // Another request can have worked in the meantime.
            if lost().is_some() {
                let at = host.clone();
                let ask = move |_| crate::storage::remote(&at, "list", "", Path::new(""));
                let _ = fs::patient(&host, Duration::ZERO, false, ask).await;
            }
        }
    }
}
/// A private folder for a file on its way.
fn stage(host: &str) -> io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("portripple-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    #[cfg(target_os = "macos")]
    {
        let folder = unsent::folder(host)?;
        crate::private_dir(&folder)?;
        builder.tempdir_in(folder)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = host;
        builder.tempdir()
    }
}
/// The bytes that a request asks for, if it names one range.
fn range<B>(req: &Request<B>) -> Option<(u64, Option<u64>)> {
    let text = req.headers().get("range")?.to_str().ok()?;
    let (from, to) = text.strip_prefix("bytes=")?.split_once('-')?;
    let from = from.trim().parse().ok()?;
    let end = match to.trim() {
        "" => None,
        to => Some(to.parse::<u64>().ok()?.checked_add(1)?),
    };
    end.is_none_or(|end| end > from).then_some((from, end))
}
/// Closes a connection that sends no request for this long.
const IDLE: Duration = Duration::from_secs(60);
/// How many connections can be open. Any local process can open the port, and
/// Windows opens a connection for almost every request and keeps it for later.
/// The one that has rested for the longest makes room for a new one.
const MANY: usize = 64;
/// A connection, and what it does since when.
struct Peer {
    now: Mutex<(Doing, Instant)>,
    close: tokio::sync::Notify,
}
#[derive(Clone, Copy, PartialEq)]
enum Doing {
    /// It has not asked for anything yet.
    Nothing,
    Waiting,
    Resting,
}
impl Peer {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            now: Mutex::new((Doing::Nothing, Instant::now())),
            close: Default::default(),
        })
    }
    fn now(&self) -> (Doing, Instant) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn set(&self, doing: Doing) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) = (doing, Instant::now());
    }
}
/// An answer. The connection rests once all of it is sent.
struct Answer(Body, Arc<Peer>);
impl hyper::body::Body for Answer {
    type Data = bytes::Bytes;
    type Error = io::Error;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context,
    ) -> Poll<Option<io::Result<Frame<Self::Data>>>> {
        Pin::new(&mut self.0).poll_frame(cx)
    }
    fn is_end_stream(&self) -> bool {
        self.0.is_end_stream()
    }
    fn size_hint(&self) -> SizeHint {
        self.0.size_hint()
    }
}
impl Drop for Answer {
    fn drop(&mut self) {
        self.1.set(Doing::Resting);
    }
}
/// Closes the connection that has rested for the longest. Returns false if
/// none of them rests.
fn make_room(peers: &mut Vec<Arc<Peer>>) -> bool {
    // The task of an open connection holds it too.
    peers.retain(|peer| Arc::strong_count(peer) > 1);
    if peers.len() < MANY {
        return true;
    }
    let times = peers.iter().map(|peer| peer.now()).enumerate();
    let resting = times.filter(|(_, (doing, _))| *doing != Doing::Waiting);
    let Some((n, _)) = resting.min_by_key(|(_, (_, since))| *since) else {
        return false;
    };
    peers.swap_remove(n).close.notify_one();
    true
}
async fn connections(
    listener: std::net::TcpListener,
    handler: DavHandler,
    bridge: fs::Bridge,
    prefix: String,
    port: u16,
    idle: Duration,
) {
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let mut peers = Vec::new();
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            // One failed accept must not take the volume down.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        if !make_room(&mut peers) {
            continue;
        }
        let peer = Peer::new();
        peers.push(peer.clone());
        let (handler, bridge) = (handler.clone(), bridge.clone());
        let prefix = prefix.clone();
        tokio::spawn(async move {
            let client = peer.clone();
            let service = service_fn(move |req: Request<Incoming>| {
                let (handler, bridge) = (handler.clone(), bridge.clone());
                let method = req.method().clone();
                let (prefix, client) = (prefix.clone(), client.clone());
                async move {
                    client.set(Doing::Waiting);
                    let mut ok = allowed(&req, &prefix, port);
                    // One that names a lock only makes it last longer.
                    if ok && method.as_str() == "LOCK" && !req.headers().contains_key("if") {
                        ok = !bridge.refuses(req.uri(), &prefix).await;
                    }
                    if ok && cfg!(windows) && method == hyper::Method::DELETE {
                        ok = bridge.new_here(req.uri(), &prefix);
                    }
                    let resp = if req.method() == hyper::Method::OPTIONS
                        && req.uri().path() == "/"
                        && !req.headers().contains_key("origin")
                    {
                        Response::builder()
                            .header("DAV", "1, 2")
                            .header("MS-Author-Via", "DAV")
                            .body(Body::empty())
                            .unwrap()
                    } else if ok {
                        let range = range(&req).filter(|_| req.method() == hyper::Method::GET);
                        fs::needed(async {
                            if method.as_str() == "UNLOCK" {
                                bridge.closed(req.uri(), &prefix).await;
                            }
                            let answer = if cfg!(windows) && method.as_str() == "PROPPATCH" {
                                let (parts, body) = req.into_parts();
                                let Some(body) = whole(body).await else {
                                    return failed();
                                };
                                if unprotects(&String::from_utf8_lossy(&body))
                                    && !bridge.made_here(&parts.uri, &prefix)
                                {
                                    return Response::builder()
                                        .status(403)
                                        .body(Body::empty())
                                        .unwrap();
                                }
                                let req = Request::from_parts(
                                    parts,
                                    Body::from(bytes::Bytes::from(body)),
                                );
                                fs::RANGE.scope(range, handler.handle(req)).await
                            } else {
                                fs::RANGE.scope(range, handler.handle(req)).await
                            };
                            // macOS asks for a range while a program reads the
                            // file, and takes an error for the end of the file.
                            if cfg!(target_os = "macos")
                                && range.is_some()
                                && !answer.status().is_success()
                            {
                                std::future::pending::<()>().await;
                            }
                            if cfg!(windows) && method.as_str() == "PROPFIND" {
                                return read_only(answer, &bridge, &prefix).await;
                            }
                            answer
                        })
                        .await
                    } else {
                        Response::builder().status(403).body(Body::empty()).unwrap()
                    };
                    if std::env::var_os("PORTRIPPLE_TRACE_MOUNT").is_some() {
                        crate::eprint!("DAV {method} {}", resp.status());
                    }
                    Ok::<_, std::convert::Infallible>(resp.map(|body| Answer(body, client)))
                }
            });
            let mut connection = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(idle)
                .serve_connection(TokioIo::new(stream), service);
            let over = async {
                let _ = (&mut connection).await;
                false
            };
            let close = async {
                peer.close.notified().await;
                true
            };
            if futures_lite::future::or(over, close).await {
                let (doing, since) = peer.now();
                if doing != Doing::Waiting && since.elapsed() > Duration::from_millis(200) {
                    // Closed in the usual way, each one keeps its port for two
                    // minutes. Many small files could then use up all ports.
                    let stream = connection.into_parts().io.into_inner();
                    let _ = stream.set_zero_linger();
                } else if doing != Doing::Nothing {
                    // An answer that is on its way still arrives.
                    Pin::new(&mut connection).graceful_shutdown();
                    let _ = connection.await;
                }
            }
        });
    }
}
/// Windows writes to its own copy first and does not tell the program that the
/// other computer refused. It refuses by itself to change or delete a file that
/// is marked as read-only, so the files that are already there are marked.
async fn read_only(answer: Response<Body>, bridge: &fs::Bridge, prefix: &str) -> Response<Body> {
    let (mut head, body) = answer.into_parts();
    let Some(list) = whole(body).await else {
        return failed();
    };
    let list = mark_read_only(&String::from_utf8_lossy(&list), |path| {
        // A new file is still on its way and has to take its content.
        path.parse().is_ok_and(|uri| bridge.new_here(&uri, prefix))
    });
    head.headers.remove(hyper::header::CONTENT_LENGTH);
    Response::from_parts(head, Body::from(list))
}
fn failed() -> Response<Body> {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = hyper::StatusCode::INTERNAL_SERVER_ERROR;
    response
}
async fn whole<B>(mut body: B) -> Option<Vec<u8>>
where
    B: hyper::body::Body + Unpin,
{
    use bytes::Buf;
    let mut all = Vec::new();
    while let Some(frame) = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx)).await {
        if let Ok(data) = frame.ok()?.into_data() {
            let mut data = data;
            while data.has_remaining() {
                let part = data.chunk();
                all.extend_from_slice(part);
                let len = part.len();
                data.advance(len);
            }
        }
    }
    Some(all)
}
/// Whether a change of attributes takes the read-only bit away from a file, and
/// does nothing else. Windows does that just before it replaces or deletes a
/// read-only file, and then does not tell that the other computer refused.
#[cfg_attr(not(windows), allow(dead_code))]
fn unprotects(change: &str) -> bool {
    // A copy sends the times of the file along.
    !change.contains("Time>")
        && change
            .split_once("<Z:Win32FileAttributes>")
            .and_then(|(_, rest)| rest.split_once('<'))
            .and_then(|(value, _)| u32::from_str_radix(value, 16).ok())
            // Neither read-only nor a folder.
            .is_some_and(|attributes| attributes & 0x11 == 0)
}
#[cfg(test)]
#[test]
fn only_a_change_that_unprotects_a_file_is_told_apart() {
    let change = |properties: &str| format!("<D:prop>{properties}</D:prop>");
    let attributes = |value| format!("<Z:Win32FileAttributes>{value}</Z:Win32FileAttributes>");
    let time = "<Z:Win32LastModifiedTime>x</Z:Win32LastModifiedTime>";
    assert!(unprotects(&change(&attributes("00000020"))));
    assert!(!unprotects(&change(&attributes("00000021"))));
    assert!(!unprotects(&change(&attributes("00000010"))));
    assert!(!unprotects(&change(&format!(
        "{time}{}",
        attributes("00000020")
    ))));
    assert!(!unprotects(&change(time)));
}
/// Adds the read-only bit to each file of a listing, unless `new` names it.
/// Folders keep their attributes.
#[cfg_attr(not(windows), allow(dead_code))]
fn mark_read_only(list: &str, new: impl Fn(&str) -> bool) -> String {
    const ATTRIBUTES: &str = "<Z:Win32FileAttributes>";
    list.split_inclusive("</D:response>")
        .map(|entry| {
            let href = entry
                .split_once("<D:href>")
                .and_then(|(_, rest)| rest.split_once("</D:href>"));
            if href.is_some_and(|(path, _)| new(&path.replace("&amp;", "&"))) {
                return entry.to_owned();
            }
            // 0x20 is an ordinary file and 0x02 a hidden one. 0x01 is read-only.
            entry
                .replace(
                    &format!("{ATTRIBUTES}00000020<"),
                    &format!("{ATTRIBUTES}00000021<"),
                )
                .replace(
                    &format!("{ATTRIBUTES}00000022<"),
                    &format!("{ATTRIBUTES}00000023<"),
                )
        })
        .collect()
}
#[cfg(test)]
#[test]
fn only_the_files_already_there_are_read_only() {
    let entry = |name: &str, attributes: &str| {
        format!(
            "<D:response><D:href>/t/{name}</D:href><Z:Win32FileAttributes>{attributes}</Z:Win32FileAttributes></D:response>"
        )
    };
    let list = |old: &str, hidden: &str| {
        [
            entry("", "00000010"),
            entry("old", old),
            entry(".hidden", hidden),
            entry("new", "00000020"),
        ]
        .concat()
    };
    let marked = mark_read_only(&list("00000020", "00000022"), |path| path == "/t/new");
    assert_eq!(marked, list("00000021", "00000023"));
}
fn allowed<B>(req: &Request<B>, prefix: &str, port: u16) -> bool {
    let h = req.headers();
    !h.contains_key("origin")
        && !h.contains_key("sec-fetch-site")
        && h.get("host")
            .is_some_and(|v| v == format!("127.0.0.1:{port}").as_str())
        && req
            .uri()
            .path()
            .strip_prefix(prefix)
            .is_some_and(|s| s.is_empty() || s.starts_with('/'))
}
#[test]
fn capability_is_scoped() {
    let r = |path: &str| {
        Request::builder()
            .uri(path)
            .header("Host", "127.0.0.1:3210")
            .body(())
            .unwrap()
    };
    assert!(allowed(&r("/secret/share/file"), "/secret/share", 3210));
    assert!(!allowed(&r("/secret/share2"), "/secret/share", 3210));
    assert!(!allowed(&r("/"), "/secret/share", 3210));
    let mut web = r("/secret/share/");
    web.headers_mut()
        .insert("origin", "https://example.org".parse().unwrap());
    assert!(!allowed(&web, "/secret/share", 3210));
}
#[test]
fn ranges_are_read() {
    let r = |text: &str| range(&Request::builder().header("Range", text).body(()).unwrap());
    assert_eq!(r("bytes=5-9"), Some((5, Some(10))));
    assert_eq!(r("bytes=5-"), Some((5, None)));
    for other in [
        "bytes=-5",
        "bytes=9-5",
        "bytes=0-1,4-5",
        "lines=1-2",
        "bytes=5-18446744073709551615",
    ] {
        assert_eq!(r(other), None, "{other}");
    }
}
#[test]
fn idle_connections_are_closed() {
    use std::io::{Read, Write};
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let handler = DavHandler::builder().build_handler();
    let bridge = fs::Bridge::new("unused".into(), false);
    let idle = Duration::from_millis(300);
    rt.spawn(connections(
        listener,
        handler,
        bridge,
        "/x".into(),
        port,
        idle,
    ));
    // One peer never sends a request; the other goes quiet after its first.
    for request in ["", "OPTIONS / HTTP/1.1\r\nHost: a\r\n\r\n"] {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).expect("still open");
        assert_eq!(answer.starts_with("HTTP/1.1 200"), !request.is_empty());
    }
}
/// Windows opens a connection for almost every request and keeps it for later.
#[test]
fn a_resting_connection_makes_room_for_a_new_one() {
    use std::io::{Read, Write};
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    rt.spawn(connections(
        listener,
        DavHandler::builder().build_handler(),
        fs::Bridge::new("unused".into(), false),
        "/x".into(),
        port,
        IDLE,
    ));
    let mut open = vec![];
    for n in 0..200 {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        // Half of them never ask for anything.
        if n % 2 == 0 {
            s.write_all(b"OPTIONS / HTTP/1.1\r\nHost: a\r\n\r\n")
                .unwrap();
            let mut answer = [0; 12];
            s.read_exact(&mut answer).expect("no answer");
            assert_eq!(&answer, b"HTTP/1.1 200");
        }
        open.push(s);
    }
    let mut rest = vec![];
    // The first ones had to go, and the last ones are still there.
    open[0].read_to_end(&mut rest).expect("still open");
    open[1].read_to_end(&mut rest).expect("still open");
    let last = &mut open[198];
    last.write_all(b"OPTIONS / HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n")
        .unwrap();
    rest.clear();
    last.read_to_end(&mut rest).unwrap();
    assert!(String::from_utf8_lossy(&rest).contains("HTTP/1.1 200"));
}
#[cfg(target_os = "macos")]
#[test]
fn the_last_message_of_a_long_log_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log");
    assert_eq!(agent::last_line(&log), None);
    let old = "old\n".repeat(500_000);
    let long = "x".repeat(5000);
    for (end, last) in [
        ("", "old"),
        ("films: \x1b[2Jgone\n\n \n", "films: \u{fffd}[2Jgone"),
        (&long, &long[..300]),
    ] {
        std::fs::write(&log, format!("{old}{end}")).unwrap();
        assert_eq!(agent::last_line(&log).unwrap(), last);
    }
}

/// A process that leaves another one running, as `storage mount` leaves its
/// worker and the file manager, must not leave its reader waiting.
#[cfg(all(test, windows))]
#[test]
#[allow(clippy::zombie_processes)] // Leaving the other process is the point.
fn a_program_left_running_does_not_hold_the_output() {
    use std::process::Command;
    const ROLE: &str = "PORTRIPPLE_TEST_LEAVES_A_PROGRAM";
    const NAME: &str = "mount::a_program_left_running_does_not_hold_the_output";
    if let Ok(role) = std::env::var(ROLE) {
        let mut ping = Command::new("ping.exe");
        ping.args(["-n", "20", "127.0.0.1"]);
        if role == "detached" {
            detach(&mut ping);
        }
        ping.spawn().unwrap();
        return;
    }
    let read = |role| {
        let began = Instant::now();
        let out = Command::new(std::env::current_exe().unwrap())
            .args([NAME, "--exact"])
            .env(ROLE, role)
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(String::from_utf8_lossy(&out.stdout).contains("1 passed"));
        began.elapsed()
    };
    let limit = Duration::from_secs(10);
    // Without the call the reader waits for the other program to end.
    assert!(read("plain") >= limit);
    assert!(read("detached") < limit);
}
