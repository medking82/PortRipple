//! The app for a computer without a desktop: lists to choose from, with the
//! arrow keys in a terminal and with numbers everywhere else.
use crate::{
    attach,
    fido::Pause,
    input,
    lang::{self, Lang},
    model::{self, Kind, Row, State, Tunnel},
    pair, shares, storage,
};
#[cfg(unix)]
use std::io::{IsTerminal, Write};
#[cfg(unix)]
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(any(unix, test))]
#[derive(Clone, Copy, PartialEq, Debug)]
enum Key {
    Up,
    Down,
    First,
    Last,
    Enter,
    Back,
    Quit,
    Digit(usize),
    Erase,
    Text(char),
    None,
}
/// One key press as a terminal sends it.
#[cfg(any(unix, test))]
fn key(bytes: &[u8]) -> Key {
    match bytes {
        [] => Key::None,
        [3 | 4] => Key::Quit,
        [b'\r' | b'\n'] => Key::Enter,
        [0x1b] => Key::Back,
        [8 | 0x7f] => Key::Erase,
        [0x1b, b'[' | b'O', rest @ ..] => match rest {
            b"A" => Key::Up,
            b"B" => Key::Down,
            b"D" => Key::Back,
            b"C" => Key::Enter,
            b"H" | b"1~" => Key::First,
            b"F" | b"4~" => Key::Last,
            _ => Key::None,
        },
        [d @ b'1'..=b'9'] => Key::Digit(usize::from(d - b'0')),
        _ => std::str::from_utf8(bytes)
            .ok()
            .and_then(|s| s.chars().next())
            .filter(|c| !c.is_control())
            .map_or(Key::None, Key::Text),
    }
}

/// The user closed the menu.
struct Closed;
type Step<T> = Result<T, Closed>;

/// A terminal that shows one page at a time. It gets its old settings back when
/// this value ends.
#[cfg(unix)]
struct Screen {
    old: libc::termios,
}
/// The settings to restore if this program crashes while a page is shown.
#[cfg(unix)]
static SAVED: std::sync::Mutex<Option<libc::termios>> = std::sync::Mutex::new(None);
/// Somebody asked this program to end.
#[cfg(unix)]
static ENDED: AtomicBool = AtomicBool::new(false);
/// The menu ends its connections itself.
#[cfg(unix)]
pub static OPEN: AtomicBool = AtomicBool::new(false);
#[cfg(unix)]
extern "C" fn cancel(_: libc::c_int) {}
#[cfg(unix)]
extern "C" fn end(_: libc::c_int) {
    ENDED.store(true, Relaxed);
}
#[cfg(unix)]
impl Screen {
    /// The menu then closes as with Ctrl+C, so the terminal and the devices get
    /// back to normal.
    fn signals(interrupt: extern "C" fn(libc::c_int)) {
        let all = [
            (libc::SIGTERM, end as extern "C" fn(libc::c_int)),
            (libc::SIGHUP, end),
            (libc::SIGINT, interrupt),
        ];
        for (signal, action) in all {
            // SAFETY: the handlers store at most one atomic value.
            unsafe { libc::signal(signal, action as libc::sighandler_t) };
        }
    }
    fn restore(old: &libc::termios) {
        Self::put("\x1b[?7h\x1b[?25h\x1b[?1049l");
        // SAFETY: these are the settings that tcgetattr returned.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, old) };
    }
    fn open() -> Option<Self> {
        if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            return None;
        }
        // SAFETY: zero is valid for termios, and the pointers are valid for each call.
        unsafe {
            let mut old = std::mem::zeroed();
            if libc::tcgetattr(0, &mut old) != 0 {
                return None;
            }
            let mut raw = old;
            raw.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN);
            raw.c_iflag &= !(libc::IXON | libc::ICRNL);
            raw.c_cc[libc::VMIN] = 0;
            raw.c_cc[libc::VTIME] = 0;
            if libc::tcsetattr(0, libc::TCSANOW, &raw) != 0 {
                return None;
            }
            *SAVED.lock().unwrap() = Some(old);
            Self::signals(end);
            Self::put("\x1b[?1049h\x1b[?25l\x1b[?7l");
            Some(Self { old })
        }
    }
    fn put(text: &str) {
        let mut out = io::stdout().lock();
        let _ = out.write_all(text.as_bytes());
        let _ = out.flush();
    }
    /// Rows and columns.
    fn size() -> (usize, usize) {
        // SAFETY: the kernel fills the one structure that the pointer names.
        let size: libc::winsize = unsafe {
            let mut size = std::mem::zeroed();
            libc::ioctl(1, libc::TIOCGWINSZ, &mut size);
            size
        };
        match (size.ws_row, size.ws_col) {
            (0, _) | (_, 0) => (24, 80),
            (rows, columns) => (rows.into(), columns.into()),
        }
    }
    fn draw(lines: &[String]) {
        let mut text = String::from("\x1b[H");
        for line in lines {
            text += line;
            text += "\x1b[0m\x1b[K\r\n";
        }
        Self::put(&(text + "\x1b[J"));
    }
    /// Waits for one key, but not longer than `wait` milliseconds. An end of the
    /// input closes the menu.
    fn key(wait: i32) -> Key {
        let ready = |ms| {
            let mut poll = libc::pollfd {
                fd: 0,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid entry.
            unsafe { libc::poll(&mut poll, 1, ms) == 1 }
        };
        let byte = || {
            let mut b = 0u8;
            // SAFETY: room for the one byte that is asked for.
            (unsafe { libc::read(0, (&raw mut b).cast(), 1) } == 1).then_some(b)
        };
        // Short waits, so a signal just before one is not missed.
        while !ENDED.load(Relaxed) && !ready(if wait < 0 { 500 } else { wait }) {
            if wait >= 0 {
                return Key::None;
            }
        }
        if ENDED.load(Relaxed) {
            return Key::Quit;
        }
        let Some(first) = byte() else {
            return Key::Quit;
        };
        let mut bytes = vec![first];
        let more = match first {
            0xc0..=0xdf => 1,
            0xe0..=0xef => 2,
            0xf0..=0xf7 => 3,
            _ => 0,
        };
        for _ in 0..more {
            bytes.extend(ready(50).then(byte).flatten());
        }
        // A lone Esc has nothing behind it. Arrow keys send all bytes at once.
        if first == 0x1b && ready(50) {
            bytes.extend(byte());
            while bytes.len() < 8 && ready(50) {
                bytes.extend(byte());
                if bytes
                    .last()
                    .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'~')
                {
                    break;
                }
            }
        }
        key(&bytes)
    }
}
#[cfg(unix)]
impl Drop for Screen {
    fn drop(&mut self) {
        *SAVED.lock().unwrap() = None;
        Self::restore(&self.old);
        // A password question may follow. Ctrl+C then ends only that program.
        Self::signals(cancel);
    }
}
/// The part of a long list that fits, with the chosen line in it.
#[cfg(any(unix, test))]
fn window(at: usize, count: usize, room: usize) -> std::ops::Range<usize> {
    let room = room.max(1);
    let start = (at + 1)
        .saturating_sub(room)
        .min(count.saturating_sub(room));
    start..count.min(start + room)
}
/// Breaks lines between words, because the terminal cuts long ones. A text
/// without blanks breaks anywhere.
#[cfg(any(unix, test))]
fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines = vec![];
    for mut rest in text.lines() {
        loop {
            let mut used = 0;
            let over = rest.char_indices().find(|(_, c)| {
                // Chinese, Japanese and Korean letters take two columns.
                used += if *c < '\u{1100}' { 1 } else { 2 };
                used > columns.max(2)
            });
            let Some((end, c)) = over else { break };
            let blank = rest[..end + c.len_utf8()].rfind(' ');
            let end = blank.map_or(end, |at| at + 1);
            lines.push(rest[..end].trim_end().to_owned());
            rest = &rest[end..];
        }
        lines.push(rest.to_owned());
    }
    lines
}

struct Menu {
    dir: PathBuf,
    l: usize,
    /// The result of the last action, shown once.
    note: String,
    open: Vec<Tunnel>,
    #[cfg(unix)]
    screen: Option<Screen>,
}
impl Menu {
    #[cfg(unix)]
    fn keys(&self) -> bool {
        self.screen.is_some()
    }
    /// Runs something that may ask for a password in the terminal.
    fn plain<T>(&mut self, job: impl FnOnce(&mut Self) -> T) -> T {
        // SAFETY: geteuid has no preconditions.
        #[cfg(unix)]
        if self.keys() && unsafe { libc::geteuid() } != 0 {
            self.screen = None;
            let result = job(self);
            self.screen = Screen::open();
            return result;
        }
        job(self)
    }
    /// Ends the connections to this computer.
    fn close(&mut self, alias: &str) {
        let (gone, open) = std::mem::take(&mut self.open)
            .into_iter()
            .partition(|t| t.host == alias);
        self.open = open;
        self.end(gone);
    }
    fn end(&mut self, gone: Vec<Tunnel>) {
        if gone.iter().any(|t| t.attached.is_some()) {
            self.plain(|_| drop(gone));
        }
    }
    /// The position of the chosen line. None goes back.
    fn choose(&mut self, title: &str, hint: &str, items: &[String]) -> Step<Option<usize>> {
        let note = std::mem::take(&mut self.note);
        #[cfg(unix)]
        if self.keys() {
            let mut at = 0;
            loop {
                let (rows, columns) = Screen::size();
                let mut lines = vec![format!("\x1b[1m{title}"), String::new()];
                for text in [hint, &note] {
                    if !text.is_empty() {
                        // The end of a line also clears the last column.
                        lines.extend(wrap(text, columns - 1));
                        lines.push(String::new());
                    }
                }
                let room = rows.saturating_sub(lines.len() + 3);
                for i in window(at, items.len(), room) {
                    let mark = if i == at { "\x1b[7m › " } else { "   " };
                    lines.push(format!("{mark}{} ", items[i]));
                }
                lines.push(String::new());
                lines.push(format!("\x1b[2m{}", lang::MENU_KEYS[self.l]));
                Screen::draw(&lines);
                match Screen::key(-1) {
                    Key::Up => at = at.checked_sub(1).unwrap_or(items.len().max(1) - 1),
                    Key::Down => at = (at + 1) % items.len().max(1),
                    Key::First => at = 0,
                    Key::Last => at = items.len().max(1) - 1,
                    Key::Enter if at < items.len() => return Ok(Some(at)),
                    Key::Digit(n) if n <= items.len() => return Ok(Some(n - 1)),
                    Key::Back | Key::Erase => return Ok(None),
                    Key::Quit => return Err(Closed),
                    _ => {}
                }
            }
        }
        loop {
            crate::print!("\n{title}");
            for text in [hint, &note] {
                if !text.is_empty() {
                    crate::print!("{text}");
                }
            }
            for (i, item) in items.iter().enumerate() {
                crate::print!("{:3}  {item}", i + 1);
            }
            crate::print!("  0  {}", lang::BACK_LINK[self.l]);
            match Self::line()?.parse::<usize>() {
                Ok(0) => return Ok(None),
                Ok(n) if n <= items.len() => return Ok(Some(n - 1)),
                _ => {}
            }
        }
    }
    fn line() -> Step<String> {
        let mut text = String::new();
        match io::stdin().read_line(&mut text) {
            Ok(n) if n > 0 => Ok(text.trim().to_owned()),
            _ => Err(Closed),
        }
    }
    /// A line of text. None goes back.
    fn ask(&mut self, title: &str, hint: &str) -> Step<Option<String>> {
        #[cfg(unix)]
        if self.keys() {
            let mut text = String::new();
            loop {
                let lines = [
                    format!("\x1b[1m{title}"),
                    String::new(),
                    hint.to_owned(),
                    String::new(),
                    format!(" › {text}\x1b[7m \x1b[0m"),
                ];
                Screen::draw(&lines);
                match Screen::key(-1) {
                    Key::Text(c) if text.len() < 1024 => text.push(c),
                    Key::Digit(n) => text.push(char::from(b'0' + n as u8)),
                    Key::Erase => drop(text.pop()),
                    Key::Enter if !text.trim().is_empty() => {
                        return Ok(Some(text.trim().to_owned()));
                    }
                    Key::Back => return Ok(None),
                    Key::Quit => return Err(Closed),
                    _ => {}
                }
            }
        }
        crate::print!("\n{title}\n{hint}");
        Ok(Some(Self::line()?).filter(|s| !s.is_empty()))
    }
    fn busy(&self, text: &str) {
        #[cfg(unix)]
        if self.keys() {
            return Screen::draw(&[format!("\x1b[1m{text}")]);
        }
        crate::print!("{text}");
    }
    /// A warning, which has a colour in a terminal.
    fn amber(&self, text: &str) -> String {
        #[cfg(unix)]
        if self.keys() {
            return format!("\x1b[33m{text}\x1b[39m");
        }
        text.to_owned()
    }
    /// Keeps the result for the next page.
    fn tell<T>(&mut self, result: io::Result<T>, good: &str) -> Option<T> {
        match result {
            Ok(value) => {
                self.note = good.to_owned();
                Some(value)
            }
            Err(e) => {
                self.note = lang::error(&e, Lang(self.l));
                None
            }
        }
    }

    fn home(&mut self) -> Step<()> {
        loop {
            let l = self.l;
            let grants = model::grants(&self.dir).unwrap_or_default();
            let links = pair::links();
            let mut gone = vec![];
            for mut tunnel in std::mem::take(&mut self.open) {
                if tunnel.alive() {
                    self.open.push(tunnel);
                } else {
                    let why = lang::reason(&tunnel.reason(), Lang(l));
                    self.note = format!("{}: {why}", tunnel.label);
                    gone.push(tunnel);
                }
            }
            self.end(gone);
            let paused = Pause::read(&self.dir).map(|pause| self.amber(&pause.words(l)));
            let share = |g: &Row| {
                let detail = match &paused {
                    Some(state) if g.kind == Kind::Key => format!("{state}    {}", g.detail),
                    _ => g.detail.clone(),
                };
                format!("{}    {}    {detail}", lang::SERVER[l], g.title)
            };
            let mut items: Vec<_> = grants.iter().map(share).collect();
            items.extend(links.iter().map(|k| {
                let state = match self.open.iter().find(|t| t.host == k.alias) {
                    Some(t) => lang::state(&t.state(), Lang(l)),
                    None => {
                        let text = mounted(&self.dir, &k.alias, Lang(l));
                        text.lines().next().unwrap_or_default().to_owned()
                    }
                };
                let kind = kind_name(k.kind, l);
                format!("{}    {}    {kind}    {state}", lang::CLIENT[l], k.computer)
            }));
            let fixed = items.len();
            items.push(lang::ADD[l].into());
            items.push(lang::PAIR_IN[l].into());
            items.push(lang::NAMES[l].into());
            if cfg!(target_os = "linux") && Path::new("/etc/alpine-release").exists() {
                items.push(lang::KEEP_BOOT[l].into());
            }
            let title = format!("PortRipple {}", env!("CARGO_PKG_VERSION"));
            let Some(i) = self.choose(&title, "", &items)? else {
                return Ok(());
            };
            match i.checked_sub(fixed) {
                None if i < grants.len() => self.share(&grants[i])?,
                None => self.link(&links[i - grants.len()])?,
                Some(0) => self.add()?,
                Some(1) => self.join()?,
                Some(2) => {
                    let names = lang::NAMES.map(str::to_owned);
                    if let Some(i) = self.choose(lang::NAMES[l], "", &names)? {
                        self.l = i;
                        let saved =
                            crate::state_dir(&self.dir).and_then(|()| Lang(i).save(&self.dir));
                        self.tell(saved, "");
                    }
                }
                _ => {
                    #[cfg(target_os = "linux")]
                    {
                        let done = crate::usbhost::keep(&self.dir);
                        if let Some(left) = self.tell(done, lang::READY_DISK[l])
                            && !left.is_empty()
                        {
                            self.note = left;
                        }
                    }
                }
            }
        }
    }
    fn share(&mut self, row: &Row) -> Step<()> {
        let l = self.l;
        let name = row.title.clone();
        loop {
            let spec = shares::path(&self.dir, &name).and_then(shares::load);
            let spec = spec.unwrap_or_default();
            let movable = spec.starts_with("usbip ") || spec.starts_with("input ");
            let on = spec.ends_with(shares::SWITCHING);
            let mut items = vec![lang::PAIR_OUT[l].to_owned(), lang::REMOVE[l].into()];
            let mut hint = row.detail.clone();
            if movable {
                let mark = if on { "✓" } else { "–" };
                items.push(format!("{} {mark}", lang::SWITCHING[l]));
                hint = format!("{hint}\n{}: {}", lang::SWITCHING[l], lang::SWITCH_NOTE[l]);
            }
            if spec.starts_with("input ") {
                items.push(lang::GIVE[l].into());
                hint = format!("{hint}\n{}", lang::INPUT_NOTE[l]);
            }
            let paused = Pause::read(&self.dir).filter(|_| row.kind == Kind::Key);
            if let Some(pause) = &paused {
                items.push(lang::RESUME[l].into());
                hint = format!("{hint}\n{}", self.amber(&pause.words(l)));
            }
            let paired = pair::peers(&self.dir).map(|mut all| {
                all.retain(|p| p.share == name);
                all
            });
            let count = paired.as_ref().map_or("?".into(), |p| p.len().to_string());
            items.push(lang::PAIRED[l].replace("{}", &count));
            match self.choose(&name, &hint, &items)? {
                None => return Ok(()),
                Some(0) => self.invite(&name)?,
                Some(i) if i + 1 == items.len() => {
                    if let Some(peers) = self.tell(paired, "") {
                        self.unpair(&name, &peers)?;
                    }
                }
                Some(1) => {
                    let mut sure = vec![lang::REMOVE[l].into(), lang::CANCEL_REMOVE[l].into()];
                    if paired.is_ok_and(|p| !p.is_empty()) {
                        sure.push(format!("{}    {}", lang::REMOVE[l], lang::FORGET_THEM[l]));
                    }
                    let hint = format!("{}\n{}", lang::KEEP_FILES[l], lang::REMOVE_LIVE[l]);
                    let answer = self.choose(&name, &hint, &sure)?;
                    if matches!(answer, Some(0 | 2)) {
                        let removed = shares::remove(&self.dir, &name);
                        // Both run, also when the device cannot be given back.
                        let forgot = if removed.is_ok() && answer != Some(0) {
                            pair::unpair(&self.dir, &name, |_| true)
                        } else {
                            Ok(())
                        };
                        #[cfg(target_os = "linux")]
                        let removed = removed.and_then(|()| match spec.split(' ').nth(2) {
                            Some(bus) if spec.starts_with("usbip 3240 ") => {
                                crate::usbhost::release(&self.dir, bus)
                            }
                            _ => Ok(()),
                        });
                        self.tell(forgot.and(removed), "");
                        return Ok(());
                    }
                }
                Some(2) if paused.is_some() => {
                    let hint = format!("{}\n{}", lang::PIN_CHECK[l], lang::PIN_LIMIT[l]);
                    let sure = [lang::RESUME[l].into(), lang::CANCEL_REMOVE[l].into()];
                    if self.choose(&name, &hint, &sure)? == Some(0) {
                        let done = Pause::end(&self.dir);
                        self.tell(done, "");
                    }
                }
                Some(2) => {
                    let done = shares::set_switching(&self.dir, &name, !on);
                    self.tell(done, "");
                }
                _ => {
                    let choice = input::Choice::new(&self.dir, &name);
                    let (now, live) = choice.read();
                    let mark = |on: bool| if on { "✓" } else { " " };
                    let mut items = vec![format!("{} {}", mark(now.is_none()), lang::THIS_ONE[l])];
                    let peers = live.iter();
                    items.extend(peers.map(|p| format!("{} {}", mark(Some(p.0) == now), p.1)));
                    if let Some(i) = self.choose(lang::GIVE[l], "", &items)? {
                        let to = i.checked_sub(1).map(|i| live[i].0);
                        self.tell(choice.write(to), "");
                    }
                }
            }
        }
    }
    /// Lists the computers that are paired with a share, to remove one.
    fn unpair(&mut self, name: &str, peers: &[pair::Peer]) -> Step<()> {
        let l = self.l;
        let list = peers.iter().map(|p| (p.computer.clone(), p.end()));
        let hint = lang::PAIRED_LIST[l];
        let Some(i) = self.pick(name, hint, lang::NO_PAIRED[l], list.collect())? else {
            return Ok(());
        };
        let peer = &peers[i];
        let hint = lang::UNPAIR_NOTE[l].replace("{}", &peer.computer);
        let hint = format!("{hint}\n{}", lang::UNPAIR_LIVE[l]);
        let sure = [lang::UNPAIR[l].into(), lang::CANCEL_REMOVE[l].into()];
        let title = format!("{}    {}", peer.computer, peer.end());
        if self.choose(&title, &hint, &sure)? == Some(0) {
            let done = pair::unpair(&self.dir, name, |p| p == peer);
            self.tell(done, "");
        }
        Ok(())
    }
    /// Shows a code until another computer used it or the user goes back.
    fn invite(&mut self, name: &str) -> Step<()> {
        let l = self.l;
        let made = pair::invite(&self.dir, name);
        let Some(code) = self.tell(made, "") else {
            return Ok(());
        };
        #[cfg(unix)]
        if self.keys() {
            let lines = [
                format!("\x1b[1m{}", lang::P_INVITE[l]),
                String::new(),
                format!("   \x1b[1;7m {code} "),
                String::new(),
                lang::P_TRUST[l].into(),
                String::new(),
                format!("\x1b[2m{}", lang::MENU_KEYS[l]),
            ];
            Screen::draw(&lines);
            loop {
                if let Some(peer) = pair::finished(&self.dir) {
                    self.note = lang::P_ALLOWED[l].replace("{}", &peer);
                    return Ok(());
                }
                match Screen::key(300) {
                    Key::Back | Key::Enter => break,
                    Key::Quit => {
                        let _ = pair::close(&self.dir);
                        return Err(Closed);
                    }
                    _ => {}
                }
            }
            let _ = pair::close(&self.dir);
            return Ok(());
        }
        // The code stays valid after the menu ends, as with `pair invite`.
        crate::print!(
            "\n{}\n\n  {code}\n\n{}",
            lang::P_INVITE[l],
            lang::P_TRUST[l]
        );
        Ok(())
    }
    fn join(&mut self) -> Step<()> {
        let l = self.l;
        let Some(code) = self.ask(lang::PAIR_IN[l], lang::P_PASTE[l])? else {
            return Ok(());
        };
        self.busy(lang::CONNECTING[l]);
        match self.tell(pair::join(&code), "") {
            Some(link) => self.link(&link),
            None => Ok(()),
        }
    }
    fn link(&mut self, link: &pair::Link) -> Step<()> {
        let l = self.l;
        loop {
            let at = self.open.iter_mut().position(|t| t.host == link.alias);
            let on = at.is_some_and(|i| self.open[i].alive());
            let mut hint = format!("{}    {}", kind_name(link.kind, l), link.alias);
            if on && link.port != 0 {
                hint = format!("{hint}\n127.0.0.1:{}", link.port);
            }
            let state = at.filter(|_| on).map(|i| self.open[i].state());
            if let Some(state) = &state {
                hint = format!("{hint}\n{}", lang::state(state, Lang(l)));
            }
            if let Some(State::Lost(_, reason) | State::Away(Some(reason))) = &state {
                hint = format!("{hint}\n{}", lang::reason(reason, Lang(l)));
            }
            let folder = mounted(&self.dir, &link.alias, Lang(l));
            if !folder.is_empty() {
                hint = format!("{hint}\n{folder}");
            }
            let first = if on { lang::STOP[l] } else { lang::USE_HERE[l] };
            let mut items = vec![first.to_owned(), lang::FORGET[l].into()];
            match state {
                Some(State::Lost(..)) => items.push(lang::START[l].into()),
                Some(State::Away(_)) => items.push(lang::USE_HERE[l].into()),
                _ => {}
            }
            match self.choose(&link.computer, &hint, &items)? {
                None => return Ok(()),
                Some(0) if on => self.close(&link.alias),
                Some(2) => {
                    let found = self.open.iter_mut().find(|t| t.host == link.alias);
                    found.into_iter().for_each(Tunnel::again);
                }
                Some(0) => {
                    if link.kind == pair::Kind::Input {
                        let hint = lang::INPUT_ASK[l].replace("{}", &link.computer);
                        let sure = [lang::START[l].into(), lang::CANCEL_REMOVE[l].into()];
                        if self.choose(lang::INPUT[l], &hint, &sure)? != Some(0) {
                            continue;
                        }
                    }
                    self.close(&link.alias);
                    self.busy(lang::CONNECTING[l]);
                    let done = if link.kind == pair::Kind::Usb {
                        self.plain(|_| attach::open(link, Lang(l)))
                    } else {
                        attach::open(link, Lang(l))
                    };
                    if let Some(tunnel) = self.tell(done, lang::CONNECTED[l]) {
                        self.open.push(tunnel);
                    }
                }
                _ => {
                    let sure = [lang::FORGET[l].into(), lang::CANCEL_REMOVE[l].into()];
                    if self.choose(&link.computer, lang::FORGET_NOTE[l], &sure)? == Some(0) {
                        self.close(&link.alias);
                        let done = pair::forget(&self.dir, &link.alias);
                        self.tell(done, "");
                        return Ok(());
                    }
                }
            }
        }
    }
    fn add(&mut self) -> Step<()> {
        let l = self.l;
        let mut kinds = vec![
            (pair::Kind::Printer, lang::PRINTER[l]),
            (pair::Kind::Folder, lang::FILES[l]),
            (pair::Kind::Key, lang::SECURITY_KEY[l]),
        ];
        if cfg!(target_os = "linux") {
            kinds.insert(0, (pair::Kind::Usb, lang::USB_DEVICE[l]));
            kinds.insert(1, (pair::Kind::Input, lang::INPUT[l]));
        }
        let items: Vec<_> = kinds.iter().map(|k| k.1.to_owned()).collect();
        let Some(i) = self.choose(lang::P_CHOOSE[l], "", &items)? else {
            return Ok(());
        };
        let (kind, title) = kinds[i];
        let made = match kind {
            pair::Kind::Printer => {
                let hint = format!("{} (631)\n{}", lang::PORT[l], lang::QUEUES[l]);
                self.ask(title, &hint)?.map(|port| {
                    let name = free(&self.dir, &format!("printer-{port}"));
                    crate::port(&port).map_err(|_| io::Error::other(lang::BADPORT[l]))?;
                    shares::add(&self.dir, &name, &["ipp", &port]).map(|()| name)
                })
            }
            pair::Kind::Folder => self.folder(title)?,
            pair::Kind::Key => {
                self.busy(lang::WAIT[l]);
                let keys = model::devices(&[]).unwrap_or_default();
                let keys: Vec<_> = keys.into_iter().filter(|d| d.kind == Kind::Key).collect();
                let list = keys.iter().map(|d| (d.title.clone(), d.detail.clone()));
                self.pick(title, "", lang::EMPTY[l], list.collect())?
                    .map(|i| {
                        let spec: Vec<_> = keys[i].spec.iter().map(String::as_str).collect();
                        let name = free(&self.dir, &format!("key-{}", spec[1..].join("-")));
                        shares::add(&self.dir, &name, &spec).map(|()| name)
                    })
            }
            pair::Kind::Input => {
                let found = input::devices();
                let list = found.iter().map(|d| (d.name.clone(), d.id.clone()));
                let hint = lang::INPUT_NOTE[l];
                self.pick(title, hint, lang::NO_INPUT[l], list.collect())?
                    .map(|i| {
                        let (v, p) = found[i].id.split_once(':').ok_or_else(crate::invalid)?;
                        let name = free(&self.dir, &format!("input-{v}-{p}"));
                        shares::add(&self.dir, &name, &["input", v, p]).map(|()| name)
                    })
            }
            pair::Kind::Usb => {
                #[cfg(not(target_os = "linux"))]
                let made = None;
                #[cfg(target_os = "linux")]
                let made = {
                    use crate::usbhost;
                    let found = usbhost::list().unwrap_or_default();
                    let list = found
                        .iter()
                        .map(|d| (d.name.clone(), format!("{}    {}", d.id, d.bus)));
                    let hint = lang::USB_PICK[l];
                    self.pick(title, hint, lang::EMPTY[l], list.collect())?
                        .map(|i| {
                            let d = &found[i];
                            usbhost::share(&self.dir, d)
                        })
                };
                made
            }
        };
        if let Some(result) = made
            && let Some(name) = self.tell(result, "")
            && let Some(row) = model::grants(&self.dir)
                .unwrap_or_default()
                .into_iter()
                .find(|g| g.title == name)
        {
            return self.share(&row);
        }
        Ok(())
    }
    fn folder(&mut self, title: &str) -> Step<Option<io::Result<String>>> {
        let l = self.l;
        let Some(path) = self.ask(title, lang::FILES_NOTE[l])? else {
            return Ok(None);
        };
        let modes = [lang::FILES_RO[l].into(), lang::FILES_RW[l].into()];
        let Some(mode) = self.choose(&path, "", &modes)? else {
            return Ok(None);
        };
        let path = PathBuf::from(path);
        if !path.is_absolute() || !path.is_dir() {
            self.note = lang::FILES_PICK[l].into();
            return Ok(None);
        }
        let last = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("folder");
        let name: String = last
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(40)
            .collect();
        let name = name.trim_matches('-');
        let name = free(&self.dir, if name.is_empty() { "folder" } else { name });
        let made = storage::grant(&self.dir, &name, ["ro", "rw"][mode], &path);
        Ok(Some(made.map(|()| name)))
    }
    fn pick(
        &mut self,
        title: &str,
        hint: &str,
        none: &str,
        list: Vec<(String, String)>,
    ) -> Step<Option<usize>> {
        if list.is_empty() {
            self.note = none.to_owned();
            return Ok(None);
        }
        let items: Vec<_> = list.iter().map(|(a, b)| format!("{a}    {b}")).collect();
        self.choose(title, hint, &items)
    }
}
/// What a mounted folder says about itself, with its state in the first line.
fn mounted(dir: &Path, host: &str, l: Lang) -> String {
    #[cfg(feature = "desktop")]
    if let Some(mounted) = crate::mount::status::of(dir, host) {
        return mounted.words(l);
    }
    let _ = (dir, host, l);
    String::new()
}
fn kind_name(kind: pair::Kind, l: usize) -> &'static str {
    match kind {
        pair::Kind::Printer => lang::PRINTER[l],
        pair::Kind::Usb => lang::USB_DEVICE[l],
        pair::Kind::Key => lang::SECURITY_KEY[l],
        pair::Kind::Folder => lang::FILES[l],
        pair::Kind::Input => lang::INPUT[l],
    }
}
/// The name, or the name with a number when a share has it already.
pub fn free(dir: &Path, name: &str) -> String {
    let taken = |n: &String| dir.join(format!("share-{n}.conf")).exists();
    let numbered = (2..).map(|i| format!("{name}-{i}"));
    let mut names = std::iter::once(name.to_owned()).chain(numbered);
    names.find(|n| !taken(n)).unwrap_or_default()
}
/// The console of Linux has no glyphs for these scripts.
fn readable(l: Lang, term: &str) -> Lang {
    let missing = ["zh", "ja", "ko", "th", "hi"];
    let code = lang::CODES[l.0].split('-').next().unwrap_or_default();
    if term == "linux" && missing.contains(&code) {
        return Lang::detect("en");
    }
    l
}
pub fn run() -> io::Result<()> {
    let dir = crate::profile::default_dir()?;
    crate::private_dir(&dir)?;
    let term = std::env::var("TERM").unwrap_or_default();
    let mut menu = Menu {
        l: readable(Lang::load(&dir), &term).0,
        dir,
        note: String::new(),
        open: vec![],
        #[cfg(unix)]
        screen: Screen::open(),
    };
    #[cfg(unix)]
    {
        // The release build ends at once after a panic, without any cleanup.
        let report = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if let Ok(Some(old)) = SAVED.try_lock().map(|saved| *saved) {
                Screen::restore(&old);
            }
            report(info);
        }));
    }
    #[cfg(unix)]
    OPEN.store(true, Relaxed);
    let _ = menu.home();
    // Detaching may ask for a password, so the terminal is normal again first.
    #[cfg(unix)]
    drop(menu.screen.take());
    Ok(())
}

#[test]
fn keys_of_a_terminal() {
    for (bytes, expected) in [
        (&b"\x1b[A"[..], Key::Up),
        (b"\x1bOB", Key::Down),
        (b"\x1b", Key::Back),
        (b"\r", Key::Enter),
        (b"\x03", Key::Quit),
        (b"7", Key::Digit(7)),
        (b"0", Key::Text('0')),
        ("é".as_bytes(), Key::Text('é')),
        (b"\x1b[200~", Key::None),
        (b"\xff", Key::None),
    ] {
        assert_eq!(key(bytes), expected, "{bytes:?}");
    }
}
#[test]
fn the_chosen_line_is_always_visible() {
    for count in 1..12 {
        for room in 0..14 {
            for at in 0..count {
                let shown = window(at, count, room);
                assert!(shown.contains(&at), "{at} of {count} in {room}");
                assert!(shown.end <= count && shown.len() <= room.max(1));
            }
        }
    }
}
#[test]
fn a_long_text_breaks_between_words() {
    assert_eq!(wrap("one two three", 7), ["one two", "three"]);
    assert_eq!(wrap("one two\n\nthree", 9), ["one two", "", "three"]);
    assert_eq!(wrap("a /long/path", 6), ["a", "/long/", "path"]);
    // These letters take two columns.
    assert_eq!(wrap("一二三四五", 5), ["一二", "三四", "五"]);
    assert_eq!(wrap("一二", 0), ["一", "二"]);
}
#[test]
fn the_linux_console_gets_readable_text() {
    assert!(readable(Lang(0), "linux").0 == 2);
    assert!(readable(Lang(7), "linux").0 == 7);
    assert!(readable(Lang(0), "xterm-256color").0 == 0);
}
