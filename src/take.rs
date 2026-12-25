//! Moves a device that one computer uses to another one. The computer that
//! shares must allow this for each share. The old user reconnects by itself, so
//! the device stays reserved for the new one for a short time.
use crate::{
    lease,
    messages::{self, Reason},
    sessions,
    shares::Device,
};
use std::{
    fs::{self, File},
    io,
    net::IpAddr,
    path::{Path, PathBuf},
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
/// In seconds since 1970.
pub fn now() -> u64 {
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
    real(&me) && fs::read_to_string(holder(dir, device)).is_ok_and(|h| h == me)
}
/// Whether the address stands for one computer. Others can hide behind a tunnel
/// that ends here.
pub fn real(peer: &str) -> bool {
    peer.parse::<IpAddr>().is_ok_and(|a| !a.is_loopback())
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
/// Ends the session when another computer takes the device.
pub fn watch(dir: &Path, device: &str, connection: Device) {
    let note = note(dir, device);
    thread::spawn(move || {
        while !note.exists() {
            thread::sleep(Duration::from_millis(100));
        }
        connection.close();
    });
}

/// The answer to a message, or why there is none.
fn ask(host: &str, message: [u8; 8]) -> io::Result<Result<Vec<u8>, Reason>> {
    let answer = messages::ask(&mut crate::ssh(host)?, &message, 9)?;
    Ok(answer.map_err(|(reason, _)| reason))
}
fn send(host: &str, message: [u8; 8]) -> io::Result<()> {
    match ask(host, message)? {
        Ok(answer) if answer == YES => Ok(()),
        Ok(_) => Err(Reason::said(OLD).into()),
        Err(reason) => Err(reason.into()),
    }
}
#[derive(Debug, PartialEq)]
pub enum Regain {
    Yes,
    /// The other computer cannot be reached, or does not give the device now.
    Later(Reason),
    /// Trying again would not help, or would disturb another computer.
    Never(Reason),
}
pub fn regain(host: &str) -> Regain {
    match ask(host, REGAIN) {
        Ok(answer) => judge(answer),
        Err(e) => Regain::Later(Reason::of(&e)),
    }
}
fn judge(answer: Result<Vec<u8>, Reason>) -> Regain {
    match answer {
        Ok(a) if a == YES => Regain::Yes,
        Ok(a) if a == NO => Regain::Never(Reason::said(IN_USE)),
        // The connection broke before the answer was complete.
        Ok(_) => Regain::Later(Reason::default()),
        // An older version answers with its help text, or that somebody has it.
        Err(reason) if reason.said && [OLD, IN_USE].contains(&&reason.text[..]) => {
            Regain::Never(Reason::said(OLD))
        }
        Err(reason) if reason.unpaired() => Regain::Never(reason),
        Err(reason) => Regain::Later(reason),
    }
}
#[test]
fn only_a_lost_connection_is_tried_again() {
    let ssh = |text: &str| Reason {
        said: false,
        text: text.into(),
    };
    assert_eq!(judge(Ok(YES.to_vec())), Regain::Yes);
    assert_eq!(judge(Ok(NO.to_vec())), Regain::Never(Reason::said(IN_USE)));
    assert_eq!(judge(Ok(vec![])), Regain::Later(ssh("")));
    for old in [OLD, IN_USE] {
        let answer = judge(Err(Reason::said(old)));
        assert_eq!(answer, Regain::Never(Reason::said(OLD)));
    }
    for text in [
        "me@desk: Permission denied (publickey).",
        "Host key verification failed.",
    ] {
        assert_eq!(judge(Err(ssh(text))), Regain::Never(ssh(text)));
    }
    for reason in [
        ssh("ssh: connect to host desk port 22: Connection timed out"),
        ssh(""),
        Reason::said(crate::shares::PAUSED),
        Reason::said("Permission denied (os error 13)"),
    ] {
        assert_eq!(judge(Err(reason.clone())), Regain::Later(reason));
    }
}
/// Takes every device or, if one is not free to take, none.
pub fn take(hosts: &[&str]) -> io::Result<()> {
    // The answer to TAKE is enough for a single one.
    let first = if hosts.len() > 1 { &[ASK][..] } else { &[] };
    for message in first.iter().copied().chain([TAKE]) {
        for host in hosts {
            send(host, message).map_err(|e| match hosts {
                // Only one can be meant.
                [_] => e,
                _ => io::Error::other(format!("{host}: {e}")),
            })?;
        }
    }
    Ok(())
}
