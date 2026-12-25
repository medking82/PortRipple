//! What ssh and the other computer write beside the data. It can be long, broken
//! or hostile, so it must not block the data, fill the memory or control a
//! terminal.
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fmt,
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};
/// A longer line arrives in pieces.
const LINE: u64 = 1024;
/// Lines that are kept, and lines that one connection may print. The help text,
/// with which older versions answer, has fewer.
const MANY: usize = 100;
/// The other computer may need 11 seconds to free a device, and ssh 8 to connect.
const LONGEST: Duration = Duration::from_secs(30);
/// Only this program itself writes such lines to the program that started it.
pub const OURS: &str = "PortRipple/";

/// Whether an app started this process and reads its news. A person who did it
/// reads the words of ssh instead.
static APP: AtomicBool = AtomicBool::new(false);
pub fn app() -> bool {
    APP.load(Relaxed)
}
/// What the app can say: try again at once, and the same because its user wants
/// the keyboard and mouse here.
pub const AGAIN: u8 = b'\n';
pub const USE_HERE: u8 = b'T';
static HERE: AtomicBool = AtomicBool::new(false);
/// How often it said something.
static SAID: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());
/// Runs `end` when the app that started this process closes the input or
/// crashes.
pub fn until_eof(end: fn()) {
    APP.store(true, Relaxed);
    thread::spawn(move || {
        let mut word = [0];
        while io::stdin().read(&mut word).is_ok_and(|n| n > 0) {
            if word[0] == USE_HERE {
                HERE.store(true, Relaxed);
            }
            wake();
        }
        end();
        wake();
    });
}
/// Whether the user asked for the keyboard and mouse since the last call.
pub fn wanted() -> bool {
    HERE.swap(false, Relaxed)
}
/// Ends a `nap`.
pub fn wake() {
    *SAID.0.lock().unwrap() += 1;
    SAID.1.notify_all();
}
/// Waits before another try, unless the app does not want to wait.
pub fn nap(time: Duration) {
    let start = Since::now();
    let mut count = SAID.0.lock().unwrap();
    let before = *count;
    while *count == before && start.elapsed() < time {
        // In steps, so that it ends soon after the computer wakes up.
        let step = (time - start.elapsed().min(time)).min(Duration::from_secs(1));
        count = SAID.1.wait_timeout(count, step).unwrap().0;
    }
}
/// Time that also passes while the computer sleeps. On some systems an `Instant`
/// stands still then.
#[derive(Clone, Copy)]
pub struct Since(Instant, SystemTime);
impl Since {
    pub fn now() -> Self {
        Self(Instant::now(), SystemTime::now())
    }
    pub fn elapsed(&self) -> Duration {
        let wall = self.1.elapsed().unwrap_or_default();
        self.0.elapsed().max(wall)
    }
}
/// Why a connection failed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reason {
    /// The PortRipple of the other computer says it. Otherwise ssh did not
    /// reach it, and the words are those of ssh.
    pub said: bool,
    pub text: String,
}
impl Reason {
    pub fn said(text: &str) -> Self {
        let text = text.to_owned();
        Self { said: true, text }
    }
    /// The same for an error of any other kind.
    pub fn of(e: &io::Error) -> Self {
        let inner = e.get_ref().and_then(|e| e.downcast_ref::<Self>());
        inner.cloned().unwrap_or_else(|| Self::said(&e.to_string()))
    }
    /// The pairing is gone, or this is a different computer. Another try would
    /// end the same way.
    pub fn unpaired(&self) -> bool {
        !self.said && unpaired(&self.text)
    }
    /// The other computer answers, but its owner does not share this now.
    pub fn withdrawn(&self) -> bool {
        use crate::shares::{GONE, PAUSED, PAUSED_KEY, REMOVED};
        self.said && [PAUSED, PAUSED_KEY, REMOVED, GONE].contains(&&self.text[..])
    }
}
impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match &self.text[..] {
            "" => "The other computer does not answer.",
            text => text,
        })
    }
}
impl std::error::Error for Reason {}
impl From<Reason> for io::Error {
    fn from(reason: Reason) -> Self {
        io::Error::other(reason)
    }
}
/// When to try again. A network comes back at any moment. A share that its owner
/// paused or removed can stay away for days.
pub struct Pace {
    beat: Duration,
    next: Duration,
    /// The last failure and how long to wait after it.
    last: Option<(Since, Duration)>,
}
impl Pace {
    pub fn new(beat: Duration) -> Self {
        let (next, last) = (beat, None);
        Self { beat, next, last }
    }
    /// How long to wait after this failure.
    pub fn after(&mut self, reason: &Reason) -> Duration {
        // No try takes that long. The computer slept, and its network comes
        // back in a moment.
        if let Some((last, wait)) = self.last
            && last.elapsed() > wait + LONGEST * 2
        {
            self.reset();
        }
        let most = self.beat * if reason.withdrawn() { 60 } else { 10 };
        let now = self.next.min(most);
        self.next = (now * 2).min(most);
        self.last = Some((Since::now(), now));
        now
    }
    pub fn reset(&mut self) {
        self.next = self.beat;
    }
}
/// What a process that keeps a connection open tells the app that started it.
/// The other computer cannot send these lines, because `show` drops them.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The local port belongs to the process.
    Listening,
    /// The other computer let this one in.
    Up,
    /// The same, and which computer of a pool answers.
    Active(String),
    /// A connection through the local port ended.
    Closed,
    /// The keyboard and mouse control this computer, or another one.
    Here,
    Away,
    /// Another computer has them, and this one may not take them.
    Denied,
    /// The connection is lost, and why. The process can go on trying.
    Lost(Reason),
}
impl News {
    pub fn tell(&self) {
        let known = matches!(
            self,
            Self::Active(_) | Self::Closed | Self::Here | Self::Away
        );
        if known || app() {
            crate::eprint!("{self}");
        } else if *self == Self::Denied {
            crate::eprint!("{}", crate::take::NOT_ALLOWED);
        }
    }
    pub fn parse(line: &str) -> Option<Self> {
        let line = line.strip_prefix(OURS)?;
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        Some(match (word, rest) {
            ("LISTENING", "") => Self::Listening,
            ("UP", "") => Self::Up,
            ("ACTIVE", host) => Self::Active(crate::alias(host).ok()?.to_owned()),
            ("CLOSED", "") => Self::Closed,
            ("INPUT", "here") => Self::Here,
            ("INPUT", "away") => Self::Away,
            ("INPUT", "denied") => Self::Denied,
            ("LOST", rest) => {
                let (by, text) = rest.split_once(' ').unwrap_or((rest, ""));
                let (said, text) = (by == "said", text.to_owned());
                Self::Lost(Reason { said, text })
            }
            _ => return None,
        })
    }
}
impl fmt::Display for News {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(OURS)?;
        match self {
            Self::Listening => f.write_str("LISTENING"),
            Self::Up => f.write_str("UP"),
            Self::Active(host) => write!(f, "ACTIVE {host}"),
            Self::Closed => f.write_str("CLOSED"),
            Self::Here => f.write_str("INPUT here"),
            Self::Away => f.write_str("INPUT away"),
            Self::Denied => f.write_str("INPUT denied"),
            Self::Lost(reason) => {
                let by = if reason.said { "said" } else { "ssh" };
                let text = reason.text.lines().last().unwrap_or_default();
                write!(f, "LOST {by} {}", crate::printable(text))
            }
        }
    }
}

/// Gives each line to `to` until the writer ends.
pub fn lines(input: impl Read, mut to: impl FnMut(&str)) {
    let mut input = BufReader::new(input);
    let mut line = vec![];
    let mut rest = false;
    while input
        .by_ref()
        .take(LINE)
        .read_until(b'\n', &mut line)
        .is_ok_and(|n| n > 0)
    {
        let text = String::from_utf8_lossy(&line);
        // The rest of a long line comes from the other side and is no notice.
        let mark = if rest && text.starts_with(OURS) {
            " "
        } else {
            ""
        };
        to(format!("{mark}{text}").trim_end());
        rest = !line.ends_with(b"\n");
        line.clear();
    }
}
#[test]
fn the_rest_of_a_long_line_is_no_notice() {
    let mut sent = vec![0xff; 341];
    sent.extend(b"xPortRipple/LOST ssh forged\n");
    let mut shown = vec![];
    lines(&sent[..], |line| {
        shown.push(crate::printable(line).to_string())
    });
    let mut news = vec![];
    let heard = shown.join("\n") + "\nPortRipple/LISTENING\n";
    lines(heard.as_bytes(), |line| news.extend(News::parse(line)));
    assert_eq!(news, [News::Listening]);
}
/// Prints a line of the other side, unless it is a notice for a program.
pub fn show(line: &str) {
    if !line.starts_with(OURS) && !line.is_empty() {
        crate::eprint!("{}", crate::printable(line));
    }
}
/// The last lines of a process, which are read in the background.
pub struct Messages {
    kept: Arc<Mutex<VecDeque<String>>>,
    end: mpsc::Receiver<()>,
}
impl Messages {
    /// `each` also gets the lines, but only the first ones.
    pub fn read(
        input: impl Read + Send + 'static,
        mut each: impl FnMut(&str) + Send + 'static,
    ) -> Self {
        let kept = Arc::<Mutex<VecDeque<String>>>::default();
        let (open, end) = mpsc::channel();
        let keep = kept.clone();
        thread::spawn(move || {
            let _open: mpsc::Sender<()> = open;
            let mut count = 0;
            lines(input, |line| {
                if count < MANY {
                    count += 1;
                    each(line);
                }
                let mut kept = keep.lock().unwrap();
                if kept.len() == MANY {
                    kept.pop_front();
                }
                kept.push_back(line.to_owned());
            });
        });
        Self { kept, end }
    }
    /// Waits for the last lines of a process that ended.
    pub fn finish(&self) {
        // Another program can still hold the pipe open.
        let _ = self.end.recv_timeout(Duration::from_secs(1));
    }
    /// All that is kept, after the process ended.
    pub fn text(&self) -> String {
        self.finish();
        Vec::from(self.kept.lock().unwrap().clone()).join("\n")
    }
    /// Ends the process after this error, and says why the connection broke off.
    pub fn end(&self, mut child: Child, e: Option<&io::Error>) -> Reason {
        let (start, mut status) = (Instant::now(), None);
        // It ends a moment after its output.
        while e.is_some_and(|e| e.kind() != io::ErrorKind::TimedOut)
            && status.is_none()
            && start.elapsed() < Duration::from_millis(500)
        {
            thread::sleep(Duration::from_millis(5));
            status = child.try_wait().ok().flatten();
        }
        let _ = child.kill();
        let _ = child.wait();
        self.reason(status)
    }
    /// Why ssh or the other side failed, after it ended. Without a status it
    /// gave no answer in time.
    pub fn reason(&self, status: Option<ExitStatus>) -> Reason {
        judge(&self.text(), status)
    }
}
/// ssh itself fails with the status 255. PortRipple never does.
fn judge(text: &str, status: Option<ExitStatus>) -> Reason {
    let code = status.and_then(|s| s.code());
    let said = code.is_some_and(|code| code != 255);
    let line = match reason(text).unwrap_or_default() {
        _ if said && help(text) => crate::take::OLD,
        // What versions up to 0.4.7 say about a share that is gone.
        line if said && line.ends_with("(os error 2)") => crate::shares::REMOVED,
        line => line,
    };
    let text = crate::printable(line.trim());
    Reason { said, text }
}
/// The line that tells why something failed. ssh writes its own words last, and
/// its warnings about the key exchange start with two stars.
pub fn reason(text: &str) -> Option<&str> {
    let useful = |l: &&str| {
        let other = l.starts_with(OURS) || l.starts_with("** ");
        !other && !l.trim().is_empty()
    };
    text.lines().rev().find(useful)
}
/// Whether ssh says that the other side does not let this computer in, or that
/// it is a different computer.
pub fn unpaired(reason: &str) -> bool {
    let refused = ["Permission denied", "Host key verification failed"];
    refused.iter().any(|text| reason.contains(text))
}
/// Whether the other side answered with its help text. A version that does not
/// know a request does that, and so does 0.4.7 for a share that is paused.
pub fn help(text: &str) -> bool {
    text.contains("PortRipple: LAN")
}
/// Sends a request with ssh and reads an answer of at most `most` bytes. If ssh
/// or the other side fails, this returns why, and all that they said.
pub fn ask(
    command: &mut Command,
    request: &[u8],
    most: u64,
) -> io::Result<Result<Vec<u8>, (Reason, String)>> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let messages = Messages::read(child.stderr.take().unwrap(), |_| ());
    // A refusal closes the pipe early. The messages tell why.
    let _ = child.stdin.take().map(|mut i| i.write_all(request));
    let out = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let mut answer = vec![];
        let read = out.take(most).read_to_end(&mut answer);
        let _ = tx.send(read.map(|_| answer));
    });
    let start = Instant::now();
    let answer = rx.recv_timeout(LONGEST);
    while start.elapsed() < LONGEST {
        if let Some(status) = child.try_wait()? {
            return match answer {
                Ok(answer) if status.success() => Ok(Ok(answer?)),
                _ => Ok(Err((messages.reason(Some(status)), messages.text()))),
            };
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(Err(Default::default()))
}
#[test]
fn lines_are_cut_and_repaired() {
    let mut found = vec![];
    let input = [&b"one\r\n\xff two\n"[..], &[b'x'; 2000], b"\nend"].concat();
    lines(&input[..], |l| found.push(l.to_owned()));
    let long = ["x".repeat(1024), "x".repeat(976)];
    assert_eq!(found, ["one", "\u{fffd} two", &long[0], &long[1], "end"]);
}
#[test]
fn only_the_last_lines_are_kept() {
    let text = (0..500).map(|i| format!("{i}\n")).collect::<String>();
    let (tx, seen) = mpsc::channel();
    let messages = Messages::read(io::Cursor::new(text), move |l| {
        let _ = tx.send(l.to_owned());
    });
    let kept = messages.text();
    assert_eq!(kept.lines().count(), MANY);
    assert_eq!(reason(&kept), Some("499"));
    assert_eq!(seen.iter().count(), MANY);
    assert_eq!(reason("why\nPortRipple/CLOSED\n\n"), Some("why"));
    assert_eq!(reason("why\n** WARNING: a weak key\n"), Some("why"));
}
#[test]
fn news_survives_the_way_to_the_app() {
    let lost = |said, text: &str| {
        News::Lost(Reason {
            said,
            text: text.into(),
        })
    };
    for news in [
        News::Listening,
        News::Up,
        News::Active("desk".into()),
        News::Closed,
        News::Here,
        News::Away,
        News::Denied,
        lost(true, "This share is paused."),
        lost(false, "me@desk: Permission denied (publickey)."),
        lost(false, ""),
    ] {
        assert_eq!(News::parse(&news.to_string()), Some(news));
    }
    // Only one line, without control characters.
    let news = lost(true, "first\nlast\x1b[2J").to_string();
    assert_eq!(news, "PortRipple/LOST said last\u{fffd}[2J");
    for other in ["PortRipple/ACTIVE -oX", "PortRipple/IPP", "LISTENING", ""] {
        assert_eq!(News::parse(other), None, "{other}");
    }
}
#[cfg(unix)]
#[test]
fn ssh_and_the_other_side_fail_differently() {
    use std::os::unix::process::ExitStatusExt;
    let judge = |text: &str, code: i32| judge(text, Some(ExitStatus::from_raw(code << 8)));
    let denied = "me@desk: Permission denied (publickey).";
    assert!(judge(denied, 255).unpaired());
    // The other PortRipple can say the same about a file.
    let file = judge("Permission denied (os error 13)", 1);
    assert!(file.said && !file.unpaired());
    assert_eq!(judge("PortRipple/BUSY\nused", 1), Reason::said("used"));
    let old = "PortRipple/BUSY\nPortRipple: LAN device sharing\nMenu";
    assert_eq!(judge(old, 1).text, crate::take::OLD);
    let gone = judge("No such file or directory (os error 2)", 1);
    assert!(gone.withdrawn());
    let paused = "PortRipple/FIDO 1050:0406\nThe security key is paused after a wrong PIN.\n";
    assert!(judge(paused, 1).withdrawn());
    let error = io::Error::from(Reason::default());
    assert_eq!(error.to_string(), "The other computer does not answer.");
    assert_eq!(Reason::of(&error), Reason::default());
}
#[test]
fn time_passes_while_the_computer_sleeps() {
    let hour = Duration::from_secs(3600);
    let before = Since(Instant::now(), SystemTime::now() - hour);
    assert!(before.elapsed() >= hour);
    // Somebody can set the clock back.
    let ahead = Since(Instant::now(), SystemTime::now() + hour);
    assert!(ahead.elapsed() < Duration::from_secs(60));
}
#[test]
fn a_computer_that_wakes_up_starts_with_short_waits_again() {
    let hour = Duration::from_secs(3600);
    let far = Reason::default();
    let mut pace = Pace::new(Duration::from_secs(1));
    for _ in 0..5 {
        pace.after(&far);
    }
    assert_eq!(pace.after(&far).as_secs(), 10);
    // The network needs a moment after an hour of sleep.
    pace.last.as_mut().unwrap().0.1 -= hour;
    assert_eq!([(); 3].map(|()| pace.after(&far).as_secs()), [1, 2, 4]);
}
#[test]
fn a_share_that_was_removed_is_asked_for_less_often() {
    let second = Duration::from_secs(1);
    let mut pace = Pace::new(second);
    let mut wait = |reason: &Reason| pace.after(reason).as_secs();
    let (far, gone) = (Reason::default(), Reason::said(crate::shares::REMOVED));
    assert_eq!([(); 6].map(|()| wait(&far)), [1, 2, 4, 8, 10, 10]);
    assert_eq!([(); 4].map(|()| wait(&gone)), [10, 20, 40, 60]);
    // The computer answers, and then its network is gone.
    assert_eq!(wait(&far), 10);
    pace.reset();
    assert_eq!(pace.after(&far), second);
}
