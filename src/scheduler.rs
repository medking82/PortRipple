// Only an explicit set of interchangeable, pinned SSH grants is eligible.
// Decide before passing any local input. A failed stream is never replayed.
use std::{
    io::{self, BufRead, BufReader, Read},
    process::{Child, Stdio},
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ipp,
    Usb,
    #[cfg(any(target_os = "linux", test))]
    Fido,
}

impl Kind {
    fn accepts(self, line: &str) -> Option<String> {
        match self {
            Self::Ipp if line == "PortRipple/IPP" => Some(String::new()),
            Self::Usb => line
                .strip_prefix("PortRipple/USBIP ")
                .filter(|s| !s.is_empty())
                .map(String::from),
            #[cfg(any(target_os = "linux", test))]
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
        #[cfg(feature = "desktop")]
        let saved = value
            .strip_prefix('@')
            .map(crate::agent::load_pool)
            .transpose()?;
        #[cfg(feature = "desktop")]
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
    pub fn select<T>(
        &self,
        mut connect: impl FnMut(&str) -> io::Result<T>,
    ) -> io::Result<(usize, T)> {
        let mut last = io::Error::other("no ready endpoint");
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
                    last = e;
                }
            }
        }
        Err(last)
    }
    pub fn host(&self, i: usize) -> &str {
        &self.hosts[i]
    }
}

pub fn ready(host: &str, kind: Kind) -> io::Result<(Child, String)> {
    let mut child = crate::ssh(host)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut input = BufReader::new(stderr);
        let mut line = Vec::new();
        while let Ok(n) = input.by_ref().take(1024).read_until(b'\n', &mut line) {
            if n == 0 || n == 1024 {
                break;
            }
            if line.starts_with(b"PortRipple/") {
                let _ = tx.send(kind.accepts(String::from_utf8_lossy(&line).trim_end()));
                drop(tx);
                let _ = io::copy(&mut input, &mut io::sink());
                return;
            }
            line.clear();
        }
    });
    if let Ok(Some(id)) = rx.recv_timeout(Duration::from_secs(7)) {
        return Ok((child, id));
    }
    let _ = child.kill();
    let _ = child.wait();
    Err(io::Error::other(
        "SSH share unavailable or wrong device type",
    ))
}

#[cfg(target_os = "linux")]
pub fn key(hosts: &str, socket: &std::path::Path) -> io::Result<()> {
    use std::{os::unix::net::UnixStream, path::PathBuf};
    let pool = Pool::new(hosts)?;
    let dir =
        PathBuf::from(std::env::var_os("HOME").ok_or_else(crate::invalid)?).join(".yubiswitch");
    std::fs::create_dir_all(&dir)?;
    let _owner = crate::lease(&dir, "key-auto")?;
    let mut delay = 1;
    loop {
        match pool.select(|host| ready(host, Kind::Fido)) {
            Ok((i, (mut child, id))) => {
                // Opening a new local device invalidates every previous CTAPHID channel.
                let local = match UnixStream::connect(socket) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(e);
                    }
                };
                let guard = crate::remote::publish(&dir, pool.host(i), &id).ok();
                let start = Instant::now();
                let _ = crate::bridge(local, child);
                drop(guard);
                pool.failed(i);
                if start.elapsed() >= Duration::from_secs(3) {
                    delay = 1;
                    continue;
                }
            }
            Err(e) => eprintln!("PortRipple: {e}"),
        }
        thread::sleep(Duration::from_secs(delay));
        delay = (delay * 2).min(10);
    }
}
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
        io::Write,
        os::unix::{fs::PermissionsExt, net::UnixListener},
        process::Command,
    };
    if let Some(path) = std::env::var_os("PR_TEST_SOCKET") {
        key("key1,key2", std::path::Path::new(&path)).unwrap();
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
