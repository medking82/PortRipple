//! Passes the reports of the virtual security key on to the computer that has
//! the real one, and connects again when that session ends.
//!
//! A new session knows no channel: the other computer ends it for a request on a
//! channel that it did not give out. So only `CTAPHID_INIT` starts a session, and
//! a request on any other channel is refused here.
//!
//! A key counts wrong PINs and erases itself after eight. So after one refusal of
//! a PIN, or of the token that a PIN buys, nothing is passed on until the relay
//! is started again.

use std::{
    io::{self, Read, Write},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};

use serde_cbor::Value;

use crate::messages::{self, News, Reason};

use super::{CANCEL, CBOR, CLIENT_PIN, ERROR, Frame, GET_INFO, INIT, frames};

const CHANNEL_BUSY: u8 = 0x06;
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
    /// The channel that asked what the key can do.
    asked: Option<[u8; 4]>,
    /// The channel that gave a PIN, or a fingerprint, for a token.
    token: Option<[u8; 4]>,
    /// A PIN request that is still arriving: its channel, length and bytes.
    pin: Option<Gathered>,
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    sessions: u64,
    failed: Option<Instant>,
    /// A PIN was refused.
    stopped: bool,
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

impl State {
    /// Ends the session from this side. The key may have counted a PIN whose
    /// answer did not come yet, so that stops everything too.
    fn end(&mut self) {
        if self.session.take().is_some_and(|s| s.token.is_some()) {
            self.stopped = true;
            stop();
        }
    }
}

fn refuse(sink: &Sink, channel: [u8; 4], code: u8) {
    for frame in frames(channel, ERROR, &[code]) {
        sink(&frame);
    }
}

/// The CBOR answers that are about a PIN: wrong, blocked, not authorized.
const PIN_ERRORS: std::ops::RangeInclusive<u8> = 0x31..=0x34;

/// Says why, and ends the connection of the app. Nothing starts it again by
/// itself, so the next PIN is one that its owner decides to type.
fn stop() {
    if !messages::app() {
        return crate::eprint!("{}", crate::attach::PIN_STOPPED);
    }
    News::Lost(Reason::said(crate::attach::PIN_STOPPED)).tell();
    std::thread::spawn(|| {
        // Windows still gets the answer that stopped this.
        std::thread::sleep(Duration::from_millis(500));
        std::process::exit(1);
    });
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

/// A message whose frames are still arriving.
pub(super) struct Gathered {
    channel: [u8; 4],
    length: usize,
    data: Vec<u8>,
}

impl Gathered {
    fn start(frame: &Frame) -> Self {
        let length = usize::from(u16::from_be_bytes([frame[5], frame[6]]));
        Self {
            channel: frame[..4].try_into().unwrap(),
            length,
            data: frame[7..7 + length.min(57)].to_vec(),
        }
    }
    fn add(&mut self, frame: &Frame) {
        let wanted = (self.length - self.data.len()).min(59);
        self.data.extend_from_slice(&frame[5..5 + wanted]);
    }
    fn complete(&self) -> bool {
        self.data.len() == self.length
    }
}

/// The answer to getInfo without large blobs. Windows would ask for the right
/// to write them together with the right to sign in, which the other computer
/// refuses, and it passes on no request that writes them anyway.
pub(super) fn without_large_blobs(answer: &[u8]) -> Vec<u8> {
    let unchanged = || answer.to_vec();
    let Some((0, body)) = answer.split_first() else {
        return unchanged();
    };
    let Ok(Value::Map(mut map)) = serde_cbor::from_slice::<Value>(body) else {
        return unchanged();
    };
    // Extensions, options and the room for large blobs.
    if let Some(Value::Array(extensions)) = map.get_mut(&Value::Integer(2)) {
        extensions.retain(|e| *e != Value::Text("largeBlobKey".into()));
    }
    if let Some(Value::Map(options)) = map.get_mut(&Value::Integer(4)) {
        options.remove(&Value::Text("largeBlobs".into()));
    }
    map.remove(&Value::Integer(11));
    let mut changed = vec![0];
    match serde_cbor::to_vec(&Value::Map(map)) {
        Ok(body) => changed.extend(body),
        Err(_) => return unchanged(),
    }
    changed
}

/// What kind of PIN request a whole one is, to see which the other computer
/// refuses. Only numbers that say what is asked for, never the PIN or keys.
/// The flag says that the request asks for a token.
pub(super) fn pin_request(part: &mut Option<Gathered>, frame: &Frame) -> Option<(bool, String)> {
    if frame[4] == CBOR && frame[7] == CLIENT_PIN {
        *part = Some(Gathered::start(frame));
    } else if frame[4] & 0x80 == 0
        && let Some(part) = part.as_mut().filter(|p| p.channel == frame[..4])
    {
        part.add(frame);
    }
    let data = part.take_if(|p| p.complete())?.data;
    let body = data.get(1..)?;
    let Ok(value) = serde_cbor::from_slice::<serde_cbor::Value>(body) else {
        return Some((true, "PIN request that cannot be read".into()));
    };
    let canonical = serde_cbor::to_vec(&value).is_ok_and(|bytes| bytes == body);
    let serde_cbor::Value::Map(map) = value else {
        return Some((true, "PIN request that is no map".into()));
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
    let subcommand = number(2);
    // getPinToken, and the two requests with permissions.
    let token = matches!(&subcommand[..], "5" | "6" | "9");
    let line = format!(
        "PIN request {subcommand} with permissions {}, fields {fields:?}, canonical {canonical}",
        number(9)
    );
    Some((token, line))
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
        lock(&self.state).end();
    }

    /// One report from Windows.
    pub fn forward(&mut self, frame: &Frame) {
        let channel: [u8; 4] = frame[..4].try_into().unwrap();
        let (first, command) = (frame[4] & 0x80 != 0, frame[4]);
        let mut state = lock(&self.state);
        if state.stopped {
            drop(state);
            if first && command != CANCEL {
                refuse(&self.sink, channel, OTHER_ERROR);
            }
            return;
        }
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
                        asked: None,
                        token: None,
                        pin: None,
                    });
                    let (shared, sink) = (self.state.clone(), self.sink.clone());
                    std::thread::spawn(move || listen(number, from, &shared, &sink));
                }
                Err(error) => {
                    state.failed = Some(Instant::now());
                    drop(state);
                    // The app hears why from the check of the connection.
                    if !messages::app() {
                        crate::eprint!("{error}");
                    }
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
        if let Some((token, line)) = pin_request(&mut session.pin, frame) {
            crate::print!("Windows: {line}");
            if token {
                session.token = Some(channel);
            }
        }
        if first && command != CANCEL {
            crate::print!("Windows: {}", name(frame));
            session.waiting = Some(channel);
            let get_info = command == CBOR && frame[5..8] == [0, 1, GET_INFO];
            session.asked = get_info.then_some(channel);
        }
        if session
            .to
            .write_all(frame)
            .and_then(|()| session.to.flush())
            .is_err()
        {
            state.end();
            state.failed = Some(Instant::now());
            drop(state);
            refuse(&self.sink, channel, OTHER_ERROR);
        }
    }
}

/// Hands the answers of one session to Windows until it ends.
fn listen(number: u64, mut from: Box<dyn Read + Send>, state: &Mutex<State>, sink: &Sink) {
    let mut frame = [0; 64];
    let mut info = None;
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
        if frame[4] == CBOR && session.asked == Some(channel) {
            session.asked = None;
            info = Some(Gathered::start(&frame));
        }
        // The answer to a request for a token, or a complaint about a PIN.
        let answer = frame[4] == CBOR || frame[4] == ERROR;
        let token = answer && session.token == Some(channel);
        if token {
            session.token = None;
        }
        let refused = frame[4] == CBOR && PIN_ERRORS.contains(&frame[7])
            // Busy means that the request did not get to the key.
            || token && frame[7] != 0 && (frame[4] != ERROR || frame[7] != CHANNEL_BUSY);
        if refused {
            shared.stopped = true;
            shared.session = None;
            drop(shared);
            stop();
            sink(&frame);
            return;
        }
        drop(shared);
        let own = info.as_ref().is_some_and(|part: &Gathered| {
            part.channel == channel && (frame[4] == CBOR || frame[4] & 0x80 == 0)
        });
        if !own {
            sink(&frame);
            continue;
        }
        if frame[4] != CBOR
            && let Some(part) = &mut info
        {
            part.add(&frame);
        }
        if let Some(part) = info.take_if(|part| part.complete()) {
            frames(channel, CBOR, &without_large_blobs(&part.data))
                .iter()
                .for_each(|frame| sink(frame));
        }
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
    // The key may have counted a PIN whose answer never came.
    if session.token.is_some() {
        shared.stopped = true;
        stop();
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
        let (token, line) = pin_request(&mut part, &parts[1]).unwrap();
        assert!(token);
        assert_eq!(
            line,
            "PIN request 9 with permissions 3, fields [1, 2, 6, 9, 10], canonical true"
        );
    }

    #[test]
    fn windows_does_not_hear_of_large_blobs() {
        let text = |t: &str| Value::Text(t.into());
        let map = |entries: Vec<(Value, Value)>| Value::Map(entries.into_iter().collect());
        let answer = |extensions: Vec<Value>, options: Vec<(Value, Value)>, room: bool| {
            let mut entries = vec![
                (Value::Integer(2), Value::Array(extensions)),
                (Value::Integer(3), Value::Bytes(vec![7; 100])),
                (Value::Integer(4), map(options)),
            ];
            if room {
                entries.push((Value::Integer(11), Value::Integer(4096)));
            }
            let mut all = vec![0];
            all.extend(serde_cbor::to_vec(&map(entries)).unwrap());
            all
        };
        let pin = (text("clientPin"), Value::Bool(true));
        let blobs = (text("largeBlobs"), Value::Bool(true));
        let full = answer(
            vec![text("largeBlobKey"), text("hmac-secret")],
            vec![pin.clone(), blobs],
            true,
        );
        let (mut relay, sessions, windows) = relay();
        let mut far = open(&mut relay, &sessions, &windows, [2; 4]);
        relay.forward(&report([2; 4], CBOR, &[GET_INFO]));
        read(&mut far);
        for frame in frames([2; 4], CBOR, &full) {
            far.1.write_all(&frame).unwrap();
        }
        let expected = answer(vec![text("hmac-secret")], vec![pin], false);
        for frame in frames([2; 4], CBOR, &expected) {
            assert_eq!(next(&windows), frame);
        }
    }

    #[test]
    fn one_refused_pin_stops_everything() {
        // {1: 2, 2: 9}, answered with a wrong PIN or refused by the other computer.
        for (command, status) in [(CBOR, 0x31), (CBOR, 0x27), (ERROR, 0x01)] {
            let (mut relay, sessions, windows) = relay();
            let mut far = open(&mut relay, &sessions, &windows, [2; 4]);
            relay.forward(&report([2; 4], CBOR, &[CLIENT_PIN, 0xa2, 1, 2, 2, 9]));
            read(&mut far);
            far.1
                .write_all(&report([2; 4], command, &[status]))
                .unwrap();
            assert_eq!(next(&windows)[7], status);
            relay.reset();
            relay.forward(&report(BROADCAST, INIT, &[1; 8]));
            assert_eq!(next(&windows)[4..8], [ERROR, 0, 1, OTHER_ERROR]);
            assert!(sessions.try_recv().is_err());
        }
    }

    #[test]
    fn a_busy_key_stops_nothing() {
        let (mut relay, sessions, windows) = relay();
        let mut far = open(&mut relay, &sessions, &windows, [2; 4]);
        relay.forward(&report([2; 4], CBOR, &[CLIENT_PIN, 0xa2, 1, 2, 2, 9]));
        read(&mut far);
        let busy = report([2; 4], ERROR, &[CHANNEL_BUSY]);
        far.1.write_all(&busy).unwrap();
        assert_eq!(next(&windows), busy);
        let again = report([2; 4], CBOR, &[4]);
        relay.forward(&again);
        assert_eq!(read(&mut far), again);
    }

    #[test]
    fn a_token_request_without_an_answer_stops_everything() {
        let (mut relay, sessions, windows) = relay();
        let mut far = open(&mut relay, &sessions, &windows, [2; 4]);
        relay.forward(&report([2; 4], CBOR, &[CLIENT_PIN, 0xa2, 1, 2, 2, 9]));
        read(&mut far);
        drop(far);
        next(&windows);
        relay.forward(&report(BROADCAST, INIT, &[1; 8]));
        assert_eq!(next(&windows)[4..8], [ERROR, 0, 1, OTHER_ERROR]);
        assert!(sessions.try_recv().is_err());
    }

    #[test]
    fn a_driver_that_leaves_during_a_token_request_stops_everything() {
        let (mut relay, sessions, windows) = relay();
        let mut far = open(&mut relay, &sessions, &windows, [2; 4]);
        relay.forward(&report([2; 4], CBOR, &[CLIENT_PIN, 0xa2, 1, 2, 2, 9]));
        read(&mut far);
        relay.reset();
        relay.forward(&report(BROADCAST, INIT, &[1; 8]));
        assert_eq!(next(&windows)[4..8], [ERROR, 0, 1, OTHER_ERROR]);
        assert!(sessions.try_recv().is_err());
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
