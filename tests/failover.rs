// Real TCP + forced-command processes, with an isolated SSH stand-in.
#![cfg(all(unix, feature = "desktop"))]
use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::PermissionsExt,
    process::{Child, Command},
    thread,
    time::Duration,
};
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn listen() -> TcpListener {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    l.set_nonblocking(true).unwrap();
    l
}
fn send(port: u16, data: &[u8]) -> TcpStream {
    for _ in 0..300 {
        if let Ok(mut s) = TcpStream::connect(("127.0.0.1", port)) {
            s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            s.write_all(data).unwrap();
            return s;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("listener not ready")
}
fn accept(l: &TcpListener) -> TcpStream {
    for _ in 0..400 {
        if let Ok((s, _)) = l.accept() {
            // Darwin can inherit O_NONBLOCK from the listener. Bound read_exact by the timeout.
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            return s;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("no connection")
}
#[test]
fn no_replay_and_standby_recovery() {
    let root = tempfile::tempdir().unwrap();
    let d = root.path();
    let bin = env!("CARGO_BIN_EXE_portripple");
    let a = listen();
    let b = listen();
    let addr = a.local_addr().unwrap();
    for (name, l) in [("first", &a), ("second", &b)] {
        assert!(
            Command::new(bin)
                .arg("share")
                .arg(d)
                .args([name, "ipp", &l.local_addr().unwrap().port().to_string()])
                .status()
                .unwrap()
                .success()
        );
    }
    let ssh = d.join("ssh");
    fs::write(
        &ssh,
        r#"#!/bin/sh
for name do :; done
case "$name" in
wrong) echo 'PortRipple/FIDO 1050:0406' >&2; exit 1;;
first|second) exec "$BIN" serve "$PROFILE" "$name";;
*) exit 1;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
    let port = listen().local_addr().unwrap().port();
    let _proc = Running(
        Command::new(bin)
            .env("PATH", d)
            .env("BIN", bin)
            .env("PROFILE", d)
            .args(["client", "wrong,first,second", &port.to_string()])
            .spawn()
            .unwrap(),
    );
    let mut buf = [0; 4];
    let mut c = send(port, b"POST");
    let mut peer = accept(&a);
    peer.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"POST");
    drop(peer);
    drop(a);
    assert_eq!(c.read(&mut buf).unwrap(), 0);
    assert!(b.accept().is_err());
    let mut c = send(port, b"HEAD");
    let mut peer = accept(&b);
    peer.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"HEAD");
    peer.write_all(b"OK").unwrap();
    c.read_exact(&mut buf[..2]).unwrap();
    assert_eq!(&buf[..2], b"OK");
    drop(peer);
    drop(c);
    drop(b);
    let recovered = TcpListener::bind(addr).unwrap();
    recovered.set_nonblocking(true).unwrap();
    let _c = send(port, b"BACK");
    accept(&recovered).read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"BACK");
}
