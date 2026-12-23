use std::{
    fs, io,
    os::unix::fs::{MetadataExt, symlink},
    path::Path,
    process::Command,
};
const APP: &str = "/Applications/PortRipple.app";
const BIN: &str = "Contents/MacOS/portripple";
const MENU: &str = "Contents/Helpers/PortRippleMenu";

fn recognized(path: &Path, id: &str) -> bool {
    let Ok(info) = Command::new("/usr/bin/codesign")
        .arg("-dv")
        .arg(path)
        .output()
    else {
        return false;
    };
    info.status.success()
        && String::from_utf8_lossy(&info.stderr)
            .lines()
            .any(|l| l.strip_prefix("Identifier=") == Some(id))
        && Command::new("/usr/bin/codesign")
            .arg("--verify")
            .arg(path)
            .output()
            .is_ok_and(|o| o.status.success())
}

fn migrate(home: &Path, app: &Path) -> io::Result<()> {
    let uid = home.metadata()?.uid();
    if uid == 0 || !app.join(BIN).is_file() || !app.join(MENU).is_file() {
        return Ok(());
    }
    for (relative, target, id) in [
        (
            "Applications/PortRipple.app",
            app.to_owned(),
            "io.github.medking82.PortRipple",
        ),
        (
            ".local/bin/portripple",
            app.join(BIN),
            "io.github.medking82.PortRipple.cli",
        ),
        (
            "Library/Application Support/PortRipple/PortRippleMenu",
            app.join(MENU),
            "PortRippleMenu",
        ),
    ] {
        let old = home.join(relative);
        // Earlier PKGs used a different executable name inside the same bundle.
        if relative == ".local/bin/portripple"
            && fs::read_link(&old).is_ok_and(|v| v == app.join("Contents/MacOS/yubiswitch"))
        {
            let tmp = tempfile::tempdir_in(old.parent().unwrap())?;
            let link = tmp.path().join("cli");
            symlink(&target, &link)?;
            fs::rename(link, &old)?;
            continue;
        }
        if !old.try_exists()?
            || old.is_symlink()
            || old.metadata()?.uid() != uid
            || old.canonicalize()? == target.canonicalize()?
            || !recognized(&old, id)
        {
            continue;
        }
        let parent = old.parent().unwrap();
        let backup = tempfile::Builder::new()
            .prefix(".portripple-backup-")
            .tempdir_in(parent)?;
        let saved = backup.path().join("previous");
        let link = backup.path().join("link");
        symlink(&target, &link)?;
        fs::rename(&old, &saved)?;
        // Never let TempDir remove a user's previous installation on an error.
        let _ = backup.keep();
        if let Err(e) = fs::rename(&link, &old) {
            fs::rename(&saved, &old)?;
            return Err(e);
        }
    }
    Ok(())
}

/// Starts the menu helper anew. After a login launchd only accepts the program
/// it knew then. It refuses a restart with kickstart once an update has
/// replaced the file, so the helper is removed and registered again.
pub fn refresh_menu() {
    const LABEL: &str = "io.github.medking82.PortRipple.menu";
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let file = home.join(format!("Library/LaunchAgents/{LABEL}.plist"));
    let Ok(uid) = file
        .metadata()
        .and_then(|_| home.metadata())
        .map(|m| m.uid())
    else {
        return;
    };
    let domain = format!("gui/{uid}");
    let launchctl = |args: &[&std::ffi::OsStr]| {
        Command::new("/bin/launchctl")
            .args(args)
            .output()
            .is_ok_and(|out| out.status.success())
    };
    let service = format!("{domain}/{LABEL}");
    let loaded = launchctl(&["print".as_ref(), service.as_ref()]);
    launchctl(&["bootout".as_ref(), service.as_ref()]);
    // bootout ends asynchronously, so the first tries can collide with it.
    for _ in 0..if loaded { 10 } else { 1 } {
        if launchctl(&["bootstrap".as_ref(), domain.as_ref(), file.as_ref()]) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

pub fn reconcile() -> io::Result<()> {
    let app = Path::new(APP);
    if std::env::current_exe()? != app.join(BIN) {
        return Ok(());
    }
    let home = std::env::home_dir().ok_or_else(crate::invalid)?;
    if !home.is_absolute() || home.metadata()?.uid() == 0 {
        return Ok(());
    }
    migrate(&home, app)?;
    refresh_menu();
    Ok(())
}

#[test]
fn redirects_only_recognized_user_installations() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let app = home.join("system/PortRipple.app");
    for file in [BIN, MENU] {
        let target = app.join(file);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, b"current").unwrap();
    }
    let cli = home.join(".local/bin/portripple");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    let other = home.join("Applications/PortRipple.app");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("custom"), b"unrelated").unwrap();
    fs::copy(std::env::current_exe().unwrap(), &cli).unwrap();
    assert!(
        Command::new("/usr/bin/codesign")
            .args(["-f", "-s", "-", "-i", "io.github.medking82.PortRipple.cli"])
            .arg(&cli)
            .status()
            .unwrap()
            .success()
    );
    for _ in 0..2 {
        migrate(home, &app).unwrap();
    }
    assert_eq!(fs::read_link(&cli).unwrap(), app.join(BIN));
    assert!(other.join("custom").exists());
    assert_eq!(fs::read_dir(cli.parent().unwrap()).unwrap().count(), 2);
}
