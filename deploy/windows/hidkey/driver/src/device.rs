//! The HID side: descriptors, pending reads and written reports.

use std::{
    collections::VecDeque,
    ptr::{copy_nonoverlapping, null_mut},
    sync::{
        Mutex,
        atomic::{AtomicPtr, Ordering},
    },
};

use wdk::println;
use wdk_sys::{
    NTSTATUS, PVOID, ULONG, WDF_IO_QUEUE_CONFIG, WDF_NO_HANDLE, WDF_NO_OBJECT_ATTRIBUTES,
    WDF_PNPPOWER_EVENT_CALLBACKS, WDFDEVICE, WDFDEVICE_INIT, WDFDRIVER, WDFQUEUE, WDFREQUEST,
    call_unsafe_wdf_function_binding,
};

use crate::pipe::{self, Frame};

/// `HID_CTL_CODE` in hidport.h: `FILE_DEVICE_KEYBOARD`, `METHOD_NEITHER`.
const fn hid_code(function: u32) -> u32 {
    (0x0b << 16) | (function << 2) | 3
}
const GET_DEVICE_DESCRIPTOR: u32 = hid_code(0);
const GET_REPORT_DESCRIPTOR: u32 = hid_code(1);
const READ_REPORT: u32 = hid_code(2);
const WRITE_REPORT: u32 = hid_code(3);
const GET_STRING: u32 = hid_code(4);
const GET_DEVICE_ATTRIBUTES: u32 = hid_code(9);
const SET_OUTPUT_REPORT: u32 = hid_code(22);

/// The FIDO HID report descriptor: usage page 0xF1D0, usage 1, no report IDs.
const REPORT_DESCRIPTOR: [u8; 34] = [
    0x06, 0xd0, 0xf1, 0x09, 0x01, 0xa1, 0x01, // FIDO, CTAPHID, application
    0x09, 0x20, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 0x40, 0x81, 0x02, // 64 in
    0x09, 0x21, 0x15, 0x00, 0x26, 0xff, 0x00, 0x75, 0x08, 0x95, 0x40, 0x91, 0x02, // 64 out
    0xc0,
];
const HID_DESCRIPTOR: [u8; 9] = [
    9,
    0x21,
    0x00,
    0x01,
    0,
    1,
    0x22,
    REPORT_DESCRIPTOR.len() as u8,
    0,
];
/// `HID_DEVICE_ATTRIBUTES`. 1209:0001 is the pid.codes pair for testing.
const ATTRIBUTES: [u8; 32] = {
    let mut bytes = [0; 32];
    bytes[0] = 32;
    bytes[4] = 0x09;
    bytes[5] = 0x12;
    bytes[6] = 0x01;
    bytes[9] = 0x01;
    bytes
};

const SUCCESS: NTSTATUS = 0;
const UNSUCCESSFUL: NTSTATUS = 0xC000_0001_u32 as NTSTATUS;
const INVALID_PARAMETER: NTSTATUS = 0xC000_000D_u32 as NTSTATUS;
const BUFFER_TOO_SMALL: NTSTATUS = 0xC000_0023_u32 as NTSTATUS;
const NOT_SUPPORTED: NTSTATUS = 0xC000_00BB_u32 as NTSTATUS;
const NOT_CONNECTED: NTSTATUS = 0xC000_009D_u32 as NTSTATUS;

/// One device per host process: the queue that holds the pending reads.
static READS: AtomicPtr<wdk_sys::WDFQUEUE__> = AtomicPtr::new(null_mut());
/// Frames that arrived while no read was pending.
static ARRIVED: Mutex<VecDeque<Frame>> = Mutex::new(VecDeque::new());
const BACKLOG: usize = 256;

pub extern "C" fn add(_driver: WDFDRIVER, mut init: *mut WDFDEVICE_INIT) -> NTSTATUS {
    let mut power = WDF_PNPPOWER_EVENT_CALLBACKS {
        Size: size_of::<WDF_PNPPOWER_EVENT_CALLBACKS>() as ULONG,
        EvtDeviceSelfManagedIoInit: Some(start),
        EvtDeviceSelfManagedIoCleanup: Some(stop),
        ..WDF_PNPPOWER_EVENT_CALLBACKS::default()
    };
    let mut device: WDFDEVICE = null_mut();
    // SAFETY: `init` is the framework's, and the structures live through the calls.
    let status = unsafe {
        call_unsafe_wdf_function_binding!(WdfFdoInitSetFilter, init);
        call_unsafe_wdf_function_binding!(WdfDeviceInitSetPnpPowerEventCallbacks, init, &mut power);
        call_unsafe_wdf_function_binding!(
            WdfDeviceCreate,
            &mut init,
            WDF_NO_OBJECT_ATTRIBUTES,
            &mut device,
        )
    };
    if status < 0 {
        return status;
    }

    let mut requests =
        queue_config(wdk_sys::_WDF_IO_QUEUE_DISPATCH_TYPE::WdfIoQueueDispatchParallel);
    requests.DefaultQueue = 1;
    requests.EvtIoDeviceControl = Some(control);
    requests.Settings.Parallel.NumberOfPresentedRequests = ULONG::MAX;
    // SAFETY: `device` was just created, and `requests` lives through the call.
    let status = unsafe {
        call_unsafe_wdf_function_binding!(
            WdfIoQueueCreate,
            device,
            &mut requests,
            WDF_NO_OBJECT_ATTRIBUTES,
            WDF_NO_HANDLE.cast(),
        )
    };
    if status < 0 {
        return status;
    }

    let mut reads = queue_config(wdk_sys::_WDF_IO_QUEUE_DISPATCH_TYPE::WdfIoQueueDispatchManual);
    let mut queue: WDFQUEUE = null_mut();
    // SAFETY: as above.
    let status = unsafe {
        call_unsafe_wdf_function_binding!(
            WdfIoQueueCreate,
            device,
            &mut reads,
            WDF_NO_OBJECT_ATTRIBUTES,
            &mut queue,
        )
    };
    if status >= 0 {
        READS.store(queue, Ordering::Release);
    }
    status
}

fn queue_config(dispatch: wdk_sys::WDF_IO_QUEUE_DISPATCH_TYPE) -> WDF_IO_QUEUE_CONFIG {
    WDF_IO_QUEUE_CONFIG {
        Size: size_of::<WDF_IO_QUEUE_CONFIG>() as ULONG,
        DispatchType: dispatch,
        PowerManaged: wdk_sys::_WDF_TRI_STATE::WdfUseDefault,
        ..WDF_IO_QUEUE_CONFIG::default()
    }
}

extern "C" fn start(_device: WDFDEVICE) -> NTSTATUS {
    if pipe::start(arrived) {
        SUCCESS
    } else {
        UNSUCCESSFUL
    }
}

extern "C" fn stop(_device: WDFDEVICE) {
    pipe::stop();
    READS.store(null_mut(), Ordering::Release);
    if let Ok(mut frames) = ARRIVED.lock() {
        frames.clear();
    }
}

/// A frame from `PortRipple`, to hand to the next read.
fn arrived(frame: Frame) {
    if let Ok(mut frames) = ARRIVED.lock() {
        if frames.len() == BACKLOG {
            frames.pop_front();
        }
        frames.push_back(frame);
    }
    deliver();
}

/// Completes pending reads with arrived frames. A completion can send the next
/// read on this same thread, so no lock is held while completing.
fn deliver() {
    loop {
        let queue = READS.load(Ordering::Acquire);
        if queue.is_null() {
            return;
        }
        let Ok(mut frames) = ARRIVED.lock() else {
            return;
        };
        if frames.is_empty() {
            return;
        }
        let mut request: WDFREQUEST = null_mut();
        // SAFETY: the queue lives until `stop`, which first ends the only other caller.
        let status = unsafe {
            call_unsafe_wdf_function_binding!(WdfIoQueueRetrieveNextRequest, queue, &mut request)
        };
        if status < 0 {
            return;
        }
        let Some(frame) = frames.pop_front() else {
            return;
        };
        drop(frames);
        reply(request, &frame);
    }
}

extern "C" fn control(
    _queue: WDFQUEUE,
    request: WDFREQUEST,
    _output_length: usize,
    _input_length: usize,
    code: ULONG,
) {
    match code {
        GET_DEVICE_DESCRIPTOR => reply(request, &HID_DESCRIPTOR),
        GET_DEVICE_ATTRIBUTES => reply(request, &ATTRIBUTES),
        GET_REPORT_DESCRIPTOR => reply(request, &REPORT_DESCRIPTOR),
        GET_STRING => string(request),
        READ_REPORT => {
            let queue = READS.load(Ordering::Acquire);
            // SAFETY: the request is ours, and the queue belongs to the same device.
            let status = unsafe {
                call_unsafe_wdf_function_binding!(WdfRequestForwardToIoQueue, request, queue)
            };
            if status < 0 {
                complete(request, status, 0);
            } else {
                deliver();
            }
        }
        WRITE_REPORT | SET_OUTPUT_REPORT => write(request),
        _ => complete(request, NOT_SUPPORTED, 0),
    }
}

/// One output report, on its way to `PortRipple`.
fn write(request: WDFREQUEST) {
    let Some(bytes) = input(request) else {
        return complete(request, INVALID_PARAMETER, 0);
    };
    // Without report IDs a leading zero may still be there.
    let body = match bytes.len() {
        65 if bytes[0] == 0 => &bytes[1..],
        _ => bytes,
    };
    let Ok(frame) = Frame::try_from(body) else {
        println!("output report of {} bytes", bytes.len());
        return complete(request, INVALID_PARAMETER, 0);
    };
    let length = bytes.len();
    if pipe::send(&frame) {
        complete(request, SUCCESS, length);
    } else {
        complete(request, NOT_CONNECTED, 0);
    }
}

fn string(request: WDFREQUEST) {
    let id = input(request)
        .and_then(|bytes| bytes.get(..2))
        .map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]));
    let text = match id {
        // HID_STRING_ID_IMANUFACTURER, IPRODUCT and ISERIALNUMBER.
        Some(14) => "PortRipple",
        Some(15) => "PortRipple Security Key",
        Some(16) => "1",
        _ => return complete(request, INVALID_PARAMETER, 0),
    };
    let bytes: Vec<u8> = text
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    reply(request, &bytes);
}

/// The input buffer, valid until the request is completed.
fn input<'a>(request: WDFREQUEST) -> Option<&'a [u8]> {
    let mut buffer: PVOID = null_mut();
    let mut length = 0;
    // SAFETY: the request is ours, and the pointers are valid for writing.
    let status = unsafe {
        call_unsafe_wdf_function_binding!(
            WdfRequestRetrieveInputBuffer,
            request,
            1,
            &mut buffer,
            &mut length,
        )
    };
    // SAFETY: on success the framework gives `length` readable bytes.
    (status >= 0).then(|| unsafe { std::slice::from_raw_parts(buffer.cast(), length) })
}

fn reply(request: WDFREQUEST, bytes: &[u8]) {
    let mut buffer: PVOID = null_mut();
    let mut length = 0;
    // SAFETY: the request is ours, and the pointers are valid for writing.
    let status = unsafe {
        call_unsafe_wdf_function_binding!(
            WdfRequestRetrieveOutputBuffer,
            request,
            1,
            &mut buffer,
            &mut length,
        )
    };
    if status < 0 {
        return complete(request, status, 0);
    }
    if length < bytes.len() {
        return complete(request, BUFFER_TOO_SMALL, 0);
    }
    // SAFETY: the output buffer holds at least `bytes.len()` bytes.
    unsafe { copy_nonoverlapping(bytes.as_ptr(), buffer.cast(), bytes.len()) };
    complete(request, SUCCESS, bytes.len());
}

fn complete(request: WDFREQUEST, status: NTSTATUS, length: usize) {
    // SAFETY: each request is completed once, by whoever holds it.
    unsafe {
        call_unsafe_wdf_function_binding!(
            WdfRequestCompleteWithInformation,
            request,
            status,
            length as _,
        );
    }
}
