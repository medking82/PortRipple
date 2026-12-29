//! The client end of `PortRipple`'s pipe. Reads and writes are overlapped:
//! a blocking read on a plain handle would also hold back every write.

use std::{
    ptr::{null, null_mut},
    sync::{
        Arc, Mutex,
        atomic::{AtomicPtr, Ordering},
    },
    thread::JoinHandle,
};

use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    },
    Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OVERLAPPED, OPEN_EXISTING, ReadFile, SECURITY_IDENTIFICATION,
        SECURITY_SQOS_PRESENT, WriteFile,
    },
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::GetNamedPipeServerSessionId,
        RemoteDesktop::WTSGetActiveConsoleSessionId,
        Threading::{
            CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
        },
    },
};

use crate::log;

pub type Frame = [u8; 64];
/// The same name as in `src/hidkey.rs` of `PortRipple`.
const NAME: &str = r"\\.\pipe\portripple-hidkey";
const RETRY_MS: u32 = 500;
const WRITE_MS: u32 = 1000;

struct Handle(HANDLE);
// SAFETY: kernel handles may be used from any thread.
unsafe impl Send for Handle {}
// SAFETY: as above.
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned here.
        unsafe { CloseHandle(self.0) };
    }
}

static PIPE: Mutex<Option<Arc<Handle>>> = Mutex::new(None);
static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
/// Signalled to end the worker. It is never closed while the worker runs.
static STOP: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(null_mut());

fn event() -> Option<Handle> {
    // SAFETY: a manual-reset event without a name.
    let event = unsafe { CreateEventW(null(), 1, 0, null()) };
    (!event.is_null()).then(|| Handle(event))
}

pub fn start(received: fn(Frame)) -> bool {
    let Some(stop) = event() else { return false };
    let stop_handle = stop.0;
    STOP.store(stop_handle, Ordering::Release);
    let Ok(worker) = std::thread::Builder::new().spawn(move || run(&stop, received)) else {
        return false;
    };
    WORKER.lock().map(|mut slot| *slot = Some(worker)).is_ok()
}

pub fn stop() {
    let stop = STOP.swap(null_mut(), Ordering::AcqRel);
    if !stop.is_null() {
        // SAFETY: the worker owns the event and waits for this signal before it ends.
        unsafe { SetEvent(stop) };
    }
    if let Some(worker) = WORKER.lock().ok().and_then(|mut slot| slot.take()) {
        let _ = worker.join();
    }
}

fn run(stop: &Handle, received: fn(Frame)) {
    let mut last = String::new();
    loop {
        let result = connect();
        let state = match &result {
            Ok(_) => "connected".to_owned(),
            Err(why) => why.clone(),
        };
        // Every half second brings the same answer; write only what changes.
        if state != last {
            log::line(&state);
            last = state;
        }
        if let Ok(pipe) = result {
            let pipe = Arc::new(pipe);
            if let Ok(mut slot) = PIPE.lock() {
                *slot = Some(pipe.clone());
            }
            while let Some(frame) = receive(&pipe, stop) {
                received(frame);
            }
            last = "disconnected".to_owned();
            log::line(&last);
            if let Ok(mut slot) = PIPE.lock() {
                *slot = None;
            }
        }
        // SAFETY: the event is open.
        if unsafe { WaitForSingleObject(stop.0, RETRY_MS) } == WAIT_OBJECT_0 {
            return;
        }
    }
}

fn connect() -> Result<Handle, String> {
    let name: Vec<u16> = NAME.encode_utf16().chain([0]).collect();
    // SAFETY: `name` ends in zero. The server may only learn who calls.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        // SAFETY: reads the error of the call above.
        let error = unsafe { GetLastError() };
        return Err(format!("open the pipe: error {error}"));
    }
    let handle = Handle(handle);
    let mut session = 0;
    // SAFETY: the handle is open and `session` is valid for writing.
    if unsafe { GetNamedPipeServerSessionId(handle.0, &mut session) } == 0 {
        return Err("the session of the server is unknown".to_owned());
    }
    // SAFETY: takes nothing.
    let console = unsafe { WTSGetActiveConsoleSessionId() };
    // Only the program of the person at this computer is a key.
    if session == console {
        Ok(handle)
    } else {
        Err(format!("server in session {session}, console is {console}"))
    }
}

fn overlapped(event: &Handle) -> OVERLAPPED {
    // SAFETY: all zero is a valid OVERLAPPED.
    let mut state: OVERLAPPED = unsafe { std::mem::zeroed() };
    state.hEvent = event.0;
    state
}

/// The next frame, or `None` when the pipe broke or the device goes away.
fn receive(pipe: &Handle, stop: &Handle) -> Option<Frame> {
    let done = event()?;
    let mut frame = [0; 64];
    let mut filled = 0;
    while filled < frame.len() {
        let mut state = overlapped(&done);
        let mut count = 0;
        // SAFETY: the buffer and `state` outlive the operation: each path below
        // waits for its end before returning.
        unsafe {
            let started = ReadFile(
                pipe.0,
                frame[filled..].as_mut_ptr(),
                (frame.len() - filled) as u32,
                null_mut(),
                &mut state,
            );
            if started == 0 && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            let waits = [done.0, stop.0];
            if WaitForMultipleObjects(2, waits.as_ptr(), 0, INFINITE) != WAIT_OBJECT_0 {
                CancelIoEx(pipe.0, &state);
                GetOverlappedResult(pipe.0, &state, &mut count, 1);
                return None;
            }
            if GetOverlappedResult(pipe.0, &state, &mut count, 1) == 0 || count == 0 {
                return None;
            }
        }
        filled += count as usize;
    }
    Some(frame)
}

/// Sends a frame. False when `PortRipple` is not there or does not take it.
pub fn send(frame: &Frame) -> bool {
    // The lock also keeps two writers from mixing their frames.
    let Ok(slot) = PIPE.lock() else { return false };
    let (Some(pipe), Some(done)) = (slot.as_ref(), event()) else {
        return false;
    };
    let mut state = overlapped(&done);
    let mut count = 0;
    // SAFETY: the frame and `state` outlive the operation, which is waited for.
    unsafe {
        let started = WriteFile(pipe.0, frame.as_ptr(), 64, null_mut(), &mut state);
        if started == 0 && GetLastError() != ERROR_IO_PENDING {
            return false;
        }
        if WaitForSingleObject(done.0, WRITE_MS) != WAIT_OBJECT_0 {
            CancelIoEx(pipe.0, &state);
        }
        GetOverlappedResult(pipe.0, &state, &mut count, 1) != 0 && count == 64
    }
}
