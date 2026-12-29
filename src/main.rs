mod agent;
mod attach;
mod console;
#[cfg(feature = "desktop")]
mod desktop;
mod fido;
#[cfg(all(feature = "desktop", windows))]
mod hidkey;
mod input;
mod lang;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
mod mac_install;
mod menu;
mod messages;
mod model;
#[cfg(feature = "desktop")]
mod mount;
#[cfg(target_os = "linux")]
mod remote;
mod scheduler;
mod sessions;
mod shares;
mod storage;
mod take;
#[cfg(target_os = "linux")]
mod uhid;
#[cfg(target_os = "linux")]
mod usbhost;
mod usbip;
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};
mod pair;
mod profile;
use messages::{Messages, News, Reason};
/// For the app: whether a printer can be reached, before somebody prints.
const CHECK: &str = "--check";
#[cfg(target_os = "linux")]
fn endpoint(hid: bool) -> &'static Path {
    let (new, old) = if hid {
        ("/run/portripple-hid.sock", "/run/yubiswitch-hid.sock")
    } else {
        ("/run/portripple-fido.sock", "/run/yubiswitch-fido.sock")
    };
    Path::new(if !Path::new(new).exists() && Path::new(old).exists() {
        old
    } else {
        new
    })
}
fn invalid() -> io::Error {
    io::Error::other(
        "PortRipple: LAN device sharing
Menu: menu (choose with the arrow keys, for computers without a desktop)
Agent: status | doctor | devices --json | pools | pool NAME HOSTS | configure NAME fido VID PID | configure NAME ipp PORT | configure NAME usbip PORT BUS_ID | revoke NAME | install | rollback | update\n  Changes preview by default. Add --apply to commit. Use --json for automation.\n  mcp [--allow-write] | client @POOL PORT | key-auto @POOL [SOCKET] (Linux)
Pairing:
  pair invite SHARE (on the computer that shares) | pair join CODE (on the other one)
  pair list [--json] | pair remove SHARE COMPUTER [END_OF_KEY] (on the computer that shares)
Storage:
  storage mount SSH_ALIAS (macOS: kept across logins) | storage unmount SSH_ALIAS
  storage remember NAME (Linux)
  storage share NAME ro|rw ABSOLUTE_DIRECTORY | storage access NAME ro|rw
  storage list SSH_ALIAS [FOLDER] | storage mkdir SSH_ALIAS FOLDER
  storage get|put SSH_ALIAS REMOTE_PATH LOCAL_PATH
Server:
  gui [DIR] | native DIR (macOS) | devices | exports USBIP_PORT
  share DIR NAME fido VID PID
  share DIR NAME ipp PORT
  share DIR NAME usbip PORT BUS_ID
  share DIR NAME input VID PID (Linux: keyboard and mouse for several computers)
  usb list | usb on BUS_ID | usb off BUS_ID | usb keep (Linux: prepare devices for USB/IP)
  shares DIR | unshare DIR NAME | serve DIR NAME
  switching DIR NAME on|off (USB/IP and input: may paired computers take the device?)
Client:
  client SSH_ALIAS[,BACKUP...] LOCAL_PORT
  input SSH_ALIAS (Windows: use the keyboard and mouse of another computer)
  take SSH_ALIAS... (USB/IP: take the devices from another computer)
  key SSH_ALIAS[,BACKUP...] (Linux) | key-auto SSH_ALIAS[,BACKUP...] (Linux system socket) | key-stdio SSH_ALIAS (raw CTAPHID)
  hidkey SSH_ALIAS (Windows: the security key of another computer for browsers, with the driver)
  hidkey-stub (Windows: answer that driver without a key, for tests)
DIR must be an absolute, private directory. See README for SSH pairing.",
    )
}
/// The path of this program. Linux reports another one after an update has
/// replaced the file, so `main` asks before anything else.
fn program() -> io::Result<PathBuf> {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    if let Some(path) = PATH.get() {
        return Ok(path.clone());
    }
    let path = std::env::current_exe()?;
    Ok(PATH.get_or_init(|| path).clone())
}
fn state_dir(dir: &Path) -> io::Result<()> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(invalid());
    }
    // Whoever can write here can add grants. OpenSSH applies the same rule to
    // authorized_keys. Group access stays allowed for per-user groups.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = dir.metadata()?;
        // SAFETY: geteuid has no preconditions.
        let user = unsafe { libc::geteuid() };
        if meta.mode() & 0o002 != 0 || (meta.uid() != user && meta.uid() != 0 && user != 0) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "Other users can change {}. Use a directory you own and run chmod 700 on it.",
                    dir.display()
                ),
            ));
        }
    }
    Ok(())
}
/// Creates a profile directory that only its owner can open.
fn private_dir(dir: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(dir)
}
fn lease(dir: &Path, profile: &str) -> io::Result<File> {
    state_dir(dir)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join(format!("{profile}.lock")))?;
    file.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => {
            io::Error::new(io::ErrorKind::WouldBlock, "device already in use")
        }
        std::fs::TryLockError::Error(e) => e,
    })?;
    Ok(file)
}
fn port(p: &str) -> io::Result<u16> {
    p.parse().ok().filter(|v| *v != 0).ok_or_else(invalid)
}
fn alias(name: &str) -> io::Result<&str> {
    if name.is_empty()
        || name.starts_with('-')
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err(invalid());
    }
    Ok(name)
}
fn pump(mut input: impl Read, mut out: impl Write) -> io::Result<()> {
    let mut buf = [0; 16384];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&buf[..n])?;
        out.flush()?
    }
}
fn backend(port: u16) -> io::Result<TcpStream> {
    let backend =
        TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), Duration::from_secs(5))?;
    backend.set_nodelay(true)?;
    Ok(backend)
}
fn relay(backend: TcpStream) -> io::Result<()> {
    let sink = backend.try_clone()?;
    thread::spawn(move || {
        let _ = pump(io::stdin(), &sink);
        let _ = sink.shutdown(Shutdown::Write);
    });
    pump(backend, io::stdout())
}
trait Local: Read + Write + Send + 'static {
    fn duplicate(&self) -> io::Result<Self>
    where
        Self: Sized;
    fn close(&self);
}
macro_rules! local {
    ($kind:ty) => {
        impl Local for $kind {
            fn duplicate(&self) -> io::Result<Self> {
                self.try_clone()
            }
            fn close(&self) {
                let _ = self.shutdown(Shutdown::Both);
            }
        }
    };
}
local!(TcpStream);
#[cfg(target_os = "linux")]
local!(std::os::unix::net::UnixStream);
/// Lets this process and its ssh run before ordinary programs, so that a
/// pointer does not lag while the processor is busy.
#[cfg(windows)]
mod swift {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut core::ffi::c_void;
        fn SetPriorityClass(process: *mut core::ffi::c_void, class: u32) -> i32;
    }
    static CLASS: AtomicU32 = AtomicU32::new(0);
    pub fn on() {
        const ABOVE_NORMAL: u32 = 0x8000;
        // SAFETY: calls with the handle of this process and a plain number.
        unsafe { SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL) };
        CLASS.store(ABOVE_NORMAL, Relaxed);
    }
    /// A child does not inherit it.
    pub fn class() -> u32 {
        CLASS.load(Relaxed)
    }
}
fn ssh(host: &str) -> io::Result<Command> {
    let mut command = Command::new("ssh");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000 | swift::class());
    }
    command.args([
        "-T",
        "-oBatchMode=yes",
        "-oStrictHostKeyChecking=yes",
        "-oClearAllForwardings=yes",
        "-oForwardAgent=no",
        "-oForwardX11=no",
        "-oControlPath=none",
        "-oServerAliveInterval=5",
        "-oServerAliveCountMax=2",
        "-oConnectTimeout=8",
        alias(host)?,
    ]);
    Ok(command)
}
const FAILED: &str = "SSH session failed";
/// The number follows.
pub const PORT_USED: &str = "Another program on this computer uses port ";
/// Why a connection failed. A person has read the words of ssh already.
fn failure(messages: &Messages, status: std::process::ExitStatus) -> io::Error {
    if messages::app() {
        messages.reason(Some(status)).into()
    } else {
        messages.finish();
        io::Error::other(FAILED)
    }
}
fn direct(host: &str) -> io::Result<std::process::Child> {
    ssh(host)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}
/// Joins a local connection with a session. The error is that of the session.
fn bridge(
    connection: impl Local,
    mut child: std::process::Child,
    messages: Messages,
) -> io::Result<()> {
    let src = connection.duplicate()?;
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let upload = thread::spawn(move || pump(src, stdin));
    let mut dest = connection;
    let result = pump(stdout, &mut dest);
    dest.close();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let _ = upload.join();
    // A local program can go away at any time.
    if result.is_err() || status.success() {
        return Ok(());
    }
    Err(failure(&messages, status))
}
fn route_tcp(socket: TcpStream, pool: &scheduler::Pool, multi: bool) -> io::Result<()> {
    // Reports of a mouse are small and must not wait for the next one.
    socket.set_nodelay(true)?;
    if !multi {
        let mut child = direct(pool.host(0))?;
        let messages = Messages::read(child.stderr.take().unwrap(), |line| {
            messages::show(line);
            if line.starts_with(messages::OURS) {
                News::Up.tell();
            }
        });
        return bridge(socket, child, messages);
    }
    socket.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut first = [0u8];
    if socket.peek(&mut first)? == 0 {
        return Ok(());
    }
    socket.set_read_timeout(None)?;
    let kind = match first[0] {
        1 => scheduler::Kind::Usb,
        b'A'..=b'Z' | 0x16 => scheduler::Kind::Ipp,
        _ => return Err(invalid()),
    };
    let (i, session) = pool.ready(kind)?;
    News::Active(pool.host(i).to_owned()).tell();
    let result = bridge(socket, session.child, session.messages);
    if result.is_err() {
        pool.failed(i);
    }
    result
}
/// With this process ends every ssh that it started.
fn until_eof() {
    messages::until_eof(|| std::process::exit(0));
}
/// `check` says that the app wants to know whether it works before it is used.
fn listen(host: &str, p: u16, check: bool) -> io::Result<()> {
    let pool = Arc::new(scheduler::Pool::new(host)?);
    let multi = host.contains(',') || host.starts_with('@');
    #[cfg(windows)]
    if pool.any(|h| {
        let mut links = pair::links().into_iter();
        links.any(|l| l.alias == *h && l.kind == pair::Kind::Usb)
    }) {
        swift::on();
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, p)).map_err(|e| match e.kind() {
        io::ErrorKind::AddrInUse => io::Error::other(format!("{PORT_USED}{p}")),
        _ => e,
    })?;
    News::Listening.tell();
    let (failed, failures) = std::sync::mpsc::channel();
    if check {
        let pool = pool.clone();
        thread::spawn(move || scheduler::check(&pool, scheduler::Kind::Port, &failures));
    }
    let count = Arc::new(AtomicUsize::new(0));
    for socket in listener.incoming() {
        // A reset peer or a full descriptor table must not end the listener.
        let socket = match socket {
            Ok(socket) => socket,
            Err(e) => {
                crate::eprint!("{e}");
                thread::sleep(Duration::from_millis(100));
                continue;
            }
        };
        if count.load(Ordering::Acquire) >= 16 {
            continue;
        }
        let pool = pool.clone();
        let count = count.clone();
        let failed = failed.clone();
        count.fetch_add(1, Ordering::AcqRel);
        thread::spawn(move || {
            match route_tcp(socket, &pool, multi) {
                Err(e) if messages::app() => {
                    News::Lost(Reason::of(&e)).tell();
                    let _ = failed.send(());
                }
                Err(e) => crate::eprint!("{e}"),
                Ok(()) => {}
            }
            News::Closed.tell();
            count.fetch_sub(1, Ordering::AcqRel);
        });
    }
    Ok(())
}
fn run(args: &[&str]) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    if args == ["--reconcile-install"] {
        return mac_install::reconcile();
    }
    match args {
        #[cfg(feature = "desktop")]
        ["storage", "mount", host] => mount::start(host),
        #[cfg(feature = "desktop")]
        ["storage", "mount-worker", host] => mount::worker(host),
        #[cfg(feature = "desktop")]
        ["storage", "unmount", host] => mount::stop(host),
        #[cfg(not(feature = "desktop"))]
        [] => menu::run(),
        ["menu"] => menu::run(),
        ["storage", rest @ ..] => storage::cli(rest),
        ["pair", rest @ ..] => pair::cli(rest),
        ["mcp"] => agent::serve(false),
        ["mcp", "--allow-write"] => agent::serve(true),
        ["devices", "--json"]
        | [
            "status" | "doctor" | "pools" | "pool" | "configure" | "revoke" | "install"
            | "rollback" | "update" | "plan" | "links" | "give" | "forget",
            ..,
        ] => agent::cli(args),
        #[cfg(target_os = "linux")]
        ["key-auto", hosts, socket] if Path::new(socket).is_absolute() => {
            scheduler::key(hosts, Path::new(socket), "key-auto")
        }
        // A server that has the package with the desktop app.
        #[cfg(all(feature = "desktop", target_os = "linux"))]
        [] if ["WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY"]
            .iter()
            .all(|name| std::env::var_os(name).is_none_or(|v| v.is_empty())) =>
        {
            menu::run()
        }
        #[cfg(feature = "desktop")]
        [] | ["gui"] => desktop::run(None, false),
        // The entry that starts PortRipple at sign-in.
        #[cfg(all(feature = "desktop", windows))]
        ["gui", "--background"] => desktop::run(None, true),
        #[cfg(feature = "desktop")]
        ["gui", d] => desktop::run(Some(Path::new(d)), false),
        #[cfg(target_os = "macos")]
        ["native", d] => mac::run(Some(Path::new(d))),
        ["devices"] => shares::inventory(),
        ["exports", p] => usbip::list(port(p)?),
        ["share", d, name, spec @ ..] => shares::add(Path::new(d), name, spec),
        ["shares", d] => shares::list(Path::new(d)),
        ["unshare", d, name] => shares::remove(Path::new(d), name),
        #[cfg(target_os = "linux")]
        ["usb", rest @ ..] => usbhost::cli(rest),
        ["switching", d, name, "on"] => shares::set_switching(Path::new(d), name, true),
        ["switching", d, name, "off"] => shares::set_switching(Path::new(d), name, false),
        ["input", host] => input::client(host, false, false),
        ["input", host, input::UNTIL_EOF] => input::client(host, true, false),
        ["input", host, input::UNTIL_EOF, input::RETURN_ONLY] => input::client(host, true, true),
        ["take", hosts @ ..] if !hosts.is_empty() => take::take(hosts),
        ["serve", d, name] => shares::serve(Path::new(d), name),
        #[cfg(all(feature = "desktop", windows))]
        ["hidkey-stub", copy @ ..] if copy.len() < 2 => hidkey::stand_in(copy.first().copied()),
        #[cfg(all(feature = "desktop", windows))]
        ["hidkey", host, input::UNTIL_EOF] => {
            until_eof();
            hidkey::bridge(host)
        }
        #[cfg(all(feature = "desktop", windows))]
        ["hidkey", host] => hidkey::bridge(host),
        ["key-stdio", host] => {
            #[cfg(target_os = "linux")]
            let status = remote::run(host)?;
            #[cfg(not(target_os = "linux"))]
            let status = {
                let mut child = ssh(host)?.stderr(Stdio::piped()).spawn()?;
                let messages = child.stderr.take().unwrap();
                let messages = Messages::read(messages, messages::show);
                let status = child.wait()?;
                messages.finish();
                status
            };
            if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(FAILED))
            }
        }
        ["--version"] => {
            crate::print!("PortRipple {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        ["--help"] | ["-h"] => {
            crate::print!("{}", invalid());
            Ok(())
        }
        ["client", host, p] => listen(host, port(p)?, false),
        ["client", host, p, input::UNTIL_EOF, check @ ..] if matches!(check, [] | [CHECK]) => {
            until_eof();
            listen(host, port(p)?, check == [CHECK])
        }
        #[cfg(target_os = "linux")]
        ["key-auto", hosts] => scheduler::key(hosts, endpoint(true), "key-auto"),
        #[cfg(target_os = "linux")]
        ["key", host, input::UNTIL_EOF] => {
            until_eof();
            run(&["key", host])
        }
        #[cfg(target_os = "linux")]
        ["key", host] => scheduler::key(host, endpoint(false), "key"),
        #[cfg(target_os = "linux")]
        ["uhid"] => uhid::run(),
        _ => Err(invalid()),
    }
}
/// Text from a server or a device, safe to print in a terminal.
fn printable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() && c != '\n' {
                '\u{fffd}'
            } else {
                c
            }
        })
        .collect()
}
/// Like `println!`, for any code page and without stopping on a closed pipe.
#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => { $crate::console::line(&format!($($arg)*)) };
}
#[macro_export]
macro_rules! eprint {
    ($($arg:tt)*) => { $crate::console::error(&format!($($arg)*)) };
}
fn main() -> std::process::ExitCode {
    let _ = program();
    // The Windows SSH server leaves this to the programs in its sessions. An ssh
    // that they start takes it for its own and waits forever.
    // SAFETY: no other thread runs yet.
    #[cfg(windows)]
    unsafe {
        std::env::remove_var("c28fc6f98a2c44abbbd89d6a3037d0d9_POSIX_FD_STATE")
    };
    // An argument can hold bytes that are not text.
    let args: Result<Vec<_>, _> = std::env::args_os()
        .skip(1)
        .map(std::ffi::OsString::into_string)
        .collect();
    let result = match &args {
        Ok(args) => run(&args.iter().map(String::as_str).collect::<Vec<_>>()),
        Err(_) => Err(invalid()),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            if messages::app() {
                News::Lost(Reason::of(&e)).tell();
            } else {
                crate::eprint!("{}", printable(&e.to_string()));
            }
            std::process::ExitCode::FAILURE
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn endpoints() {
        for bad in ["", "-oProxyCommand=cmd", "name;cmd", "a b", "user@host"] {
            assert!(alias(bad).is_err())
        }
        assert!(alias("lab-1").is_ok());
        assert!(port("0").is_err());
        assert!(port("65536").is_err());
        assert!(run(&["serve", "ipp", "631", "extra"]).is_err())
    }
    #[test]
    fn exclusive() {
        let path = std::env::temp_dir().join(format!("portripple-{}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let hold = lease(&path, "test").unwrap();
        assert!(lease(&path, "test").is_err());
        // A concurrent process spawn can briefly inherit the descriptor until exec.
        hold.unlock().unwrap();
        drop(hold);
        drop(lease(&path, "test").unwrap());
        std::fs::remove_file(path.join("test.lock")).unwrap();
        std::fs::remove_dir(path).unwrap();
    }
}

#[cfg(test)]
#[test]
fn terminal_text_has_no_escapes() {
    assert_eq!(printable("a\x1b[2J\nb\u{9b}"), "a\u{fffd}[2J\nb\u{fffd}");
}
#[cfg(test)]
#[test]
fn prefer_current_and_preserve_legacy() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let fresh = root.join(".portripple");
    assert_eq!(profile::resolve(root), fresh);
    let old = root.join(".yubiswitch");
    std::fs::create_dir(&old).unwrap();
    assert_eq!(profile::resolve(root), old);
    std::fs::create_dir(&fresh).unwrap();
    assert_eq!(profile::resolve(root), fresh);
    assert!(old.is_dir());
}
