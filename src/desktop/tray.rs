use super::Console;
use super::lang::{self, Lang};
use eframe::egui::{Context, ViewportCommand};
use ksni::{MenuItem, blocking::TrayMethods, menu::StandardItem};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
struct Item {
    status: Option<(bool, bool)>,
    ctx: Context,
    lang: Lang,
    quit: Arc<AtomicBool>,
}
pub(super) fn show(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(ViewportCommand::Focus);
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::unique("restore"), true));
    }
    ctx.request_repaint();
}
impl ksni::Tray for Item {
    fn id(&self) -> String {
        "portripple".into()
    }
    fn title(&self) -> String {
        "PortRipple".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let img = image::load_from_memory(include_bytes!("../../assets/symbol.png"))
            .unwrap()
            .resize_exact(48, 48, image::imageops::FilterType::Lanczos3);
        let mut data = img.to_rgba8().into_raw();
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.rotate_right(1)
        }
        vec![ksni::Icon {
            width: 48,
            height: 48,
            data,
        }]
    }
    fn activate(&mut self, _: i32, _: i32) {
        show(&self.ctx)
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut menu = Vec::new();
        if let Some((yubi, ok)) = self.status {
            let name = if yubi { "YubiKey" } else { "FIDO2" };
            let state = if ok {
                lang::CONNECTED[self.lang.0]
            } else {
                lang::OFFLINE[self.lang.0]
            };
            menu.push(
                StandardItem {
                    label: format!("{name}  ·  {state}"),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            menu.push(MenuItem::Separator);
        }
        menu.extend([
            StandardItem {
                label: lang::OPEN[self.lang.0].into(),
                activate: Box::new(|s: &mut Item| show(&s.ctx)),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: lang::QUIT[self.lang.0].into(),
                activate: Box::new(|s: &mut Item| {
                    s.quit.store(true, Ordering::Release);
                    s.ctx.request_repaint();
                }),
                ..Default::default()
            }
            .into(),
        ]);
        menu
    }
}
pub struct Tray {
    status: Option<(bool, bool)>,
    handle: Option<ksni::blocking::Handle<Item>>,
    quit: Arc<AtomicBool>,
}
impl Tray {
    pub fn start(ctx: &Context, lang: Lang) -> Self {
        let quit = Arc::new(AtomicBool::new(false));
        let handle = Item {
            status: None,
            ctx: ctx.clone(),
            lang,
            quit: quit.clone(),
        }
        .spawn()
        .ok();
        Self {
            handle,
            quit,
            status: None,
        }
    }
    pub fn sync(&mut self, keys: &[(String, String, bool)]) {
        let status = keys
            .iter()
            .max_by_key(|k| k.2)
            .map(|k| (k.1.starts_with("1050:"), k.2));
        if status != self.status {
            self.status = status;
            if let Some(h) = &self.handle {
                h.update(|s| s.status = status);
            }
        }
    }
    pub fn language(&self, lang: Lang) {
        if let Some(h) = &self.handle {
            h.update(|s| s.lang = lang);
        }
    }
    /// Whether somebody chose to quit in the menu. Each choice counts once.
    pub fn exiting(&self) -> bool {
        self.quit.swap(false, Ordering::AcqRel)
    }
}
// A second desktop launch asks the original instance to raise its window.
pub fn primary(dir: &Path) -> std::io::Result<Option<std::os::unix::net::UnixDatagram>> {
    use std::os::unix::net::UnixDatagram;
    let path = dir.join("console.sock");
    match UnixDatagram::bind(&path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            let s = UnixDatagram::unbound()?;
            match s.send_to(b"show", &path) {
                Ok(_) => Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => {
                    use std::os::unix::fs::FileTypeExt;
                    if !path.symlink_metadata()?.file_type().is_socket() {
                        return Err(e);
                    }
                    std::fs::remove_file(&path)?;
                    UnixDatagram::bind(path).map(Some)
                }
                Err(e) => Err(e),
            }
        }
        Err(e) => Err(e),
    }
}
pub fn listen(s: std::os::unix::net::UnixDatagram, ctx: Arc<std::sync::Mutex<Context>>) {
    std::thread::spawn(move || {
        let mut b = [0u8; 8];
        while let Ok(n) = s.recv(&mut b) {
            if &b[..n] == b"show" {
                show(&ctx.lock().unwrap().clone());
            }
        }
    });
}

// Wayland compositors can decline to raise a minimized surface. Keep the
// console (including its tunnels) alive while replacing just the window.
pub fn run(
    opts: eframe::NativeOptions,
    dir: std::path::PathBuf,
    socket: std::os::unix::net::UnixDatagram,
) -> std::io::Result<()> {
    use eframe::App;
    use std::{cell::RefCell, rc::Rc};
    struct Window(Rc<RefCell<Console>>);
    impl App for Window {
        fn logic(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
            let mut app = self.0.borrow_mut();
            app.logic(ctx, frame);
            if !app.quitting
                && ctx
                    .data_mut(|d| d.remove_temp::<bool>(eframe::egui::Id::unique("restore")))
                    .unwrap_or(false)
                && !ctx.input(|i| i.focused)
            {
                app.reopen = true;
                app.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        fn ui(&mut self, ui: &mut eframe::egui::Ui, frame: &mut eframe::Frame) {
            self.0.borrow_mut().ui(ui, frame)
        }
        fn clear_color(&self, v: &eframe::egui::Visuals) -> [f32; 4] {
            self.0.borrow().clear_color(v)
        }
    }
    let target = Arc::new(std::sync::Mutex::new(Context::default()));
    let mut listener = Some(socket);
    let state = Rc::new(RefCell::new(None::<Rc<RefCell<Console>>>));
    loop {
        let slot = state.clone();
        let dest = target.clone();
        let socket = listener.take();
        let path = dir.clone();
        eframe::run_native(
            "PortRipple",
            opts.clone(),
            Box::new(move |cc| {
                let ctx = &cc.egui_ctx;
                *dest.lock().unwrap() = ctx.clone();
                let mut saved = slot.borrow_mut();
                let console =
                    saved.get_or_insert_with(|| Rc::new(RefCell::new(Console::new(ctx, path))));
                let mut app = console.borrow_mut();
                if let Some(s) = socket {
                    listen(s, dest);
                    app.tray = Some(Tray::start(ctx, app.lang));
                    if std::env::var_os("PORTRIPPLE_START_MINIMIZED").is_some()
                        && app.tray.as_ref().is_some_and(|t| t.handle.is_some())
                    {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                    }
                } else {
                    app.reopen = false;
                    app.quitting = false;
                    app.ctx = ctx.clone();
                    app.glyphs = super::glyphs::Glyphs::new(ctx, app.lang.0);
                    app.brand = super::brand_texture(ctx);
                    app.wall = super::glass::Glass::new(ctx);
                    app.applied = (false, true);
                    app.wall_job = None;
                    app.live.rebind(ctx);
                    if let Some(h) = app.tray.as_ref().and_then(|t| t.handle.as_ref()) {
                        h.update(|s| s.ctx = ctx.clone());
                    }
                    app.refresh();
                }
                Ok(Box::new(Window(console.clone())))
            }),
        )
        .map_err(|e| std::io::Error::other(e.to_string()))?;
        if !state.borrow().as_ref().is_some_and(|a| a.borrow().reopen) {
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::tests::{click, frame, logic};
    #[test]
    fn the_menu_shows_the_window_and_asks_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), dir.path().into());
        app.lang = Lang(2);
        app.tray = Some(Tray {
            status: None,
            handle: None,
            quit: Arc::new(true.into()),
        });
        // Short work that must finish, so the app asks before it quits.
        let (_work, rx) = std::sync::mpsc::channel();
        app.leave_job = Some(rx);
        assert!(logic(&mut app).contains(&ViewportCommand::Visible(true)));
        assert!(app.closing && !app.quitting);
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        // Cancel
        click(&mut app, 504., 404.);
        assert!(!app.closing);
        logic(&mut app);
        assert!(!app.closing && !app.quitting);
    }
}
