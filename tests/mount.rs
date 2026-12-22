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
impl Mount {
    fn new(fill: impl FnOnce(&Path)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let r = root.display();
        fs::create_dir(root.join("data")).unwrap();
        fs::create_dir(root.join("bin")).unwrap();
        fill(&root.join("data"));
        share(&root);
        script(
            root.join("bin/ssh"),
            format!("#!/bin/sh\ntee -a {r}/requests | {BIN} serve {r}/.portripple s\n"),
        );
        script(
            root.join("bin/gio"),
            format!("#!/bin/sh\necho \"$@\" >>{r}/gio\ncat {r}/gio\n"),
        );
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
    fn requests(&self, kind: &str) -> usize {
        String::from_utf8_lossy(&fs::read(self.dir.path().join("requests")).unwrap())
            .matches(&format!("{{\"{kind}\""))
            .count()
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
    // The first part of each open and the two jumps, and never the whole file.
    assert_eq!((m.requests("Read"), m.requests("Get")), (4, 0));
    let (status, body) = m.send("GET", "big", "", b"");
    assert_eq!(status, 200);
    assert!(body == data, "whole file differs");
    assert_eq!(m.send("GET", "empty", "", b""), (200, vec![]));
    assert_eq!(m.send("GET", "missing", "", b"").0, 404);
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
