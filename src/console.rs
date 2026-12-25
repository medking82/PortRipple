//! Terminal output. A reader that closed its end must not stop a service, and
//! Windows programs decode a pipe with the code page of their console.
use std::io::{self, IsTerminal, Write};

pub fn line(text: &str) {
    write(&mut io::stdout().lock(), text);
}
pub fn error(text: &str) {
    write(&mut io::stderr().lock(), text);
}
fn write(out: &mut (impl Write + IsTerminal), text: &str) {
    // Rust writes UTF-16 to a console window, so only pipes and files need
    // the code page.
    let mut bytes = match out.is_terminal() {
        true => text.as_bytes().to_vec(),
        false => encode(text),
    };
    bytes.push(b'\n');
    let _ = out.write_all(&bytes);
    let _ = out.flush();
}
/// JSON for another program. On Windows only ASCII leaves the process, which
/// every code page decodes to the same text.
pub fn json(value: &serde_json::Value, pretty: bool) -> String {
    let text = match pretty {
        true => format!("{value:#}"),
        false => value.to_string(),
    };
    if cfg!(windows) { ascii(&text) } else { text }
}
/// JSON holds other characters only inside strings, where an escape means the
/// same.
fn ascii(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}
#[cfg(not(windows))]
fn encode(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}
#[cfg(windows)]
fn encode(text: &str) -> Vec<u8> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleOutputCP() -> u32;
    }
    // Over SSH the reader is a terminal on another system, which expects UTF-8.
    // So does the app that started this process.
    let ssh = std::env::var_os("SSH_CONNECTION").is_some();
    if text.is_ascii() || ssh || crate::messages::app() {
        return text.as_bytes().to_vec();
    }
    // SAFETY: the function has no preconditions. Zero means no console.
    convert(text, unsafe { GetConsoleOutputCP() })
}
#[cfg(windows)]
fn convert(text: &str, page: u32) -> Vec<u8> {
    use std::ptr::{null, null_mut};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WideCharToMultiByte(
            page: u32,
            flags: u32,
            wide: *const u16,
            wide_len: i32,
            out: *mut u8,
            out_len: i32,
            default: *const u8,
            used: *mut i32,
        ) -> i32;
    }
    let plain = || text.as_bytes().to_vec();
    let wide: Vec<u16> = text.encode_utf16().collect();
    let Ok(len) = i32::try_from(wide.len()) else {
        return plain();
    };
    if page == 0 || page == 65001 {
        return plain();
    }
    // SAFETY: the first call only measures. The second writes at most the
    // measured size into a buffer of that size.
    unsafe {
        let size = WideCharToMultiByte(
            page,
            0,
            wide.as_ptr(),
            len,
            null_mut(),
            0,
            null(),
            null_mut(),
        );
        if size <= 0 {
            return plain();
        }
        let mut out = vec![0; size as usize];
        let n = WideCharToMultiByte(
            page,
            0,
            wide.as_ptr(),
            len,
            out.as_mut_ptr(),
            size,
            null(),
            null_mut(),
        );
        out.truncate(n.max(0) as usize);
        out
    }
}
#[test]
fn escaped_json_keeps_its_meaning() {
    let value = serde_json::json!({"name":"照片 กขค é 😀 \" \\ \n","n":[1,"다"]});
    let text = ascii(&format!("{value:#}"));
    assert!(text.is_ascii());
    let back: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(back, value);
}
#[cfg(windows)]
#[test]
fn text_follows_the_code_page() {
    assert_eq!(convert("中文", 936), [0xd6, 0xd0, 0xce, 0xc4]);
    assert_eq!(convert("中文", 950), [0xa4, 0xa4, 0xa4, 0xe5]);
    assert_eq!(convert("日本", 932), [0x93, 0xfa, 0x96, 0x7b]);
    assert_eq!(convert("한", 949), [0xc7, 0xd1]);
    assert_eq!(convert("中文", 65001), "中文".as_bytes());
    assert_eq!(convert("中文", 0), "中文".as_bytes());
    assert_eq!(convert("中文", 437), b"??");
}
