//! The icon in the notification area of Windows, the single instance behind it
//! and the start at sign-in.
use super::lang::{self, Lang};
use eframe::egui::Context;
use std::{
    cell::RefCell,
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT,
        WPARAM,
    },
    System::{
        Console::{FreeConsole, GetConsoleProcessList},
        LibraryLoader::GetModuleHandleW,
        Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
            RegSetKeyValueW,
        },
        Threading::CreateMutexW,
    },
    UI::{Shell::*, WindowsAndMessaging::*},
};

/// The window of the icon. Another start and the uninstaller look for it.
const CLASS: &str = "PortRippleTray";
/// For a window with its own profile, which others must not find.
const OTHER: &str = "PortRippleTrayOther";
const ICON: u32 = WM_APP + 1;
const AGAIN: u32 = WM_APP + 2;
const END: u32 = WM_APP + 3;
const OPEN_ITEM: usize = 1;
const QUIT_ITEM: usize = 2;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// A start from the Start menu or at sign-in has a console window of its own
/// before Windows 11 24H2. It closes, and one of a terminal stays.
pub fn leave_console() {
    let mut list = [0u32; 2];
    // SAFETY: the list has the size that the call is told.
    unsafe {
        if GetConsoleProcessList(list.as_mut_ptr(), 2) == 1 {
            FreeConsole();
        }
    }
}

/// Held by the one window of the default profile.
pub struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}
/// None if another window runs, which is then told to show itself unless this
/// start is a quiet one.
pub fn primary(quiet: bool) -> std::io::Result<Option<Instance>> {
    let name = wide("Local\\PortRippleConsole");
    // SAFETY: the name ends with zero.
    let (handle, error) = unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        (handle, GetLastError())
    };
    if handle.is_null() {
        return Err(std::io::Error::last_os_error());
    }
    let instance = Instance(handle);
    if error != ERROR_ALREADY_EXISTS {
        return Ok(Some(instance));
    }
    if quiet {
        return Ok(None);
    }
    // The other one may still be starting.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        let class = wide(CLASS);
        // SAFETY: the class ends with zero. A window that has gone in the
        // meantime makes the calls fail.
        unsafe {
            let window = FindWindowW(class.as_ptr(), null());
            if !window.is_null() {
                let mut process = 0;
                GetWindowThreadProcessId(window, &mut process);
                AllowSetForegroundWindow(process);
                if PostMessageW(window, AGAIN, 0, 0) != 0 {
                    return Ok(None);
                }
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    // It does not answer, so the user gets a window anyway.
    Ok(Some(instance))
}

#[derive(Default)]
pub struct Asked {
    /// The user wants to see the window.
    pub open: bool,
    pub quit: bool,
    /// Somebody started PortRipple while it runs.
    pub again: bool,
}
#[derive(Default)]
struct Shared {
    asked: Mutex<(Asked, Option<Context>, usize)>,
    news: Condvar,
    added: AtomicBool,
}
impl Shared {
    fn tell(&self, set: impl FnOnce(&mut Asked)) {
        let mut asked = self.asked.lock().unwrap();
        set(&mut asked.0);
        self.news.notify_all();
        if let Some(ctx) = &asked.1 {
            ctx.request_repaint();
        }
    }
}

pub struct Tray {
    shared: Arc<Shared>,
    /// The window of the icon, as a number so that it can cross threads.
    window: isize,
    thread: Option<thread::JoinHandle<()>>,
}
impl Tray {
    /// None if the window for the icon cannot be made.
    pub fn start(lang: Lang, only: bool) -> Option<Self> {
        let shared = Arc::new(Shared::default());
        shared.asked.lock().unwrap().2 = lang.0;
        let (tx, rx) = mpsc::channel();
        let theirs = shared.clone();
        let class = if only { CLASS } else { OTHER };
        let thread = thread::spawn(move || run(theirs, class, tx));
        let window = rx.recv().ok()?;
        Some(Self {
            shared,
            window,
            thread: Some(thread),
        })
    }
    /// Without the icon, a hidden window could not come back.
    pub fn added(&self) -> bool {
        self.shared.added.load(Ordering::Acquire)
    }
    /// For a start without a window. False when the user chose to quit. The
    /// window also opens when no icon appears, so the user can reach it.
    pub fn wait(&self) -> bool {
        let start = Instant::now();
        let mut asked = self.shared.asked.lock().unwrap();
        loop {
            if std::mem::take(&mut asked.0.quit) {
                return false;
            }
            let open = std::mem::take(&mut asked.0.open);
            let again = std::mem::take(&mut asked.0.again);
            if open || again || (!self.added() && start.elapsed() > Duration::from_secs(60)) {
                return true;
            }
            let step = Duration::from_secs(1);
            asked = self.shared.news.wait_timeout(asked, step).unwrap().0;
        }
    }
    pub fn watch(&self, ctx: &Context) {
        self.shared.asked.lock().unwrap().1 = Some(ctx.clone());
    }
    /// What the user asked for since the last call.
    pub fn asked(&self) -> Asked {
        std::mem::take(&mut self.shared.asked.lock().unwrap().0)
    }
    pub fn language(&self, lang: Lang) {
        self.shared.asked.lock().unwrap().2 = lang.0;
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: a message with no pointers.
        unsafe { PostMessageW(self.window as HWND, END, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Icon {
    shared: Arc<Shared>,
    picture: HICON,
    /// Explorer says this when its taskbar is new, as after it crashed.
    taskbar: u32,
}
thread_local! {
    static ICON_STATE: RefCell<Option<Icon>> = const { RefCell::new(None) };
}

fn picture() -> HICON {
    const SIDE: u32 = 32;
    let Ok(image) = image::load_from_memory(include_bytes!("../../assets/symbol.png")) else {
        return null_mut();
    };
    let mut data = image
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3)
        .to_rgba8()
        .into_raw();
    // Windows wants blue first.
    for pixel in data.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    // The alpha of the colors decides, so the mask hides nothing.
    let mask = [0u8; (SIDE * SIDE / 8) as usize];
    // SAFETY: both buffers have the size of a picture of this side.
    unsafe {
        CreateIcon(
            GetModuleHandleW(null()),
            SIDE as i32,
            SIDE as i32,
            1,
            32,
            mask.as_ptr(),
            data.as_ptr(),
        )
    }
}

fn data(window: HWND, picture: HICON) -> NOTIFYICONDATAW {
    // SAFETY: all zero is a valid value of this plain structure.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = ICON;
    data.hIcon = picture;
    for (to, from) in data.szTip.iter_mut().zip(wide("PortRipple")) {
        *to = from;
    }
    data
}

fn add(window: HWND) {
    ICON_STATE.with_borrow(|icon| {
        let Some(icon) = icon else { return };
        // SAFETY: the structure is filled and lives during the call.
        let done = unsafe { Shell_NotifyIconW(NIM_ADD, &data(window, icon.picture)) } != 0;
        icon.shared.added.store(done, Ordering::Release);
        // At sign-in the taskbar can come later than this program.
        // SAFETY: the timer belongs to this window.
        unsafe {
            if done {
                KillTimer(window, 1);
            } else {
                SetTimer(window, 1, 2000, None);
            }
        }
    });
}

fn tell(set: impl FnOnce(&mut Asked)) {
    ICON_STATE.with_borrow(|icon| {
        if let Some(icon) = icon {
            icon.shared.tell(set);
        }
    });
}

fn menu(window: HWND) {
    let lang = ICON_STATE
        .with_borrow(|icon| Some(icon.as_ref()?.shared.asked.lock().unwrap().2))
        .unwrap_or_default();
    // SAFETY: the menu is destroyed here, and its texts live during the calls.
    // Windows copies them.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let (open, quit) = (wide(lang::OPEN[lang]), wide(lang::QUIT[lang]));
        AppendMenuW(menu, MF_STRING, OPEN_ITEM, open.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, QUIT_ITEM, quit.as_ptr());
        SetMenuDefaultItem(menu, OPEN_ITEM as u32, 0);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Without this the menu stays open after a click elsewhere.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        chosen as usize
    };
    match chosen {
        OPEN_ITEM => tell(|a| a.open = true),
        QUIT_ITEM => tell(|a| a.quit = true),
        _ => {}
    }
}

unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        ICON => match l as u32 {
            WM_LBUTTONUP => tell(|a| a.open = true),
            WM_RBUTTONUP => menu(window),
            _ => {}
        },
        AGAIN => tell(|a| a.again = true),
        // The uninstaller asks the program to end.
        WM_CLOSE => tell(|a| a.quit = true),
        WM_TIMER => add(window),
        // SAFETY: this window belongs to this thread.
        END => unsafe {
            DestroyWindow(window);
        },
        WM_DESTROY => {
            ICON_STATE.with_borrow(|icon| {
                let Some(icon) = icon else { return };
                // SAFETY: as in `add`. The picture is destroyed once.
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &data(window, icon.picture));
                    DestroyIcon(icon.picture);
                }
            });
            // SAFETY: ends the loop of this thread.
            unsafe { PostQuitMessage(0) };
        }
        _ => {
            let taskbar = ICON_STATE.with_borrow(|i| i.as_ref().map(|i| i.taskbar));
            if taskbar == Some(message) {
                add(window);
            } else {
                // SAFETY: passes on what Windows gave.
                return unsafe { DefWindowProcW(window, message, w, l) };
            }
        }
    }
    0
}

/// The thread of the icon.
fn run(shared: Arc<Shared>, class: &str, ready: mpsc::Sender<isize>) {
    let class = wide(class);
    let taskbar = wide("TaskbarCreated");
    // SAFETY: the strings end with zero and live as long as the calls need them.
    unsafe {
        let module = GetModuleHandleW(null());
        let mut kind: WNDCLASSW = std::mem::zeroed();
        kind.lpfnWndProc = Some(procedure);
        kind.hInstance = module;
        kind.lpszClassName = class.as_ptr();
        RegisterClassW(&kind);
        ICON_STATE.set(Some(Icon {
            shared,
            picture: picture(),
            taskbar: RegisterWindowMessageW(taskbar.as_ptr()),
        }));
        // Not shown, but a top window, which hears about a new taskbar.
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if window.is_null() {
            return;
        }
        add(window);
        let _ = ready.send(window as isize);
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// The start at sign-in, an entry of the current user.
pub mod login {
    use super::*;
    const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
    const NAME: &str = "PortRipple";
    /// In the profile: the user has switched it off.
    const OFF: &str = "no-login";

    pub fn enabled() -> bool {
        let (key, name) = (wide(KEY), wide(NAME));
        let mut size = 0;
        // SAFETY: asks only for the size of the value.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_SZ,
                null_mut(),
                null_mut(),
                &mut size,
            ) == 0
        }
    }
    fn write(on: bool) -> std::io::Result<()> {
        let (key, name) = (wide(KEY), wide(NAME));
        // SAFETY: the strings end with zero, and the size is that of the value.
        let code = unsafe {
            if on {
                let program = crate::program()?;
                let value = wide(&format!("\"{}\" gui --background", program.display()));
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    (value.len() * 2) as u32,
                )
            } else if enabled() {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr())
            } else {
                0
            }
        };
        match code {
            0 => Ok(()),
            code => Err(std::io::Error::from_raw_os_error(code as i32)),
        }
    }
    /// The choice of the user in Appearance.
    pub fn set(dir: &Path, on: bool) -> std::io::Result<()> {
        write(on)?;
        if on {
            match std::fs::remove_file(dir.join(OFF)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            std::fs::write(dir.join(OFF), "")
        }
    }
    /// An installed copy starts at sign-in until the user switches that off.
    /// A copy from the ZIP file can be anywhere and waits to be asked.
    pub fn install_default(dir: &Path) -> std::io::Result<()> {
        let program = crate::program()?;
        let installed = program
            .parent()
            .is_some_and(|folder| folder.join("Uninstall.exe").is_file());
        if installed && !dir.join(OFF).exists() {
            write(true)?;
        }
        Ok(())
    }
}
