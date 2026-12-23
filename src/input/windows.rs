//! Puts events into the input queue of Windows. Windows keeps them away from
//! programs with more rights, the sign-in screen and permission questions.
use super::Act;
use std::io;

#[repr(C)]
#[derive(Clone, Copy)]
struct Mouse {
    x: i32,
    y: i32,
    data: i32,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Keyboard {
    key: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}
#[repr(C)]
union Event {
    mouse: Mouse,
    keyboard: Keyboard,
}
#[repr(C)]
struct Input {
    kind: u32,
    event: Event,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
}
fn mouse(x: i32, y: i32, data: i32, flags: u32) -> Input {
    let (time, extra) = (0, 0);
    let mouse = Mouse {
        x,
        y,
        data,
        flags,
        time,
        extra,
    };
    Input {
        kind: 0,
        event: Event { mouse },
    }
}
fn input(act: Act) -> Input {
    match act {
        Act::Move(x, y) => mouse(x, y, 0, 0x1),
        Act::Wheel(n) => mouse(0, 0, n, 0x800),
        Act::Tilt(n) => mouse(0, 0, n, 0x1000),
        Act::Button(n, down) => {
            // Each flag for a button that goes up follows the one for down.
            let (flag, data) = match n {
                0 => (0x2, 0),
                1 => (0x8, 0),
                2 => (0x20, 0),
                n => (0x80, i32::from(n) - 2),
            };
            mouse(0, 0, data, if down { flag } else { flag << 1 })
        }
        Act::Key(scan, extended, down) => {
            let flags = 0x8 | u32::from(extended) | if down { 0 } else { 0x2 };
            let (key, time, extra) = (0, 0, 0);
            let keyboard = Keyboard {
                key,
                scan,
                flags,
                time,
                extra,
            };
            Input {
                kind: 1,
                event: Event { keyboard },
            }
        }
    }
}
pub fn inject(acts: &[Act]) -> io::Result<()> {
    let inputs: Vec<Input> = acts.iter().map(|a| input(*a)).collect();
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: the array holds `len` complete structures for the whole call.
    // Windows may refuse input, for example while it asks for permission. That
    // must not end the connection.
    unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<Input>() as i32,
        )
    };
    Ok(())
}
#[test]
fn the_layout_is_the_one_of_windows() {
    let size = if cfg!(target_pointer_width = "64") {
        40
    } else {
        28
    };
    assert_eq!(size_of::<Input>(), size);
}
