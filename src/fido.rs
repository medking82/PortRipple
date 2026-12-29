use crate::shares::Grant;
use hidapi::{HidApi, HidDevice};
use serde_cbor::Value as V;

use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    net::IpAddr,
    path::Path,
    time::{Duration, Instant},
};
type Packet = [u8; 64];
fn field(v: &V, k: V) -> Option<&V> {
    if let V::Map(m) = v { m.get(&k) } else { None }
}
#[path = "scope.rs"]
mod scope;
use std::sync::mpsc::{self, Receiver, TryRecvError};
fn incoming(mut input: impl Read + Send + 'static) -> Receiver<Packet> {
    let (tx, rx) = mpsc::sync_channel(4);
    std::thread::spawn(move || {
        loop {
            let mut b = [0; 64];
            if input.read_exact(&mut b).is_err() || tx.send(b).is_err() {
                break;
            }
        }
    });
    rx
}
/// Passes the packets on while the share exists. The end looks like the end of
/// the client, which also ends a request that waits for a touch.
fn granted(input: Receiver<Packet>, mut grant: Grant) -> Receiver<Packet> {
    let (tx, rx) = mpsc::sync_channel(4);
    std::thread::spawn(move || {
        let (mut looked, mut full) = (Instant::now(), None);
        loop {
            // Also while the key is busy and nobody takes the packets.
            if looked.elapsed() >= Grant::BEAT {
                looked = Instant::now();
                if !grant.stands() {
                    drop(tx);
                    return crate::sessions::leave();
                }
            }
            let packet = match full.take() {
                Some(packet) => {
                    std::thread::sleep(Duration::from_millis(5));
                    packet
                }
                None => match input.recv_timeout(Grant::BEAT) {
                    Ok(packet) => packet,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                },
            };
            match tx.try_send(packet) {
                Ok(()) => {}
                Err(mpsc::TrySendError::Full(packet)) => full = Some(packet),
                Err(mpsc::TrySendError::Disconnected(_)) => return,
            }
        }
    });
    rx
}
#[test]
fn packets_end_with_the_share() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("share-key.conf");
    std::fs::write(&file, "fido 1050 0407\n").unwrap();
    let grant = Grant::new(dir.path(), "key", "fido 1050 0407").unwrap();
    let (tx, input) = mpsc::channel();
    let out = granted(input, grant);
    let second = Duration::from_secs(1);
    tx.send([1; 64]).unwrap();
    assert_eq!(out.recv_timeout(second), Ok([1; 64]));
    std::thread::sleep(second);
    tx.send([2; 64]).unwrap();
    assert_eq!(out.recv_timeout(second), Ok([2; 64]));
    // The client goes on sending, and the key is busy with a request.
    (0..20).for_each(|_| tx.send([3; 64]).unwrap());
    std::fs::remove_file(file).unwrap();
    std::thread::sleep(second * 2);
    assert!((0..20).any(|_| out.try_recv() == Err(TryRecvError::Disconnected)));
}
fn cancel(cid: [u8; 4]) -> [u8; 65] {
    let mut w = [0; 65];
    w[1..5].copy_from_slice(&cid);
    w[5] = 0x91;
    w
}
fn invalid() -> io::Error {
    io::Error::other("invalid FIDO frame")
}
/// A wrong PIN stops all sessions, because too many of them block a key until it
/// is reset. Only the owner of this computer ends the pause.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Pause {
    /// The computer that sent the PIN.
    pub from: Option<IpAddr>,
    /// In seconds since 1970.
    pub since: Option<u64>,
}
impl Pause {
    /// The keys are paused while this file exists. Versions up to 0.4.7 look for
    /// it too, but they write only the first line.
    pub const FILE: &str = "pin-paused";
    fn start(dir: &Path) -> io::Result<()> {
        let (from, since) = (crate::sessions::peer(), crate::take::now());
        let text = format!("PIN verification failed\n{from} {since}\n");
        fs::write(dir.join(Self::FILE), text)
    }
    pub fn read(dir: &Path) -> Option<Self> {
        let text = match fs::read_to_string(dir.join(Self::FILE)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
            text => text.unwrap_or_default(),
        };
        let line = text.lines().nth(1).unwrap_or_default();
        let (from, since) = line.split_once(' ').unwrap_or_default();
        Some(Self {
            from: from.parse().ok(),
            since: since.parse().ok(),
        })
    }
    /// The state of a paused key in the language of the user.
    pub fn words(&self, l: usize) -> String {
        let text = crate::lang::PIN_PAUSED[l];
        self.from
            .map_or(text.into(), |from| format!("{text}    {from}"))
    }
    /// The user at this computer has checked the PIN.
    pub fn end(dir: &Path) -> io::Result<()> {
        match fs::remove_file(dir.join(Self::FILE)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            done => done,
        }
    }
    fn check(dir: &Path) -> io::Result<()> {
        match Self::read(dir) {
            Some(_) => Err(io::Error::other(crate::shares::PAUSED_KEY)),
            None => Ok(()),
        }
    }
}
/// What a session needs of a key. Tests use a stand-in.
trait Key {
    fn write(&self, report: &[u8]) -> io::Result<usize>;
    fn read_timeout(&self, report: &mut [u8], ms: i32) -> io::Result<usize>;
}
impl Key for HidDevice {
    fn write(&self, report: &[u8]) -> io::Result<usize> {
        HidDevice::write(self, report).map_err(io::Error::other)
    }
    fn read_timeout(&self, report: &mut [u8], ms: i32) -> io::Result<usize> {
        HidDevice::read_timeout(self, report, ms).map_err(io::Error::other)
    }
}
/// Fails when the key is paused or was pulled out. The client can then connect
/// again before somebody signs in.
fn look(k: &impl Key, dir: &Path) -> io::Result<()> {
    Pause::check(dir)?;
    // Without a request, the reports belong to other programs.
    let unplugged = |_| io::Error::other(crate::shares::UNPLUGGED_KEY);
    while k.read_timeout(&mut [0; 64], 0).map_err(unplugged)? > 0 {}
    Ok(())
}
fn run(mut s: impl Write, rx: Receiver<Packet>, k: impl Key, dir: &Path) -> io::Result<()> {
    let mut channels = HashSet::new();
    let mut following: Option<([u8; 4], Instant, i128)> = None;
    // Cache only complete capability reports, never assertions or PIN exchanges.
    let mut info: Option<(Instant, Vec<Packet>)> = None;
    // Keep getNextAssertion on the same physical transaction. Idle clients
    // otherwise own no lock, even while the SSH session stays connected.
    let mut held = None;
    let mut pending = None;
    loop {
        let first = if let Some(frame) = pending.take() {
            frame
        } else {
            let wait = if held.is_some() { 30 } else { 1 };
            match rx.recv_timeout(Duration::from_secs(wait)) {
                Ok(frame) => frame,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if held.take().is_none() {
                        look(&k, dir)?;
                    }
                    following = None;
                    continue;
                }
            }
        };
        let cid: [u8; 4] = first[..4].try_into().unwrap();
        let cmd = first[4];
        let len = u16::from_be_bytes([first[5], first[6]]) as usize;
        if len > 7609 || !(channels.contains(&cid) || cmd == 0x86 && cid == [255; 4]) {
            return Err(invalid());
        }
        let mut packets = vec![first];
        let mut body = first[7..].to_vec();
        while body.len() < len {
            let frame = rx
                .recv_timeout(Duration::from_secs(3))
                .map_err(|_| invalid())?;
            if frame[..4] != cid || frame[4] as usize != packets.len() - 1 {
                return Err(invalid());
            }
            body.extend_from_slice(&frame[5..]);
            packets.push(frame);
        }
        body.truncate(len);
        let lease = match held.take() {
            Some(lock) => Ok(lock),
            None => super::lease(dir, "fido"),
        };
        // The session that had the key before can have sent a wrong PIN.
        Pause::check(dir)?;
        let guard = match lease {
            Ok(lock) => lock,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if cmd != 0x91 {
                    let mut busy = [0; 64];
                    busy[..4].copy_from_slice(&cid);
                    busy[4..8].copy_from_slice(&[0xbf, 0, 1, 6]);
                    s.write_all(&busy)?;
                    s.flush()?;
                }
                continue;
            }
            Err(e) => return Err(e),
        };
        let remaining = following
            .take()
            .filter(|(id, t, _)| *id == cid && t.elapsed() < Duration::from_secs(30))
            .map_or(0, |v| v.2);
        if !scope::allowed(cmd, &body, remaining > 0) {
            let mut reply = [0u8; 64];
            reply[..4].copy_from_slice(&cid);
            reply[4..8].copy_from_slice(&[0xbf, 0, 1, 1]);
            s.write_all(&reply)?;
            s.flush()?;
            continue;
        }
        let discovery = cmd == 0x90 && body == [4];
        if discovery {
            if let Some((_, frames)) = info
                .as_ref()
                .filter(|(t, _)| t.elapsed() < Duration::from_secs(3))
            {
                for mut frame in frames.iter().copied() {
                    frame[..4].copy_from_slice(&cid);
                    s.write_all(&frame)?;
                    s.flush()?;
                }
                continue;
            }
        } else if cmd != 0x86 {
            info = None
        }
        let mut capture = Vec::<Packet>::new();
        let assertion = cmd == 0x90 && body.first() == Some(&2);
        let mut answer = Vec::new();
        let mut seq = 0;
        let mut answer_len = 0;
        let mut retries = 0;
        for frame in packets {
            let mut w = [0; 65];
            w[1..].copy_from_slice(&frame);
            k.write(&w)?;
        }
        if cmd == 0x91 {
            continue;
        }
        let start = Instant::now();
        let mut gone = None;
        let mut left = 0usize;

        loop {
            let disconnected = if pending.is_none() {
                match rx.try_recv() {
                    Ok(frame) if frame[..4] == cid && frame[4..7] == [0x91, 0, 0] => {
                        if cmd == 0x90 {
                            k.write(&cancel(cid))?;
                        }
                        false
                    }
                    Ok(frame) => {
                        pending = Some(frame);
                        false
                    }
                    Err(TryRecvError::Disconnected) => true,
                    Err(TryRecvError::Empty) => false,
                }
            } else {
                false
            };
            if disconnected && asks_for_pin(&body) {
                // The key has counted this PIN, so its answer still matters.
                let since = *gone.get_or_insert_with(Instant::now);
                if since.elapsed() > Duration::from_secs(5) {
                    Pause::start(dir)?;
                    return Err(io::Error::other(crate::shares::PAUSED_KEY));
                }
            } else if disconnected || start.elapsed() > Duration::from_secs(120) {
                if cmd == 0x90 {
                    let _ = k.write(&cancel(cid));
                }
                return Err(io::Error::other("HID disconnected or timed out"));
            }
            let mut r = [0; 64];
            if k.read_timeout(&mut r, 100)? != 64 || r[..4] != cid {
                continue;
            }
            // CTAPHID_ERR_CHANNEL_BUSY: only replay a single read-only request.
            if discovery && left == 0 && r[4..8] == [0xbf, 0, 1, 6] && retries < 4 {
                retries += 1;
                std::thread::sleep(Duration::from_millis(6 * retries));
                let mut w = [0; 65];
                w[1..].copy_from_slice(&first);
                k.write(&w)?;
                continue;
            }
            if r[4] == 0xbb {
                let sent = s.write_all(&r).and_then(|()| s.flush());
                if sent.is_err() && !asks_for_pin(&body) {
                    return sent;
                }
                continue;
            }
            if r[4] & 128 != 0 {
                if r[4] != cmd && r[4] != 0xbf {
                    continue;
                }
                if cmd == 0x86 && r[4] == cmd {
                    if r[7..15] != body {
                        continue;
                    }
                    if channels.len() >= 4096 {
                        return Err(invalid());
                    }
                    channels.insert(<[u8; 4]>::try_from(&r[15..19]).unwrap());
                }
                if left != 0 || u16::from_be_bytes([r[5], r[6]]) > 7609 {
                    return Err(invalid());
                }
                if r[4] == 0x90 && r[7] == 0 {
                    if assertion {
                        answer_len = u16::from_be_bytes([r[5], r[6]]) as usize;
                        answer.extend_from_slice(&r[7..]);
                    }
                    if body == [8] && remaining > 1 {
                        following = Some((cid, Instant::now(), remaining - 1));
                    }
                }
                if r[4] == 0x90 {
                    let status = r[7];
                    if pause_on_error(&body, status) {
                        Pause::start(dir)?;
                    }
                }
                left = (u16::from_be_bytes([r[5], r[6]]) as usize).saturating_sub(57)
            } else if left > 0 {
                if r[4] != seq {
                    return Err(invalid());
                }
                seq += 1;
                if !answer.is_empty() {
                    answer.extend_from_slice(&r[5..]);
                }
                left = left.saturating_sub(59)
            } else {
                continue;
            }
            if discovery {
                if r[4] == 0x90 && r[7] == 0 {
                    capture.clear();
                    capture.push(r)
                } else if !capture.is_empty() && r[4] as usize == capture.len() - 1 {
                    capture.push(r)
                } else {
                    capture.clear()
                }
            }
            s.write_all(&r)?;
            s.flush()?;
            if left == 0 {
                if let Some(n) = additional(&answer, answer_len) {
                    following = Some((cid, Instant::now(), n))
                }
                if following.is_some() {
                    held = Some(guard);
                }
                if valid_info(&mut capture) {
                    info = Some((Instant::now(), capture));
                }
                break;
            }
        }
    }
    Ok(())
}
/// Requests that reached the key, and reports that it sends.
#[cfg(test)]
impl Key for (mpsc::Sender<Packet>, Receiver<Packet>) {
    fn write(&self, report: &[u8]) -> io::Result<usize> {
        let packet = report[1..].try_into().unwrap();
        self.0.send(packet).map_err(io::Error::other)?;
        Ok(report.len())
    }
    fn read_timeout(&self, report: &mut [u8], ms: i32) -> io::Result<usize> {
        match self.1.recv_timeout(Duration::from_millis(ms as u64)) {
            Ok(packet) => report.copy_from_slice(&packet),
            Err(mpsc::RecvTimeoutError::Timeout) => return Ok(0),
            Err(e) => return Err(io::Error::other(e)),
        }
        Ok(report.len())
    }
}
/// A session with a stand-in for the key.
#[cfg(test)]
struct Desk {
    dir: tempfile::TempDir,
    client: mpsc::Sender<Packet>,
    answers: Receiver<Packet>,
    requests: Receiver<Packet>,
    /// The key is pulled out when this is dropped.
    reports: mpsc::SyncSender<Packet>,
    end: Receiver<io::Result<()>>,
}
#[cfg(test)]
impl Desk {
    /// The key keeps up to `queue` reports until the session reads them.
    fn new(queue: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let (client, input) = mpsc::channel();
        let (answers, output) = io::pipe().unwrap();
        let (asked, requests) = mpsc::channel();
        let (reports, reported) = mpsc::sync_channel(queue);
        let (ended, end) = mpsc::channel();
        let folder = dir.path().to_owned();
        std::thread::spawn(move || ended.send(run(output, input, (asked, reported), &folder)));
        Self {
            dir,
            client,
            answers: incoming(answers),
            requests,
            reports,
            end,
        }
    }
    /// Opens the channel 1 2 3 4.
    fn open(&self) {
        let mut init = [0; 64];
        init[..7].copy_from_slice(&[255, 255, 255, 255, 0x86, 0, 8]);
        self.client.send(init).unwrap();
        assert_eq!(self.requests.recv(), Ok(init));
        init[6] = 17;
        init[15..19].copy_from_slice(&[1, 2, 3, 4]);
        self.reports.send(init).unwrap();
        assert_eq!(self.answers.recv(), Ok(init));
    }
}
/// Why the session ended.
#[cfg(test)]
fn ended(end: &Receiver<io::Result<()>>) -> String {
    let end = end.recv_timeout(Duration::from_secs(10));
    end.expect("the session goes on").unwrap_err().to_string()
}
/// A CBOR message on the channel 1 2 3 4.
#[cfg(test)]
fn message(body: &[u8]) -> Packet {
    let mut packet = [0; 64];
    packet[..7].copy_from_slice(&[1, 2, 3, 4, 0x90, 0, body.len() as u8]);
    packet[7..7 + body.len()].copy_from_slice(body);
    packet
}
#[test]
fn a_key_that_was_pulled_out_ends_the_session() {
    let desk = Desk::new(31);
    // Another session uses the key. Its reports come before the end.
    let _lease = super::lease(desk.dir.path(), "fido").unwrap();
    (0..31).for_each(|_| desk.reports.send([7; 64]).unwrap());
    drop(desk.reports);
    assert_eq!(ended(&desk.end), crate::shares::UNPLUGGED_KEY);
    assert!(desk.requests.recv().is_err() && desk.answers.recv().is_err());
}
#[test]
fn a_wrong_pin_pauses_the_key() {
    let desk = Desk::new(1);
    desk.open();
    let pin = message(&[6, 0xa3, 2, 9, 9, 1, 10, 0x61, b'a']);
    desk.client.send(pin).unwrap();
    assert_eq!(desk.requests.recv(), Ok(pin));
    desk.reports.send(message(&[0x31])).unwrap();
    assert_eq!(desk.answers.recv(), Ok(message(&[0x31])));
    assert_eq!(ended(&desk.end), crate::shares::PAUSED_KEY);
    // Nothing may ask the key a second time.
    assert!(desk.requests.recv().is_err());
    let text = std::fs::read_to_string(desk.dir.path().join("pin-paused")).unwrap();
    let from = format!("PIN verification failed\n{} ", crate::sessions::peer());
    assert!(text.starts_with(&from), "{text}");
}
#[test]
fn a_wrong_pin_counts_when_its_sender_hangs_up() {
    let desk = Desk::new(1);
    desk.open();
    let pin = message(&[6, 0xa4, 1, 2, 2, 9, 9, 1, 10, 0x61, b'a']);
    desk.client.send(pin).unwrap();
    drop(desk.client);
    assert_eq!(desk.requests.recv(), Ok(pin));
    std::thread::sleep(Duration::from_millis(300));
    desk.reports.send(message(&[0x31])).unwrap();
    let _ = desk.end.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(desk.dir.path().join("pin-paused").exists());
}
#[test]
fn a_paused_key_gets_no_request() {
    let desk = Desk::new(1);
    desk.open();
    // Another client sent a wrong PIN.
    std::fs::write(desk.dir.path().join("pin-paused"), "").unwrap();
    desk.client.send(message(&[4])).unwrap();
    assert_eq!(ended(&desk.end), crate::shares::PAUSED_KEY);
    assert!(desk.requests.recv().is_err() && desk.answers.recv().is_err());
}
pub fn serve(vid: u16, pid: u16, dir: &Path, grant: Grant) -> io::Result<()> {
    super::state_dir(dir)?;
    Pause::check(dir)?;
    let device = open(vid, pid)?;
    if std::env::var_os("SSH_CONNECTION").is_some() {
        crate::eprint!("PortRipple/FIDO {vid:04X}:{pid:04X}");
    }
    run(
        io::stdout(),
        granted(incoming(io::stdin()), grant),
        device,
        dir,
    )
}
pub fn check(vid: u16, pid: u16) -> io::Result<()> {
    open(vid, pid).map(drop)
}
fn open(vid: u16, pid: u16) -> io::Result<HidDevice> {
    // The virtual keys of PortRipple: that of Linux, and of Windows.
    if matches!((vid, pid), (0xf00d, 1) | (0x1209, 1)) {
        return Err(io::Error::other("cannot re-export the virtual FIDO device"));
    }
    let api = HidApi::new().map_err(io::Error::other)?;
    let mut keys = api.device_list().filter(|i| {
        i.vendor_id() == vid && i.product_id() == pid && i.usage_page() == 0xf1d0 && i.usage() == 1
    });
    let key = keys
        .next()
        .ok_or_else(|| io::Error::other(crate::shares::UNPLUGGED_KEY))?;
    if keys.next().is_some() {
        return Err(io::Error::other("ambiguous FIDO device"));
    }
    key.open_device(&api).map_err(io::Error::other)
}
fn valid_info(frames: &mut [Packet]) -> bool {
    let Some(first) = frames.first() else {
        return false;
    };
    let len = u16::from_be_bytes([first[5], first[6]]) as usize;
    if !(2..=2048).contains(&len) || frames.len() != 1 + (len.saturating_sub(57)).div_ceil(59) {
        return false;
    }
    let mut bytes = first[7..].to_vec();
    for frame in &frames[1..] {
        bytes.extend_from_slice(&frame[5..]);
    }
    let Ok(v) = serde_cbor::from_slice::<V>(&bytes[1..len]) else {
        return false;
    };
    if !matches!(field(&v,V::Integer(1)),Some(V::Array(a)) if a.iter().any(|x|matches!(x,V::Text(version) if version.starts_with("FIDO_2_"))))
    {
        return false;
    }
    let padding = bytes.len() - len;
    frames.last_mut().unwrap()[64 - padding..].fill(0);
    true
}
#[test]
fn capability_report() {
    let mut p = [255u8; 64];
    p[4..8].copy_from_slice(&[0x90, 0, 13, 0]);
    p[8..12].copy_from_slice(&[0xa1, 1, 0x81, 0x68]);
    p[12..20].copy_from_slice(b"FIDO_2_1");
    assert!(valid_info(std::slice::from_mut(&mut p)));
    assert_eq!(p[20..], [0; 44]);
    p[6] = 60;
    assert!(!valid_info(&mut [p]));
}

fn additional(data: &[u8], len: usize) -> Option<i128> {
    let v: V = serde_cbor::from_slice(data.get(1..len)?).ok()?;
    match field(&v, V::Integer(5)) {
        Some(V::Integer(n @ 2..=255)) => Some(n - 1),
        _ => None,
    }
}
#[test]
fn multiple_accounts() {
    assert_eq!(additional(&[0, 0xa1, 5, 3, 0], 4), Some(2));
    assert_eq!(additional(&[0, 0xa1, 5, 1], 4), None);
    assert_eq!(additional(&[], 1), None);
}

/// Whether the key may check a PIN for this request. The other requests of this
/// kind have a known form.
fn asks_for_pin(body: &[u8]) -> bool {
    match body {
        [6, _, 1, _, 2, sub, ..] | [6, _, 2, sub, ..] => !matches!(*sub, 1 | 2 | 6 | 7),
        [6, ..] => true,
        _ => false,
    }
}
fn pause_on_error(body: &[u8], status: u8) -> bool {
    matches!(status, 0x32 | 0x34) || (matches!(status, 0x31 | 0x33) && body.first() == Some(&6))
}
#[test]
fn selection_is_not_a_bad_pin() {
    assert!(!pause_on_error(&[1], 0x31));
    assert!(!pause_on_error(&[2], 0x31));
    assert!(pause_on_error(&[6], 0x31));
    assert!(pause_on_error(&[6], 0x34));
}
#[test]
fn cancel_only_current_channel() {
    assert_eq!(&cancel([2, 3, 4, 5])[..8], &[0, 2, 3, 4, 5, 0x91, 0, 0]);
}

pub fn devices() -> io::Result<()> {
    let api = HidApi::new().map_err(io::Error::other)?;
    for i in api
        .device_list()
        .filter(|i| i.usage_page() == 0xf1d0 && i.usage() == 1)
    {
        crate::print!("FIDO {:04x} {:04x}", i.vendor_id(), i.product_id());
    }
    Ok(())
}
