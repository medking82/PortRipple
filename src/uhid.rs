//! PID 1 supplies a private connection and an already open UHID descriptor.
//! No descriptor, input usage or event type is selected by the peer.
use std::{
    env,
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::FromRawFd,
        unix::{
            fs::{FileTypeExt, MetadataExt},
            net::UnixStream,
        },
    },
    thread,
};
pub fn run() -> io::Result<()> {
    if env::var("LISTEN_PID").ok() != Some(std::process::id().to_string())
        || env::var("LISTEN_FDS").as_deref() != Ok("2")
    {
        return Err(io::Error::other("activation required"));
    }
    let fds = env::var("LISTEN_FDNAMES").unwrap_or_default();
    let i = fds
        .split(':')
        .position(|n| n == "uhid")
        .filter(|i| *i < 2)
        .ok_or(io::Error::other("missing uhid"))? as i32;
    // SAFETY: systemd passed two owned descriptors starting at 3.
    let mut u = unsafe { File::from_raw_fd(3 + i) };
    let m = u.metadata()?;
    if !m.file_type().is_char_device() || m.rdev() != libc::makedev(10, 239) {
        return Err(io::Error::other("wrong device"));
    }
    let mut s = unsafe { UnixStream::from_raw_fd(4 - i) };
    s.peer_addr()?;
    let desc = [
        0x06, 0xd0, 0xf1, 0x09, 1, 0xa1, 1, 0x09, 0x20, 0x15, 0, 0x26, 0xff, 0, 0x75, 8, 0x95, 64,
        0x81, 2, 0x09, 0x21, 0x15, 0, 0x26, 0xff, 0, 0x75, 8, 0x95, 64, 0x91, 2, 0xc0,
    ];
    let mut create = vec![0u8; 280];
    create[0] = 11;
    create[4..19].copy_from_slice(b"PortRipple FIDO");
    create[260] = desc.len() as u8;
    create[262] = 3;
    create[264..266].copy_from_slice(&0xf00du16.to_le_bytes());
    create[268] = 1;
    create.extend(desc);
    u.write_all(&create)?;

    let mut reader = u.try_clone()?;
    let mut upstream = s.try_clone()?;
    thread::spawn(move || {
        let mut buf = [0u8; 4380];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            if buf[0] != 6 || n < 4103 {
                continue;
            }
            let data = match u16::from_le_bytes([buf[4100], buf[4101]]) {
                64 => &buf[4..68],
                65 if buf[4] == 0 => &buf[5..69],
                _ => continue,
            };
            if upstream.write_all(data).is_err() {
                break;
            }
        }
        let _ = upstream.shutdown(std::net::Shutdown::Both);
    });
    let mut reply = [0u8; 70];
    reply[0] = 12;
    reply[4] = 64;
    while s.read_exact(&mut reply[6..]).is_ok() {
        u.write_all(&reply)?
    }
    u.write_all(&1u32.to_le_bytes())
}
