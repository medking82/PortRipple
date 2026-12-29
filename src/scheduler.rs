// Only an explicit set of interchangeable, pinned SSH grants is eligible.
// Decide before passing any local input. A failed stream is never replayed.
use crate::messages::{self, Messages, News, Pace, Reason};
use std::{
    io,
    process::Child,
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ipp,
    Usb,
    /// What a local port can lead to.
    Port,
    #[cfg(any(target_os = "linux", all(windows, feature = "desktop"), test))]
    Fido,
}

impl Kind {
    fn accepts(self, line: &str) -> Option<String> {
        match self {
            Self::Port => Self::Ipp.accepts(line).or_else(|| Self::Usb.accepts(line)),
            Self::Ipp if line == "PortRipple/IPP" => Some(String::new()),
            Self::Usb => line
                .strip_prefix("PortRipple/USBIP ")
                .filter(|s| !s.is_empty())
                .map(String::from),
            #[cfg(any(target_os = "linux", all(windows, feature = "desktop"), test))]
            Self::Fido => line
                .strip_prefix("PortRipple/FIDO ")
                .filter(|id| {
                    id.len() == 9
                        && id.as_bytes()[4] == b':'
                        && id
                            .bytes()
                            .enumerate()
                            .all(|(i, b)| i == 4 || b.is_ascii_hexdigit())
                        && !id.eq_ignore_ascii_case("f00d:0001")
                })
                .map(String::from),
            _ => None,
        }
    }
}
struct Health {
    preferred: usize,
    retry: Vec<Option<Instant>>,
}
pub struct Pool {
    hosts: Vec<String>,
    health: Mutex<Health>,
}
impl Pool {
    pub fn new(value: &str) -> io::Result<Self> {
        let saved = value
            .strip_prefix('@')
            .map(crate::agent::load_pool)
            .transpose()?;
        let value = saved.as_deref().unwrap_or(value);
        let mut hosts = Vec::<String>::new();
        for h in value.split(',') {
            let h = crate::alias(h.trim())?;
            if hosts.len() >= 8 || h.len() > 128 || hosts.iter().any(|x| x.eq_ignore_ascii_case(h))
            {
                return Err(crate::invalid());
            }
            hosts.push(h.to_owned());
        }
        Ok(Self {
            health: Mutex::new(Health {
                preferred: 0,
                retry: vec![None; hosts.len()],
            }),
            hosts,
        })
    }
    fn order(&self) -> Vec<usize> {
        let health = self.health.lock().unwrap();
        let now = Instant::now();
        let n = self.hosts.len();
        let mut ids: Vec<_> = (0..n).map(|i| (i + health.preferred) % n).collect();
        ids.sort_by_key(|&i| health.retry[i].filter(|t| *t > now));
        ids
    }
    pub fn failed(&self, i: usize) {
        let mut h = self.health.lock().unwrap();
        h.retry[i] = Some(Instant::now() + Duration::from_secs(10));
        if h.preferred == i {
            h.preferred = (i + 1) % self.hosts.len();
        }
    }
    /// If all of them fail, the error is that of the last one. One that can work
    /// again counts more than a pairing that is gone.
    pub fn select<T>(
        &self,
        mut connect: impl FnMut(&str) -> io::Result<T>,
    ) -> io::Result<(usize, T)> {
        let mut last = None;
        for i in self.order() {
            match connect(&self.hosts[i]) {
                Ok(value) => {
                    let mut h = self.health.lock().unwrap();
                    h.retry[i] = None;
                    h.preferred = i;
                    return Ok((i, value));
                }
                Err(e) => {
                    self.failed(i);
                    if last.is_none() || !Reason::of(&e).unpaired() {
                        last = Some(e);
                    }
                }
            }
        }
        Err(last.unwrap_or_else(crate::invalid))
    }
    /// Starts a session with the first computer that has the share.
    pub fn ready(&self, kind: Kind) -> io::Result<(usize, Session)> {
        // Only a single one gets the time that ssh needs to give up.
        let limit = if self.hosts.len() == 1 { 12 } else { 7 };
        self.select(|host| ready(host, kind, Duration::from_secs(limit)))
    }
    #[cfg(windows)]
    pub fn any(&self, test: impl FnMut(&String) -> bool) -> bool {
        self.hosts.iter().any(test)
    }
    pub fn host(&self, i: usize) -> &str {
        &self.hosts[i]
    }
}

/// A connection whose other side has said that it has the share.
pub struct Session {
    pub child: Child,
    pub messages: Messages,
    /// Which device it is, if that can differ.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub id: String,
}
fn ready(host: &str, kind: Kind, limit: Duration) -> io::Result<Session> {
    let mut child = crate::direct(host)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let mut greeting = Some(tx);
    let messages = Messages::read(child.stderr.take().unwrap(), move |line| {
        // What comes later is about the open connection.
        if greeting.is_none() {
            messages::show(line);
        } else if line.starts_with(messages::OURS)
            && let Some(tx) = greeting.take()
        {
            let _ = tx.send(match kind.accepts(line) {
                Some(id) => Ok(id),
                None if line == "PortRipple/BUSY" => Err(crate::take::IN_USE),
                None => Err("This is not the expected kind of share."),
            });
        }
    });
    let reason = match rx.recv_timeout(limit) {
        Ok(Ok(id)) => {
            return Ok(Session {
                child,
                messages,
                id,
            });
        }
        Ok(Err(text)) => Err(text),
        Err(mpsc::RecvTimeoutError::Disconnected) => Ok(child.wait().ok()),
        Err(mpsc::RecvTimeoutError::Timeout) => Ok(None),
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(match reason {
        Ok(status) => messages.reason(status).into(),
        Err(text) => Reason::said(text).into(),
    })
}
/// Logs in without using the share, so that the app can say whether it works.
/// It tries again until that succeeds, and again after a use of it failed.
pub fn check(pool: &Pool, kind: Kind, failed: &mpsc::Receiver<()>) {
    loop {
        let mut pace = Pace::new(Duration::from_secs(3));
        loop {
            match pool.ready(kind) {
                Ok((i, mut session)) => {
                    let _ = session.child.kill();
                    let _ = session.child.wait();
                    News::Active(pool.host(i).to_owned()).tell();
                    break;
                }
                Err(e) => {
                    let reason = Reason::of(&e);
                    // Only pairing again helps.
                    if reason.unpaired() {
                        News::Lost(reason).tell();
                        std::process::exit(1);
                    }
                    let wait = pace.after(&reason);
                    News::Lost(reason).tell();
                    messages::nap(wait);
                }
            }
        }
        if failed.recv().is_err() {
            return;
        }
        while failed.try_recv().is_ok() {}
    }
}

/// Keeps a security key of another computer connected to a local socket that
/// makes a virtual key. `owner` names the lock of that socket.
#[cfg(target_os = "linux")]
pub fn key(hosts: &str, socket: &std::path::Path, owner: &str) -> io::Result<()> {
    use std::os::unix::net::UnixStream;
    let pool = Pool::new(hosts)?;
    let dir = crate::profile::default_dir()?;
    crate::private_dir(&dir)?;
    let _owner = crate::lease(&dir, owner)?;
    let mut pace = Pace::new(Duration::from_secs(1));
    let mut closed = 0;
    loop {
        let error = match pool.ready(Kind::Fido) {
            Ok((i, mut session)) => {
                // Opening a new local device invalidates every previous CTAPHID channel.
                let local = match UnixStream::connect(socket) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = session.child.kill();
                        let _ = session.child.wait();
                        return Err(io::Error::other(format!("{NO_LOCAL} {e}")));
                    }
                };
                let guard = crate::remote::publish(&dir, pool.host(i), &session.id).ok();
                News::Active(pool.host(i).to_owned()).tell();
                let start = Instant::now();
                let result = crate::bridge(local, session.child, session.messages);
                drop(guard);
                pool.failed(i);
                let short = start.elapsed() < Duration::from_secs(3);
                if !short {
                    pace.reset();
                }
                match result {
                    // The other side only ends after this one.
                    Ok(()) if short && closed >= 4 => return Err(io::Error::other(NO_LOCAL)),
                    Ok(()) => {
                        closed = if short { closed + 1 } else { 0 };
                        io::Error::other(NO_LOCAL)
                    }
                    Err(e) => e,
                }
            }
            Err(e) => e,
        };
        let reason = Reason::of(&error);
        let wait = pace.after(&reason);
        if messages::app() {
            // Somebody has to pair the computers again.
            if reason.unpaired() {
                return Err(error);
            }
            News::Lost(reason).tell();
        } else {
            crate::eprint!("PortRipple: {error}");
        }
        messages::nap(wait);
    }
}
#[cfg(target_os = "linux")]
const NO_LOCAL: &str = "The virtual security key of this computer does not answer.";
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_explicit_aliases() {
        for s in [
            "",
            "-o",
            "a,a",
            "a,A",
            "a,,b",
            "me@host",
            "a,b,c,d,e,f,g,h,i",
        ] {
            assert!(Pool::new(s).is_err());
        }
        assert_eq!(Pool::new("one, two").unwrap().host(1), "two");
    }
    #[test]
    fn wrong_grant_or_loop_is_rejected() {
        assert!(Kind::Ipp.accepts("PortRipple/FIDO 1050:0406").is_none());
        assert!(Kind::Fido.accepts("PortRipple/FIDO F00D:0001").is_none());
        assert!(Kind::Fido.accepts("PortRipple/FIDO 1050:0406").is_some());
    }
    #[test]
    fn sticky_failover_and_recovery() {
        let p = Pool::new("a,b,c").unwrap();
        let (i, _) = p
            .select(|h| {
                if h == "b" {
                    Ok(())
                } else {
                    Err(crate::invalid())
                }
            })
            .unwrap();
        assert_eq!(i, 1);
        assert_eq!(p.order()[0], 1);
        p.failed(i);
        assert_eq!(p.order()[0], 2);
        assert!(p.select::<()>(|_| Err(crate::invalid())).is_err());
        assert_eq!(
            p.select(|h| if h == "a" {
                Ok(())
            } else {
                Err(crate::invalid())
            })
            .unwrap()
            .0,
            0
        );
    }
}

#[cfg(all(test, target_os = "linux", feature = "desktop"))]
#[test]
fn fresh_key_socket_on_switch() {
    use std::{
        fs,
        io::{Read, Write},
        os::unix::{fs::PermissionsExt, net::UnixListener},
        process::Command,
        thread,
    };
    if let Some(path) = std::env::var_os("PR_TEST_SOCKET") {
        key("key1,key2", std::path::Path::new(&path), "key-auto").unwrap();
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let socket = t.path().join("test.sock");
    let server = UnixListener::bind(&socket).unwrap();
    server.set_nonblocking(true).unwrap();
    let ssh = t.path().join("ssh");
    fs::write(
        &ssh,
        r#"#!/bin/sh
for host do :; done
echo "PortRipple/FIDO 1050:0406" >&2
IFS= read -r line || exit 1
echo "$host $line"
"#,
    )
    .unwrap();
    fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
    let mut worker = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "scheduler::fresh_key_socket_on_switch"])
        .env("HOME", t.path())
        .env("PR_TEST_SOCKET", &socket)
        .env("PATH", t.path())
        .spawn()
        .unwrap();
    let result = (|| -> io::Result<Vec<String>> {
        let mut replies = Vec::new();
        for msg in ["first", "fresh"] {
            let start = Instant::now();
            let mut s = loop {
                match server.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(5) =>
                    {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(e) => return Err(e),
                }
            };
            s.set_read_timeout(Some(Duration::from_secs(3)))?;
            writeln!(s, "{msg}")?;
            let mut reply = String::new();
            s.read_to_string(&mut reply)?;
            replies.push(reply);
        }
        Ok(replies)
    })();
    let _ = worker.kill();
    let _ = worker.wait();
    assert_eq!(result.unwrap(), ["key1 first\n", "key2 fresh\n"]);
}
