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
/// Can this computer go on with the device after its connection was lost? This
/// never takes it from another computer.
pub const REGAIN: [u8; 8] = *b"PRtake\0\x03";
pub const NO: [u8; 8] = *b"PRtake\0\x04";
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
/// Whether another computer has the device reserved.
pub fn reserved(dir: &Path, device: &str) -> io::Result<bool> {
    let text = match fs::read_to_string(note(dir, device)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        text => text?,
    };
    let me = sessions::peer();
    Ok(text
        .trim_end()
        .split_once(' ')
        .is_some_and(|(until, peer)| {
            // A clock that was set back must not reserve the device for long.
            let until = until.parse::<u64>();
            until.is_ok_and(|t| (now()..=now() + RESERVED).contains(&t))
                && (peer != me || me == sessions::UNKNOWN)
        }))
}
/// Call this with the lock held. Fails while another computer has the device
/// reserved.
pub fn admit(dir: &Path, device: &str) -> io::Result<()> {
    if reserved(dir, device)? {
        return Err(denied("Another computer has just taken this device."));
    }
    match fs::remove_file(note(dir, device)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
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

/// The answer to a message, or what the other side says instead.
fn ask(host: &str, message: [u8; 8]) -> io::Result<Result<Vec<u8>, String>> {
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
    if out.status.success() {
        return Ok(Ok(answer));
    }
    Ok(Err(String::from_utf8_lossy(&out.stderr).into_owned()))
}
fn send(host: &str, message: [u8; 8]) -> io::Result<()> {
    let text = match ask(host, message)? {
        Ok(answer) if answer == YES => return Ok(()),
        Ok(_) => String::new(),
        Err(text) => text,
    };
    let mut lines = text.lines().filter(|l| !l.starts_with("PortRipple/"));
    Err(match lines.next() {
        // An older version answers with its help text.
        Some(line) if !line.starts_with("PortRipple: LAN") => io::Error::other(line.to_owned()),
        _ => io::Error::other(OLD),
    })
}
pub enum Regain {
    Yes,
    /// The other computer cannot be reached, or the device is not plugged in.
    Later,
    /// Trying again would not help, or would disturb another computer.
    Never(String),
}
pub fn regain(host: &str) -> Regain {
    match ask(host, REGAIN) {
        Ok(answer) => judge(answer),
        Err(_) => Regain::Later,
    }
}
fn judge(answer: Result<Vec<u8>, String>) -> Regain {
    let text = match answer {
        Ok(a) if a == YES => return Regain::Yes,
        Ok(a) if a == NO => return Regain::Never(IN_USE.into()),
        // The connection broke before the answer was complete.
        Ok(_) => return Regain::Later,
        Err(text) => text,
    };
    // An older version answers with its help text, or that somebody has it.
    if text.contains("PortRipple: LAN") || text.contains(IN_USE) {
        return Regain::Never(OLD.into());
    }
    // The pairing is gone, or this is a different computer.
    let refused = ["Permission denied", "Host key verification failed"];
    match text.lines().find(|l| refused.iter().any(|r| l.contains(r))) {
        Some(line) => Regain::Never(line.trim().to_owned()),
        None => Regain::Later,
    }
}
#[test]
fn only_a_lost_connection_is_tried_again() {
    let never = |a| matches!(judge(a), Regain::Never(_));
    let later = |a| matches!(judge(a), Regain::Later);
    assert!(matches!(judge(Ok(YES.to_vec())), Regain::Yes));
    assert!(never(Ok(NO.to_vec())) && later(Ok(vec![])));
    for text in [
        "PortRipple/BUSY\nPortRipple: LAN device sharing\nMenu",
        IN_USE,
        "me@desk: Permission denied (publickey).",
        "Host key verification failed.",
    ] {
        assert!(never(Err(text.into())), "{text}");
    }
    for text in [
        "ssh: connect to host desk port 22: Connection timed out",
        "",
    ] {
        assert!(later(Err(text.into())), "{text}");
    }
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
