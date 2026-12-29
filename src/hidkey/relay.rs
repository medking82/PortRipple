//! Passes the reports of the virtual security key on to the computer that has
//! the real one, and connects again when that session ends.
//!
//! A new session knows no channel: the other computer ends it for a request on a
//! channel that it did not give out. So only `CTAPHID_INIT` starts a session, and
//! a request on any other channel is refused here.

use std::{
    io::{self, Read, Write},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use super::{CANCEL, CBOR, CLIENT_PIN, ERROR, Frame, INIT, frames};

const INVALID_CHANNEL: u8 = 0x0b;
const OTHER_ERROR: u8 = 0x7f;
const KEEPALIVE: u8 = 0xbb;
const BROADCAST: [u8; 4] = [0xff; 4];
/// After a session that never answered, such as a paused or unplugged key, this
/// long passes before the next try. Windows repeats requests without a pause.
const REST: Duration = Duration::from_secs(2);

/// The ends of a new session: what the key gets, and what it says.
pub type Link = (Box<dyn Write + Send>, Box<dyn Read + Send>);
/// Takes a report for Windows.
pub type Sink = Arc<dyn Fn(&Frame) + Send + Sync>;

struct Session {
    number: u64,
    to: Box<dyn Write + Send>,
    channels: Vec<[u8; 4]>,
    /// The channel of a request without an answer yet.
    waiting: Option<[u8; 4]>,
    answered: bool,
    /// A PIN request that is still arriving: its channel, length and bytes.
    pin: Option<([u8; 4], usize, Vec<u8>)>,
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    sessions: u64,
    failed: Option<Instant>,
}

pub struct Relay<C> {
    connect: C,
    sink: Sink,
    state: Arc<Mutex<State>>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn refuse(sink: &Sink, channel: [u8; 4], code: u8) {
    for frame in frames(channel, ERROR, &[code]) {
        sink(&frame);
    }
}

/// What a report starts, without its contents: they can hold a PIN.
pub(super) fn name(frame: &Frame) -> String {
    match frame[4] {
        INIT => "INIT".into(),
        CBOR => format!("CBOR {:#04x}", frame[7]),
        ERROR => format!("ERROR {:#04x}", frame[7]),
        command => format!("command {command:#04x}"),
    }
}

/// What kind of PIN request a whole one is, to see which the other computer
/// refuses. Only numbers that say what is asked for, never the PIN or keys.
pub(super) fn pin_request(
    part: &mut Option<([u8; 4], usize, Vec<u8>)>,
    frame: &Frame,
) -> Option<String> {
    let channel: [u8; 4] = frame[..4].try_into().unwrap();
    if frame[4] == CBOR && frame[7] == CLIENT_PIN {
        let length = usize::from(u16::from_be_bytes([frame[5], frame[6]]));
        *part = Some((channel, length, frame[7..7 + length.min(57)].to_vec()));
    } else if frame[4] & 0x80 == 0
        && let Some((_, length, data)) = part.as_mut().filter(|p| p.0 == channel)
    {
        let wanted = (*length - data.len()).min(59);
        data.extend_from_slice(&frame[5..5 + wanted]);
    }
    let (_, _, data) = part.take_if(|p| p.2.len() == p.1)?;
    let body = data.get(1..)?;
    let Ok(value) = serde_cbor::from_slice::<serde_cbor::Value>(body) else {
        return Some("PIN request that cannot be read".into());
    };
    let canonical = serde_cbor::to_vec(&value).is_ok_and(|bytes| bytes == body);
    let serde_cbor::Value::Map(map) = value else {
        return Some("PIN request that is no map".into());
    };
    let number = |key| match map.get(&serde_cbor::Value::Integer(key)) {
        Some(serde_cbor::Value::Integer(n)) => n.to_string(),
        _ => "none".into(),
    };
    let fields: Vec<_> = map
        .keys()
        .filter_map(|key| match key {
            serde_cbor::Value::Integer(n) => Some(*n),
            _ => None,
        })
        .collect();
    Some(format!(
        "PIN request {} with permissions {}, fields {fields:?}, canonical {canonical}",
        number(2),
        number(9)
    ))
}

impl<C: FnMut() -> io::Result<Link>> Relay<C> {
    pub fn new(connect: C, sink: Sink) -> Self {
        Self {
            connect,
            sink,
            state: Arc::default(),
        }
    }

    /// Ends the session, for a driver that is gone.
    pub fn reset(&mut self) {
        lock(&self.state).session = None;
    }

    /// One report from Windows.
    pub fn forward(&mut self, frame: &Frame) {
        let channel: [u8; 4] = frame[..4].try_into().unwrap();
        let (first, command) = (frame[4] & 0x80 != 0, frame[4]);
        let mut state = lock(&self.state);
        if state.session.is_none() {
            if !(channel == BROADCAST && command == INIT) {
                if first && command != CANCEL {
                    drop(state);
                    refuse(&self.sink, channel, INVALID_CHANNEL);
                }
                return;
            }
            if state.failed.is_some_and(|at| at.elapsed() < REST) {
                drop(state);
                return refuse(&self.sink, channel, OTHER_ERROR);
            }
            match (self.connect)() {
                Ok((to, from)) => {
                    state.sessions += 1;
                    let number = state.sessions;
                    state.session = Some(Session {
                        number,
                        to,
                        channels: Vec::new(),
                        waiting: None,
                        answered: false,
                        pin: None,
                    });
                    let (shared, sink) = (self.state.clone(), self.sink.clone());
                    std::thread::spawn(move || listen(number, from, &shared, &sink));
                }
                Err(error) => {
                    state.failed = Some(Instant::now());
                    drop(state);
                    crate::eprint!("{error}");
                    return refuse(&self.sink, channel, OTHER_ERROR);
                }
            }
        }
        let Some(session) = state.session.as_mut() else {
            return;
        };
        if channel != BROADCAST && !session.channels.contains(&channel) {
            if first && command != CANCEL {
                drop(state);
                refuse(&self.sink, channel, INVALID_CHANNEL);
            }
            return;
        }
        if let Some(line) = pin_request(&mut session.pin, frame) {
            crate::print!("Windows: {line}");
        }
        if first && command != CANCEL {
            crate::print!("Windows: {}", name(frame));
            session.waiting = Some(channel);
        }
        if session
            .to
            .write_all(frame)
            .and_then(|()| session.to.flush())
            .is_err()
        {
            state.session = None;
            state.failed = Some(Instant::now());
            drop(state);
            refuse(&self.sink, channel, OTHER_ERROR);
        }
    }
}

/// Hands the answers of one session to Windows until it ends.
fn listen(number: u64, mut from: Box<dyn Read + Send>, state: &Mutex<State>, sink: &Sink) {
    let mut frame = [0; 64];
    while from.read_exact(&mut frame).is_ok() {
        let mut shared = lock(state);
        let Some(session) = shared.session.as_mut().filter(|s| s.number == number) else {
            return;
        };
        session.answered = true;
        let channel: [u8; 4] = frame[..4].try_into().unwrap();
        if frame[4] == INIT && channel == BROADCAST {
            session.channels.push(frame[15..19].try_into().unwrap());
        }
        if frame[4] & 0x80 != 0 && frame[4] != KEEPALIVE {
            crate::print!("key: {}", name(&frame));
            session.waiting = session.waiting.filter(|waiting| *waiting != channel);
        }
        drop(shared);
        sink(&frame);
    }
    let mut shared = lock(state);
    if shared.session.as_ref().is_none_or(|s| s.number != number) {
        return;
    }
    let Some(session) = shared.session.take() else {
        return;
    };
    if !session.answered {
        shared.failed = Some(Instant::now());
    }
    drop(shared);
    crate::print!("The session with the key ended.");
    if let Some(channel) = session.waiting {
        refuse(sink, channel, OTHER_ERROR);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{self, Receiver, Sender};

    /// The other computer's end of one session.
    type Far = (io::PipeReader, io::PipeWriter);

    fn relay() -> (
        Relay<impl FnMut() -> io::Result<Link>>,
        Receiver<Far>,
        Receiver<Frame>,
    ) {
        let (sessions, far): (Sender<Far>, _) = mpsc::channel();
        let (answers, windows) = mpsc::channel();
        let connect = move || {
            let (requests, to) = io::pipe()?;
            let (from, replies) = io::pipe()?;
            sessions.send((requests, replies)).unwrap();
            Ok((Box::new(to) as _, Box::new(from) as _))
        };
        let sink: Sink = Arc::new(move |frame: &Frame| {
            let _ = answers.send(*frame);
        });
        (Relay::new(connect, sink), far, windows)
    }

    fn report(channel: [u8; 4], command: u8, data: &[u8]) -> Frame {
        frames(channel, command, data)[0]
    }

    fn next(windows: &Receiver<Frame>) -> Frame {
        windows.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    fn read(far: &mut Far) -> Frame {
        let mut frame = [0; 64];
        far.0.read_exact(&mut frame).unwrap();
        frame
    }

    /// INIT, answered with `channel`.
    fn open(
        relay: &mut Relay<impl FnMut() -> io::Result<Link>>,
        sessions: &Receiver<Far>,
        windows: &Receiver<Frame>,
        channel: [u8; 4],
    ) -> Far {
        let init = report(BROADCAST, INIT, &[1; 8]);
        relay.forward(&init);
        let mut far = sessions.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(read(&mut far), init);
        let mut reply = [1; 17];
        reply[8..12].copy_from_slice(&channel);
        far.1.write_all(&report(BROADCAST, INIT, &reply)).unwrap();
        next(windows);
        far
    }

    #[test]
    fn a_pin_request_is_named_without_its_secrets() {
        // {1: 2, 2: 9, 6: 80 bytes, 9: 3, 10: "a.example"}
        let mut body = vec![CLIENT_PIN, 0xa5, 1, 2, 2, 9, 6, 0x58, 80];
        body.extend([0x5a; 80]);
        body.extend([9, 3, 10, 0x69]);
        body.extend(b"a.example");
        let mut part = None;
        let parts = frames([1; 4], CBOR, &body);
        assert_eq!(pin_request(&mut part, &parts[0]), None);
        assert_eq!(
            pin_request(&mut part, &parts[1]).unwrap(),
            "PIN request 9 with permissions 3, fields [1, 2, 6, 9, 10], canonical true"
        );
    }

    #[test]
    fn a_request_without_a_session_connects_nothing() {
        let (mut relay, sessions, windows) = relay();
        relay.forward(&report([1; 4], CBOR, &[4]));
        assert_eq!(next(&windows)[4..8], [ERROR, 0, 1, INVALID_CHANNEL]);
        assert!(sessions.try_recv().is_err());
    }

    #[test]
    fn only_channels_of_this_session_pass() {
        let (mut relay, sessions, windows) = relay();
        let mut far = open(&mut relay, &sessions, &windows, [2; 4]);
        relay.forward(&report([9; 4], CBOR, &[4]));
        assert_eq!(next(&windows)[4..8], [ERROR, 0, 1, INVALID_CHANNEL]);
        let request = report([2; 4], CBOR, &[4]);
        relay.forward(&request);
        assert_eq!(read(&mut far), request);
    }

    #[test]
    fn a_session_that_ends_fails_the_request_and_the_next_init_connects() {
        let (mut relay, sessions, windows) = relay();
        let mut far = open(&mut relay, &sessions, &windows, [2; 4]);
        relay.forward(&report([2; 4], CBOR, &[4]));
        read(&mut far);
        drop(far);
        let failed = next(&windows);
        assert_eq!((&failed[..4], failed[7]), (&[2; 4][..], OTHER_ERROR));
        relay.forward(&report([2; 4], CBOR, &[4]));
        assert_eq!(next(&windows)[7], INVALID_CHANNEL);
        open(&mut relay, &sessions, &windows, [3; 4]);
    }

    #[test]
    fn a_failing_connection_rests_before_the_next_try() {
        let tries = Arc::new(Mutex::new(0));
        let count = tries.clone();
        let connect = move || -> io::Result<Link> {
            *count.lock().unwrap() += 1;
            Err(io::Error::other("no route"))
        };
        let mut relay = Relay::new(connect, Arc::new(|_: &Frame| {}));
        relay.forward(&report(BROADCAST, INIT, &[1; 8]));
        relay.forward(&report(BROADCAST, INIT, &[1; 8]));
        assert_eq!(*tries.lock().unwrap(), 1);
    }
}
