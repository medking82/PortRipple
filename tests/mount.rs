//! A mounted share over its real WebDAV address, with ssh and gio replaced.
#![cfg(all(target_os = "linux", feature = "desktop"))]
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    os::unix::fs::{DirBuilderExt, PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread::sleep,
    time::{Duration, Instant, UNIX_EPOCH},
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
struct Mount {
    dir: tempfile::TempDir,
    worker: Child,
    host: String,
    path: String,
}
impl Drop for Mount {
    fn drop(&mut self) {
        let _ = self.worker.kill();
        let _ = self.worker.wait();
    }
}
fn script(path: PathBuf, text: String) {
    fs::write(&path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}
fn share(root: &Path) {
    fs::DirBuilder::new()
        .mode(0o700)
        .create(root.join(".portripple"))
        .unwrap();
    let ok = Command::new(BIN)
        .env("HOME", root)
        .args(["storage", "share", "s", "rw"])
        .arg(root.join("data"))
        .status()
        .unwrap();
    assert!(ok.success());
}
/// ssh over a network that can break. The file `down` ends all sessions, and new
/// ones fail. The file `cut` breaks the next session: after so many bytes in the
/// named direction, or where it would pass the given word.
const SSH: &str = r#"#!/usr/bin/python3
import os, subprocess, sys, threading, time
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
def lost(text):
    os.write(2, text)
    os._exit(255)
def broken():
    return os.path.exists(root + "/down")
if broken():
    lost(open(root + "/down", "rb").read())
way, what = None, b""
try:
    mine = f"{root}/cut-{os.getpid()}"
    os.rename(root + "/cut", mine)
    way, what = open(mine).read().split()
    what = what.encode()
except FileNotFoundError:
    pass
server = subprocess.Popen(
    [BIN, "serve", root + "/.portripple", "s"], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
def pump(name, source, sink, log):
    count = 0
    while data := os.read(source, 65536):
        log(data)
        count += len(data)
        if way == name and (count > int(what) if what.isdigit() else what in data):
            lost(b"Connection reset by 10.0.0.5 port 22\n")
        while data:
            data = data[os.write(sink, data):]
    os.close(sink)
def watch():
    while not broken():
        time.sleep(0.02)
    lost(b"Timeout, server s not responding.\n")
requests = open(root + "/requests", "ab", buffering=0)
for job in (watch, lambda: pump("request", 0, server.stdin.fileno(), requests.write)):
    threading.Thread(target=job, daemon=True).start()
pump("answer", server.stdout.fileno(), 1, len)
os._exit(server.wait())
"#;
/// gio, which lists everything it was told since the last volume went. The file
/// `busy` stands for a program that uses a volume.
const GIO: &str = r#"#!/bin/sh
if [ "$1 $2" = "mount -u" ]; then
    [ ! -e ROOT/busy ] && rm ROOT/gio
    exit
fi
echo "$@" >>ROOT/gio
cat ROOT/gio
"#;
impl Mount {
    fn new(fill: impl FnOnce(&Path)) -> Self {
        Self::with(fill, |r| {
            format!("#!/bin/sh\ntee -a {r}/requests | {BIN} serve {r}/.portripple s\n")
        })
    }
    fn on_a_bad_network(fill: impl FnOnce(&Path)) -> Self {
        Self::with(fill, |_| SSH.replacen("BIN", &format!("{BIN:?}"), 1))
    }
    /// The network is away until `up`.
    fn down(&self, reason: &str) {
        fs::write(self.dir.path().join("down"), format!("{reason}\n")).unwrap();
        // Sessions that are open end as well.
        sleep(Duration::from_millis(300));
    }
    fn up(&self) {
        fs::remove_file(self.dir.path().join("down")).unwrap();
    }
    /// Ends all sessions. The next one breaks as told.
    fn cut(&self, way: &str, what: &str) {
        self.down("");
        fs::write(self.dir.path().join("cut"), format!("{way} {what}")).unwrap();
        self.up();
    }
    fn with(fill: impl FnOnce(&Path), ssh: impl FnOnce(std::path::Display) -> String) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let r = root.display();
        fs::create_dir(root.join("data")).unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        fill(&root.join("data"));
        share(&root);
        script(root.join("bin/ssh"), ssh(root.display()));
        script(root.join("bin/gio"), GIO.replace("ROOT", &r.to_string()));
        let path = format!("{r}/bin:{}", std::env::var("PATH").unwrap());
        let mut worker = Command::new(BIN)
            .env("HOME", &root)
            .env("PATH", path)
            .args(["storage", "mount-worker", "s"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(worker.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line, "READY\n");
        let url = fs::read_to_string(root.join(".portripple/mount-s.url")).unwrap();
        let (host, path) = url
            .trim()
            .split_once("://")
            .unwrap()
            .1
            .split_once('/')
            .unwrap();
        Self {
            dir,
            worker,
            host: host.into(),
            path: format!("/{}/", path.trim_end_matches('/')),
        }
    }
    fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }
    /// What the worker tells the window about itself.
    fn state(&self) -> Value {
        let file = self.dir.path().join(".portripple/mount-s.state");
        serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
    }
    fn send(&self, method: &str, name: &str, extra: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let mut s = TcpStream::connect(&self.host).unwrap();
        write!(
            s,
            "{method} {}{name} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n{extra}\r\n",
            self.path,
            self.host,
            body.len()
        )
        .unwrap();
        s.write_all(body).unwrap();
        let mut answer = vec![];
        s.read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let status = std::str::from_utf8(&answer[9..12])
            .unwrap()
            .parse()
            .unwrap();
        (status, answer.split_off(end + 4))
    }
    fn log(&self) -> String {
        let log = fs::read(self.dir.path().join("requests")).unwrap();
        String::from_utf8_lossy(&log).into_owned()
    }
    fn requests(&self, kind: &str) -> usize {
        self.log().matches(&format!("{{\"{kind}\"")).count()
    }
    fn sessions(&self) -> usize {
        self.log().matches("\"Session\"").count()
    }
    /// How many bytes the requests for parts asked for.
    fn asked(&self) -> u64 {
        let len = |s: &str| s.split([',', '}']).next().unwrap().parse::<u64>().unwrap();
        self.log().split("\"len\":").skip(1).map(len).sum()
    }
}
fn noise(n: usize) -> Vec<u8> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}
#[test]
fn reads_only_the_parts_asked_for() {
    let data = noise(20_000_003);
    let m = Mount::new(|d| {
        fs::write(d.join("big"), &data).unwrap();
        fs::write(d.join("empty"), "").unwrap();
    });
    let (status, body) = m.send("GET", "big", "Range: bytes=15000000-15000099\r\n", b"");
    assert_eq!((status, &body[..]), (206, &data[15_000_000..15_000_100]));
    let (status, body) = m.send("GET", "big", "Range: bytes=-7\r\n", b"");
    assert_eq!((status, &body[..]), (206, &data[data.len() - 7..]));
    // The first range alone, the start and a jump for the second, and never the
    // whole file.
    assert_eq!((m.requests("Read"), m.requests("Get")), (3, 0));
    assert!(m.asked() < 200_000, "{}", m.asked());
    let (status, body) = m.send("GET", "big", "", b"");
    assert_eq!(status, 200);
    assert!(body == data, "whole file differs");
    assert_eq!(m.send("GET", "empty", "", b""), (200, vec![]));
    assert_eq!(m.send("GET", "missing", "", b"").0, 404);
}
/// macOS asks for a file as a whole and for pieces of it at the same time.
#[test]
fn requests_for_one_file_share_its_parts() {
    let data = noise(24 << 20);
    let m = Mount::new(|d| fs::write(d.join("big"), &data).unwrap());
    let (m, data) = (&m, &data);
    std::thread::scope(|s| {
        let whole = s.spawn(move || m.send("GET", "big", "", b"").1);
        for i in 1..=8 {
            s.spawn(move || {
                let (start, end) = ((i * 5) << 19, ((i * 5) << 19) + (1 << 20));
                let range = format!("Range: bytes={start}-{}\r\n", end - 1);
                let (status, body) = m.send("GET", "big", &range, b"");
                assert_eq!(status, 206);
                assert!(body == data[start..end], "piece {i}");
            });
        }
        assert!(whole.join().unwrap() == *data);
    });
    let most = data.len() as u64 * 13 / 10;
    assert!(m.asked() < most, "{} of {most}", m.asked());
}
#[test]
fn small_files_and_folders_cost_few_requests() {
    let m = Mount::on_a_bad_network(|_| ());
    for i in 0..20 {
        assert_eq!(m.send("PUT", &format!("f{i}"), "", b"content").0, 201);
    }
    assert!(m.requests("List") <= 21, "{}", m.requests("List"));
    for i in 0..5 {
        assert_eq!(m.send("MKCOL", &format!("d{i}"), "", b"").0, 201);
    }
    assert_eq!(m.sessions(), 1);
    // The folder was created, and only the answer was lost.
    m.cut("answer", "Done");
    assert_eq!(m.send("MKCOL", "late", "", b"").0, 201);
    assert!(m.data().join("late").is_dir());
    assert_eq!(m.send("MKCOL", "late", "", b"").0, 405);
    // The kept listing is no reason to replace a file, nor to refuse a name
    // that is free again.
    fs::write(m.data().join("other"), "not mine").unwrap();
    assert!(m.send("PUT", "other", "", b"content").0 >= 400);
    assert_eq!(fs::read(m.data().join("other")).unwrap(), b"not mine");
    assert_eq!(m.send("PROPFIND", "f1", "Depth: 0\r\n", b"").0, 207);
    fs::remove_file(m.data().join("f1")).unwrap();
    assert_eq!(m.send("PUT", "f1", "", b"again").0 / 100, 2);
    assert_eq!(fs::read(m.data().join("f1")).unwrap(), b"again");
}
#[test]
fn lookups_share_a_listing_and_see_own_changes() {
    let m = Mount::new(|d| {
        for i in 0..40 {
            fs::write(d.join(format!("f{i}")), "x").unwrap();
        }
    });
    for i in 0..40 {
        let (status, body) = m.send("PROPFIND", &format!("f{i}"), "Depth: 0\r\n", b"");
        assert_eq!(status, 207);
        assert!(String::from_utf8(body).unwrap().contains("getlastmodified"));
    }
    assert!(m.requests("List") <= 3, "{}", m.requests("List"));
    assert_eq!(m.send("PROPFIND", "new", "Depth: 0\r\n", b"").0, 404);
    assert_eq!(m.send("PUT", "new", "", b"hello").0, 201);
    assert_eq!(m.send("PROPFIND", "new", "Depth: 0\r\n", b"").0, 207);
    assert_eq!(m.send("GET", "new", "", b""), (200, b"hello".to_vec()));
    assert_eq!(m.send("MKCOL", "sub", "", b"").0, 201);
    assert_eq!(m.send("PROPFIND", "sub/", "Depth: 0\r\n", b"").0, 207);
    // Another program replaced the file: an open asks for the current size.
    fs::write(m.data().join("new"), "longer text").unwrap();
    assert_eq!(m.send("GET", "new", "", b"").1, b"longer text");
}
const AWAY: &str = "ssh: connect to host s port 22: Operation timed out";
/// A program does not learn that a read failed: macOS ends the file there.
#[test]
fn a_read_goes_on_after_the_connection_broke() {
    let data = noise(20_000_003);
    let m = Mount::on_a_bad_network(|d| fs::write(d.join("big"), &data).unwrap());
    m.cut("answer", "9000000");
    let (status, body) = m.send("GET", "big", "", b"");
    assert_eq!(status, 200);
    assert!(body == data, "{} of {} bytes", body.len(), data.len());
}
/// Nor that an upload failed: it has already been told that all is written.
#[test]
fn an_upload_is_sent_again_after_the_connection_broke() {
    let data = noise(20_000_003);
    let m = Mount::on_a_bad_network(|_| ());
    m.cut("request", "9000000");
    assert_eq!(m.send("PUT", "big", "", &data).0, 201);
    assert!(fs::read(m.data().join("big")).unwrap() == data);
    // Here everything arrived, and only the answer was lost.
    m.cut("answer", "Done");
    assert_eq!(m.send("PUT", "other", "", &data).0, 201);
    assert!(fs::read(m.data().join("other")).unwrap() == data);
    // A file that somebody else made in the meantime is not the one sent.
    m.cut("answer", "Done");
    std::thread::scope(|s| {
        s.spawn(|| {
            let file = m.data().join("third");
            while !file.exists() {
                sleep(Duration::from_millis(1));
            }
            fs::write(file, "changed").unwrap();
        });
        assert!(m.send("PUT", "third", "", &data).0 >= 400);
    });
    assert_eq!(fs::read(m.data().join("third")).unwrap(), b"changed");
}
/// The owner ends the pairing of another computer. That ends every session.
#[test]
fn the_end_of_another_pairing_goes_unnoticed() {
    let m = Mount::on_a_bad_network(|d| {
        fs::write(d.join("one"), "1").unwrap();
        fs::write(d.join("two"), "2").unwrap();
    });
    let root = m.dir.path().canonicalize().unwrap();
    assert_eq!(m.send("GET", "one", "", b"").1, b"1");
    let sessions = m.sessions();
    fs::create_dir(root.join(".ssh")).unwrap();
    let line = format!(
        "command=\"portripple serve {}/.portripple s\" ssh-ed25519 {} other\n",
        root.display(),
        "A".repeat(68)
    );
    fs::write(root.join(".ssh/authorized_keys"), line).unwrap();
    let mut remove = Command::new(BIN);
    remove.env("HOME", &root).args(["pair", "remove", "s"]);
    assert!(remove.arg("other").status().unwrap().success());
    assert_eq!(m.send("GET", "two", "", b""), (200, b"2".to_vec()));
    assert_eq!(m.sessions(), sessions + 1);
}
#[test]
fn a_known_folder_stays_while_the_network_is_away() {
    let m = Mount::on_a_bad_network(|d| fs::write(d.join("old"), "old").unwrap());
    assert_eq!(m.send("PROPFIND", "old", "Depth: 0\r\n", b"").0, 207);
    m.down(AWAY);
    // The listing is no longer fresh.
    sleep(Duration::from_millis(2100));
    let start = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| assert_eq!(m.send("PROPFIND", "old", "Depth: 0\r\n", b"").0, 207));
        }
        // Only the other computer can say whether this name is free.
        let upload = s.spawn(|| m.send("PUT", "new", "", b"content").0);
        sleep(Duration::from_secs(2));
        assert!(!upload.is_finished());
        m.up();
        assert_eq!(upload.join().unwrap(), 201);
    });
    assert_eq!(fs::read(m.data().join("new")).unwrap(), b"content");
    assert_eq!(m.send("PROPFIND", "new", "Depth: 0\r\n", b"").0, 207);
    assert!(start.elapsed() < Duration::from_secs(12));
}
#[test]
fn the_worker_says_whether_the_other_computer_answers() {
    let m = Mount::on_a_bad_network(|_| ());
    let state = m.state();
    assert_eq!(state["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(state["pid"], m.worker.id());
    assert_eq!(state["opening"], false);
    assert_eq!(state["lost"], Value::Null);
    m.down(AWAY);
    m.send("PROPFIND", "", "Depth: 0\r\n", b"");
    let lost = m.state()["lost"].clone();
    let since = UNIX_EPOCH + Duration::from_secs(lost[0].as_u64().unwrap());
    assert!(since.elapsed().unwrap() < Duration::from_secs(5));
    assert_eq!(lost[1], json!({"said":false,"text":AWAY}));
    // Nobody uses the folder, and the worker finds out all the same.
    m.up();
    let start = Instant::now();
    while m.state()["lost"] != Value::Null {
        assert!(start.elapsed() < Duration::from_secs(20));
        sleep(Duration::from_millis(20));
    }
}
#[test]
fn a_connection_that_is_back_is_left_alone() {
    let m = Mount::on_a_bad_network(|_| ());
    m.cut("answer", "Done");
    assert_eq!(m.send("PUT", "new", "", b"new").0, 201);
    let sent = || fs::metadata(m.dir.path().join("requests")).unwrap().len();
    let before = sent();
    // The worker would ask by itself after three seconds.
    sleep(Duration::from_secs(4));
    assert_eq!(sent(), before);
}
#[test]
fn a_worker_that_ends_takes_its_state_along() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join(".portripple/mount-s.state");
    let seen = dir.path().join("seen");
    let ssh = format!("#!/bin/sh\ncp {state:?} {seen:?}\nexit 255\n");
    script(dir.path().join("ssh"), ssh);
    let path = format!("{}:/usr/bin:/bin", dir.path().display());
    let mut worker = Command::new(BIN);
    worker.env("HOME", dir.path()).env("PATH", path);
    let status = worker.args(["storage", "mount-worker", "s"]).status();
    assert!(!status.unwrap().success());
    let seen: Value = serde_json::from_slice(&fs::read(seen).unwrap()).unwrap();
    assert_eq!(seen["opening"], true);
    assert!(!state.exists());
}
#[test]
fn an_older_worker_is_replaced() {
    let mut m = Mount::new(|_| ());
    let root = m.dir.path().to_owned();
    let file = |name: &str| root.join(".portripple").join(name);
    let volume = || fs::read_to_string(file("mount-s.url")).unwrap();
    let shown = |volume: &str| {
        let log = fs::read_to_string(root.join("gio")).unwrap();
        log.lines().any(|line| line == format!("open {volume}"))
    };
    let mount = || {
        let path = format!("{}/bin:{}", root.display(), std::env::var("PATH").unwrap());
        let mut mount = Command::new(BIN);
        mount.env("HOME", &root).env("PATH", path);
        let status = mount.args(["storage", "mount", "s"]).status();
        assert!(status.unwrap().success());
    };
    let old = volume();
    // One of 0.4.7 says nothing. It stays as long as a program uses its volume.
    fs::remove_file(file("mount-s.state")).unwrap();
    fs::write(root.join("busy"), "").unwrap();
    mount();
    assert_eq!(volume(), old);
    assert!(shown(&old));
    fs::remove_file(root.join("busy")).unwrap();
    fs::write(file("mount-s.state"), r#"{"version":"0.0.1"}"#).unwrap();
    mount();
    let new = volume();
    assert_ne!(new, old);
    assert!(m.worker.wait().unwrap().success());
    assert!(shown(&new));
    let state = m.state();
    assert_eq!(state["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(state["opening"], false);
    // The same version and a newer one stay.
    mount();
    assert_eq!(volume(), new);
    fs::write(file("mount-s.state"), r#"{"version":"999.0.0"}"#).unwrap();
    mount();
    assert_eq!(volume(), new);
    let pid = state["pid"].to_string();
    assert!(Command::new("kill").arg(pid).status().unwrap().success());
}
#[test]
fn a_refusal_is_not_waited_for() {
    let m = Mount::on_a_bad_network(|d| fs::write(d.join("old"), noise(200_000)).unwrap());
    m.down("me@10.0.0.5: Permission denied (publickey).");
    let start = Instant::now();
    assert!(m.send("GET", "old", "", b"").0 >= 400);
    assert!(m.send("PUT", "new", "", b"content").0 >= 400);
    assert!(start.elapsed() < Duration::from_secs(3));
}
/// A program that opens a file for writing asks for a lock first. Without a
/// refusal here macOS reports a change as saved that the share does not take.
#[test]
fn an_existing_file_cannot_be_opened_for_writing() {
    let m = Mount::new(|d| fs::write(d.join("old"), "old").unwrap());
    let lock = br#"<?xml version="1.0"?><D:lockinfo xmlns:D="DAV:"><D:lockscope><D:exclusive/></D:lockscope><D:locktype><D:write/></D:locktype></D:lockinfo>"#;
    assert_eq!(m.send("LOCK", "old", "Depth: 0\r\n", lock).0, 403);
    assert_eq!(m.send("LOCK", "new", "Depth: 0\r\n", lock).0 / 100, 2);
}
/// One session with the endpoint, without the client.
struct Raw(Child);
impl Drop for Raw {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Raw {
    fn open(root: &Path) -> Self {
        let mut raw = Self(
            Command::new(BIN)
                .arg("serve")
                .arg(root.join(".portripple"))
                .arg("s")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        raw.take(19);
        raw
    }
    fn take(&mut self, n: usize) -> Vec<u8> {
        let mut b = vec![0; n];
        self.0.stdout.as_mut().unwrap().read_exact(&mut b).unwrap();
        b
    }
    fn ask(&mut self, path: &str, offset: u64, len: u32, stamp: &Value) -> Value {
        self.send(json!({"Read":{"path":path,"offset":offset,"len":len,"stamp":stamp}}))
    }
    fn send(&mut self, request: Value) -> Value {
        let v = request.to_string();
        let out = self.0.stdin.as_mut().unwrap();
        out.write_all(&(v.len() as u32).to_be_bytes()).unwrap();
        out.write_all(v.as_bytes()).unwrap();
        let n = u32::from_be_bytes(self.take(4).try_into().unwrap());
        serde_json::from_slice(&self.take(n as usize)).unwrap()
    }
}
#[test]
fn parts_stay_inside_the_share_and_in_one_version() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let data = root.join("data");
    fs::create_dir(&data).unwrap();
    fs::write(root.join("secret"), "secret").unwrap();
    fs::write(data.join("file"), "0123456789").unwrap();
    symlink("../secret", data.join("link")).unwrap();
    fs::hard_link(root.join("secret"), data.join("hard")).unwrap();
    share(&root);
    let mut raw = Raw::open(&root);
    for path in ["link", "hard", "../secret", "/etc/passwd", ""] {
        assert!(
            raw.ask(path, 0, 9, &Value::Null)["Error"].is_string(),
            "{path}"
        );
    }
    let part = raw.ask("file", 4, 3, &Value::Null)["Part"].clone();
    assert_eq!((&part["size"], &part["len"]), (&json!(10), &json!(3)));
    assert_eq!(&raw.take(35)[..3], b"456");
    let past = raw.ask("file", 99, u32::MAX, &part["stamp"]);
    assert_eq!(past["Part"]["len"], 0);
    raw.take(32);
    // Same size, new content: a reader must not mix the two versions.
    fs::write(data.join("next"), "9876543210").unwrap();
    fs::rename(data.join("next"), data.join("file")).unwrap();
    assert!(raw.ask("file", 4, 3, &part["stamp"])["Error"].is_string());
    assert!(raw.ask("file", 4, 3, &Value::Null)["Part"].is_object());
}
#[test]
fn names_in_any_script_survive_and_others_are_counted() {
    use std::os::unix::ffi::OsStrExt;
    const NAMES: [&str; 6] = [
        "旅行照片.txt",
        "報價單 龜鬱.txt",
        "議事録 カタカナ ソ表.txt",
        "한국어 문서.txt",
        "ไทย हिन्दी Ελλ Łódź.txt",
        "🎵 100% #1.txt",
    ];
    let m = Mount::new(|d| {
        for name in NAMES {
            fs::write(d.join(name), name).unwrap();
        }
        // GBK and Shift-JIS bytes from an old drive.
        for name in [&b"\xb2\xe2\xca\xd4"[..], b"\x83\x65\x83\x58\x83\x67"] {
            fs::write(d.join(std::ffi::OsStr::from_bytes(name)), "x").unwrap();
        }
    });
    let encode = |name: &str| -> String { name.bytes().map(|b| format!("%{b:02X}")).collect() };
    let (_, list) = m.send("PROPFIND", "", "Depth: 1\r\n", b"");
    let list = String::from_utf8(list).unwrap().to_uppercase();
    for name in NAMES {
        assert_eq!(m.send("GET", &encode(name), "", b"").1, name.as_bytes());
        let first = name.chars().next().unwrap().to_string();
        assert!(list.contains(&encode(&first)), "{name}");
    }
    let new = "新文件 ソ能.txt";
    assert_eq!(m.send("PUT", &encode(new), "", b"new").0, 201);
    assert_eq!(fs::read(m.data().join(new)).unwrap(), b"new");
    let list = Raw::open(m.dir.path()).send(json!({"List":""}));
    assert_eq!(list["List"]["unreadable"], 2);
}
#[test]
fn closed_output_and_odd_arguments_do_not_crash() {
    use std::os::unix::ffi::OsStrExt;
    let full = fs::File::options().write(true).open("/dev/full").unwrap();
    let help = Command::new(BIN).arg("--help").stdout(full).status();
    assert!(help.unwrap().success());
    let odd = Command::new(BIN)
        .arg(std::ffi::OsStr::from_bytes(b"\xb2\xe2"))
        .output()
        .unwrap();
    assert_eq!(odd.status.code(), Some(1));
}
