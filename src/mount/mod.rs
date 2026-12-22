//! Per-mount loopback WebDAV adapter. All file operations still go through the
//! paired, forced SSH command; never export the local filesystem.
mod fs;
mod native;
use dav_server::{DavHandler, DavMethodSet, memls::MemLs};
use hyper::{Request, Response, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{io, sync::Arc, time::Duration};

#[cfg(not(target_os = "macos"))]
pub fn start(host: &str) -> io::Result<()> {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    let host = checked(host)?;
    if reopen(host)? {
        return Ok(());
    }
    let mut cmd = Command::new(std::env::current_exe()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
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
        Ok(())
    } else {
        Err(io::Error::other(
            "Cannot mount share. Check SSH pairing and the system WebDAV client.",
        ))
    }
}
#[cfg(not(target_os = "macos"))]
fn record(host: &str) -> io::Result<std::path::PathBuf> {
    Ok(crate::profile::default_dir()?.join(format!("mount-{host}.url")))
}
/// Whether a worker serves this share now.
#[cfg(not(target_os = "macos"))]
pub fn active(dir: &std::path::Path, host: &str) -> bool {
    dir.join(format!("mount-{host}.url")).is_file()
        && std::fs::File::open(dir.join(format!("mount-{host}.lock")))
            .is_ok_and(|f| matches!(f.try_lock_shared(), Err(std::fs::TryLockError::WouldBlock)))
}
#[cfg(target_os = "macos")]
pub fn active(_: &std::path::Path, host: &str) -> bool {
    native::find(host).is_ok_and(|volume| volume.is_some())
}
/// Shows the volume a running worker already serves, so mounting twice does
/// not add a second volume. False when a new worker should start.
#[cfg(not(target_os = "macos"))]
fn reopen(host: &str) -> io::Result<bool> {
    let dir = crate::profile::default_dir()?;
    crate::private_dir(&dir)?;
    // A worker takes a few seconds to notice that its volume was ejected.
    for _ in 0..24 {
        match crate::lease(&dir, &format!("mount-{host}")) {
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if let Ok(volume) = std::fs::read_to_string(record(host)?)
            && native::mounted(&volume)
        {
            native::reveal(&volume);
            return Ok(true);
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
        crate::storage::remote(host, "list", "", std::path::Path::new(""))?;
    }
    agent::install(host)?;
    for _ in 0..60 {
        if let Some(volume) = native::find(host)? {
            native::reveal(&volume);
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err(io::Error::other(agent::last_log(host).unwrap_or_else(
        || "Saved. The share appears when its server is reachable.".into(),
    )))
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
    if let Some(volume) = native::find(host)? {
        native::unmount(&volume)?;
    }
    agent::remove(host)
}
#[cfg(target_os = "macos")]
mod agent {
    use std::{fs, io, io::Write, path::PathBuf, process::Command};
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
        let text = fs::read_to_string(log(host).ok()?).ok()?;
        let line = text.lines().rev().find(|l| !l.trim().is_empty())?;
        Some(line.chars().take(300).collect())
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
    pub(super) fn install(host: &str) -> io::Result<()> {
        let exe = std::env::current_exe()?.canonicalize()?;
        let exe = xml(exe.to_str().ok_or_else(crate::invalid)?);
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
	<string>Background</string>
	<key>StandardErrorPath</key>
	<string>{log}</string>
</dict>
</plist>
"#
        );
        let path = file(host)?;
        let target = format!("{}/{label}", domain());
        let loaded = launchctl(&["print", &target]).is_ok();
        if loaded && fs::read_to_string(&path).is_ok_and(|s| s == body) {
            // Already saved; start it again if the volume was ejected.
            return launchctl(&["kickstart", &target]);
        }
        let dir = path.parent().ok_or_else(crate::invalid)?;
        fs::create_dir_all(dir)?;
        let mut temp = tempfile::NamedTempFile::new_in(dir)?;
        temp.write_all(body.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(&path).map_err(|e| e.error)?;
        if loaded {
            let _ = launchctl(&["bootout", &target]);
        }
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
        let _ = launchctl(&["bootout", &format!("{}/{}", domain(), label(host))]);
        match fs::remove_file(file(host)?) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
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
    #[cfg(not(target_os = "macos"))]
    let _owner = {
        let dir = crate::profile::default_dir()?;
        crate::private_dir(&dir)?;
        crate::lease(&dir, &format!("mount-{host}"))?
    };
    let mut wait = Duration::from_secs(5);
    let writable = loop {
        match crate::storage::remote(host, "list", "", std::path::Path::new("")) {
            Ok(list) => break list.ok_or_else(crate::invalid)?.writable,
            // At login the network or the server may not be up yet.
            Err(e) if cfg!(target_os = "macos") => {
                crate::eprint!("PortRipple {host}: {e}. Retrying in {}s", wait.as_secs());
                std::thread::sleep(wait);
                wait = (wait * 2).min(Duration::from_secs(300));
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
    let mut methods = vec!["options", "propfind", "head", "get"];
    if writable {
        methods.extend(["put", "mkcol", "lock", "unlock"]);
    }
    let mut builder = DavHandler::builder()
        .strip_prefix(&prefix)
        .read_buf_size(256 << 10)
        .methods(DavMethodSet::from_vec(methods).map_err(io::Error::other)?)
        .filesystem(Box::new(fs::Bridge::new(host.into(), writable)));
    if writable {
        builder = builder.locksystem(MemLs::new());
    }
    let handler = builder.build_handler();
    rt.spawn(connections(listener, handler, prefix, port, IDLE));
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
    crate::print!("READY");
    loop {
        std::thread::sleep(Duration::from_secs(8));
        if !native::mounted(&volume) {
            break;
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = std::fs::remove_file(record(host)?);
    Ok(())
}
/// Closes a connection that sends no request for this long. Any local process
/// can open the port, so idle peers must not use up the connection limit.
const IDLE: Duration = Duration::from_secs(60);
async fn connections(
    listener: std::net::TcpListener,
    handler: DavHandler,
    prefix: String,
    port: u16,
    idle: Duration,
) {
    let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
        return;
    };
    let limit = Arc::new(tokio::sync::Semaphore::new(64));
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            // One failed accept must not take the volume down.
            tokio::time::sleep(Duration::from_millis(100)).await;
            continue;
        };
        let Ok(permit) = limit.clone().try_acquire_owned() else {
            continue;
        };
        let handler = handler.clone();
        let prefix = prefix.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let service = service_fn(move |req: Request<Incoming>| {
                let handler = handler.clone();
                let method = req.method().clone();
                let ok = allowed(&req, &prefix, port);
                async move {
                    let resp = if req.method() == hyper::Method::OPTIONS
                        && req.uri().path() == "/"
                        && !req.headers().contains_key("origin")
                    {
                        Response::builder()
                            .header("DAV", "1, 2")
                            .header("MS-Author-Via", "DAV")
                            .body(dav_server::body::Body::empty())
                            .unwrap()
                    } else if ok {
                        handler.handle(req).await
                    } else {
                        Response::builder()
                            .status(403)
                            .body(dav_server::body::Body::empty())
                            .unwrap()
                    };
                    if std::env::var_os("PORTRIPPLE_TRACE_MOUNT").is_some() {
                        crate::eprint!("DAV {method} {}", resp.status());
                    }
                    Ok::<_, std::convert::Infallible>(resp)
                }
            });
            let _ = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(idle)
                .serve_connection(TokioIo::new(stream), service)
                .await;
        });
    }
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
    let idle = Duration::from_millis(300);
    rt.spawn(connections(listener, handler, "/x".into(), port, idle));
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
