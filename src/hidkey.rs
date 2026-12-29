//! The other end of the virtual security key in `deploy/windows/hidkey`: the
//! driver connects to this pipe and moves 64-byte CTAPHID reports over it.
//! `bridge` passes them to the key of another computer; `stand_in` answers them
//! itself, to see what Windows and the browsers send.

mod relay;

use std::{
    io,
    process::{Child, ChildStdout, Stdio},
    ptr::null_mut,
    sync::{Arc, Mutex},
    time::Instant,
};

use crate::messages::{self, Messages};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_IO_PENDING, ERROR_PIPE_CONNECTED, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE, LocalFree,
    },
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile,
        WriteFile,
    },
    System::{
        IO::{GetOverlappedResult, OVERLAPPED},
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        Threading::{CreateEventW, GetCurrentProcess, OpenProcessToken},
    },
};
type Frame = [u8; 64];
/// The same name as in the driver.
const NAME: &str = r"\\.\pipe\portripple-hidkey";

const PING: u8 = 0x81;
const INIT: u8 = 0x86;
const CBOR: u8 = 0x90;
const CANCEL: u8 = 0x91;
const ERROR: u8 = 0xbf;
const INVALID_COMMAND: u8 = 0x01;
const INVALID_LENGTH: u8 = 0x03;
const INVALID_SEQUENCE: u8 = 0x04;
const GET_INFO: u8 = 0x04;
const OPERATION_DENIED: u8 = 0x27;
/// The longest CTAPHID message: 57 bytes, then 128 frames of 59.
const LONGEST: usize = 57 + 128 * 59;

struct Message {
    channel: [u8; 4],
    command: u8,
    length: usize,
    data: Vec<u8>,
    sequence: u8,
}

/// A key that only says what it is, and denies everything else.
#[derive(Default)]
struct StandIn {
    channels: u32,
    partial: Option<Message>,
}

impl StandIn {
    fn receive(&mut self, frame: &Frame) -> Vec<Frame> {
        let channel: [u8; 4] = frame[..4].try_into().unwrap();
        if frame[4] & 0x80 == 0 {
            let Some(message) = self.partial.as_mut().filter(|m| m.channel == channel) else {
                return Vec::new();
            };
            if frame[4] != message.sequence {
                self.partial = None;
                return frames(channel, ERROR, &[INVALID_SEQUENCE]);
            }
            message.sequence += 1;
            let wanted = (message.length - message.data.len()).min(59);
            message.data.extend_from_slice(&frame[5..5 + wanted]);
        } else {
            let length = usize::from(u16::from_be_bytes([frame[5], frame[6]]));
            if length > LONGEST {
                return frames(channel, ERROR, &[INVALID_LENGTH]);
            }
            self.partial = Some(Message {
                channel,
                command: frame[4],
                length,
                data: frame[7..7 + length.min(57)].to_vec(),
                sequence: 0,
            });
        }
        match self.partial.take_if(|m| m.data.len() == m.length) {
            Some(message) => self.answer(message),
            None => Vec::new(),
        }
    }

    fn answer(&mut self, message: Message) -> Vec<Frame> {
        let channel = message.channel;
        match message.command {
            INIT if message.data.len() == 8 => {
                let assigned = if channel == [0xff; 4] {
                    self.channels += 1;
                    self.channels.to_be_bytes()
                } else {
                    channel
                };
                let mut reply = message.data;
                reply.extend_from_slice(&assigned);
                // Protocol 2, version 0.1.0, CBOR and no U2F messages.
                reply.extend_from_slice(&[2, 0, 1, 0, 0x0c]);
                frames(channel, INIT, &reply)
            }
            PING => frames(channel, PING, &message.data),
            CBOR if message.data.first() == Some(&GET_INFO) => frames(channel, CBOR, &info()),
            CBOR => frames(channel, CBOR, &[OPERATION_DENIED]),
            CANCEL => Vec::new(),
            _ => frames(channel, ERROR, &[INVALID_COMMAND]),
        }
    }
}

/// The answer to authenticatorGetInfo: success, then versions, AAGUID, options.
fn info() -> Vec<u8> {
    let mut reply = vec![0x00, 0xa3, 0x01, 0x81, 0x68];
    reply.extend_from_slice(b"FIDO_2_0");
    reply.extend_from_slice(&[0x03, 0x50]);
    reply.extend_from_slice(&[0; 16]);
    reply.extend_from_slice(&[0x04, 0xa2, 0x62, b'r', b'k', 0xf4, 0x62, b'u', b'p', 0xf5]);
    reply
}

/// One message as an initialization frame and its continuations.
fn frames(channel: [u8; 4], command: u8, data: &[u8]) -> Vec<Frame> {
    let mut first = [0; 64];
    first[..4].copy_from_slice(&channel);
    first[4] = command;
    first[5..7].copy_from_slice(&(data.len() as u16).to_be_bytes());
    let (head, rest) = data.split_at(data.len().min(57));
    first[7..7 + head.len()].copy_from_slice(head);
    let mut all = vec![first];
    for (sequence, part) in rest.chunks(59).enumerate() {
        let mut next = [0; 64];
        next[..4].copy_from_slice(&channel);
        next[4] = sequence as u8;
        next[5..5 + part.len()].copy_from_slice(part);
        all.push(next);
    }
    all
}

struct Pipe(HANDLE);
// SAFETY: kernel handles may be used from any thread.
unsafe impl Send for Pipe {}
// SAFETY: as above.
unsafe impl Sync for Pipe {}
impl Drop for Pipe {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned here.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The security identifier of the person who runs this program, as text.
fn user() -> io::Result<String> {
    let mut token = null_mut();
    // SAFETY: the pseudo handle of this process needs no closing.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = Pipe(token);
    // u64 keeps the pointer inside TOKEN_USER aligned.
    let mut buffer = [0u64; 32];
    let mut length = 0;
    // SAFETY: the buffer is writable for the size given.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut length,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut text = null_mut();
    // SAFETY: the call above filled a TOKEN_USER, whose SID points into the buffer.
    let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    // SAFETY: `sid` is valid, and the text is freed below.
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the text ends in zero.
    let result = unsafe {
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    };
    // SAFETY: allocated by ConvertSidToStringSidW.
    unsafe { LocalFree(text.cast()) };
    Ok(result)
}

/// The pipe, open to this person and to user-mode drivers only.
fn create() -> io::Result<Pipe> {
    // UD is the identity of the UMDF host processes.
    let rules = wide(&format!("D:P(A;;GA;;;{})(A;;GRGW;;;UD)", user()?));
    let mut descriptor = null_mut();
    // SAFETY: the text ends in zero, and the descriptor is freed below.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            rules.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    // SAFETY: the name ends in zero, and the attributes live through the call.
    let handle = unsafe {
        CreateNamedPipeW(
            wide(NAME).as_ptr(),
            // Fails when another program already took the name.
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
            PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            4096,
            0,
            &attributes,
        )
    };
    let failed = io::Error::last_os_error();
    // SAFETY: allocated by the conversion above.
    unsafe { LocalFree(descriptor) };
    if handle == INVALID_HANDLE_VALUE {
        Err(failed)
    } else {
        Ok(Pipe(handle))
    }
}

/// Runs one overlapped operation on the pipe and waits for its end. Answers go
/// out while a read waits, which a plain handle would not allow.
fn finish(pipe: &Pipe, operation: impl FnOnce(*mut OVERLAPPED) -> i32) -> io::Result<u32> {
    // SAFETY: a manual-reset event without a name.
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let event = Pipe(event);
    // SAFETY: all zero is a valid OVERLAPPED.
    let mut state: OVERLAPPED = unsafe { std::mem::zeroed() };
    state.hEvent = event.0;
    if operation(&mut state) == 0 {
        // SAFETY: reads the error of the operation.
        match unsafe { GetLastError() } {
            ERROR_IO_PENDING => {}
            ERROR_PIPE_CONNECTED => return Ok(0),
            _ => return Err(io::Error::last_os_error()),
        }
    }
    let mut count = 0;
    // SAFETY: `state` lives until the operation ended, which this waits for.
    if unsafe { GetOverlappedResult(pipe.0, &state, &mut count, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(count)
}

fn read(pipe: &Pipe) -> Option<Frame> {
    let mut frame = [0; 64];
    let mut filled = 0;
    while filled < frame.len() {
        let rest = &mut frame[filled..];
        // SAFETY: the rest is writable for its length, until `finish` returns.
        let count = finish(pipe, |state| unsafe {
            ReadFile(
                pipe.0,
                rest.as_mut_ptr(),
                rest.len() as u32,
                null_mut(),
                state,
            )
        });
        match count {
            Ok(0) | Err(_) => return None,
            Ok(count) => filled += count as usize,
        }
    }
    Some(frame)
}

fn write(pipe: &Pipe, frame: &Frame) -> bool {
    // SAFETY: the frame is readable for its length, until `finish` returns.
    let count = finish(pipe, |state| unsafe {
        WriteFile(pipe.0, frame.as_ptr(), 64, null_mut(), state)
    });
    count.is_ok_and(|count| count == 64)
}

fn hex(frame: &Frame) -> String {
    frame.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn wait(pipe: &Pipe) -> io::Result<()> {
    crate::print!("Waiting for the driver.");
    // SAFETY: the pipe is open. A client may have come before the call.
    finish(pipe, |state| unsafe { ConnectNamedPipe(pipe.0, state) })?;
    crate::print!("The driver is connected.");
    Ok(())
}

fn leave(pipe: &Pipe) {
    crate::print!("The driver is gone.");
    // SAFETY: the pipe is open.
    unsafe { DisconnectNamedPipe(pipe.0) };
}

/// Waits for the driver and answers it until the program is stopped.
pub fn stand_in() -> io::Result<()> {
    let pipe = create()?;
    let start = Instant::now();
    let log = |text: &str| crate::print!("{:9.3} {text}", start.elapsed().as_secs_f64());
    loop {
        wait(&pipe)?;
        let mut key = StandIn::default();
        while let Some(frame) = read(&pipe) {
            log(&format!("from Windows {}", hex(&frame)));
            for reply in key.receive(&frame) {
                log(&format!("to Windows   {}", hex(&reply)));
                if !write(&pipe, &reply) {
                    break;
                }
            }
        }
        leave(&pipe);
    }
}

/// What the key says, and the ssh process behind it, reaped when done.
struct Answers(ChildStdout, Child);
impl io::Read for Answers {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}
impl Drop for Answers {
    fn drop(&mut self) {
        let _ = self.1.kill();
        let _ = self.1.wait();
    }
}

/// A session like that of `key-stdio`: the other computer starts the share that
/// the pairing allows.
fn session(host: &str) -> io::Result<relay::Link> {
    let mut child = crate::ssh(host)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (Some((to, from)), Some(messages)) = (pipes, child.stderr.take()) else {
        return Err(io::Error::other("ssh without pipes"));
    };
    // Its thread ends with the process.
    drop(Messages::read(messages, messages::show));
    Ok((Box::new(to), Box::new(Answers(from, child))))
}

/// Makes the security key of another computer the one that Windows sees.
pub fn bridge(host: &str) -> io::Result<()> {
    let host = crate::alias(host)?.to_owned();
    let pipe = Arc::new(create()?);
    loop {
        wait(&pipe)?;
        let (out, one) = (pipe.clone(), Mutex::new(()));
        let sink: relay::Sink = Arc::new(move |frame: &Frame| {
            // Two threads answer; their frames must not mix.
            let _one = one.lock();
            write(&out, frame);
        });
        let mut relay = relay::Relay::new(|| session(&host), sink);
        while let Some(frame) = read(&pipe) {
            relay.forward(&frame);
        }
        relay.reset();
        leave(&pipe);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn request(channel: [u8; 4], command: u8, data: &[u8]) -> Vec<Frame> {
        frames(channel, command, data)
    }

    #[test]
    fn init_gives_each_caller_a_channel() {
        let mut key = StandIn::default();
        let nonce = [7; 8];
        for channel in [1u32, 2] {
            let replies = key.receive(&request([0xff; 4], INIT, &nonce)[0]);
            assert_eq!(replies.len(), 1);
            assert_eq!(replies[0][..7], [0xff, 0xff, 0xff, 0xff, INIT, 0, 17]);
            assert_eq!(replies[0][7..15], nonce);
            assert_eq!(replies[0][15..19], channel.to_be_bytes());
        }
    }

    #[test]
    fn a_long_request_is_answered_once_complete() {
        let mut key = StandIn::default();
        let parts = request([0, 0, 0, 1], PING, &(0..=255).collect::<Vec<u8>>());
        assert_eq!(parts.len(), 5);
        for part in &parts[..4] {
            assert!(key.receive(part).is_empty());
        }
        assert_eq!(key.receive(&parts[4]), parts);
    }

    #[test]
    fn a_frame_out_of_order_ends_the_request() {
        let mut key = StandIn::default();
        let parts = request([0, 0, 0, 1], PING, &[1; 200]);
        key.receive(&parts[0]);
        let replies = key.receive(&parts[2]);
        assert_eq!(replies[0][4..8], [ERROR, 0, 1, INVALID_SEQUENCE]);
        assert!(key.receive(&parts[1]).is_empty());
    }

    #[test]
    fn get_info_is_answered_and_the_rest_denied() {
        let mut key = StandIn::default();
        let answer = info();
        // A map of three entries, ending with the value of "up".
        assert_eq!(
            (answer[0], answer[1], answer.last()),
            (0, 0xa3, Some(&0xf5))
        );
        let replies = key.receive(&request([0, 0, 0, 1], CBOR, &[GET_INFO])[0]);
        assert_eq!(
            replies[0][7..7 + answer.len().min(57)],
            answer[..answer.len().min(57)]
        );
        let replies = key.receive(&request([0, 0, 0, 1], CBOR, &[0x01])[0]);
        assert_eq!(replies[0][4..8], [CBOR, 0, 1, OPERATION_DENIED]);
    }
}
