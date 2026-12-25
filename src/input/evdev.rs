//! Reads one keyboard, mouse or receiver on Linux. Each connected computer has
//! its own process. A small file names the process that has the devices. While
//! it names nobody, they work on this computer.
use super::{AWAY, BACK, Back, Choice, DENIED, HERE, KEY, MOVE, NOTE, PING, TAKE, message};
use crate::shares::Grant;
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
const TICK: Duration = Duration::from_millis(100);
/// The client answers every second.
const SILENCE: Duration = Duration::from_secs(6);
const SETTLE: Duration = Duration::from_secs(5);
/// Nobody uses devices that rest for this long.
const REST: Duration = Duration::from_secs(2);
const EVENT: usize = size_of::<libc::input_event>();
const KEYS: usize = 96;

/// `_IOC(_IOC_READ, 'E', number, size)`
const fn get(number: u32, size: usize) -> u32 {
    2 << 30 | (size as u32) << 16 | 0x45 << 8 | number
}
fn ioctl(file: &File, request: u32, data: &mut [u8]) -> io::Result<()> {
    // SAFETY: the kernel writes at most the size that the request holds, and
    // every caller passes a buffer of that size.
    match unsafe { libc::ioctl(file.as_raw_fd(), request as _, data.as_mut_ptr()) } {
        n if n < 0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}
struct Device {
    /// Where it is plugged in.
    place: Vec<u8>,
    file: File,
    /// The wheel also reports parts of a step.
    fine: bool,
    grabbed: bool,
}
impl Device {
    fn grab(&mut self, on: bool) -> io::Result<()> {
        if self.grabbed != on {
            // SAFETY: EVIOCGRAB takes a number, not a pointer.
            let n = unsafe { libc::ioctl(self.file.as_raw_fd(), 0x4004_4590 as _, i32::from(on)) };
            if n < 0 {
                return Err(io::Error::last_os_error());
            }
            self.grabbed = on;
        }
        Ok(())
    }
    fn idle(&self) -> bool {
        let mut down = [0; KEYS];
        ioctl(&self.file, get(0x18, KEYS), &mut down).is_ok() && down.iter().all(|b| *b == 0)
    }
}
/// Every part of the one device with these IDs. A receiver often has a
/// keyboard and a mouse part. Skips files in `seen`, because opening and closing
/// them all takes long enough to disturb a movement.
fn open(vendor: u16, product: u16, seen: &mut BTreeSet<PathBuf>) -> io::Result<Vec<Device>> {
    let (mut found, mut place, mut closed) = (vec![], None, false);
    for entry in fs::read_dir("/dev/input")? {
        let path = entry?.path();
        let name = path.file_name().and_then(|n| n.to_str());
        if !name.is_some_and(|n| n.starts_with("event")) || seen.contains(&path) {
            continue;
        }
        let mut options = OpenOptions::new();
        let options = options.read(true).custom_flags(libc::O_NONBLOCK);
        let file = match options.open(&path) {
            Ok(file) => file,
            Err(e) => {
                closed |= e.kind() == io::ErrorKind::PermissionDenied;
                continue;
            }
        };
        seen.insert(path);
        let mut id = [0; 8];
        if ioctl(&file, get(0x02, 8), &mut id).is_err()
            || id[2..4] != vendor.to_ne_bytes()
            || id[4..6] != product.to_ne_bytes()
        {
            continue;
        }
        let (mut kinds, mut axes) = ([0; 4], [0; 2]);
        ioctl(&file, get(0x20, 4), &mut kinds)?;
        // Keys or movement, but no touch surface with positions.
        if kinds[0] & 0b110 == 0 || kinds[0] & 0b1000 != 0 && kinds[0] & 0b100 == 0 {
            continue;
        }
        if kinds[0] & 0b100 != 0 {
            ioctl(&file, get(0x22, 2), &mut axes)?;
        }
        // "usb-0000:00:14.0-2/input1": the parts of one device share the front.
        let mut phys = [0; 128];
        let _ = ioctl(&file, get(0x07, 128), &mut phys);
        let end = phys.iter().position(|b| *b == b'/' || *b == 0);
        let front = phys[..end.unwrap_or(128)].to_vec();
        if place.get_or_insert_with(|| front.clone()) != &front {
            return Err(io::Error::other("Two input devices have this ID."));
        }
        found.push(Device {
            place: front,
            file,
            fine: axes[1] & 0b1000 != 0,
            grabbed: false,
        });
    }
    match found.len() {
        0 if closed => Err(io::Error::other(
            "This account cannot read input devices. Add it to the group \"input\" and sign in again.",
        )),
        0 => Err(io::Error::other(crate::shares::UNPLUGGED_INPUT)),
        _ => Ok(found),
    }
}
pub fn check(vendor: u16, product: u16) -> io::Result<()> {
    open(vendor, product, &mut BTreeSet::new()).map(drop)
}

/// Tap Right Ctrl or Scroll Lock twice, or hold both mouse buttons for a
/// second, to go to the next computer.
#[derive(Default)]
struct Gesture {
    tapped: Option<(u16, Instant)>,
    down: Option<u16>,
    buttons: [bool; 2],
    both: Option<Instant>,
}
impl Gesture {
    fn key(&mut self, code: u16, value: i32, now: Instant) -> bool {
        if let 272 | 273 = code {
            self.buttons[usize::from(code - 272)] = value != 0;
            self.both = self.buttons.iter().all(|b| *b).then_some(now);
        }
        match (code, value) {
            (97 | 70, 1) => {
                self.down = Some(code);
                self.tapped = self.tapped.filter(|t| {
                    t.0 == code && now.duration_since(t.1) < Duration::from_millis(400)
                });
                false
            }
            (_, 0) if self.down == Some(code) => {
                self.down = None;
                let twice = self.tapped.is_some();
                self.tapped = (!twice).then_some((code, now));
                twice
            }
            (_, 2) if self.down == Some(code) => false,
            // Right Ctrl as part of a shortcut does not count.
            (_, 0) => false,
            _ => {
                (self.down, self.tapped) = (None, None);
                false
            }
        }
    }
    fn held(&mut self, now: Instant) -> bool {
        let held = self
            .both
            .is_some_and(|t| now.duration_since(t) >= Duration::from_secs(1));
        if held {
            self.both = None;
        }
        held
    }
}

/// Never waits: a client that reads nothing must not keep the devices.
fn send(bytes: &[u8]) -> io::Result<()> {
    for part in bytes.chunks(4096) {
        let mut poll = libc::pollfd {
            fd: 1,
            events: libc::POLLOUT,
            revents: 0,
        };
        // SAFETY: one valid entry. After POLLOUT, a pipe takes 4096 bytes at once.
        let n = unsafe {
            if libc::poll(&mut poll, 1, 2000) == 1 && poll.revents & libc::POLLOUT != 0 {
                libc::write(1, part.as_ptr().cast(), part.len())
            } else {
                -1
            }
        };
        if n != part.len() as isize {
            return Err(io::Error::other("The other computer does not answer."));
        }
    }
    Ok(())
}
/// The bytes of whole events that are ready. None when the device is gone.
fn events(file: &mut File) -> Option<Vec<libc::input_event>> {
    let mut buf = [0; EVENT * 64];
    let n = match file.read(&mut buf) {
        Ok(0) => return None,
        Ok(n) => n,
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => 0,
        Err(_) => return None,
    };
    let whole = buf[..n].as_chunks::<EVENT>().0.iter();
    // SAFETY: the kernel writes whole events, and any bytes are a valid one.
    let event =
        |b: &[u8; EVENT]| unsafe { b.as_ptr().cast::<libc::input_event>().read_unaligned() };
    Some(whole.map(event).collect())
}
/// The messages of some events. `held` follows what the client has down.
fn encode(list: &[libc::input_event], fine: bool, held: &mut Vec<u16>, out: &mut Vec<u8>) {
    for e in list {
        match (e.type_, e.code) {
            // The kernel lost events, so nobody knows which keys are down.
            (0, 3) => release(held, out),
            (1, code) => {
                // A key that went down for somebody else is not ours to repeat.
                if e.value != 1 && !held.contains(&code) {
                    continue;
                }
                held.retain(|c| *c != code);
                if e.value != 0 {
                    held.push(code);
                }
                out.extend(message(KEY, code, e.value));
            }
            (2, 6 | 8) if fine => {}
            (2, 0 | 1 | 6 | 8 | 11 | 12) => out.extend(message(MOVE, e.code, e.value)),
            _ => {}
        }
    }
}
fn release(held: &mut Vec<u16>, out: &mut Vec<u8>) {
    for code in held.drain(..) {
        out.extend(message(KEY, code, 0));
    }
}

pub fn serve(
    vendor: u16,
    product: u16,
    dir: &Path,
    share: &str,
    mut grant: Grant,
) -> io::Result<()> {
    let mut seen = BTreeSet::new();
    let mut devices = open(vendor, product, &mut seen)?;
    crate::eprint!("PortRipple/INPUT {vendor:04x}:{product:04x}");
    let me = std::process::id();
    let choice = Choice::new(dir, share);
    let (mut gesture, mut held) = (Gesture::default(), vec![]);
    let (mut mine, mut watch) = (false, false);
    let start = Instant::now();
    let (mut checked, mut pinged, mut heard) = (None::<Instant>, None::<Instant>, start);
    // The parts of a receiver appear one after another, so look a bit longer.
    let (mut retry, mut until) = (start, start + SETTLE);
    let (mut refused, mut looked) = (0, start);
    // The last movement here, while a computer waits for its devices.
    let (mut waits, mut noted) = (None::<Instant>, None::<Instant>);
    loop {
        let now = Instant::now();
        let mut out = vec![];
        if now - looked >= Grant::BEAT {
            looked = now;
            if !grant.stands() {
                release(&mut held, &mut out);
                out.extend(message(AWAY, 0, 0));
                return send(&out);
            }
        }
        if waits.is_some_and(|moved| now - moved >= REST) {
            waits = None;
            if choice.back(me) == Back::WhenIdle {
                choice.write(Some(me))?;
                checked = None;
            }
        }
        if checked.is_none_or(|t| now - t >= TICK) {
            checked = Some(now);
            let (active, live) = choice.read();
            let chosen = active == Some(me);
            let before = (mine, watch);
            // While nobody has the devices, one process looks for the gesture.
            watch = active.is_none() && live.first().is_some_and(|l| l.0 == me);
            // A key that is down must first come up where it went down.
            if chosen && !devices.is_empty() && (mine || devices.iter().all(Device::idle)) {
                let mut taken = true;
                // Also a part that appeared later.
                for d in devices.iter_mut().filter(|d| !d.grabbed) {
                    if d.idle() {
                        taken &= d.grab(true).is_ok();
                        events(&mut d.file);
                    }
                }
                if taken {
                    refused = 0;
                    if !mine {
                        mine = true;
                        out.extend(message(HERE, 0, 0));
                    }
                } else {
                    // The last user may need a moment. Until then every part
                    // works here, not only some of them.
                    refused += 1;
                    if !mine {
                        for d in &mut devices {
                            let _ = d.grab(false);
                        }
                    }
                    if refused > 20 {
                        choice.write(None)?;
                        return Err(io::Error::other(
                            "Another program on the sharing computer keeps this device for itself.",
                        ));
                    }
                }
            } else if !chosen && (mine || devices.iter().any(|d| d.grabbed)) {
                release(&mut held, &mut out);
                if mine {
                    out.extend(message(AWAY, 0, 0));
                }
                mine = false;
                for d in &mut devices {
                    let _ = d.grab(false);
                }
            }
            if !mine {
                noted = None;
            } else if noted.is_none_or(|t| now - t >= NOTE) {
                noted = Some(now);
                choice.note(me)?;
            }
            // Events that nobody watched are missing in the old state.
            if (mine, watch) != before {
                gesture = Gesture::default();
            }
        }
        if pinged.is_none_or(|t| now - t >= Duration::from_secs(1)) {
            pinged = Some(now);
            out.extend(message(PING, 0, 0));
        }
        if !out.is_empty() {
            send(&out)?;
        }
        if now - heard > SILENCE {
            return Err(io::Error::other("The other computer does not answer."));
        }
        if now >= retry && (devices.is_empty() || now < until) {
            // Somebody plugged the receiver in again.
            retry = now + Duration::from_millis(500);
            if devices.is_empty() {
                until = now + SETTLE;
                seen.clear();
            }
            for d in open(vendor, product, &mut seen).unwrap_or_default() {
                if devices.first().is_none_or(|first| first.place == d.place) {
                    devices.push(d);
                }
            }
        }

        let mut polls: Vec<_> = [0]
            .into_iter()
            .chain(devices.iter().map(|d| d.file.as_raw_fd()))
            .map(|fd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            })
            .collect();
        // SAFETY: the pointer and the length belong to one live vector.
        let n = unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as _, TICK.as_millis() as _) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        let now = Instant::now();
        if polls[0].revents != 0 {
            let mut buf = [0u8; 64];
            // SAFETY: the buffer has 64 bytes. poll says that reading does not wait.
            let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
            if n <= 0 {
                return Ok(());
            }
            heard = now;
            let words = &buf[..n as usize];
            if words.contains(&TAKE) {
                waits = None;
                if choice.may_take(me, crate::shares::switching(dir, share)) {
                    choice.write(Some(me))?;
                } else {
                    send(&message(DENIED, 0, 0))?;
                }
                checked = None;
            } else if words.contains(&BACK) && !mine {
                match choice.back(me) {
                    Back::Now => {
                        choice.write(Some(me))?;
                        checked = None;
                    }
                    found => {
                        waits = (found == Back::WhenIdle).then_some(now);
                        send(&message(AWAY, 0, 0))?;
                    }
                }
            }
        }
        let (mut out, mut gone, mut tap) = (vec![], false, false);
        for d in &mut devices {
            let Some(list) = events(&mut d.file) else {
                gone = true;
                continue;
            };
            if mine || watch {
                for e in list.iter().filter(|e| e.type_ == 1) {
                    tap |= gesture.key(e.code, e.value, now);
                }
            }
            if waits.is_some() && !list.is_empty() {
                // A person whose pointer is gone moves the mouse. One who types
                // or clicks works here.
                let pressed = list.iter().any(|e| e.type_ == 1 && e.value == 1);
                waits = (!pressed).then_some(now);
            }
            if mine && d.grabbed {
                encode(&list, d.fine, &mut held, &mut out);
            }
        }
        let held_down = (mine || watch) && gesture.held(now);
        if gone {
            devices.clear();
            gesture = Gesture::default();
            release(&mut held, &mut out);
            // When it returns, it starts like a device that was just chosen.
            if mine {
                mine = false;
                out.extend(message(AWAY, 0, 0));
            }
        }
        if !out.is_empty() {
            send(&out)?;
        }
        if (tap || held_down) && crate::shares::switching(dir, share) {
            choice.next()?;
            checked = None;
        } else if tap && mine {
            choice.write(None)?;
            checked = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn event(type_: u16, code: u16, value: i32) -> libc::input_event {
        // SAFETY: zero is valid for every field.
        let mut e: libc::input_event = unsafe { std::mem::zeroed() };
        (e.type_, e.code, e.value) = (type_, code, value);
        e
    }
    #[test]
    fn only_complete_presses_are_sent() {
        let (mut held, mut out) = (vec![], vec![]);
        // Enter went down before the switch and comes up after it.
        let list = [
            event(1, 28, 2),
            event(1, 28, 0),
            event(4, 4, 7),
            event(1, 30, 1),
            event(2, 8, 1),
            event(2, 11, 120),
            event(0, 0, 0),
        ];
        encode(&list, true, &mut held, &mut out);
        assert_eq!(out, [message(KEY, 30, 1), message(MOVE, 11, 120)].concat());
        out.clear();
        encode(&[event(0, 3, 0)], true, &mut held, &mut out);
        assert_eq!(out, message(KEY, 30, 0));
        assert!(held.is_empty());
    }
    #[test]
    fn only_a_double_tap_switches() {
        let at = |ms| Duration::from_millis(ms);
        let run = |keys: &[(u16, i32, u64)]| {
            let (mut g, t) = (Gesture::default(), Instant::now());
            keys.iter().any(|(c, v, ms)| g.key(*c, *v, t + at(*ms)))
        };
        assert!(run(&[(97, 1, 0), (97, 0, 60), (97, 1, 200), (97, 0, 260)]));
        // Two different keys, too slow, and a shortcut in between.
        assert!(!run(&[(97, 1, 0), (97, 0, 60), (70, 1, 200), (70, 0, 260)]));
        assert!(!run(&[(97, 1, 0), (97, 0, 60), (97, 1, 900), (97, 0, 960)]));
        assert!(!run(&[
            (97, 1, 0),
            (46, 1, 20),
            (46, 0, 40),
            (97, 0, 60),
            (97, 1, 200),
            (97, 0, 260)
        ]));
        let (mut g, t) = (Gesture::default(), Instant::now());
        g.key(272, 1, t);
        assert!(!g.held(t + at(2000)));
        g.key(273, 1, t);
        assert!(!g.held(t + at(900)));
        assert!(g.held(t + at(1000)));
        assert!(!g.held(t + at(3000)));
    }
}
