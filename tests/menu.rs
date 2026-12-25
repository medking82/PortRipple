//! The menu without a terminal: numbers from standard input.
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, PermissionsExt};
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
#[test]
fn a_paused_key_goes_on_after_a_question() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".portripple");
    std::fs::create_dir(&dir).unwrap();
    std::fs::write(dir.join("language"), "en").unwrap();
    std::fs::write(dir.join("share-key.conf"), "fido 1050 0407\n").unwrap();
    std::fs::write(dir.join("share-office.conf"), "ipp 6310\n").unwrap();
    let marker = dir.join("pin-paused");
    let line = "PIN verification failed\n192.168.1.9 1766665544\n";
    std::fs::write(&marker, line).unwrap();
    // The first answer keeps the pause, and the second ends it.
    for (answer, paused) in [(2, true), (1, false)] {
        let text = menu(tmp.path(), &format!("1\n3\n{answer}\n"));
        let row = "    key    Paused after a wrong PIN    192.168.1.9    FIDO2    1050:0407\n";
        assert!(text.contains(row), "{text}");
        // A terminal does not wrap these lines, so each of them is short.
        let question = "\nCheck the PIN on this computer first.\nToo many wrong PINs block the key until it is reset.\n";
        assert!(text.contains(question), "{text}");
        assert!(
            !text
                .lines()
                .any(|l| l.contains("office") && l.contains("PIN"))
        );
        assert_eq!(marker.exists(), paused);
    }
    let text = menu(tmp.path(), "1\n");
    assert!(!text.contains("PIN") && !text.contains("Resume"), "{text}");
}
#[cfg(feature = "desktop")]
#[test]
fn a_mounted_folder_tells_whether_it_works() {
    let tmp = tempfile::tempdir().unwrap();
    let (links, dir) = (
        tmp.path().join(".ssh/portripple"),
        tmp.path().join(".portripple"),
    );
    for folder in [&links, &dir] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(dir.join("language"), "en").unwrap();
    let link = "# PortRipple films storage studio 18631\n";
    std::fs::write(links.join("films.conf"), link).unwrap();
    // The worker holds this lock as long as it runs.
    let lock = std::fs::File::create(dir.join("mount-films.lock")).unwrap();
    lock.lock().unwrap();
    let since = std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() - 100;
    let lost = format!(
        r#"{{"lost":[{since},{{"said":false,"text":"Connection timed out"}}],"waiting":2}}"#
    );
    std::fs::write(dir.join("mount-films.state"), lost).unwrap();
    let text = menu(tmp.path(), "1\n0\n");
    let (list, page) = text.split_once("Folder    films\n").unwrap();
    assert!(
        list.contains("studio    Folder    Reconnecting 1:4"),
        "{list}"
    );
    assert!(page.starts_with("Reconnecting 1:4"), "{page}");
    for line in [
        "Cannot reach the other computer. Check that both are on the same network.",
        "Keep this computer on. Files still to be sent: 2.",
    ] {
        assert!(page.lines().any(|l| l == line), "{page}");
    }
}

#[cfg(unix)]
#[test]
fn a_computer_loses_its_pairing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join(".portripple");
    let keys = tmp.path().join(".ssh/authorized_keys");
    for folder in [&dir, keys.parent().unwrap()] {
        std::fs::create_dir(folder).unwrap();
    }
    std::fs::write(dir.join("language"), "en").unwrap();
    let share = || std::fs::write(dir.join("share-office.conf"), "ipp 631\n").unwrap();
    let line = |share: &str, name: &str, key: &str| {
        let dir = dir.display();
        format!("command=\"portripple serve {dir} {share}\" ssh-ed25519 AAAA{key} {name}\n")
    };
    let laptop = line("office", "laptop", "firstkey");
    let phone = line("office", "phone", "otherkey");
    let other = line("scan", "laptop", "firstkey");
    let kept = || std::fs::read_to_string(&keys).unwrap();
    share();
    std::fs::write(&keys, format!("{laptop}{phone}{other}")).unwrap();
    // Two answers show the computers of the share. The next one asks first.
    let text = menu(tmp.path(), "1\n3\n1\n2\n");
    assert!(text.contains("  3  Paired: 2\n"), "{text}");
    assert!(text.contains("  1  laptop    …firstkey\n"), "{text}");
    assert!(text.contains("laptop needs a new code"), "{text}");
    assert_eq!(kept(), format!("{laptop}{phone}{other}"));
    let text = menu(tmp.path(), "1\n3\n1\n1\n");
    assert!(text.contains("  3  Paired: 1\n"), "{text}");
    assert_eq!(kept(), format!("{phone}{other}"));
    // The computers of a share stay unless the owner says otherwise.
    menu(tmp.path(), "1\n2\n1\n");
    assert_eq!(kept(), format!("{phone}{other}"));
    share();
    let text = menu(tmp.path(), "1\n2\n3\n");
    assert!(text.contains("Also forget its computers"), "{text}");
    assert!(!dir.join("share-office.conf").exists());
    assert_eq!(kept(), other);
    share();
    let text = menu(tmp.path(), "1\n3\n0\n2\n");
    assert!(text.contains("  3  Paired: 0\n"), "{text}");
    assert!(text.contains("No computer is paired"), "{text}");
    assert!(!text.contains("Also forget"), "{text}");
    // Root can read every file.
    if keys.metadata().unwrap().uid() != 0 {
        std::fs::set_permissions(&keys, PermissionsExt::from_mode(0o000)).unwrap();
        let text = menu(tmp.path(), "1\n3\n2\n");
        assert!(text.contains("  3  Paired: ?\n"), "{text}");
        assert!(text.contains("open a terminal as administrator"), "{text}");
        assert!(text.contains("./portripple pair list\n"), "{text}");
        assert!(!text.contains("Also forget"), "{text}");
    }
}
