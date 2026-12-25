//! What ssh and the other computer write beside the data can be long or hostile.
#![cfg(all(unix, feature = "desktop"))]
use std::{
    fs,
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Child, Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
/// A home folder with a stand-in for ssh.
fn home(script: &str) -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    let ssh = home.path().join("ssh");
    fs::write(&ssh, format!("#!/bin/sh\n{script}\n")).unwrap();
    fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
    home
}
fn start(home: &Path, args: &[&str]) -> Child {
    let path = std::env::join_paths([home, Path::new("/bin"), Path::new("/usr/bin")]);
    Command::new(BIN)
        .args(args)
        .env("HOME", home)
        .env("BIN", BIN)
        .env("PATH", path.unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}
/// The output of a command that must end soon.
fn ends(home: &Path, args: &[&str]) -> Output {
    let mut child = start(home, args);
    let begin = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if begin.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{args:?} does not end");
        }
        thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
}
const MEGABYTE: &str = "head -c 1000000 /dev/zero | tr '\\0' 'x' >&2";
#[test]
fn a_flood_of_messages_does_not_block_the_answer() {
    // The answer comes after more than a pipe can hold.
    let answer = r"printf 'PRtake\0\002'";
    let home = home(&format!("cat >/dev/null; {MEGABYTE}; {answer}; {MEGABYTE}"));
    let out = ends(home.path(), &["take", "office"]);
    assert!(out.status.success(), "{out:?}");
}
#[test]
fn a_flood_of_messages_does_not_block_a_refusal() {
    let last = "echo 'me@office: Permission denied (publickey).' >&2; exit 255";
    let home = home(&format!("cat >/dev/null; {MEGABYTE}; {last}"));
    // Pairing first looks whether the port answers.
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    let code = format!("me@{}/K7QF-29XM-4TRA", port.local_addr().unwrap());
    for (args, answer) in [
        (&["take", "office"][..], "Permission denied (publickey)."),
        (&["pair", "join", &code], "This code is wrong"),
    ] {
        let out = ends(home.path(), args);
        assert!(!out.status.success(), "{args:?}");
        let text = String::from_utf8(out.stderr).unwrap();
        // The flood is one line, which is cut.
        assert!(text.len() < 1100 && text.contains(answer), "{text}");
    }
}
#[test]
fn messages_cannot_control_the_terminal() {
    let home = home(r"printf 'one\033[2Jtwo\nPortRipple/CLOSED\n' >&2; exit 1");
    let out = ends(home.path(), &["storage", "list", "office"]);
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(!text.contains('\x1b') && text.contains("two"), "{text:?}");

    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let mut child = start(home.path(), &["client", "office", &port.to_string()]);
    let open = (0..300).any(|_| {
        thread::sleep(Duration::from_millis(10));
        TcpStream::connect(("127.0.0.1", port)).is_ok()
    });
    assert!(open);
    thread::sleep(Duration::from_millis(500));
    let _ = child.kill();
    let text = String::from_utf8(child.wait_with_output().unwrap().stderr).unwrap();
    assert!(!text.contains('\x1b') && text.contains("two"), "{text:?}");
    // Only this program itself may say that a connection ended.
    let ended = text.lines().filter(|l| *l == "PortRipple/CLOSED").count();
    assert_eq!(ended, 1, "{text:?}");
}
/// Runs a real `serve` for the folder share of this home.
const SERVE: &str = "exec \"$BIN\" serve \"$HOME/.portripple\" photos";
#[test]
fn a_failure_tells_what_ssh_said() {
    let line = "ssh: connect to host office port 22: Connection refused";
    let home = home(&format!("echo '{line}' >&2; exit 255"));
    for args in [&["storage", "list", "office"][..], &["take", "office"]] {
        let out = ends(home.path(), args);
        assert_eq!(out.status.code(), Some(1));
        let text = String::from_utf8(out.stderr).unwrap();
        assert!(text.trim_end().ends_with(line), "{text:?}");
        assert_eq!(text.lines().count(), 1, "{text:?}");
    }
}
#[test]
fn a_paused_folder_says_so() {
    let home = home(SERVE);
    let photos = tempfile::tempdir().unwrap();
    let folder = photos.path().to_str().unwrap();
    let run = |args: &[&str]| ends(home.path(), args);
    assert!(
        run(&["storage", "share", "photos", "ro", folder])
            .status
            .success()
    );
    assert!(run(&["storage", "list", "office"]).status.success());
    let grant = home.path().join(".portripple/share-photos.conf");
    let text = fs::read_to_string(&grant).unwrap();
    fs::write(&grant, format!("paused {text}")).unwrap();
    let out = run(&["storage", "list", "office"]);
    let text = String::from_utf8(out.stderr).unwrap();
    assert_eq!(text, "This share is paused.\n");
}
