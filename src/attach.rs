//! Connects a USB/IP device through the client that the user installed:
//! usbip-win2 on Windows, the usbip tool on Linux.
use crate::{
    lang::Lang,
    model::Tunnel,
    pair::{Kind, Link},
    take, usbip,
};
use std::{
    io,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};
pub const MISSING: &str = "Install a USB/IP client first: usbip-win2 on Windows, usbip on Linux.";

/// Older versions do not know the low-latency mode, so there is no fallback.
pub fn program() -> Option<PathBuf> {
    let name = format!("usbip{}", std::env::consts::EXE_SUFFIX);
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut places: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if cfg!(windows) {
        let files = std::env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
        places.push(PathBuf::from(files).join("USBip"));
    } else {
        places.extend(["/usr/sbin".into(), "/sbin".into()]);
    }
    let mut files = places.into_iter().map(|p| p.join(&name));
    // `is_absolute` keeps a program in the current folder out.
    files.find(|f| f.is_absolute() && f.is_file())
}
fn run(args: &[&str], change: bool) -> io::Result<String> {
    let program = program().ok_or_else(|| io::Error::other(MISSING))?;
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let _ = change;
        let mut command = Command::new(program);
        command.creation_flags(0x08000000);
        command
    };
    #[cfg(unix)]
    let mut command = {
        // SAFETY: geteuid has no preconditions.
        if change && unsafe { libc::geteuid() } != 0 {
            let mut command = Command::new("pkexec");
            command.arg(program);
            command
        } else {
            Command::new(program)
        }
    };
    let out = command.args(args).output()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(text);
    }
    let error = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    let error = if error.is_empty() { text } else { error };
    Err(io::Error::other(crate::printable(error.trim())))
}
/// Attaches the device that the local end of a tunnel offers, and returns its
/// bus ID.
pub fn attach(port: u16) -> io::Result<String> {
    let start = Instant::now();
    let bus = loop {
        match usbip::offered(port) {
            Err(_) if start.elapsed() < Duration::from_secs(8) => {
                thread::sleep(Duration::from_millis(200));
            }
            done => break done?,
        }
    };
    let number = port.to_string();
    if cfg!(windows) {
        let to = ["-t", &number, "attach", "-r", "127.0.0.1", "-b", &bus];
        run(
            &[&to[..], &["--receive-mode", "low-latency", "--once"]].concat(),
            true,
        )?;
    } else {
        let to = ["--tcp-port", &number, "attach", "-r", "127.0.0.1", "-b"];
        run(&[&to[..], &[&bus]].concat(), true)?;
    }
    Ok(bus)
}
/// The hub port in the output of `usbip port` that belongs to this tunnel.
fn hub_port(text: &str, port: u16) -> Option<String> {
    let mark = format!("usbip://127.0.0.1:{port}/");
    let mut found = None;
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("Port ") {
            let digits = rest.split(':').next().unwrap_or_default().trim();
            found = digits.parse::<u16>().ok();
        }
        if line.contains(&mark) {
            return found.map(|n| n.to_string());
        }
    }
    None
}
/// Detaches it again. Windows would otherwise try to reconnect for hours. Other
/// USB/IP devices of the user stay as they are.
pub fn detach(port: u16, bus: &str) {
    if let Some(n) = run(&["port"], false).ok().and_then(|t| hub_port(&t, port)) {
        let _ = run(&["detach", "-p", &n], true);
    }
    if cfg!(windows) {
        let number = port.to_string();
        let to = ["-t", &number, "attach", "-r", "127.0.0.1", "-b", bus];
        let _ = run(&[&to[..], &["--stop"]].concat(), true);
    }
}
/// Everything between a paired share and its use on this computer. It waits, so
/// a window calls it on another thread.
pub fn open(link: &Link, language: Lang) -> io::Result<Tunnel> {
    if link.kind == Kind::Folder {
        return Err(io::Error::other(
            "Open shared folders in the desktop app or with \"portripple storage\".",
        ));
    }
    if link.kind == Kind::Usb && program().is_none() {
        return Err(io::Error::other(MISSING));
    }
    acquire(&link.alias, link.kind)?;
    let mut tunnel = Tunnel::start(&link.alias, &link.port.to_string(), link.kind, language)?;
    if link.kind == Kind::Usb {
        tunnel.attached = Some((link.port, attach(link.port)?));
    } else {
        // A wrong key, a used port or a missing permission ends it at once.
        thread::sleep(Duration::from_millis(700));
        if !tunnel.alive() {
            return Err(io::Error::other(tunnel.reason()));
        }
    }
    Ok(tunnel)
}
/// Takes the device from another computer if the share allows that.
fn acquire(host: &str, kind: Kind) -> io::Result<()> {
    if kind != Kind::Usb {
        return Ok(());
    }
    match take::take(&[host]) {
        // An older server shares the device but cannot move it.
        Err(e) if e.to_string().ends_with(take::OLD) => Ok(()),
        done => done,
    }
}
#[test]
fn finds_the_port_of_a_tunnel() {
    let linux = "Imported USB devices\n====================\nPort 00: <Port in Use> at Full Speed(12Mbps)\n       unknown vendor : unknown product (0627:0001)\n       3-1 -> usbip://127.0.0.1:13241/1-2\n           -> remote bus/dev 001/002\nPort 08: <Port in Use> at Low Speed(1.5Mbps)\n       x (1:2)\n       4-1 -> usbip://127.0.0.1:13240/1-3\n";
    assert_eq!(hub_port(linux, 13240).as_deref(), Some("8"));
    assert_eq!(hub_port(linux, 13241).as_deref(), Some("0"));
    assert_eq!(hub_port(linux, 1324), None);
}
