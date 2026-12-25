//! One keyboard and mouse for several computers. The computer that shares them
//! reads the events, and only the chosen computer gets them.
//!
//! Every message is 8 bytes: kind, zero, code (16 bits) and value (32 bits).
//! Codes and values are those of the Linux input system. The client answers a
//! PING with one byte, and sends TAKE when its user wants the devices.
use crate::messages::{self, Messages, News, Pace, Reason};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering::Relaxed},
    time::{Duration, Instant},
};
#[cfg(target_os = "linux")]
#[path = "input/evdev.rs"]
mod evdev;
#[cfg(target_os = "linux")]
pub use evdev::{check, serve};
#[cfg(windows)]
#[path = "input/windows.rs"]
mod windows;

pub const PING: u8 = 0;
pub const KEY: u8 = 1;
pub const MOVE: u8 = 2;
/// The events come to this computer from now on, or no longer.
pub const HERE: u8 = 3;
pub const AWAY: u8 = 4;
pub const DENIED: u8 = 5;
/// From the client.
pub const PONG: u8 = b'P';
pub const TAKE: u8 = b'T';
/// The same after the connection was lost. It never takes the devices from
/// another computer. Versions up to 0.4.7 ignore it.
pub const BACK: u8 = b'B';

#[cfg(any(target_os = "linux", test))]
pub fn message(kind: u8, code: u16, value: i32) -> [u8; 8] {
    let (c, v) = (code.to_be_bytes(), value.to_be_bytes());
    [kind, 0, c[0], c[1], v[0], v[1], v[2], v[3]]
}
/// A keyboard, mouse or receiver of this computer.
pub struct Device {
    pub id: String,
    pub name: String,
}
/// This list needs no rights, unlike reading the devices.
pub fn devices() -> Vec<Device> {
    let text = std::fs::read_to_string("/proc/bus/input/devices").unwrap_or_default();
    parse(&text)
}
fn parse(text: &str) -> Vec<Device> {
    let mut found: Vec<Device> = vec![];
    for part in text.split("\n\n") {
        let line = |mark: &str| part.lines().find_map(|l| l.strip_prefix(mark));
        let field = |name: &str| {
            let mut words = line("I: ")?.split_whitespace();
            words.find_map(|w| w.strip_prefix(name).map(str::to_owned))
        };
        let kinds = line("B: EV=").and_then(|v| u32::from_str_radix(v, 16).ok());
        let kinds = kinds.unwrap_or(0);
        // USB and Bluetooth devices that move or repeat keys. A power button does neither.
        let wanted = kinds & 0b100 != 0 || kinds & 0x10_0000 != 0;
        let (Some(bus), Some(v), Some(p)) = (field("Bus="), field("Vendor="), field("Product="))
        else {
            continue;
        };
        if !wanted || !matches!(&bus[..], "0003" | "0005") {
            continue;
        }
        let id = format!("{v}:{p}");
        if found.iter().all(|d| d.id != id) {
            let name = line("N: Name=").unwrap_or_default().trim_matches('"');
            found.push(Device {
                name: crate::printable(name),
                id,
            });
        }
    }
    found
}
/// How long the devices wait for a computer whose connection was lost, and how
/// often a session says that it still has them.
#[cfg(any(target_os = "linux", test))]
const RETURN: Duration = Duration::from_secs(150);
#[cfg(target_os = "linux")]
const NOTE: Duration = Duration::from_secs(30);
/// What happens to the devices when a lost connection returns.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq)]
enum Back {
    /// The old session still holds them, and nobody can use them.
    Now,
    /// They work on this computer now, and somebody can be typing.
    WhenIdle,
    /// Somebody chose another computer or this one, or it was away for long.
    No,
}
/// Who has the devices of a share: a session, or None for this computer.
pub struct Choice {
    file: PathBuf,
    dir: PathBuf,
    share: String,
}
impl Choice {
    pub fn new(dir: &Path, share: &str) -> Self {
        Self {
            file: dir.join(format!("input-{share}.active")),
            dir: dir.into(),
            share: share.into(),
        }
    }
    /// The chosen session, and all of them with the addresses of their clients.
    pub fn read(&self) -> (Option<u32>, Vec<(u32, String)>) {
        let live = crate::sessions::live(&self.dir, &self.share);
        let named = std::fs::read_to_string(&self.file).ok();
        let named = named.and_then(|s| s.trim().parse().ok());
        (named.filter(|p| live.iter().any(|l| l.0 == *p)), live)
    }
    pub fn write(&self, to: Option<u32>) -> io::Result<()> {
        let text = to.map_or("local\n".into(), |p| format!("{p}\n"));
        crate::pair::replace(&self.file, text.as_bytes())
    }
    /// Beside the choice, because 0.4.7 reads only a number there.
    #[cfg(any(target_os = "linux", test))]
    fn user(&self) -> PathBuf {
        self.file.with_extension("user")
    }
    /// Remembers this session as the one that has the devices now.
    #[cfg(any(target_os = "linux", test))]
    fn note(&self, me: u32) -> io::Result<()> {
        let live = self.read().1;
        let peer = live.iter().find(|l| l.0 == me).map_or("", |l| &l.1);
        crate::pair::replace(&self.user(), format!("{me} {peer}\n").as_bytes())
    }
    /// Whether a session may take the devices from the one that has them: when
    /// that is an older one of the same computer, or when switching is allowed.
    #[cfg(any(target_os = "linux", test))]
    fn may_take(&self, me: u32, switching: bool) -> bool {
        let (now, live) = self.read();
        let peer = |id| live.iter().find(|l| l.0 == id).map(|l| &l.1);
        let same = |now| peer(now) == peer(me) && peer(me).is_some_and(|p| crate::take::real(p));
        switching || now.is_none_or(|now| now == me || same(now))
    }
    /// Whether the devices belong to a computer whose connection returns.
    #[cfg(any(target_os = "linux", test))]
    fn back(&self, me: u32) -> Back {
        let (_, live) = self.read();
        let word = |file: &Path| std::fs::read_to_string(file).unwrap_or_default();
        let (named, user) = (word(&self.file), word(&self.user()));
        let mut user = user.split_whitespace();
        let mine = live
            .iter()
            .any(|l| l.0 == me && crate::take::real(&l.1) && Some(&l.1[..]) == user.clone().nth(1));
        if !mine || user.next() != Some(named.trim()) {
            return Back::No;
        }
        if live.iter().any(|l| l.0.to_string() == named.trim()) {
            return Back::Now;
        }
        let noted = self.user().metadata().and_then(|m| m.modified());
        match noted.map(|t| t.elapsed()) {
            Ok(Ok(age)) if age < RETURN => Back::WhenIdle,
            _ => Back::No,
        }
    }
    /// This computer, then every connected one in the order they came.
    #[cfg(target_os = "linux")]
    fn next(&self) -> io::Result<()> {
        let (now, live) = self.read();
        let at = now.and_then(|n| live.iter().position(|l| l.0 == n));
        self.write(live.get(at.map_or(0, |i| i + 1)).map(|l| l.0))
    }
    /// Gives the devices to a connected computer, or to this one ("local").
    pub fn give(&self, to: &str) -> io::Result<()> {
        if to == "local" {
            return self.write(None);
        }
        let live = self.read().1;
        let found = live.iter().rev().find(|l| l.1 == to);
        let found = found.ok_or_else(|| io::Error::other("That computer is not connected."))?;
        self.write(Some(found.0))
    }
}
/// What the operating system has to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    /// A scan code of set 1, and whether it has the prefix E0.
    Key(u16, bool, bool),
    /// 0 left, 1 right, 2 middle, 3 back, 4 forward.
    Button(u8, bool),
    Move(i32, i32),
    /// 120 for one step of the wheel.
    Wheel(i32),
    Tilt(i32),
}
/// Power, sleep and unknown keys have no entry, so nobody can press them.
fn key(code: u16) -> Option<(u16, bool)> {
    Some(match code {
        1..=83 | 86..=88 => (code, false),
        // Brazilian and Japanese keyboards
        89 => (0x73, false),
        92 => (0x79, false),
        93 => (0x70, false),
        94 => (0x7b, false),
        121 => (0x7e, false),
        124 => (0x7d, false),
        183..=193 => (code - 183 + 0x64, false),
        194 => (0x76, false),
        // OK on a remote control
        352 => (0x1c, false),
        _ => {
            let scan = match code {
                96 => 0x1c,
                97 => 0x1d,
                98 => 0x35,
                99 => 0x37,
                100 => 0x38,
                102 => 0x47,
                103 => 0x48,
                104 => 0x49,
                105 => 0x4b,
                106 => 0x4d,
                107 => 0x4f,
                108 => 0x50,
                109 => 0x51,
                110 => 0x52,
                111 => 0x53,
                113 => 0x20,
                114 => 0x2e,
                115 => 0x30,
                125 => 0x5b,
                126 => 0x5c,
                127 | 139 => 0x5d,
                140 => 0x21,
                155 => 0x6c,
                158 => 0x6a,
                159 => 0x69,
                163 => 0x19,
                164 => 0x22,
                165 => 0x10,
                166 => 0x24,
                172 => 0x32,
                173 => 0x67,
                217 => 0x65,
                _ => return None,
            };
            (scan, true)
        }
    })
}
fn press(code: u16, down: bool) -> Option<Act> {
    match code {
        272..=276 => Some(Act::Button((code - 272) as u8, down)),
        _ => key(code).map(|(scan, extended)| Act::Key(scan, extended, down)),
    }
}
/// Turns messages into actions and knows which keys are down.
#[derive(Default)]
pub struct Decoder {
    held: Vec<u16>,
    here: bool,
}
impl Decoder {
    /// Releases everything, so no key stays down after a switch or an error.
    pub fn release(&mut self) -> Vec<Act> {
        let held = std::mem::take(&mut self.held);
        held.iter().filter_map(|c| press(*c, false)).collect()
    }
    pub fn add(&mut self, m: [u8; 8], out: &mut Vec<Act>) -> io::Result<()> {
        let code = u16::from_be_bytes([m[2], m[3]]);
        let value = i32::from_be_bytes([m[4], m[5], m[6], m[7]]);
        match (m[0], code) {
            (PING | DENIED, _) => {}
            (HERE, _) => self.here = true,
            (AWAY, _) => {
                self.here = false;
                out.extend(self.release());
            }
            (KEY | MOVE, _) if !self.here => return Err(crate::invalid()),
            (KEY, _) => {
                if let Some(act) = press(code, value != 0) {
                    self.held.retain(|c| *c != code);
                    if value != 0 {
                        self.held.push(code);
                    }
                    out.push(act);
                }
            }
            (MOVE, 0 | 1) => {
                let value = value.clamp(-10_000, 10_000);
                let (x, y) = if code == 0 { (value, 0) } else { (0, value) };
                // Both directions of one report are one movement.
                if let Some(Act::Move(a, b)) = out.last_mut() {
                    (*a, *b) = (a.saturating_add(x), b.saturating_add(y));
                } else {
                    out.push(Act::Move(x, y));
                }
            }
            (MOVE, 6 | 8 | 11 | 12) => {
                let value = value.clamp(-10_000, 10_000);
                out.push(match code {
                    6 => Act::Tilt(value * 120),
                    12 => Act::Tilt(value),
                    8 => Act::Wheel(value * 120),
                    _ => Act::Wheel(value),
                });
            }
            (MOVE, _) => {}
            _ => return Err(crate::invalid()),
        }
        Ok(())
    }
}
#[cfg(not(windows))]
mod windows {
    pub fn inject(acts: &[super::Act]) -> usize {
        acts.len()
    }
    pub fn down(_: super::Act) -> bool {
        false
    }
}
use windows::{down, inject};

/// Keys and buttons that went up. Windows refuses input while it asks for
/// permission, so a release counts only when the key is really up.
#[derive(Default)]
struct Releases(Vec<(Act, bool)>);
impl Releases {
    fn inject(&mut self, acts: &[Act]) {
        let done = inject(acts);
        for (i, act) in acts.iter().enumerate() {
            let up = match *act {
                Act::Key(scan, extended, _) => Act::Key(scan, extended, false),
                Act::Button(n, _) => Act::Button(n, false),
                _ => continue,
            };
            self.0.retain(|r| r.0 != up);
            if *act == up {
                self.0.push((up, i < done));
            }
        }
    }
    /// Repeats what did not work. Returns whether every key is up.
    fn check(&mut self) -> bool {
        self.0.retain(|(act, sent)| !sent || down(*act));
        for (act, sent) in &mut self.0 {
            *sent = inject(&[*act]) == 1;
        }
        self.0.is_empty()
    }
}
/// The user or the app that started this process wants it to end.
static STOP: AtomicBool = AtomicBool::new(false);
/// No key is down any more.
static DONE: AtomicBool = AtomicBool::new(false);
/// For the app: this process ends when its input closes.
pub const UNTIL_EOF: &str = "--until-eof";
/// The link was open before the program restarted.
pub const RETURN_ONLY: &str = "--return-only";

const BEAT: Duration = Duration::from_secs(1);

/// Lets the keyboard and mouse of another computer control this one.
pub fn client(host: &str, until_eof: bool, back: bool) -> io::Result<()> {
    if !cfg!(windows) {
        return Err(io::Error::other(
            "Only Windows can use the keyboard and mouse of another computer yet.",
        ));
    }
    #[cfg(windows)]
    {
        windows::catch_close();
        crate::swift::on();
    }
    if until_eof {
        messages::until_eof(|| STOP.store(true, Relaxed));
    }
    let session = |word, heard: &mut bool| {
        let mut child = crate::direct(host)?;
        let to = child.stdin.take().ok_or_else(crate::invalid)?;
        let from = child.stdout.take().ok_or_else(crate::invalid)?;
        let messages = child.stderr.take().ok_or_else(crate::invalid)?;
        let messages = Messages::read(messages, messages::show);
        let result = receive(from, to, (word, BEAT), heard, &STOP, messages::wanted);
        let reason = messages.end(child, result.as_ref().err());
        result.map_err(|_| reason.into())
    };
    let result = keep(session, &STOP, messages::wanted, BEAT, back);
    DONE.store(true, Relaxed);
    result
}
/// Connects again until the user stops it or another try cannot help. `session`
/// gets the first word and says whether the other computer answered.
fn keep(
    mut session: impl FnMut(u8, &mut bool) -> io::Result<()>,
    stop: &AtomicBool,
    mut wanted: impl FnMut() -> bool,
    beat: Duration,
    back: bool,
) -> io::Result<()> {
    let first = if back { BACK } else { TAKE };
    let (mut word, mut worked, mut pace) = (first, back, Pace::new(beat));
    loop {
        let (start, mut heard) = (Instant::now(), false);
        let result = session(word, &mut heard);
        let Err(e) = result else { return Ok(()) };
        if stop.load(Relaxed) {
            return Ok(());
        }
        worked |= heard;
        let reason = Reason::of(&e);
        if !worked || reason.unpaired() {
            return Err(e);
        }
        if start.elapsed() >= beat * 20 {
            pace.reset();
        }
        let wait = pace.after(&reason);
        if !messages::app() {
            crate::eprint!("The connection was lost. Trying again.");
        }
        News::Lost(reason).tell();
        messages::nap(wait);
        if stop.load(Relaxed) {
            return Ok(());
        }
        word = if wanted() { TAKE } else { BACK };
    }
}
/// One connection. The other computer says something every beat. Before its
/// first message ssh has to sign in.
fn receive(
    mut from: impl Read + Send + 'static,
    mut to: impl Write,
    (word, beat): (u8, Duration),
    heard: &mut bool,
    stop: &AtomicBool,
    mut wanted: impl FnMut() -> bool,
) -> io::Result<()> {
    use std::sync::mpsc::{RecvTimeoutError::Timeout, sync_channel};
    to.write_all(&[word])?;
    let (tx, rx) = sync_channel(64);
    std::thread::spawn(move || {
        let mut buf = [0; 4096];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let (mut decoder, mut rest, mut acts) = (Decoder::default(), vec![], vec![]);
    let mut releases = Releases::default();
    let (mut last, mut limit) = (Instant::now(), beat * 15);
    // Since when the other computer owes the word whether the devices are here.
    let mut asked = None;
    let result = loop {
        if stop.load(Relaxed) {
            break Ok(());
        }
        if wanted()
            && let Err(e) = to.write_all(&[TAKE])
        {
            break Err(e);
        }
        // Versions up to 0.4.7 say nothing when they do not know the word.
        if asked.is_some_and(|t: Instant| t.elapsed() > beat * 2) {
            asked = None;
            News::Away.tell();
        }
        match rx.recv_timeout(beat / 10) {
            Ok(bytes) => {
                last = Instant::now();
                if !*heard {
                    (*heard, limit, asked) = (true, beat * 3, Some(last));
                }
                rest.extend(bytes);
            }
            Err(Timeout) if last.elapsed() < limit => continue,
            Err(Timeout) => break Err(io::ErrorKind::TimedOut.into()),
            Err(_) => break Err(io::ErrorKind::UnexpectedEof.into()),
        }
        let whole = rest.len() / 8 * 8;
        let mut pong = false;
        let step = rest.drain(..whole).collect::<Vec<u8>>();
        let step = step.as_chunks::<8>().0.iter().try_for_each(|m| {
            let news = match m[0] {
                HERE => Some(News::Here),
                AWAY => Some(News::Away),
                DENIED => Some(News::Denied),
                _ => None,
            };
            pong |= m[0] == PING;
            if let Some(news) = news {
                asked = None;
                news.tell();
            }
            decoder.add(*m, &mut acts)
        });
        if pong {
            releases.check();
        }
        releases.inject(&acts);
        acts.clear();
        let answer = if pong { to.write_all(&[PONG]) } else { Ok(()) };
        if let Err(e) = step.and(answer) {
            break Err(e);
        }
    };
    releases.inject(&decoder.release());
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(5));
        if releases.check() {
            break;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn decode(d: &mut Decoder, messages: &[[u8; 8]]) -> io::Result<Vec<Act>> {
        let mut out = vec![];
        for m in messages {
            d.add(*m, &mut out)?;
        }
        Ok(out)
    }
    #[test]
    fn a_report_becomes_one_movement() {
        let mut d = Decoder::default();
        let report = [
            message(HERE, 0, 0),
            message(MOVE, 0, 5),
            message(MOVE, 1, -3),
            message(MOVE, 11, 120),
            message(MOVE, 6, -1),
            message(KEY, 272, 1),
        ];
        assert_eq!(
            decode(&mut d, &report).unwrap(),
            [
                Act::Move(5, -3),
                Act::Wheel(120),
                Act::Tilt(-120),
                Act::Button(0, true)
            ]
        );
    }
    #[test]
    fn nothing_stays_down_after_a_switch() {
        let mut d = Decoder::default();
        // Left Shift, A twice as a repeating key, then Right Ctrl.
        let keys = [(42, 1), (30, 1), (30, 2), (97, 1), (30, 0)];
        let mut all = vec![message(HERE, 0, 0)];
        all.extend(keys.map(|(c, v)| message(KEY, c, v)));
        assert_eq!(decode(&mut d, &all).unwrap().len(), 5);
        assert_eq!(
            decode(&mut d, &[message(AWAY, 0, 0)]).unwrap(),
            [Act::Key(42, false, false), Act::Key(0x1d, true, false)]
        );
        assert!(d.release().is_empty());
        // Events for another computer are an error, not input.
        assert!(decode(&mut d, &[message(KEY, 30, 1)]).is_err());
        assert!(decode(&mut d, &[message(9, 0, 0)]).is_err());
    }
    #[test]
    fn power_keys_cannot_be_pressed() {
        // KEY_POWER, KEY_SLEEP, KEY_WAKEUP, KEY_SUSPEND
        for code in [116, 142, 143, 205, 0, 84, 600] {
            assert_eq!(press(code, true), None, "{code}");
        }
    }
    #[test]
    fn lists_keyboards_and_mice_once() {
        let text = "I: Bus=0003 Vendor=0627 Product=0001 Version=0111\nN: Name=\"Fly Mouse\"\nB: EV=120013\n\n\
            I: Bus=0003 Vendor=0627 Product=0001 Version=0111\nN: Name=\"Fly Mouse Consumer\"\nB: EV=17\n\n\
            I: Bus=0019 Vendor=0000 Product=0001 Version=0000\nN: Name=\"Power Button\"\nB: EV=3\n\n\
            I: Bus=0003 Vendor=046d Product=c52b Version=0111\nN: Name=\"Receiver\"\nB: EV=17\n";
        let found = parse(text);
        let found: Vec<_> = found.iter().map(|d| (&d.id[..], &d.name[..])).collect();
        assert_eq!(
            found,
            [("0627:0001", "Fly Mouse"), ("046d:c52b", "Receiver")]
        );
    }
    /// Long enough for a busy computer that wakes a thread late.
    const BEAT: Duration = Duration::from_millis(200);
    /// A computer that sends each part after some beats, and then nothing.
    struct Slow(Vec<(u32, Vec<u8>)>);
    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                std::thread::sleep(BEAT * 100);
                return Ok(0);
            }
            let (beats, bytes) = self.0.remove(0);
            std::thread::sleep(BEAT * beats);
            buf[..bytes.len()].copy_from_slice(&bytes);
            Ok(bytes.len())
        }
    }
    fn talk(from: impl Read + Send + 'static, stop: bool, want: bool) -> (io::Result<()>, Vec<u8>) {
        let (stop, mut want, mut sent, mut heard) = (stop.into(), want, vec![], false);
        let wants = || std::mem::take(&mut want);
        let result = receive(from, &mut sent, (TAKE, BEAT), &mut heard, &stop, wants);
        (result, sent)
    }
    #[test]
    fn a_silent_or_closed_connection_ends() {
        let input = [message(HERE, 0, 0), message(PING, 0, 0)].concat();
        let (result, sent) = talk(io::Cursor::new(input.clone()), false, false);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
        assert_eq!(sent, [TAKE, PONG]);
        // The user stops it. That is not an error.
        talk(io::Cursor::new(input), true, false).0.unwrap();
    }
    #[test]
    fn a_slow_sign_in_is_not_silence() {
        let start = Instant::now();
        let ping = message(PING, 0, 0).to_vec();
        let (result, sent) = talk(Slow(vec![(6, ping.clone()), (1, ping)]), false, false);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(sent, [TAKE, PONG, PONG]);
        assert!(start.elapsed() < BEAT * 60);
    }
    #[test]
    fn the_user_can_ask_again_while_connected() {
        let input = Slow(vec![(0, message(DENIED, 0, 0).to_vec())]);
        assert_eq!(talk(input, false, true).1, [TAKE, TAKE]);
    }
    #[test]
    fn a_lost_connection_returns_without_taking() {
        let lost = || Err(Reason::default().into());
        let run = |wants: bool, answers: Vec<(bool, Reason)>| {
            let (stop, mut words) = (AtomicBool::new(false), vec![]);
            let mut answers = answers.into_iter();
            let session = |word, heard: &mut bool| {
                words.push(word);
                let Some((up, reason)) = answers.next() else {
                    stop.store(true, Relaxed);
                    return lost();
                };
                *heard = up;
                Err(reason.into())
            };
            let result = keep(session, &stop, || wants, Duration::from_millis(1), false);
            (result.map_err(|e| Reason::of(&e)), words)
        };
        let cut = Reason::default();
        let out = |text: &str| Reason {
            said: false,
            text: text.into(),
        };
        let twice = vec![(true, cut.clone()), (false, out("Host is down"))];
        assert_eq!(run(false, twice.clone()), (Ok(()), vec![TAKE, BACK, BACK]));
        // Only a person takes them from another computer.
        assert_eq!(run(true, twice), (Ok(()), vec![TAKE, TAKE, TAKE]));
        // Nobody waits for a first try that failed, or for a pairing that is gone.
        let down = out("Host is down");
        let first = run(false, vec![(false, down.clone())]);
        assert_eq!(first, (Err(down), vec![TAKE]));
        let gone = out("me@desk: Permission denied (publickey).");
        let later = run(false, vec![(true, cut), (false, gone.clone())]);
        assert_eq!(later, (Err(gone), vec![TAKE, BACK]));
    }
    #[test]
    fn devices_return_only_to_the_computer_that_lost_them() {
        let dir = tempfile::tempdir().unwrap();
        let choice = Choice::new(dir.path(), "desk");
        // Another process holds the lock of a session that lives.
        let open = |pid: u32, peer: &str| {
            let name = format!(".client-{pid}-{pid}-{peer}-desk");
            let file = std::fs::File::create(dir.path().join(name)).unwrap();
            file.lock().unwrap();
            file
        };
        let old = open(1, "10.0.0.5");
        let _new = open(2, "10.0.0.5");
        let _other = open(3, "10.0.0.6");
        // These two share a tunnel, and can be different computers.
        let _hidden = (open(4, "127.0.0.1"), open(5, "127.0.0.1"));
        choice.write(Some(4)).unwrap();
        choice.note(4).unwrap();
        assert!(!choice.may_take(5, false) && choice.may_take(4, false));
        assert_eq!(choice.back(5), Back::No);
        choice.write(None).unwrap();
        assert_eq!(choice.back(2), Back::No);
        choice.write(Some(1)).unwrap();
        choice.note(1).unwrap();
        // The old connection is dead, but the computer has not noticed it yet.
        assert_eq!(choice.back(2), Back::Now);
        assert!(choice.may_take(2, false));
        assert_eq!(choice.back(3), Back::No);
        assert!(!choice.may_take(3, false) && choice.may_take(3, true));
        drop(old);
        assert_eq!(choice.back(2), Back::WhenIdle);
        assert_eq!(choice.back(3), Back::No);
        assert!(choice.may_take(3, false));
        // It was away for too long.
        let user = std::fs::File::options()
            .write(true)
            .open(choice.user())
            .unwrap();
        let long_ago = std::time::SystemTime::now() - RETURN * 2;
        user.set_modified(long_ago).unwrap();
        assert_eq!(choice.back(2), Back::No);
        user.set_modified(std::time::SystemTime::now()).unwrap();
        assert_eq!(choice.back(2), Back::WhenIdle);
        // Somebody wants them on the sharing computer.
        choice.write(None).unwrap();
        assert_eq!(choice.back(2), Back::No);
    }
    // On Windows this would press real keys.
    #[cfg(not(windows))]
    #[test]
    fn a_key_pressed_again_is_not_released_later() {
        let mut r = Releases::default();
        r.inject(&[Act::Key(30, false, true), Act::Key(30, false, false)]);
        assert_eq!(r.0, [(Act::Key(30, false, false), true)]);
        r.inject(&[Act::Key(30, false, true)]);
        assert!(r.0.is_empty() && r.check());
    }
}
