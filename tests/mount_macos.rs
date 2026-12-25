//! The worker of a mounted share on macOS while the other computer is away. It
//! mounts nothing until that computer has answered once.
#![cfg(all(target_os = "macos", feature = "desktop"))]
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

#[test]
fn a_waiting_worker_tells_what_it_waits_for() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join(".portripple");
    // An earlier worker could not send this file.
    let file = dir.join("unsent/films/a");
    let mut private = fs::DirBuilder::new();
    private.mode(0o700).recursive(true).create(&file).unwrap();
    fs::write(file.join("data"), "film").unwrap();
    fs::write(file.join("name"), "film.mov").unwrap();
    let away = "ssh: connect to host films port 22: Operation timed out";
    let ssh = home.path().join("ssh");
    fs::write(&ssh, format!("#!/bin/sh\necho '{away}' >&2\nexit 255\n")).unwrap();
    fs::set_permissions(&ssh, fs::Permissions::from_mode(0o700)).unwrap();
    // launchd opens the log before the worker starts.
    let log = home.path().join("Library/Logs/PortRipple-mount-films.log");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "old\n".repeat(300_000) + "newest\n").unwrap();
    let errors = fs::OpenOptions::new().append(true).open(&log).unwrap();
    let mut worker = Command::new(env!("CARGO_BIN_EXE_portripple"))
        .args(["storage", "mount-worker", "films"])
        .env("HOME", home.path())
        .env("PATH", home.path())
        .stderr(errors)
        .spawn()
        .unwrap();
    let state = dir.join("mount-films.state");
    let end = format!("old\nnewest\nPortRipple films: {away}. Trying again.\n");
    let start = Instant::now();
    let mut text = String::new();
    while !text.ends_with(&end) && start.elapsed() < Duration::from_secs(10) {
        sleep(Duration::from_millis(20));
        text = fs::read_to_string(&log).unwrap();
    }
    let id = worker.id();
    worker.kill().unwrap();
    worker.wait().unwrap();
    assert!(text.ends_with(&end) && text.len() < 100_000);
    let said: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    assert_eq!(said["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(said["pid"], id);
    assert_eq!(said["opening"], true);
    assert_eq!(said["lost"][1], json!({"said":false,"text":away}));
    assert_eq!(said["waiting"], 1);
    let mode = fs::metadata(state).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
