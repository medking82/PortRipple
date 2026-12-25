//! A shared folder on the computer that shares it, over the pipe of `serve`.
#![cfg(unix)]
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, symlink},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, SystemTime},
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
/// A profile that shares one folder.
struct Shared(tempfile::TempDir);
impl Shared {
    fn new() -> Self {
        // The folder for temporary files can be in memory, where some systems
        // keep no birth times.
        let shared = Self(tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap());
        let profile = shared.path(".portripple");
        fs::DirBuilder::new().mode(0o700).create(profile).unwrap();
        fs::create_dir(shared.path("data")).unwrap();
        let data = shared.path("data");
        shared.storage(&["share", "s", "rw", data.to_str().unwrap()]);
        shared
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn storage(&self, args: &[&str]) {
        let mut command = Command::new(BIN);
        command.env("HOME", self.0.path()).arg("storage").args(args);
        assert!(command.status().unwrap().success(), "{args:?}");
    }
    fn file(&self) -> PathBuf {
        self.path(".portripple/share-s.conf")
    }
    fn text(&self) -> String {
        fs::read_to_string(self.file()).unwrap()
    }
    fn change(&self, change: impl FnOnce(&mut Value)) {
        let text = self.text();
        let (start, grant) = text.split_at(text.find('{').unwrap());
        let mut grant = serde_json::from_str(grant).unwrap();
        change(&mut grant);
        fs::write(self.file(), format!("{start}{grant}\n")).unwrap();
    }
    /// A restart, or another drive that was there first, gives other numbers.
    fn restart(&self) {
        self.change(|grant| {
            grant["device"] = json!(1);
            grant["mount"] = json!("another-boot-7");
        });
    }
    /// A grant as 0.4.7 writes it.
    fn make_old(&self) -> String {
        self.change(|grant| drop(grant.as_object_mut().unwrap().remove("identity")));
        self.text()
    }
    /// What the shared folder contains.
    fn names(&self) -> BTreeSet<String> {
        let entries = fs::read_dir(self.path("data")).unwrap();
        let names = entries.map(|e| e.unwrap().file_name().into_string().unwrap());
        names.collect()
    }
    fn make_again(&self) {
        fs::remove_dir_all(self.path("data")).unwrap();
        fs::create_dir(self.path("data")).unwrap();
    }
    fn open(&self) -> Session {
        Session::open(&self.path(".portripple"))
    }
    fn served(&self) -> bool {
        self.open().served()
    }
}
/// One session, as ssh starts it.
struct Session(Child);
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
impl Session {
    fn open(profile: &Path) -> Self {
        let mut command = Command::new(BIN);
        command.arg("serve").arg(profile).arg("s");
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut session = Self(command.spawn().unwrap());
        assert_eq!(session.take(19), b"PortRipple/Files/1\n");
        session
    }
    fn take(&mut self, n: usize) -> Vec<u8> {
        let mut data = vec![0; n];
        let output = self.0.stdout.as_mut().unwrap();
        output.read_exact(&mut data).unwrap();
        data
    }
    fn send(&mut self, data: &[u8]) -> io::Result<()> {
        self.0.stdin.as_mut().unwrap().write_all(data)
    }
    fn answer(&mut self) -> Value {
        let size = u32::from_be_bytes(self.take(4).try_into().unwrap());
        serde_json::from_slice(&self.take(size as usize)).unwrap()
    }
    fn ask(&mut self, request: Value) -> Value {
        let request = request.to_string();
        self.send(&(request.len() as u32).to_be_bytes()).unwrap();
        self.send(request.as_bytes()).unwrap();
        self.answer()
    }
    fn served(&mut self) -> bool {
        self.ask(json!({"List":""}))["List"].is_object()
    }
}
#[test]
fn a_folder_is_served_again_after_a_restart() {
    let shared = Shared::new();
    shared.restart();
    assert!(shared.served());
    shared.make_again();
    assert!(!shared.served());
}
/// The numbers of a folder or a drive that is gone go to the next one.
#[test]
fn another_folder_with_the_same_numbers_is_refused() {
    let shared = Shared::new();
    assert!(shared.served());
    shared.make_again();
    let inode = shared.path("data").metadata().unwrap().ino();
    shared.change(|grant| grant["inode"] = json!(inode));
    assert!(!shared.served());
}

#[test]
fn a_grant_of_an_older_version_is_completed_once() {
    let shared = Shared::new();
    let complete = shared.text();
    let old = shared.make_old();
    shared.restart();
    let restarted = shared.text();
    assert!(!shared.served());
    assert_eq!(shared.text(), restarted);
    fs::write(shared.file(), &old).unwrap();
    let mut session = shared.open();
    // The folder is on a drive that can hang. The client learns before that the
    // session is there.
    assert_eq!(session.ask(json!("Session")), "Ready");
    assert_eq!(shared.text(), old);
    assert!(session.served());
    assert_eq!(shared.text(), complete);
    shared.restart();
    assert!(shared.served());
}
#[test]
fn a_command_completes_an_older_grant() {
    let shared = Shared::new();
    let complete = shared.text();
    shared.make_old();
    shared.storage(&["access", "s", "rw"]);
    assert_eq!(shared.text(), complete);
    if cfg!(target_os = "linux") {
        shared.make_old();
        shared.storage(&["remember", "s"]);
        assert_eq!(shared.text(), complete);
    }
}
/// A session of 0.4.7 ends when the grant changes in any way.
#[test]
fn an_older_grant_stays_as_it_is_while_another_session_is_open() {
    let shared = Shared::new();
    let complete = shared.text();
    let old = shared.make_old();
    let other = shared.open();
    let mut session = shared.open();
    assert!(session.served());
    assert_eq!(shared.text(), old);
    drop(other);
    assert!(session.served());
    assert_eq!(shared.text(), complete);
    // This one read the old text and goes on.
    assert!(session.served());
}
#[test]
fn an_upload_removes_the_parts_that_killed_ones_left() {
    let shared = Shared::new();
    let old = SystemTime::now() - Duration::from_secs(2 * 3600);
    let make = |name: &str, time| {
        let file = File::create(shared.path("data").join(name)).unwrap();
        file.set_modified(time).unwrap();
    };
    // This number belongs to a program that runs: this test.
    let own = format!(".portripple-part-{}-1", std::process::id());
    for name in [&own[..], ".portripple-part-4000001-17"] {
        make(name, old);
    }
    // A session with the number 1 is open.
    let session = File::create(shared.path(".portripple/.client-1-1-local-s")).unwrap();
    session.lock().unwrap();
    let others = [
        ".portripple-part-1-1",
        ".portripple-part-2-1-1",
        ".portripple-part-+2-1",
        ".portripple-part-2-",
        ".portripple-part-2",
        ".portripple-2-1",
        "portripple-part-2-1",
        ".portripple-part-3-1",
        "target",
    ];
    for name in others {
        make(name, old);
    }
    let data = shared.path("data");
    fs::hard_link(data.join(".portripple-part-3-1"), data.join("second")).unwrap();
    symlink("target", data.join(".portripple-part-4-1")).unwrap();
    fs::create_dir(data.join(".portripple-part-5-1")).unwrap();
    let folder = File::open(data.join(".portripple-part-5-1")).unwrap();
    folder.set_modified(old).unwrap();
    make(".portripple-part-4000001-18", SystemTime::now());
    let mut expected = shared.names();
    let mut upload = shared.open();
    assert_eq!(upload.ask(json!({"Put":["new", 0]})), "Ready");
    upload.send(&Sha256::digest(b"")).unwrap();
    assert_eq!(upload.answer(), "Done");
    expected.remove(&own);
    expected.remove(".portripple-part-4000001-17");
    expected.insert("new".into());
    assert_eq!(shared.names(), expected);
}
#[test]
fn an_upload_ends_when_its_folder_is_paused_or_removed() {
    let paused = "This share is paused.";
    let removed = "This share was removed on the computer that shares it.";
    for reason in [paused, removed] {
        let shared = Shared::new();
        let mut session = shared.open();
        assert_eq!(session.ask(json!({"Put":["new", 2_000_000]})), "Ready");
        if reason == paused {
            let next = shared.path("next");
            fs::write(&next, format!("paused {}", shared.text())).unwrap();
            fs::rename(next, shared.file()).unwrap();
        } else {
            fs::remove_file(shared.file()).unwrap();
        }
        let ended = (0..2000).any(|_| {
            thread::sleep(Duration::from_millis(5));
            session.send(&[0; 1000]).is_err()
        });
        assert!(ended);
        assert_eq!(session.answer()["Error"], reason);
        assert!(shared.names().is_empty());
    }
}
