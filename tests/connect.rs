//! Connections that an app keeps open, with stand-ins for the other programs.
#![cfg(all(unix, feature = "desktop"))]
use crate::common;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
/// A home folder with one paired share and stand-ins for other programs.
fn home(kind: &str, port: u16, programs: &[(&str, &str)]) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    for (name, script) in programs {
        let file = home.path().join(name);
        fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(file, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let links = home.path().join(".ssh/portripple");
    fs::create_dir_all(&links).unwrap();
    let link = format!("# PortRipple share {kind} studio {port}\n");
    fs::write(links.join("office.conf"), link).unwrap();
    home
}
/// The MCP server opens connections in the same way as the window.
struct App {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}
impl App {
    fn start(home: &Path) -> Self {
        Self::run(Path::new(BIN), home)
    }
    fn run(program: &Path, home: &Path) -> Self {
        let path = std::env::join_paths([home, Path::new("/bin"), Path::new("/usr/bin")]);
        let mut child = Command::new(program)
            .args(["mcp", "--allow-write"])
            .env("HOME", home)
            .env("PATH", path.unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let to = child.stdin.take().unwrap();
        let from = BufReader::new(child.stdout.take().unwrap());
        let mut app = Self { child, to, from };
        app.call(
            "initialize",
            json!({"protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"test","version":"1"}}),
        );
        app
    }
    fn call(&mut self, method: &str, params: Value) -> Value {
        let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        writeln!(self.to, "{request}").unwrap();
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()["result"].take()
    }
    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let name = format!("portripple_{name}");
        self.call("tools/call", json!({"name":name,"arguments":arguments}))
    }
    fn connect(&mut self) -> Value {
        self.tool("connect", json!({"alias":"office","confirm":true}))
    }
    /// Why the connection was refused.
    fn refused(&mut self) -> String {
        let result = self.connect();
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_owned()
    }
    fn link(&mut self) -> Value {
        let mut links = self.tool("links", json!({}));
        links["structuredContent"]["links"][0].take()
    }
    fn connected(&mut self) -> bool {
        self.link()["connected"] == true
    }
}
impl Drop for App {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn free() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}
/// Whether this becomes true soon.
fn soon(mut what: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !what() {
        if start.elapsed() > Duration::from_secs(10) {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}
/// A share of a printer that sends everything back.
const PRINTER: &str = "echo PortRipple/IPP >&2; exec cat";
#[test]
fn a_printer_is_connected_when_the_other_computer_answers() {
    let ssh = format!(
        "case $(cat $HOME/net) in
        up) {PRINTER};;
        paused) echo 'This share is paused.' >&2; exit 1;;
        gone) echo 'me@studio: Permission denied (publickey).' >&2; exit 255;;
        *) echo 'ssh: connect to host studio port 22: Host is down' >&2; exit 255;;
        esac"
    );
    let port = free();
    let home = home("ipp", port, &[("ssh", &ssh)]);
    let net = |state: &str| fs::write(home.path().join("net"), state).unwrap();
    net("down");
    let mut app = App::start(home.path());
    app.connect();
    let link = app.link();
    assert_eq!(link["connected"], false);
    assert_eq!(link["state"], "reconnecting");
    let reason = link["reason"].as_str().unwrap();
    assert!(reason.contains("Host is down"), "{reason}");
    // The network comes back.
    net("up");
    assert!(soon(|| app.connected()), "{}", app.link());
    // A job that fails is news as well.
    net("paused");
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    assert_eq!(s.read(&mut [0; 4]).unwrap_or(0), 0);
    assert!(soon(|| app.link()["reason"] == "This share is paused."));
    net("up");
    assert!(soon(|| app.connected()), "{}", app.link());
    // Another try cannot help when the pairing is gone.
    net("gone");
    drop(TcpStream::connect(("127.0.0.1", port)).unwrap());
    assert!(soon(|| app.link()["state"] == "disconnected"));
    let result = app.connect();
    assert_eq!(result["isError"], true, "{result}");
}
#[test]
fn a_crash_of_the_app_ends_its_connections() {
    let port = free();
    let home = home("ipp", port, &[("ssh", PRINTER)]);
    let mut app = App::start(home.path());
    let result = app.connect();
    assert!(result["isError"] != true && app.connected(), "{result}");
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
    s.write_all(b"POST").unwrap();
    let mut buf = [0; 4];
    s.read_exact(&mut buf).unwrap();
    app.child.kill().unwrap();
    app.child.wait().unwrap();
    // The connection ends and the port is free for the next start.
    assert_eq!(s.read(&mut buf).unwrap_or(0), 0);
    let mut app = App::start(home.path());
    assert!(
        soon(|| app.connect()["isError"] != true && app.connected()),
        "{}",
        app.connect()
    );
}
#[test]
fn an_update_leaves_a_running_app_able_to_connect() {
    let home = home("ipp", free(), &[("ssh", PRINTER)]);
    let folder = tempfile::tempdir_in(Path::new(BIN).parent().unwrap()).unwrap();
    let program = folder.path().join("portripple");
    fs::hard_link(BIN, &program).unwrap();
    let mut app = App::run(&program, home.path());
    fs::remove_file(&program).unwrap();
    fs::hard_link(BIN, &program).unwrap();
    let result = app.connect();
    assert!(result["isError"] != true && app.connected(), "{result}");
    let result = app.tool("install", json!({}));
    assert_ne!(result["isError"], true, "{result}");
}
#[test]
fn a_foreign_listener_never_gets_the_device() {
    // Another program listens where the share of the other computer should be.
    let port = common::usbipd();
    let home = home(
        "usbip",
        port,
        &[
            ("ssh", r"cat >>$HOME/asked; printf 'PRtake\0\002'"),
            ("usbip", "echo usbip $* >>$HOME/calls"),
            ("pkexec", "echo pkexec $* >>$HOME/calls"),
        ],
    );
    let why = App::start(home.path()).refused();
    let calls = fs::read_to_string(home.path().join("calls")).unwrap_or_default();
    assert!(!calls.contains("attach"), "{calls}");
    assert!(why.contains(&port.to_string()), "{why}");
    // Nobody lost the device for this.
    assert!(!home.path().join("asked").exists());
}
#[test]
fn a_connection_belongs_to_one_program() {
    let home = home("ipp", free(), &[("ssh", PRINTER)]);
    let mut first = App::start(home.path());
    first.connect();
    assert!(first.connected());
    let mut second = App::start(home.path());
    let why = second.refused();
    assert!(why.contains("already open"), "{why}");
    assert_eq!(second.link()["state"], "open_in_another_program");
    assert!(first.connected());
    first.tool("disconnect", json!({"alias":"office","confirm":true}));
    assert_eq!(second.link()["state"], "disconnected");
    let result = second.connect();
    assert!(result["isError"] != true && second.connected(), "{result}");
}
/// A single computer needs no second one to come back.
#[cfg(target_os = "linux")]
#[test]
fn a_security_key_comes_back() {
    let ssh = "echo x >>$HOME/tries
        case $(cat $HOME/net) in
        up) echo 'PortRipple/FIDO 1050:0406' >&2; read -r line && echo \"$line\"; exit 255;;
        *) echo 'ssh: connect to host studio port 22: Host is down' >&2; exit 255;;
        esac";
    let home = home("fido", 0, &[("ssh", ssh)]);
    let net = |state: &str| fs::write(home.path().join("net"), state).unwrap();
    net("up");
    let socket = home.path().join("key.sock");
    let device = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    device.set_nonblocking(true).unwrap();
    let path = std::env::join_paths([home.path(), Path::new("/bin"), Path::new("/usr/bin")]);
    let mut client = Command::new(BIN)
        .args(["key-auto", "office"])
        .arg(&socket)
        .env("HOME", home.path())
        .env("PATH", path.unwrap())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let asks = |text: &str| {
        let mut s = None;
        assert!(soon(|| {
            s = device.accept().ok().map(|s| s.0);
            s.is_some()
        }));
        let mut s = s.unwrap();
        s.set_nonblocking(false).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        writeln!(s, "{text}").unwrap();
        let mut answer = String::new();
        s.read_to_string(&mut answer).unwrap();
        assert_eq!(answer.trim(), text);
    };
    asks("one");
    // It ends, and the computer is away for a while.
    net("down");
    let tries = || fs::read(home.path().join("tries")).unwrap().len() / 2;
    assert!(soon(|| tries() >= 3));
    assert!(client.try_wait().unwrap().is_none());
    net("up");
    asks("two");
    let _ = client.kill();
    let _ = client.wait();
}
