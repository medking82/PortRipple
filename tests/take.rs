//! Two computers use one USB/IP device in turn, with a stand-in for usbipd.
#![cfg(unix)]
mod common;
use common::{IMPORT, usbipd, usbipd_sending};
use std::{
    fs,
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    thread,
    time::Duration,
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
struct Setup(tempfile::TempDir);
impl Setup {
    fn new() -> Self {
        Self::with(usbipd())
    }
    fn with(port: u16) -> Self {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("profile");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        // The alias of the test is the address of the computer that connects.
        let ssh = t.path().join("ssh");
        let script = format!(
            "#!/bin/sh\nfor host do :; done\nSSH_CONNECTION=\"$host 1 10.0.0.9 22\" exec '{BIN}' serve '{}' mouse\n",
            dir.display()
        );
        fs::write(&ssh, script).unwrap();
        fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
        let setup = Self(t);
        let port = port.to_string();
        assert!(ok(
            &setup.run(&["share", "DIR", "mouse", "usbip", &port, "1-2"])
        ));
        setup
    }
    fn dir(&self) -> PathBuf {
        self.0.path().join("profile")
    }
    fn run(&self, args: &[&str]) -> Output {
        let dir = self.dir();
        let args = args.iter().map(|a| match *a {
            "DIR" => dir.to_str().unwrap(),
            a => a,
        });
        let path = std::env::join_paths([self.0.path(), Path::new("/bin"), Path::new("/usr/bin")]);
        let mut command = Command::new(BIN);
        command.args(args).env("PATH", path.unwrap());
        command.output().unwrap()
    }
    /// Imports the device as a computer with this address.
    fn import(&self, peer: &str) -> Result<Child, String> {
        let mut child = Command::new(BIN)
            .args(["serve", self.dir().to_str().unwrap(), "mouse"])
            .env("SSH_CONNECTION", format!("{peer} 1 10.0.0.9 22"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.as_mut().unwrap();
        let mut request = [0; 40];
        request[..8].copy_from_slice(&IMPORT);
        request[8..11].copy_from_slice(b"1-2");
        let _ = input.write_all(&request);
        let mut reply = [0; 320];
        if child
            .stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut reply)
            .is_ok()
        {
            return Ok(child);
        }
        let out = child.wait_with_output().unwrap();
        Err(String::from_utf8(out.stderr).unwrap())
    }
}
fn ok(out: &Output) -> bool {
    out.status.success()
}
fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}
#[test]
fn a_device_moves_only_when_the_share_allows_it() {
    let setup = Setup::new();
    let mut first = setup.import("10.0.0.1").unwrap();
    let refused = setup.import("10.0.0.2").unwrap_err();
    assert!(refused.contains("is using this device"), "{refused}");

    let out = setup.run(&["take", "10.0.0.2"]);
    assert!(
        !ok(&out) && text(&out).contains("does not allow switching"),
        "{out:?}"
    );
    assert!(first.try_wait().unwrap().is_none(), "still in use");

    // After the network was away, the same computer replaces its connection.
    let out = setup.run(&["take", "10.0.0.1"]);
    assert!(ok(&out), "{out:?}");
    assert!(first.wait().unwrap().success());
    let mut first = setup.import("10.0.0.1").unwrap();
    assert!(!ok(&setup.run(&["take", "10.0.0.2"])));
    assert!(first.try_wait().unwrap().is_none(), "still in use");

    assert!(ok(&setup.run(&["switching", "DIR", "mouse", "on"])));
    let out = setup.run(&["take", "10.0.0.2"]);
    assert!(ok(&out), "{out:?}");
    assert!(first.wait().unwrap().success());
    // The first computer reconnects by itself and must wait.
    let refused = setup.import("10.0.0.1").unwrap_err();
    assert!(refused.contains("has just taken"), "{refused}");
    let mut second = setup.import("10.0.0.2").unwrap();
    // Later it can take the device back.
    assert!(ok(&setup.run(&["take", "10.0.0.1"])));
    assert!(second.wait().unwrap().success());
    let mut first = setup.import("10.0.0.1").unwrap();
    // A computer that lost its network can replace its own old session.
    assert!(ok(&setup.run(&["take", "10.0.0.1"])));
    assert!(first.wait().unwrap().success());
}
#[test]
fn a_free_device_is_not_reserved_without_permission() {
    let setup = Setup::new();
    assert!(ok(&setup.run(&["take", "10.0.0.2"])));
    let mut first = setup.import("10.0.0.1").unwrap();
    drop(first.stdin.take());
    first.kill().unwrap();
    first.wait().unwrap();
    for (switching, good) in [("on", true), ("off", true), ("maybe", false)] {
        let out = setup.run(&["switching", "DIR", "mouse", switching]);
        assert_eq!(ok(&out), good, "{switching}");
    }
    let grant = fs::read_to_string(setup.dir().join("share-mouse.conf")).unwrap();
    assert_eq!(grant.split_whitespace().count(), 4);
}
/// Asks to go on with the device after a lost connection, as the app does.
fn regains(setup: &Setup, peer: &str) -> bool {
    let mut child = Command::new(BIN)
        .args(["serve", setup.dir().to_str().unwrap(), "mouse"])
        .env("SSH_CONNECTION", format!("{peer} 1 10.0.0.9 22"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(b"PRtake\0\x03").unwrap();
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(ok(&out), "{out:?}");
    match &out.stdout[..] {
        b"PRtake\0\x02" => true,
        b"PRtake\0\x04" => false,
        other => panic!("{other:?}"),
    }
}
#[test]
fn reconnecting_never_takes_the_device_from_another_computer() {
    let setup = Setup::new();
    assert!(ok(&setup.run(&["switching", "DIR", "mouse", "on"])));
    // Nobody has it, for example after the sharing computer started again.
    assert!(regains(&setup, "10.0.0.1"));
    let mut first = setup.import("10.0.0.1").unwrap();
    // Switching is allowed, but a reconnection is not a wish to switch.
    assert!(!regains(&setup, "10.0.0.2"));
    assert!(first.try_wait().unwrap().is_none(), "still in use");
    // The server did not notice yet that the network broke the connection.
    assert!(regains(&setup, "10.0.0.1"));
    assert!(first.wait().unwrap().success());
    let mut first = setup.import("10.0.0.1").unwrap();
    // Another computer takes it on purpose, and the first one stays away.
    assert!(ok(&setup.run(&["take", "10.0.0.2"])));
    assert!(first.wait().unwrap().success());
    assert!(!regains(&setup, "10.0.0.1"));
    let mut second = setup.import("10.0.0.2").unwrap();
    assert!(!regains(&setup, "10.0.0.1"));
    assert!(second.try_wait().unwrap().is_none(), "still in use");
    second.kill().unwrap();
    second.wait().unwrap();
}
#[test]
fn a_removed_share_ends_its_open_session() {
    let setup = Setup::new();
    let mut first = setup.import("10.0.0.1").unwrap();
    // The permission to switch can change while the device is in use.
    assert!(ok(&setup.run(&["switching", "DIR", "mouse", "on"])));
    thread::sleep(Duration::from_millis(1500));
    assert!(first.try_wait().unwrap().is_none(), "still in use");
    assert!(ok(&setup.run(&["unshare", "DIR", "mouse"])));
    let ended = (0..300).any(|_| {
        thread::sleep(Duration::from_millis(10));
        first.try_wait().unwrap().is_some()
    });
    if !ended {
        first.kill().unwrap();
    }
    let out = first.wait_with_output().unwrap();
    assert!(ended, "the session goes on");
    assert!(text(&out).contains("stopped sharing"), "{out:?}");
}
/// Waits for the end of a session whose output nobody reads.
fn ends(child: &mut Child) -> bool {
    (0..300).any(|_| {
        thread::sleep(Duration::from_millis(10));
        child.try_wait().unwrap().is_some()
    })
}
#[test]
fn a_session_that_nobody_reads_lets_go() {
    // The device was sending when the network broke. The pipe is full.
    let setup = Setup::with(usbipd_sending(4 << 20));
    let mut first = setup.import("10.0.0.1").unwrap();
    thread::sleep(Duration::from_millis(300));
    assert!(regains(&setup, "10.0.0.1"));
    assert!(ends(&mut first), "the old session goes on");
    let mut second = setup.import("10.0.0.1").unwrap();
    thread::sleep(Duration::from_millis(300));
    assert!(ok(&setup.run(&["unshare", "DIR", "mouse"])));
    let ended = ends(&mut second);
    if !ended {
        second.kill().unwrap();
    }
    assert!(ended, "the session goes on without the share");
    let left = fs::read_dir(setup.dir()).unwrap();
    let left = left.map(|e| e.unwrap().file_name().into_string().unwrap());
    assert!(!left.into_iter().any(|n| n.starts_with(".client-")));
}
#[test]
fn a_session_without_a_request_ends_with_the_share() {
    let setup = Setup::new();
    let mut idle = Command::new(BIN)
        .args(["serve", setup.dir().to_str().unwrap(), "mouse"])
        .env("SSH_CONNECTION", "10.0.0.1 1 10.0.0.9 22")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(700));
    assert!(idle.try_wait().unwrap().is_none(), "ended too early");
    assert!(ok(&setup.run(&["unshare", "DIR", "mouse"])));
    let ended = ends(&mut idle);
    if !ended {
        idle.kill().unwrap();
    }
    assert!(ended, "it can still ask for the device");
}
