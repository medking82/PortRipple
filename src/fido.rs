use hidapi::{HidApi, HidDevice};
use serde_cbor::Value as V;

use std::{
    collections::HashSet,
    io::{self, Read, Write},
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
fn cancel(cid: [u8; 4]) -> [u8; 65] {
    let mut w = [0; 65];
    w[1..5].copy_from_slice(&cid);
    w[5] = 0x91;
    w
}
fn invalid() -> io::Error {
    io::Error::other("invalid FIDO frame")
}
fn run(
    mut s: impl Write,
    rx: Receiver<Packet>,
    k: HidDevice,
    pause: &std::path::Path,
) -> io::Result<()> {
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
        } else if held.is_some() {
            match rx.recv_timeout(Duration::from_secs(30)) {
                Ok(frame) => frame,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    held = None;
                    following = None;
                    continue;
                }
            }
        } else if let Ok(frame) = rx.recv() {
            frame
        } else {
            break;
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
        let guard = match held.take() {
            Some(lock) => lock,
            None => match super::lease(pause.parent().unwrap(), "fido") {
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
            },
        };
        let paused = pause.try_exists()?;
        let remaining = following
            .take()
            .filter(|(id, t, _)| *id == cid && t.elapsed() < Duration::from_secs(30))
            .map_or(0, |v| v.2);
        if !scope::allowed(paused, cmd, &body, remaining > 0) {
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
            k.write(&w).map_err(io::Error::other)?;
        }
        if cmd == 0x91 {
            continue;
        }
        let start = Instant::now();
        let mut left = 0usize;

        loop {
            let disconnected = if pending.is_none() {
                match rx.try_recv() {
                    Ok(frame) if frame[..4] == cid && frame[4..7] == [0x91, 0, 0] => {
                        if cmd == 0x90 {
                            k.write(&cancel(cid)).map_err(io::Error::other)?;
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
            if disconnected || start.elapsed() > Duration::from_secs(120) {
                if cmd == 0x90 {
                    let _ = k.write(&cancel(cid));
                }
                return Err(io::Error::other("HID disconnected or timed out"));
            }
            let mut r = [0; 64];
            if k.read_timeout(&mut r, 100).map_err(io::Error::other)? != 64 || r[..4] != cid {
                continue;
            }
            // CTAPHID_ERR_CHANNEL_BUSY: only replay a single read-only request.
            if discovery && left == 0 && r[4..8] == [0xbf, 0, 1, 6] && retries < 4 {
                retries += 1;
                std::thread::sleep(Duration::from_millis(6 * retries));
                let mut w = [0; 65];
                w[1..].copy_from_slice(&first);
                k.write(&w).map_err(io::Error::other)?;
                continue;
            }
            if r[4] == 0xbb {
                s.write_all(&r)?;
                s.flush()?;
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
                        std::fs::write(pause, "PIN verification failed")?;
                        crate::eprint!("Paused after authenticator PIN error");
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
pub fn serve(vid: u16, pid: u16, dir: &std::path::Path) -> io::Result<()> {
    super::state_dir(dir)?;
    let device = open(vid, pid)?;
    if std::env::var_os("SSH_CONNECTION").is_some() {
        crate::eprint!("PortRipple/FIDO {vid:04X}:{pid:04X}");
    }
    run(
        io::stdout(),
        incoming(io::stdin()),
        device,
        &dir.join("pin-paused"),
    )
}
pub fn check(vid: u16, pid: u16) -> io::Result<()> {
    open(vid, pid).map(drop)
}
fn open(vid: u16, pid: u16) -> io::Result<HidDevice> {
    if (vid, pid) == (0xf00d, 1) {
        return Err(io::Error::other("cannot re-export the virtual FIDO device"));
    }
    let api = HidApi::new().map_err(io::Error::other)?;
    let mut keys = api.device_list().filter(|i| {
        i.vendor_id() == vid && i.product_id() == pid && i.usage_page() == 0xf1d0 && i.usage() == 1
    });
    let key = keys
        .next()
        .ok_or_else(|| io::Error::other("no matching FIDO device"))?;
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
