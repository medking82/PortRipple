//! The menu without a terminal: numbers from standard input.
use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};
fn menu(home: &Path, input: &str) -> String {
    let mut child = Command::new(env!("CARGO_BIN_EXE_portripple"))
        .arg("menu")
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env("LC_ALL", "en_US.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}
#[test]
fn shares_and_removes_a_printer() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(tmp.path().join(".portripple")).unwrap();
    std::fs::write(tmp.path().join(".portripple/language"), "en").unwrap();
    // On Linux a USB device and an input device come before the printer.
    let printer = if cfg!(target_os = "linux") { 3 } else { 1 };
    let text = menu(tmp.path(), &format!("1\n{printer}\n99999\n"));
    assert!(text.contains("Enter a port from 1 to 65535."), "{text}");
    let text = menu(tmp.path(), &format!("1\n{printer}\n6310\n0\n"));
    assert!(text.contains("printer-6310"), "{text}");
    let file = tmp.path().join(".portripple/share-printer-6310.conf");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ipp 6310\n");
    // The first answer keeps the share, and the second removes it.
    menu(tmp.path(), "1\n2\n2\n");
    assert!(file.exists());
    menu(tmp.path(), "1\n2\n1\n");
    assert!(!file.exists());
}
