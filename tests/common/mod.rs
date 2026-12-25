//! A stand-in for usbipd.
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};
pub const IMPORT: [u8; 8] = [1, 17, 128, 3, 0, 0, 0, 0];
fn device() -> Vec<u8> {
    let mut d = vec![0; 312];
    d[256..259].copy_from_slice(b"1-2");
    d[299] = 1;
    d[310] = 1;
    d
}
/// Lists one device unless somebody uses it, as usbipd does.
pub fn usbipd() -> u16 {
    usbipd_sending(0)
}
/// The device sends so many bytes at once after somebody imported it.
pub fn usbipd_sending(bytes: usize) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let used = Arc::new(AtomicBool::new(false));
    thread::spawn(move || {
        for s in listener.incoming() {
            let used = used.clone();
            thread::spawn(move || answer(s.unwrap(), &used, bytes));
        }
    });
    port
}
fn answer(mut s: TcpStream, used: &AtomicBool, bytes: usize) -> std::io::Result<()> {
    let mut head = [0; 8];
    s.read_exact(&mut head)?;
    if head == IMPORT {
        s.read_exact(&mut [0; 32])?;
        assert!(!used.swap(true, Ordering::SeqCst), "imported twice");
        s.write_all(&[1, 17, 0, 3, 0, 0, 0, 0])?;
        s.write_all(&device())?;
        let _ = s.write_all(&vec![0; bytes]);
        let _ = s.read(&mut [0]);
        used.store(false, Ordering::SeqCst);
        return Ok(());
    }
    s.write_all(&[1, 17, 0, 5, 0, 0, 0, 0, 0, 0, 0])?;
    if used.load(Ordering::SeqCst) {
        s.write_all(&[0])
    } else {
        s.write_all(&[1])?;
        s.write_all(&device())
    }
}
