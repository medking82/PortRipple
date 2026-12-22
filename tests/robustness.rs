//! Failures around one bad file, peer or descriptor must stay local to it.
#![cfg(all(unix, feature = "desktop"))]
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    path::Path,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, SystemTime},
};
const BIN: &str = env!("CARGO_BIN_EXE_portripple");
fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(BIN)
        .env("HOME", home)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}
fn profile(home: &Path) -> std::path::PathBuf {
    let dir = home.join(".portripple");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    dir
}
#[test]
fn damaged_grant_is_listed_and_removable() {
    let home = tempfile::tempdir().unwrap();
    let dir = profile(home.path());
    let d = dir.to_str().unwrap();
    assert!(
        run(home.path(), &["share", d, "good", "ipp", "8631"])
            .status
            .success()
    );
    // Truncated write, broken storage record and bytes that are not UTF-8.
    fs::write(dir.join("share-cut.conf"), "ipp 86").unwrap();
    fs::write(dir.join("share-disk.conf"), "storage rw {\"path\"\n").unwrap();
    fs::write(dir.join("share-raw.conf"), [0xff, 0xfe]).unwrap();
    let out = run(home.path(), &["status", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for name in ["good", "cut", "disk", "raw"] {
        assert!(text.contains(&format!("\"name\":\"{name}\"")), "{text}");
    }
    let out = run(home.path(), &["shares", d]);
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("good ipp 8631")
    );
    for name in ["cut", "disk", "raw"] {
        let out = run(home.path(), &["serve", d, name]);
        assert!(!String::from_utf8_lossy(&out.stdout).contains("PortRipple/Files"));
        assert!(
            run(home.path(), &["unshare", d, name]).status.success(),
            "{name}"
        );
    }
    assert!(
        !run(home.path(), &["unshare", d, "missing"])
            .status
            .success()
    );
}
#[test]
fn damaged_pool_does_not_hide_the_others() {
    let home = tempfile::tempdir().unwrap();
    let dir = profile(home.path());
    fs::write(dir.join("pool-good.txt"), "one,two").unwrap();
    fs::write(dir.join("pool-bad.txt"), "-oProxyCommand=x").unwrap();
    let out = run(home.path(), &["pools", "--json"]);
    assert!(out.status.success(), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["pools"]["good"][1], "two");
    assert!(v["pools"]["bad"]["error"].is_string());
}
#[test]
fn profile_writable_by_others_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let dir = profile(home.path());
    let d = dir.to_str().unwrap();
    assert!(
        run(home.path(), &["share", d, "one", "ipp", "8631"])
            .status
            .success()
    );
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
    for args in [
        &["share", d, "two", "ipp", "8631"][..],
        &["serve", d, "one"],
    ] {
        let out = run(home.path(), args);
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains("chmod 700"),
            "{out:?}"
        );
    }
}
#[test]
fn errors_are_plain_text() {
    let home = tempfile::tempdir().unwrap();
    let out = run(home.path(), &["no-such-command"]);
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stderr).unwrap();
    assert!(
        !text.contains("Custom {") && !text.contains("\\n"),
        "{text}"
    );
    assert!(text.lines().count() > 5);
}
#[test]
fn killed_sessions_leave_no_files_behind() {
    let home = tempfile::tempdir().unwrap();
    let dir = profile(home.path());
    let d = dir.to_str().unwrap();
    let disk = tempfile::tempdir().unwrap();
    assert!(
        run(
            home.path(),
            &[
                "storage",
                "share",
                "disk",
                "ro",
                disk.path().to_str().unwrap()
            ]
        )
        .status
        .success()
    );
    let stale = dir.join(".client-1-1-local-disk");
    let recent = dir.join(".client-1-2-local-disk");
    fs::write(&stale, "").unwrap();
    fs::write(&recent, "").unwrap();
    fs::File::open(&stale)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    assert!(run(home.path(), &["serve", d, "disk"]).status.success());
    assert!(!stale.exists());
    // A session that has created its file but not locked it yet is left alone.
    assert!(recent.exists());
}
#[test]
fn upload_larger_than_the_disk_is_refused_before_any_data() {
    let home = tempfile::tempdir().unwrap();
    let dir = profile(home.path());
    let disk = tempfile::tempdir().unwrap();
    assert!(
        run(
            home.path(),
            &[
                "storage",
                "share",
                "disk",
                "rw",
                disk.path().to_str().unwrap()
            ]
        )
        .status
        .success()
    );
    let mut p = Command::new(BIN)
        .arg("serve")
        .arg(&dir)
        .arg("disk")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let body = br#"{"Put":["big",9000000000000000000]}"#;
    let mut input = p.stdin.take().unwrap();
    input.write_all(&(body.len() as u32).to_be_bytes()).unwrap();
    input.write_all(body).unwrap();
    drop(input);
    let mut out = String::new();
    p.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    p.wait().unwrap();
    assert!(
        out.contains("Not enough space") && !out.contains("Ready"),
        "{out}"
    );
    assert_eq!(fs::read_dir(disk.path()).unwrap().count(), 0);
}
#[test]
fn listener_survives_running_out_of_descriptors() {
    let home = tempfile::tempdir().unwrap();
    let ssh = home.path().join("ssh");
    fs::write(&ssh, "#!/bin/sh\nexec /bin/cat\n").unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut p = Command::new("/bin/sh")
        .args(["-c", "ulimit -n 14; exec \"$0\" client host \"$1\"", BIN])
        .arg(port.to_string())
        .env("PATH", home.path())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let connect = || {
        for _ in 0..300 {
            if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
                return s;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("listener is gone")
    };
    let held: Vec<_> = (0..12).map(|_| connect()).collect();
    thread::sleep(Duration::from_millis(400));
    drop(held);
    let mut echoed = false;
    for _ in 0..20 {
        let mut s = connect();
        s.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut b = [0; 2];
        if s.write_all(b"ok").is_ok() && s.read_exact(&mut b).is_ok() {
            echoed = &b == b"ok";
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let running = p.try_wait().unwrap().is_none();
    let _ = p.kill();
    let _ = p.wait();
    assert!(running && echoed);
}
