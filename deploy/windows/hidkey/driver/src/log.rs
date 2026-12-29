//! A few lines in the host's temporary directory, for a driver that loads but
//! does not reach `PortRipple`. `install.ps1` looks for the file and prints it.

use std::{fs::OpenOptions, io::Write, ptr::null_mut};

use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree},
    Security::{
        Authorization::ConvertSidToStringSidW, GetTokenInformation, SID_AND_ATTRIBUTES,
        TOKEN_GROUPS, TOKEN_QUERY, TOKEN_USER, TokenGroups, TokenUser,
    },
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};

const NAME: &str = "portripple-hidkey-driver.log";
const LARGEST: u64 = 64 * 1024;

/// Never fails the driver: without a writable directory there is no log.
pub fn line(text: &str) {
    let path = std::env::temp_dir().join(NAME);
    let full = std::fs::metadata(&path).is_ok_and(|file| file.len() > LARGEST);
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(!full)
        .write(true)
        .truncate(full)
        .open(path)
    {
        let _ = writeln!(file, "{}: {text}", std::process::id());
    }
}

/// Who the host process is, to see which entries of the pipe's list it matches.
pub fn identity() {
    let mut token = null_mut();
    // SAFETY: the pseudo handle of this process needs no closing.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return;
    }
    // u64 keeps the pointers inside the structures aligned.
    let mut buffer = vec![0u64; 1024];
    let bytes = (buffer.len() * 8) as u32;
    let mut length = 0;
    // SAFETY: the buffer is writable for the size given.
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            bytes,
            &mut length,
        )
    } != 0
    {
        // SAFETY: the call filled a TOKEN_USER.
        let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
        line(&format!("user {}", sid(&user.User)));
    }
    // SAFETY: as above.
    if unsafe {
        GetTokenInformation(
            token,
            TokenGroups,
            buffer.as_mut_ptr().cast(),
            bytes,
            &mut length,
        )
    } != 0
    {
        let groups = buffer.as_ptr().cast::<TOKEN_GROUPS>();
        // SAFETY: the call filled a TOKEN_GROUPS with `GroupCount` entries.
        let groups = unsafe {
            std::slice::from_raw_parts(
                (&raw const (*groups).Groups).cast::<SID_AND_ATTRIBUTES>(),
                (*groups).GroupCount as usize,
            )
        };
        for group in groups {
            line(&format!("group {} {:#x}", sid(group), group.Attributes));
        }
    }
    // SAFETY: opened above.
    unsafe { CloseHandle(token) };
}

fn sid(entry: &SID_AND_ATTRIBUTES) -> String {
    let mut text = null_mut();
    // SAFETY: the SID is valid while the buffer of the caller lives.
    if unsafe { ConvertSidToStringSidW(entry.Sid, &mut text) } == 0 {
        return "?".into();
    }
    // SAFETY: the text ends in zero.
    let result = unsafe {
        let length = (0..).take_while(|&i| *text.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
    };
    // SAFETY: allocated by ConvertSidToStringSidW.
    unsafe { LocalFree(text.cast()) };
    result
}
