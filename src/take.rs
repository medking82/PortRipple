//! Moves a device that one computer uses to another one. The computer that
//! shares must allow this for each share. The old user reconnects by itself, so
//! the device stays reserved for the new one for a short time.
use crate::{lease, sessions};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    net::{IpAddr, Shutdown, TcpStream},
    path::{Path, PathBuf},
    process::Stdio,
    thread,
    time::{Duration, Instant, SystemTime},
};
/// Can this computer have the device now, or by taking it?
pub const ASK: [u8; 8] = *b"PRtake\0\0";
pub const TAKE: [u8; 8] = *b"PRtake\0\x01";
pub const YES: [u8; 8] = *b"PRtake\0\x02";
/// USB/IP for Windows reconnects after 30 and again after 45 seconds.
const RESERVED: u64 = 60;
pub const IN_USE: &str = "Another computer is using this device.";
pub const OLD: &str = "The computer that shares needs a newer PortRipple.";
pub const NOT_ALLOWED: &str = "Another computer is using this device, and this share does not allow switching. Allow it on the computer that shares.";

fn denied(text: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, text)
}
fn now() -> u64 {
    let since = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    since.map_or(0, |t| t.as_secs())
}
fn note(dir: &Path, device: &str) -> PathBuf {
    dir.join(format!("{device}.take"))
}
fn holder(dir: &Path, device: &str) -> PathBuf {
    dir.join(format!("{device}.user"))
}
/// Notes who has the device. Call this with the lock held.
pub fn sign(dir: &Path, device: &str) -> io::Result<()> {
    fs::write(holder(dir, device), sessions::peer())
}
/// Whether the device is held by an earlier connection of the same computer. The
/// SSH server can take minutes to notice that the network broke it.
pub fn own(dir: &Path, device: &str) -> bool {
    let me = sessions::peer();
    // Other computers can hide behind a tunnel that ends here.
    let real = me.parse::<IpAddr>().is_ok_and(|a| !a.is_loopback());
    real && fs::read_to_string(holder(dir, device)).is_ok_and(|h| h == me)
}
/// Asks the session that holds the device to end. Returns its lock.
pub fn request(dir: &Path, device: &str) -> io::Result<File> {
    let note = note(dir, device);
    let text = format!("{} {}\n", now() + RESERVED, sessions::peer());
    crate::pair::replace(&note, text.as_bytes())?;
    let start = Instant::now();
    loop {
        match lease(dir, device) {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            done => return done,
        }
        if start.elapsed() > Duration::from_secs(6) {
            let _ = fs::remove_file(note);
            return Err(io::Error::other("The other computer did not let go."));
        }
        thread::sleep(Duration::from_millis(50));
    }
}
/// Call this with the lock held. Fails while another computer has the device
/// reserved.
pub fn admit(dir: &Path, device: &str) -> io::Result<()> {
    let note = note(dir, device);
    let text = match fs::read_to_string(&note) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        text => text?,
    };
    let me = sessions::peer();
    if let Some((until, peer)) = text.trim_end().split_once(' ')
        && let Ok(until) = until.parse::<u64>()
        // A clock that was set back must not reserve the device for long.
        && (now()..=now() + RESERVED).contains(&until)
        && (peer != me || me == sessions::UNKNOWN)
    {
        return Err(denied("Another computer has just taken this device."));
    }
    fs::remove_file(note)
}
/// Ends the connection when another computer takes the device.
pub fn watch(dir: &Path, device: &str, connection: TcpStream) {
    let note = note(dir, device);
    thread::spawn(move || {
        while !note.exists() {
            thread::sleep(Duration::from_millis(100));
        }
        let _ = connection.shutdown(Shutdown::Both);
    });
}

fn send(host: &str, message: [u8; 8]) -> io::Result<()> {
    let mut child = crate::ssh(host)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // A refusal closes the pipe early. The message on stderr tells why.
    let _ = child.stdin.take().map(|mut i| i.write_all(&message));
    let mut answer = vec![];
    if let Some(out) = child.stdout.take() {
        out.take(9).read_to_end(&mut answer)?;
    }
    let out = child.wait_with_output()?;
    if out.status.success() && answer == YES {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    let mut lines = text.lines().filter(|l| !l.starts_with("PortRipple/"));
    Err(match lines.next() {
        // An older version answers with its help text.
        Some(line) if !line.starts_with("PortRipple: LAN") => io::Error::other(line.to_owned()),
        _ => io::Error::other(OLD),
    })
}
/// Takes every device or, if one is not free to take, none.
pub fn take(hosts: &[&str]) -> io::Result<()> {
    for message in [ASK, TAKE] {
        for host in hosts {
            send(host, message).map_err(|e| io::Error::other(format!("{host}: {e}")))?;
        }
    }
    Ok(())
}
