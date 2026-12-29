//! The same immediate-mode Rust UI and device policy run on all three platforms.
mod appearance;
#[cfg(target_os = "macos")]
mod cocoa;
mod computers;
pub(crate) mod files;
mod glyphs;
pub(crate) mod update;
use appearance::Finish;
mod glass;
#[cfg(target_os = "linux")]
mod gnome;
mod home;
mod jobs;
mod live;
mod motion;
mod paint;
mod pairing;
mod sharing;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(windows)]
#[path = "tray_windows.rs"]
mod tray;
use crate::{
    fido::Pause,
    lang::{self, Lang, NAMES},
    model::{self, Kind, Row, Tunnel},
    shares,
};
use eframe::egui::*;
use paint::*;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Home,
    Local,
    Shared,
    Add,
    Client,
    Guide,
    Appearance,
}
// macOS hidapi reuses a process-wide IOHIDManager tied to a CFRunLoop.
// Keep scans and opens on one long-lived thread, away from the UI run loop.
fn hid_job(job: impl FnOnce() + Send + 'static) {
    type Job = Box<dyn FnOnce() + Send>;
    static QUEUE: std::sync::OnceLock<mpsc::Sender<Job>> = std::sync::OnceLock::new();
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        std::thread::spawn(move || {
            for job in rx {
                job();
            }
        });
        tx
    });
    queue.send(Box::new(job)).expect("device worker stopped");
}

/// What happens when the user closes the window.
#[derive(Debug, PartialEq)]
enum Closing {
    Quit,
    Minimize,
    /// Only the icon in the notification area stays.
    #[cfg(windows)]
    Hide,
    Ask,
}
struct Console {
    live: live::Live,
    #[cfg(any(target_os = "linux", windows))]
    tray: Option<tray::Tray>,
    /// Whether Windows starts PortRipple at sign-in. None where there is no
    /// such switch.
    login: Option<bool>,
    #[cfg(target_os = "linux")]
    reopen: bool,
    brand: TextureHandle,
    quitting: bool,
    /// The message says that the shares cannot be read.
    unlisted: bool,
    /// The user closed the window while it has connections.
    closing: bool,
    files: files::Files,
    transfer: Option<files::Transfer>,
    pairing: pairing::Pairing,
    sharing: sharing::Sharing,
    jobs: jobs::Jobs,
    computers: computers::Computers,
    home: home::Home,
    glyphs: glyphs::Glyphs,
    update: update::Update,
    #[cfg(target_os = "macos")]
    backdrop: Option<objc2::rc::Retained<objc2_app_kit::NSView>>,
    /// The window buttons lie over the sidebar. Not in full screen.
    #[cfg(target_os = "macos")]
    lights: Option<bool>,
    choosing_language: bool,
    /// The last result of `growth`.
    growth: f32,
    lang: Lang,
    dir: PathBuf,
    wall: glass::Glass,
    finish: Finish,
    applied: (bool, bool),
    #[cfg(target_os = "linux")]
    compositor: gnome::Controller,
    #[cfg(target_os = "linux")]
    wall_job: Option<Receiver<Option<glass::Glass>>>,
    page: Page,
    local: Vec<Row>,
    shared: Vec<Row>,
    removing: Option<Row>,
    /// A key that was paused after a wrong PIN.
    resuming: Option<Row>,
    leaving: Option<home::Leaving>,
    leave_job: Option<Receiver<io::Result<()>>>,
    scan_error: String,
    error: String,
    copied: Option<std::time::Instant>,
    name: String,
    port: String,
    bus: String,
    usb: bool,
    host: String,
    local_port: String,
    key: bool,
    adding_link: bool,
    tunnels: Vec<Tunnel>,
    /// Why the last connection of a pairing ended.
    ended: BTreeMap<String, crate::messages::Reason>,
    ctx: Context,
    scan: Option<Receiver<io::Result<Vec<Row>>>>,
    worker: Option<Receiver<io::Result<()>>>,
}
fn brand_texture(ctx: &Context) -> TextureHandle {
    let icon = app_icon();
    ctx.load_texture(
        "PortRipple",
        ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba),
        TextureOptions::LINEAR,
    )
}
impl Console {
    fn new(ctx: &Context, dir: PathBuf) -> Self {
        let lang = Lang::load(&dir);
        let mut app = Self {
            brand: brand_texture(ctx),
            quitting: false,
            unlisted: false,
            closing: false,
            files: files::Files::default(),
            transfer: None,
            pairing: pairing::Pairing::default(),
            sharing: sharing::Sharing::default(),
            jobs: jobs::Jobs::default(),
            computers: computers::Computers::default(),
            home: home::Home::default(),
            glyphs: glyphs::Glyphs::new(ctx, lang.0),
            update: update::Update::new(),
            #[cfg(target_os = "macos")]
            backdrop: None,
            #[cfg(target_os = "macos")]
            lights: None,
            finish: Finish::load(&dir),
            applied: (false, true),
            #[cfg(target_os = "linux")]
            compositor: gnome::Controller::default(),
            #[cfg(target_os = "linux")]
            wall_job: None,
            choosing_language: false,
            growth: 1.,
            lang,
            live: live::Live::new(ctx, &dir),
            #[cfg(any(target_os = "linux", windows))]
            tray: None,
            login: None,
            #[cfg(target_os = "linux")]
            reopen: false,
            dir,
            wall: glass::Glass::new(ctx),
            page: Page::Home,
            local: vec![],
            shared: vec![],
            removing: None,
            resuming: None,
            leaving: None,
            leave_job: None,
            scan_error: String::new(),
            error: String::new(),
            copied: None,
            name: String::new(),
            port: "8631".into(),
            bus: String::new(),
            usb: false,
            host: String::new(),
            local_port: "18631".into(),
            key: false,
            adding_link: false,
            tunnels: vec![],
            ended: BTreeMap::new(),
            ctx: ctx.clone(),
            scan: None,
            worker: None,
        };
        app.refresh();
        if !cfg!(any(test, feature = "visual-tests")) {
            motion::respect();
            app.restore(&crate::pair::links(), crate::attach::reopen);
        }
        app
    }
    /// This also runs when a device or a share changes, so a message that the
    /// user may not have read yet stays.
    fn refresh(&mut self) {
        if std::mem::take(&mut self.unlisted) {
            self.error.clear();
        }
        self.computers.load(&self.ctx, &self.dir);
        match model::grants(&self.dir) {
            Ok(g) => {
                let old = std::mem::replace(&mut self.shared, g);
                self.look_at_folders(&old);
            }
            Err(e) => {
                self.error = e.to_string();
                self.unlisted = true;
                self.shared.clear();
                self.local.clear();
                return;
            }
        }
        // hidapi on macOS runs the current thread's CFRunLoop while enumerating.
        // Keep it off winit's thread, including all later refreshes and FIDO opens.
        let (tx, rx) = mpsc::channel();
        self.scan_error.clear();
        self.scan = Some(rx);
        let grants = self.shared.clone();
        let ctx = self.ctx.clone();
        hid_job(move || {
            let _ = tx.send(model::devices(&grants));
            ctx.request_repaint();
        });
    }
    fn navigate(&mut self, page: Page) {
        self.files.active = false;
        self.page = page;
        self.adding_link = false;
        self.error.clear();
        if matches!(page, Page::Home | Page::Local | Page::Shared) {
            self.refresh()
        }
    }
    /// `rail` shows only the icons, so a narrow window keeps room for the page.
    fn sidebar(&mut self, ui: &mut Ui, side: Rect, rail: bool) {
        let p = ui.painter().clone();
        let x = side.left();
        let y = side.top();
        // On macOS the window buttons come first in this row. They do not grow.
        #[cfg(target_os = "macos")]
        let lights = (self.lights == Some(true)).then(|| {
            let zoom = ui.ctx().zoom_factor();
            cocoa::LIGHTS.map(|v| v / zoom)
        });
        #[cfg(not(target_os = "macos"))]
        let lights = None::<[f32; 2]>;
        let (logo, size) = match lights {
            Some([middle, end]) => (r(end + 11., middle - 12., 24., 24.), 16.),
            None if rail => (r(x + ICONS / 2. - 15., y + 15., 30., 30.), 18.),
            None => (r(x + 11., y + 15., 30., 30.), 18.),
        };
        if !(rail && lights.is_some()) {
            p.image(self.brand.id(), logo, r(0., 0., 1., 1.), PAPER);
        }
        if !rail {
            let at = logo.right_center() + vec2(size / 2. - 3., 0.);
            label(&p, at.x, at.y, "PortRipple", size, INK);
        } else if lights.is_none() {
            let version = concat!("PortRipple ", env!("CARGO_PKG_VERSION"));
            ui.interact(logo, ui.scope_id().with("logo"), Sense::hover())
                .on_hover_text(version);
        }
        let base = side.bottom() - 20.;
        let picker = r(x + 8., base - 46., side.width() - 16., 30.);
        if self.choosing_language {
            for (i, name) in NAMES.iter().enumerate() {
                let w = (side.width() - 24.) / 2.;
                let step = ((picker.top() - y - 62.) / 8.).min(36.);
                let at = vec2((i % 2) as f32 * (w + 8.), (i / 2) as f32 * step);
                let row = r(x + 8. + at.x, y + 58. + at.y, w, step - 5.);
                if button(ui, row, name, self.lang.0 == i) {
                    self.choosing_language = false;
                    if self.lang.0 != i {
                        let next = Lang(i);
                        if let Err(e) = next.save(&self.dir) {
                            self.error = e.to_string();
                        } else {
                            self.lang = next;
                            self.error.clear();
                            #[cfg(any(target_os = "linux", windows))]
                            if let Some(t) = &self.tray {
                                t.language(next);
                            }
                            #[cfg(target_os = "macos")]
                            if !cfg!(test)
                                && self.dir == crate::profile::default_dir().unwrap_or_default()
                            {
                                crate::mac_install::refresh_menu();
                            }
                            self.ctx
                                .send_viewport_cmd(ViewportCommand::Title(lang::TITLE[i].into()));
                        }
                    }
                    ui.ctx().request_repaint();
                }
            }
            if ui.input(|v| {
                v.key_pressed(Key::Escape)
                    || (v.pointer.any_pressed()
                        && v.pointer
                            .interact_pos()
                            .is_some_and(|pt| !side.contains(pt)))
            }) {
                self.choosing_language = false;
            }
        } else {
            for (title, top) in [
                (lang::SERVER[self.lang.0], 107.),
                (lang::CLIENT[self.lang.0], 201.),
            ] {
                if rail {
                    let middle = side.center().x;
                    let line = [pos2(middle - 12., y + top), pos2(middle + 12., y + top)];
                    p.line_segment(line, Stroke::new(1., shade(90)));
                } else {
                    label(&p, x + 17., y + top, title, 13., QUIET)
                }
            }
            let pages = [
                (Page::Home, lang::HOME[self.lang.0], 76.),
                (Page::Local, lang::LOCAL[self.lang.0], 134.),
                (Page::Shared, lang::SHARED[self.lang.0], 170.),
                (Page::Client, lang::REMOTE[self.lang.0], 228.),
                (Page::Guide, lang::GUIDE[self.lang.0], 264.),
                (Page::Appearance, lang::APPEARANCE[self.lang.0], 300.),
            ];
            let shown = if self.page == Page::Add {
                Page::Shared
            } else {
                self.page
            };
            if let Some((_, _, dy)) = pages.iter().find(|p| p.0 == shown) {
                // In rows, because a spring counts in whole movements.
                let id = ui.scope_id().with("nav");
                let cy = y + 36. * motion::to(ui.ctx(), id, dy / 36., motion::SLIDE);
                let rect = r(x + 8., cy - 17., side.width() - 16., 34.);
                self.wall.pill(&p, rect);
            }
            for (i, (page, title, dy)) in pages.iter().enumerate() {
                let cy = y + dy;
                let rect = r(x + 8., cy - 17., side.width() - 16., 34.);
                let mut resp = hit(ui, rect, ("page", i), title);
                if rail {
                    resp = resp.on_hover_text(*title);
                }
                let active = *page == shown;
                if !active {
                    let glow = Color32::from_white_alpha(100);
                    p.rect_filled(rect, 17, glow.gamma_multiply(motion::lit(&resp)));
                }
                let col = if active { LINK } else { INK };
                let c = pos2(if rail { side.center().x } else { x + 26. }, cy);
                let stroke = Stroke::new(1.6, col);
                let line = |a, b| {
                    p.line_segment([c + a, c + b], stroke);
                };
                let outline = |dx, dy, w, h, rad| {
                    p.rect_stroke(
                        Rect::from_center_size(c + vec2(dx, dy), vec2(w, h)),
                        rad,
                        stroke,
                        StrokeKind::Middle,
                    );
                };
                match page {
                    Page::Local => {
                        outline(0., -2., 18., 13., 3);
                        line(vec2(0., 4.), vec2(0., 8.));
                        line(vec2(-5., 8.), vec2(5., 8.));
                    }
                    Page::Shared => {
                        for a in [vec2(6., -6.), vec2(6., 6.)] {
                            line(vec2(-5., 0.), a);
                            p.circle_filled(c + a, 3.4, col);
                        }
                        p.circle_filled(c + vec2(-6., 0.), 3.5, col);
                    }
                    Page::Home => {
                        line(vec2(-9., 0.), vec2(0., -8.));
                        line(vec2(0., -8.), vec2(9., 0.));
                        line(vec2(-6.5, -1.), vec2(-6.5, 8.));
                        line(vec2(6.5, -1.), vec2(6.5, 8.));
                        line(vec2(-6.5, 8.), vec2(6.5, 8.));
                    }
                    Page::Add => {}
                    Page::Client => {
                        outline(-4., -3., 13., 10., 2);
                        outline(4., 4., 13., 10., 2);
                    }
                    Page::Appearance => {
                        p.circle_stroke(c, 9., stroke);
                        p.circle_stroke(c, 4., stroke);
                        for n in 0..8 {
                            let v = Vec2::angled(n as f32 * std::f32::consts::FRAC_PI_4);
                            line(v * 8., v * 11.);
                        }
                    }
                    Page::Guide => {
                        // Two linked rings.
                        p.circle_stroke(c + vec2(-4., 0.), 6., stroke);
                        p.circle_stroke(c + vec2(4., 0.), 6., stroke);
                    }
                }
                let remote = *page == Page::Client && !self.live.remote.is_empty();
                if remote {
                    let ok = self.live.remote.iter().any(|k| k.2);
                    let at = if rail {
                        pos2(x + 38., cy - 9.)
                    } else {
                        pos2(side.right() - 23., cy)
                    };
                    p.circle_filled(at, 4., if ok { GREEN } else { MUTED });
                }
                if !rail {
                    // The count and the status dot need the end of the row.
                    let end = match page {
                        Page::Shared => 82.,
                        Page::Client => 80.,
                        _ => 64.,
                    };
                    let room = side.width() - end;
                    let font = FontId::new(15., FontFamily::Name("display".into()));
                    let wide = p.layout_no_wrap((*title).into(), font, col).size().x;
                    // Shrink a little before cutting. Smaller sizes use the thin font.
                    let size = (15. * room / wide).clamp(14., 15.);
                    home::line(&p, x + 45., cy, title, size, room, col);
                    if *page == Page::Shared {
                        p.text(
                            pos2(side.right() - 20., cy),
                            Align2::RIGHT_CENTER,
                            self.shared.len().to_string(),
                            FontId::proportional(14.),
                            col,
                        );
                    }
                }
                if resp.clicked() {
                    self.navigate(*page)
                }
            }
        }
        let current = NAMES[self.lang.0];
        let mut language = hit(ui, picker, "locale-switch", current);
        if rail {
            language = language.on_hover_text(current);
        }
        if language.clicked() {
            self.choosing_language = !self.choosing_language;
            ui.ctx().request_repaint();
        }
        p.rect(
            picker,
            15,
            PAPER,
            Stroke::new(1., FIELD),
            StrokeKind::Inside,
        );
        if rail {
            // A globe.
            let c = picker.center();
            let stroke = Stroke::new(1.4, INK);
            p.circle_stroke(c, 8., stroke);
            p.add(epaint::EllipseShape::stroke(c, vec2(3.6, 8.), stroke));
            p.line_segment([c - vec2(8., 0.), c + vec2(8., 0.)], stroke);
        } else {
            let y = picker.center().y;
            label(&p, picker.left() + 12., y, current, 14., INK);
            let arrow = pos2(picker.right() - 17., y);
            let dy = if self.choosing_language { -2.5 } else { 2.5 };
            for dx in [-4.5, 4.5] {
                p.line_segment(
                    [arrow + vec2(dx, -dy), arrow + vec2(0., dy)],
                    Stroke::new(1.8, INK),
                );
            }
        }
        if !rail {
            let system = if cfg!(windows) {
                "Windows"
            } else if cfg!(target_os = "macos") {
                "macOS"
            } else {
                "Linux"
            };
            label(&p, x + 20., base + 1., system, 13., INK);
        }
        if let Some(tag) = self.update.available() {
            let tag = tag.to_owned();
            let name = format!("{} {tag}", lang::UPDATE[self.lang.0]);
            let pill = if rail {
                r(x + 8., base - 11., side.width() - 16., 24.)
            } else {
                r(side.right() - 82., base - 11., 74., 24.)
            };
            if hit(ui, pill, "update", &name)
                .on_hover_text(&name)
                .clicked()
            {
                self.navigate(Page::Appearance);
                self.update.go(ui.ctx());
            }
            p.rect_filled(pill, 12, BLUE);
            if rail {
                let c = pill.center();
                for (from, to) in [
                    ((0., 5.), (0., -5.)),
                    ((-4., -1.), (0., -5.)),
                    ((4., -1.), (0., -5.)),
                ] {
                    p.line_segment([c + from.into(), c + to.into()], Stroke::new(1.8, PAPER));
                }
            } else {
                fitted(&p, pill, &tag, PAPER);
            }
        } else if !rail {
            p.text(
                pos2(side.right() - 20., base + 1.),
                Align2::RIGHT_CENTER,
                env!("CARGO_PKG_VERSION"),
                FontId::proportional(13.),
                INK,
            );
        }
    }
    fn list(&mut self, ui: &mut Ui, area: Rect) {
        let local = self.page == Page::Local;
        let count = if local { &self.local } else { &self.shared }.len();
        let p = ui.painter().clone();
        let x = area.left();
        let y = area.top();
        let desc = if local {
            lang::COUNT[self.lang.0]
        } else {
            lang::GRANTED[self.lang.0]
        }
        .replace("{}", &count.to_string());
        label(&p, x, y, &desc, 14., MUTED);
        let count = self
            .live
            .clients
            .values()
            .flatten()
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        p.text(
            pos2(area.right(), y),
            Align2::RIGHT_CENTER,
            format!("{}: {count}", lang::CLIENTS[self.lang.0]),
            FontId::proportional(14.),
            if count > 0 { GREEN } else { MUTED },
        );
        if button(
            ui,
            r(area.right() - 104., y - 41., 104., 30.),
            lang::REFRESH[self.lang.0],
            false,
        ) {
            self.error.clear();
            self.refresh();
            return;
        }
        // Also with an empty list, where a folder or printer can still be added.
        if button(
            ui,
            r(x, area.bottom() - 32., 118., 32.),
            lang::PLUS[self.lang.0],
            true,
        ) {
            self.navigate(Page::Add);
            return;
        }
        let path = self.dir.display().to_string();
        let at = r(x + 126., area.bottom() - 32., 118., 32.);
        self.copy_button(ui, at, lang::COPY[self.lang.0], path);
        let rows = if local { &self.local } else { &self.shared };
        let mut storage = None;
        let mut change = None;
        let mut toggle = None;
        let mut add = None;
        let (mut offer, mut open, mut move_, mut give, mut resume, mut paired) =
            (None, false, None, None, None, None);
        if local && self.scan.is_some() && rows.is_empty() {
            label(&p, x, y + 34., lang::WAIT[self.lang.0], 15., MUTED);
            return;
        }
        if local && !self.scan_error.is_empty() {
            p.galley(
                pos2(x, y + 26.),
                p.layout(
                    self.scan_error.clone(),
                    FontId::proportional(14.),
                    MUTED,
                    area.width(),
                ),
                MUTED,
            );
            return;
        }
        if rows.is_empty() {
            let c = area.center();
            glyph(&p, c - vec2(0., 46.), Kind::Usb);
            p.text(
                c,
                Align2::CENTER_CENTER,
                if local {
                    lang::EMPTY[self.lang.0]
                } else {
                    lang::NONE[self.lang.0]
                },
                FontId::proportional(16.),
                INK,
            );
            if button(
                ui,
                Rect::from_center_size(c + vec2(0., 40.), vec2(150., 32.)),
                if local {
                    lang::RESCAN[self.lang.0]
                } else {
                    lang::CHOOSE[self.lang.0]
                },
                true,
            ) {
                self.navigate(Page::Local)
            }
            return;
        }
        ui.scope_builder(
            UiBuilder::new().max_rect(r(x, y + 14., area.width(), area.height() - 56.)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt(("devices", local))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, row) in rows.iter().enumerate() {
                            let movable = !local && sharing::movable(row);
                            let disk = row.volume.is_some() || movable;
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), if disk { 86. } else { 54. }),
                                Sense::hover(),
                            );
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let p = ui.painter().clone();
                            let cy = rect.center().y;
                            let end = rect.right() - 4.;
                            if i > 0 {
                                p.line_segment(
                                    [pos2(x + 48., rect.top()), pos2(end, rect.top())],
                                    Stroke::new(1., shade(38)),
                                );
                            }
                            glyph(&p, pos2(x + 20., cy), row.kind);
                            // Its controls rest while it changes. A folder that
                            // hangs must not keep its share, so then the bin stays.
                            let running = self.jobs.running(&row.title);
                            let opens = running.is_some_and(|c| c.opens);
                            let mut controls = UiBuilder::new().id_salt(&row.title);
                            if running.is_some() && !opens {
                                controls = controls.disabled();
                            }
                            let l = self.lang.0;
                            let paused = row.kind == Kind::Key && self.live.paused.is_some();
                            // The switch or the bin stands to the right of this, and
                            // the button of a paused key to its left.
                            let aside = end - if local { 60. } else { BIN + 8. };
                            let free = aside - if paused { 94. } else { 4. };
                            // The title ends where the link to its computers begins.
                            let mut edge = if disk { end } else { free };
                            if let Some(name) = row.grant.as_ref().filter(|_| !local) {
                                let at = pos2(edge, cy - if disk { 25. } else { 10. });
                                let (left, clicked) = self.computers.link(ui, at, name, l);
                                edge = left;
                                if clicked {
                                    paired = Some(name.clone());
                                }
                            }
                            if let Some(volume) = row.volume {
                                use crate::storage::Volume;
                                let paused = volume == Volume::Paused;
                                let (color, state) = match opens {
                                    true => (MUTED, lang::CHECKING[l].into()),
                                    false => home::state(row, &self.live, l),
                                };
                                let left = x + 48.;
                                let online = volume == Volume::Online;
                                let rw = row.detail.starts_with("RW");
                                // The button names the access, so do not repeat it.
                                let detail = if online {
                                    row.detail[2..].trim_start()
                                } else {
                                    &row.detail
                                };
                                let clip = r(left, cy - 38., end - left, 45.);
                                let text = p.with_clip_rect(clip.intersect(p.clip_rect()));
                                home::line(&p, left, cy - 25., &row.title, 16., edge - left, INK);
                                label(&text, left, cy - 5., detail, 14., MUTED);
                                let path = clip.with_max_x(edge);
                                ui.interact(path, ui.scope_id().with(("path", i)), Sense::hover())
                                    .on_hover_text(format!(
                                        "{}\n{}\n{state}",
                                        row.title, row.detail
                                    ));
                                let (access, small) = (132., 86.);
                                let mut taken = small + 6. + BIN;
                                if online {
                                    taken += access + 6.;
                                }
                                p.circle_filled(pos2(left + 4., cy + 21.), 4., color);
                                let room = end - left - taken - 22.;
                                home::line(&p, left + 16., cy + 21., &state, 14., room, color);
                                ui.scope_builder(controls, |ui| {
                                    if bin(ui, r(end - BIN, cy + 6., BIN, BIN), lang::REMOVE[l]) {
                                        self.removing = Some(row.clone());
                                    }
                                    if opens {
                                        ui.disable();
                                    }
                                    if online
                                        && button(
                                            ui,
                                            r(end - taken, cy + 7., access, 28.),
                                            if rw {
                                                lang::FILES_RW[l]
                                            } else {
                                                lang::FILES_RO[l]
                                            },
                                            false,
                                        )
                                    {
                                        storage = Some(i);
                                    }
                                    if button(
                                        ui,
                                        r(end - BIN - 6. - small, cy + 7., small, 28.),
                                        if paused {
                                            lang::RESUME[l]
                                        } else {
                                            lang::PAUSE[l]
                                        },
                                        false,
                                    ) {
                                        change = Some(row.clone());
                                    }
                                });
                                continue;
                            }
                            if movable {
                                let (left, low) = (x + 48., cy + 21.);
                                let detail = home::describe(row, l);
                                home::line(&p, left, cy - 25., &row.title, 16., edge - left, INK);
                                home::line(&p, left, cy - 5., &detail, 14., end - left, MUTED);
                                let used = self.live.clients.contains_key(&row.title);
                                let (color, state) = home::state(row, &self.live, l);
                                ui.scope_builder(controls, |ui| {
                                    let bin_at = r(end - BIN, low - BIN / 2., BIN, BIN);
                                    if bin(ui, bin_at, lang::REMOVE[l]) {
                                        self.removing = Some(row.clone());
                                    }
                                    let on = sharing::switches(row);
                                    let b = r(bin_at.left() - 57., low - 13., 47., 26.);
                                    let name = lang::SWITCHING[l];
                                    if switch(ui, b, "switching", name, on) {
                                        move_ = Some((row.title.clone(), !on));
                                    }
                                    let words = r(b.left() - 112., low - 13., 106., 26.);
                                    fitted(&p, words, name, INK);
                                    ui.interact(words, ui.scope_id().with("why"), Sense::hover())
                                        .on_hover_text(lang::SWITCH_NOTE[l]);
                                    let action = r(words.left() - 116., low - 14., 112., 28.);
                                    let mut stop = words.left();
                                    if row.spec[0] == "input" && used {
                                        stop = action.left();
                                        if button(ui, action, lang::GIVE[l], false) {
                                            give = Some(row.title.clone());
                                        }
                                    } else if !used && !sharing::ready(row) {
                                        stop = action.left();
                                        if button(ui, action, lang::RESUME[l], true) {
                                            resume = Some(row.clone());
                                        }
                                    }
                                    p.circle_filled(pos2(left + 4., low), 4., color);
                                    let room = stop - left - 24.;
                                    home::line(&p, left + 16., low, &state, 14., room, color);
                                });
                                continue;
                            }
                            // A word stands before the switch.
                            if local && !paused {
                                edge = end - 134.;
                            }
                            let mut left = x + 48.;
                            home::line(&p, left, cy - 10., &row.title, 16., edge - left, INK);
                            let peers = row
                                .grant
                                .as_ref()
                                .and_then(|name| self.live.clients.get(name));
                            let (mut color, mut detail) = (MUTED, home::describe(row, l));
                            if !local || paused {
                                let (now, state) = home::state(row, &self.live, l);
                                p.circle_filled(pos2(left + 4., cy + 11.), 4., now);
                                left += 15.;
                                color = now;
                                detail = match row.damaged() {
                                    true => state,
                                    false => format!("{state}    {detail}"),
                                };
                            } else if let Some(set) = peers {
                                let names = set.iter().cloned().collect::<Vec<_>>().join(", ");
                                detail = format!("{detail}    {names}");
                            }
                            let room = if local { edge } else { free } - left;
                            home::line(&p, left, cy + 11., &detail, 14., room, color);
                            ui.interact(
                                r(x + 46., cy - 24., edge - x - 46., 48.),
                                ui.scope_id().with(("device", i)),
                                Sense::hover(),
                            )
                            .on_hover_text(format!("{}\n{detail}", row.title));
                            ui.scope_builder(controls.clone(), |ui| {
                                let b = r(aside - 86., cy - 14., 86., 28.);
                                if paused && button(ui, b, lang::RESUME[l], true) {
                                    self.resuming = Some(row.clone());
                                }
                                // A saved share is gone when it is off, so ask first.
                                let b = r(end - BIN, cy - BIN / 2., BIN, BIN);
                                if !local && bin(ui, b, lang::REMOVE[l]) {
                                    self.removing = Some(row.clone());
                                }
                            });
                            if !local {
                                continue;
                            }
                            if row.spec.is_empty() {
                                let print = row.kind == Kind::Printer;
                                let t = if row.grant.is_some() {
                                    lang::SHARED[self.lang.0]
                                } else if row.kind == Kind::Drive {
                                    lang::FILES_CREATE[self.lang.0]
                                } else if print {
                                    lang::IPP[self.lang.0]
                                } else {
                                    lang::USB[self.lang.0]
                                };
                                let b = r(end - 114., cy - 15., 114., 30.);
                                if link(ui, b, ("backend", i), t) {
                                    if row.grant.is_some() {
                                        open = true;
                                    } else if row.kind == Kind::Drive {
                                        storage = Some(i)
                                    } else if row.bus.is_some() && !print {
                                        offer = Some(row.clone());
                                    } else {
                                        add = Some(!print)
                                    }
                                }
                            } else {
                                let on = row.grant.is_some();
                                if !paused {
                                    let (word, color) = match peers {
                                        Some(_) => (lang::CONNECTED[l], GREEN),
                                        None if on => (lang::IDLE[l], MUTED),
                                        None => (lang::OFF[l], MUTED),
                                    };
                                    let at = pos2(aside, cy);
                                    let font = FontId::proportional(14.);
                                    p.text(at, Align2::RIGHT_CENTER, word, font, color);
                                }
                                let b = r(end - 47., cy - 13., 47., 26.);
                                let id = (local, &row.title, &row.detail);
                                if switch(&mut ui.new_child(controls), b, id, &row.title, on) {
                                    toggle = Some(i)
                                }
                            }
                        }
                    });
            },
        );
        if let Some(row) = offer {
            self.sharing.offer(row);
        }
        if let Some((name, on)) = move_ {
            self.set_switching(&name, on);
            return;
        }
        if let Some(name) = give {
            self.sharing.give(&name);
        }
        if let Some(name) = paired {
            self.computers.show(name, &self.ctx, &self.dir);
        }
        if let Some(row) = resume {
            self.resume(&row);
            return;
        }
        if open {
            self.navigate(Page::Shared);
            return;
        }
        if let Some(row) = change {
            self.change_folder(row, false);
            return;
        }
        if let Some(i) = storage {
            let row = rows[i].clone();
            self.navigate(Page::Add);
            self.files = files::Files::default();
            self.files.active = true;
            if let Some(name) = row.grant
                && let Ok((rw, path)) = crate::storage::detail(row.spec[1].trim_end())
            {
                self.files.edit = true;
                self.files.name = name;
                self.files.rw = rw;
                self.files.root = path.display().to_string();
            }
            return;
        }
        if let Some(i) = toggle {
            // Another computer loses the device, so ask first.
            if self.in_use(&rows[i]) {
                self.removing = Some(rows[i].clone());
            } else {
                self.switch_off_or_on(rows[i].clone());
            }
        }
        if let Some(usb) = add {
            self.mode(usb);
            self.navigate(Page::Add)
        }
    }
    /// Whether another computer uses this share now.
    fn in_use(&self, row: &Row) -> bool {
        let name = row.grant.as_ref();
        name.is_some_and(|name| self.live.clients.contains_key(name))
    }
    /// Asks before a share is removed, on every page that has the button.
    fn confirm_removal(&mut self, ctx: &Context) {
        let Some(row) = self.removing.clone() else {
            return;
        };
        let l = self.lang.0;
        let live = self.in_use(&row);
        let share = row.grant.as_deref().unwrap_or_default();
        let paired = self.computers.of(share).next().is_some();
        let answer = question(
            ctx,
            [lang::REMOVE[l], lang::CANCEL_REMOVE[l]],
            &row.title,
            &home::describe(&row, l),
            if self.computers.forget {
                lang::FORGET_THEM_NOTE[l]
            } else {
                lang::KEEP_FILES[l]
            },
            live.then_some(lang::REMOVE_LIVE[l]),
            paired.then_some((lang::FORGET_THEM[l], &mut self.computers.forget)),
        );
        if let Some(remove) = answer {
            self.removing = None;
            let forget = std::mem::take(&mut self.computers.forget) && remove;
            self.computers.going = forget.then(|| share.to_owned());
        }
        if answer == Some(true) {
            if row.volume.is_some() {
                self.change_folder(row, true);
            } else {
                self.switch_off_or_on(row);
            }
        }
    }
    /// Asks before a key goes on after a wrong PIN.
    fn confirm_resume(&mut self, ctx: &Context) {
        let Some(row) = self.resuming.clone() else {
            return;
        };
        let l = self.lang.0;
        let answer = question(
            ctx,
            [lang::RESUME[l], lang::CANCEL_REMOVE[l]],
            &row.title,
            &home::describe(&row, l),
            lang::PIN_CHECK[l],
            Some(lang::PIN_LIMIT[l]),
            None,
        );
        if answer.is_some() {
            self.resuming = None;
        }
        if answer == Some(true) {
            self.error.clear();
            if let Err(e) = Pause::end(&self.dir) {
                self.error = lang::error(&e, self.lang);
            }
            self.live.paused = Pause::read(&self.dir);
        }
    }
    /// What the close button of the window does.
    fn on_close(&self, busy: bool) -> Closing {
        if self.finish.shrink && cfg!(not(target_os = "macos")) {
            #[cfg(windows)]
            if self.tray.as_ref().is_some_and(tray::Tray::added) {
                return Closing::Hide;
            }
            Closing::Minimize
        } else if busy {
            Closing::Ask
        } else {
            Closing::Quit
        }
    }
    /// Connections and transfers of the user, and short work that must finish.
    fn busy(&self) -> (bool, bool) {
        (
            !self.tunnels.is_empty() || update::Running::any(),
            self.sharing.busy()
                || self.jobs.busy()
                || self.leave_job.is_some()
                || self.worker.is_some(),
        )
    }
    /// Shows the question. The window can be behind others or minimized.
    fn ask_to_quit(&mut self) {
        self.closing = true;
        #[cfg(target_os = "linux")]
        tray::show(&self.ctx);
        #[cfg(not(target_os = "linux"))]
        self.raise();
    }
    /// Brings the window back from the notification area or the taskbar.
    #[cfg(not(target_os = "linux"))]
    fn raise(&self) {
        for cmd in [
            ViewportCommand::Visible(true),
            ViewportCommand::Minimized(false),
            ViewportCommand::Focus,
        ] {
            self.ctx.send_viewport_cmd(cmd);
        }
    }
    #[cfg(windows)]
    fn tray_news(&mut self) {
        let Some(asked) = self.tray.as_ref().map(tray::Tray::asked) else {
            return;
        };
        if asked.open || asked.again {
            self.raise();
        }
        // An installer may have replaced this program while it ran.
        if asked.again {
            self.update.replaced();
        }
        if asked.quit {
            self.quit();
        }
    }
    /// For buttons that say so. It never minimizes the window instead.
    fn quit(&mut self) {
        match self.busy() {
            (false, false) => {
                self.quitting = true;
                self.ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            _ => self.ask_to_quit(),
        }
    }
    /// Asks before the end of the app ends the connections as well.
    fn confirm_quit(&mut self, ctx: &Context) {
        if !self.closing {
            return;
        }
        let l = self.lang.0;
        let answer = question(
            ctx,
            [lang::QUIT[l], lang::CANCEL_REMOVE[l]],
            "PortRipple",
            "",
            lang::QUIT_NOTE[l],
            None,
            None,
        );
        if let Some(quit) = answer {
            self.closing = false;
            if quit {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }
    /// Asks before a connection to another computer is removed.
    fn confirm_leaving(&mut self, ctx: &Context) {
        let l = self.lang.0;
        if let Some(result) = self.leave_job.as_ref().and_then(|j| j.try_recv().ok()) {
            self.leave_job = None;
            self.home.reload();
            if let Err(e) = result {
                self.error = crate::printable(&e.to_string());
            }
        }
        let Some(link) = self.leaving.clone() else {
            return;
        };
        let answer = question(
            ctx,
            [lang::FORGET[l], lang::CANCEL_REMOVE[l]],
            &link.title,
            &link.detail,
            lang::FORGET_NOTE[l],
            None,
            None,
        );
        if answer.is_some() {
            self.leaving = None;
        }
        if answer == Some(true) {
            self.error.clear();
            self.sharing.forget(&link.alias);
            for i in (0..self.tunnels.len()).rev() {
                if self.tunnels[i].host == link.alias {
                    self.close(i);
                }
            }
            // Ejecting a volume can take seconds.
            let (tx, rx) = mpsc::channel();
            self.leave_job = Some(rx);
            let (dir, ctx) = (self.dir.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(crate::pair::forget(&dir, &link.alias));
                ctx.request_repaint();
            });
        }
    }
    /// Copies `value` and says so on the button for a moment.
    fn copy_button(&mut self, ui: &mut Ui, at: Rect, title: &str, value: String) {
        let shown = Duration::from_millis(1600);
        let done = self.copied.is_some_and(|t| t.elapsed() < shown);
        let text = if done {
            lang::COPIED[self.lang.0]
        } else {
            title
        };
        if press(ui, at, text, false).on_hover_text(&value).clicked() {
            ui.ctx().copy_text(value);
            self.copied = Some(std::time::Instant::now());
            ui.ctx().request_repaint_after(shown);
        }
    }
    fn mode(&mut self, usb: bool) {
        self.usb = usb;
        self.port = if usb { "3240" } else { "8631" }.into();
    }
    fn submit(&mut self, ctx: &Context) {
        self.error.clear();
        if self.page == Page::Client {
            match Tunnel::start(
                self.host.trim(),
                self.local_port.trim(),
                if self.key {
                    crate::pair::Kind::Key
                } else {
                    crate::pair::Kind::Printer
                },
                self.lang,
                false,
            ) {
                Ok(t) => {
                    self.tunnels.push(t);
                    self.adding_link = false;
                }
                Err(e) => self.error = lang::error(&e, self.lang),
            }
            return;
        }
        let name = self.name.trim().to_owned();
        if name.is_empty()
            || name.len() > 48
            || !name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            self.error = lang::BADNAME[self.lang.0].into();
            return;
        }
        if crate::port(self.port.trim()).is_err() {
            self.error = lang::BADPORT[self.lang.0].into();
            return;
        }
        if self.usb && self.bus.trim().is_empty() {
            self.error = lang::BADBUS[self.lang.0].into();
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.worker = Some(rx);
        let (port, bus, usb, dir, ctx) = (
            self.port.trim().to_string(),
            self.bus.trim().to_string(),
            self.usb,
            self.dir.clone(),
            ctx.clone(),
        );
        std::thread::spawn(move || {
            let result = if usb {
                shares::add(&dir, &name, &["usbip", &port, &bus])
            } else {
                shares::add(&dir, &name, &["ipp", &port])
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    fn form(&mut self, ui: &mut Ui, area: Rect) {
        let client = self.page == Page::Client;
        // Very long input fields are hard to read. A file list uses the width.
        let area = if client {
            area
        } else {
            area.with_max_x(area.right().min(area.left() + 640.))
        };
        let p = ui.painter().clone();
        let x = area.left();
        let y = area.top();
        let l = self.lang.0;
        // The security key client exists on Linux only.
        let mut kinds = vec![if client {
            lang::LINK_USB[l]
        } else {
            lang::PRINTER[l]
        }];
        if !client {
            kinds.push(lang::USB_DEVICE[l]);
        } else if cfg!(target_os = "linux") {
            kinds.push(lang::SECURITY_KEY[l]);
        }
        kinds.push(lang::FILES[l]);
        let storage = kinds.len() - 1;
        let current = if self.files.active {
            storage
        } else {
            usize::from(if client { self.key } else { self.usb })
        };
        let w = (140. * kinds.len() as f32).min(area.width());
        if let Some(n) = segmented(ui, r(x, y, w, 32.), &kinds, current)
            && n != current
        {
            self.error.clear();
            if n == storage && !client {
                self.files = files::Files::default();
            }
            self.files.active = n == storage;
            if n != storage {
                if client {
                    self.key = n == 1
                } else {
                    self.mode(n == 1)
                }
            }
        }
        if self.files.active {
            // The form can wait for an answer while a transfer goes on.
            ui.scope(|ui| self.files_form(ui, area));
            if client {
                self.progress(ui, area);
            }
            return;
        }
        let fields = if client {
            let mut f = vec![(
                lang::ALIAS[self.lang.0],
                &mut self.host,
                if self.key {
                    "key-a, key-b"
                } else {
                    "printer-a, printer-b"
                },
            )];
            if !self.key {
                f.push((lang::LOCALPORT[self.lang.0], &mut self.local_port, "18631"))
            }
            f
        } else {
            let mut f = vec![
                (lang::NAME[self.lang.0], &mut self.name, "office"),
                (lang::PORT[self.lang.0], &mut self.port, "8631"),
            ];
            if self.usb {
                f.push((lang::BUS[self.lang.0], &mut self.bus, "1-2"))
            }
            f
        };
        let mut enter = false;
        for (i, (t, value, hint)) in fields.into_iter().enumerate() {
            let cy = y + 64. + i as f32 * 42.;
            field_name(&p, pos2(x, cy), t, 112.);
            let resp = ui.put(
                r(x + 120., cy - 16., area.width() - 122., 32.),
                TextEdit::singleline(value)
                    .font(FontId::proportional(15.))
                    .hint_text(RichText::new(hint).size(15.))
                    .desired_width(f32::INFINITY)
                    .frame(
                        Frame::new()
                            .fill(PAPER)
                            .stroke(Stroke::new(1., FIELD))
                            .corner_radius(12)
                            .inner_margin(vec2(11., 6.)),
                    ),
            );
            enter |= resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        }
        let note = if client {
            if self.key && cfg!(windows) {
                lang::KEY_NOTE[self.lang.0]
            } else if self.key {
                lang::UHID[self.lang.0]
            } else {
                lang::LISTEN[self.lang.0]
            }
        } else if self.usb {
            lang::EXPORT[self.lang.0]
        } else {
            lang::QUEUES[self.lang.0]
        };
        let bottom = y + if !client && self.usb { 178. } else { 136. };
        let note = p.layout(note.into(), FontId::proportional(14.), MUTED, area.width());
        // The button keeps its place unless the note is long.
        let below = bottom + note.size().y.max(34.) + 14.;
        p.galley(pos2(x, bottom), note, MUTED);
        if self.worker.is_none()
            && (button(
                ui,
                r(x, below, 145., 32.),
                if client {
                    if self.key {
                        lang::KEY[self.lang.0]
                    } else {
                        lang::START[self.lang.0]
                    }
                } else {
                    lang::SAVE[self.lang.0]
                },
                true,
            ) || enter)
        {
            self.submit(ui.ctx());
        }
        if self.worker.is_some() {
            label(&p, x, below + 16., lang::WAIT[self.lang.0], 14., MUTED);
        }
    }
    fn connections(&mut self, ui: &mut Ui, area: Rect) {
        let l = self.lang.0;
        let p = ui.painter().clone();
        let x = area.left();
        let y = area.top();
        if self.adding_link {
            if button(
                ui,
                r(area.right() - 118., y - 41., 118., 30.),
                lang::BACK_LINK[l],
                false,
            ) || ui.input(|i| i.key_pressed(Key::Escape))
            {
                self.navigate(Page::Client);
            } else {
                self.form(ui, area);
            }
            return;
        }
        let bottom = area.bottom() - 32.;
        if button(ui, r(x, bottom, 184., 32.), lang::PAIR_IN[l], true) {
            self.pairing = pairing::Pairing::joining();
            self.navigate(Page::Guide);
            return;
        }
        let add = r(x + 192., bottom, 160., 32.);
        if button(ui, add, lang::NEW_LINK[l], false) {
            self.adding_link = true;
            self.error.clear();
            return;
        }
        let rows = r(x, y - 4., area.width(), area.height() - 38.);
        #[cfg(target_os = "macos")]
        let rows = self.unsent(ui, rows);
        if self.use_rows(ui, rows, true) == 0 {
            let c = area.center();
            glyph(&p, c - vec2(0., 46.), Kind::Usb);
            p.text(
                c,
                Align2::CENTER_CENTER,
                lang::NO_THEIRS[l],
                FontId::proportional(16.),
                INK,
            );
        }
    }
}
/// Asks before something is removed. None while there is no answer. The option
/// is a switch.
fn question(
    ctx: &Context,
    [remove, cancel]: [&str; 2],
    title: &str,
    what: &str,
    note: &str,
    warning: Option<&str>,
    option: Option<(&str, &mut bool)>,
) -> Option<bool> {
    let frame = Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1., EDGE))
        .corner_radius(20)
        .inner_margin(20);
    let mut answer = None;
    let modal = Modal::new(Id::unique("remove-share"))
        .frame(frame)
        .show(ctx, |ui| {
            let p = ui.painter().clone();
            let least = if warning.is_some() { 190. } else { 150. };
            let lay = |text: &str, c| p.layout(text.into(), FontId::proportional(14.), c, 380.);
            let note = lay(note, INK);
            let warning = warning.map(|text| lay(text, rgb(0x9b4d05)));
            let below = 54. + note.size().y + 8.;
            // Some languages need more lines.
            let end = below + warning.as_ref().map_or(0., |w| w.size().y + 8.);
            let height = (end + 34.).max(least) + if option.is_some() { 40. } else { 0. };
            let (a, _) = ui.allocate_exact_size(vec2(380., height), Sense::hover());
            let title = format!("{remove}: {title}");
            home::line(&p, a.left(), a.top() + 12., &title, 17., a.width(), INK);
            home::line(&p, a.left(), a.top() + 38., what, 14., a.width(), MUTED);
            p.galley(a.min + vec2(0., 54.), note, INK);
            if let Some(warning) = warning {
                p.galley(a.min + vec2(0., below), warning, INK);
            }
            let bottom = a.bottom() - 32.;
            if let Some((text, on)) = option {
                let b = r(a.right() - 46., bottom - 42., 46., 26.);
                let room = b.left() - a.left() - 12.;
                home::line(&p, a.left(), b.center().y, text, 14., room, INK);
                *on ^= switch(ui, b, "option", text, *on);
            }
            if button(ui, r(a.right() - 238., bottom, 114., 32.), cancel, false) {
                answer = Some(false);
            }
            if danger(ui, r(a.right() - 114., bottom, 114., 32.), remove) {
                answer = Some(true);
            }
        });
    motion::unfold(ctx, modal.response.layer_id, modal.response.rect);
    if modal.should_close() && answer.is_none() {
        answer = Some(false);
    }
    answer
}
impl eframe::App for Console {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if self.finish.check && !cfg!(any(test, feature = "visual-tests")) {
            self.update.poll(ctx);
        }
        let (connected, working) = self.busy();
        if !self.quitting && self.update.finish(ctx, connected, working) {
            // If another computer has the keyboard and mouse now, it keeps them.
            let here = |t: &&Tunnel| !matches!(t.state(), model::State::Away(_));
            let open = self.tunnels.iter().filter(here);
            let links = open.map(|t| update::entry(&t.host, t.kind)).collect();
            self.update.relaunch(&self.dir, links);
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.live.changes(ctx, &self.dir) {
            self.refresh();
        }
        if self.live.changed {
            self.home.reload();
        }
        #[cfg(target_os = "linux")]
        if let Some(t) = &mut self.tray {
            t.sync(&self.live.remote);
        }
        #[cfg(target_os = "linux")]
        if self.tray.as_ref().is_some_and(tray::Tray::exiting) {
            self.quit();
        }
        #[cfg(windows)]
        self.tray_news();
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            match self.on_close(connected || working) {
                Closing::Quit => self.quitting = true,
                Closing::Minimize => {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                #[cfg(windows)]
                Closing::Hide => {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                }
                Closing::Ask => {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    self.ask_to_quit();
                }
            }
        }
    }
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.update_effect(frame);
        self.fit(ui);
        self.render(ui);
        self.glyphs.cover(ui.ctx(), self.lang.0);
    }
}
/// How much larger everything is drawn in a window of this size. Text grows
/// with a large window. In a small one the layout changes and text stays.
fn growth(window: Vec2) -> f32 {
    let fit = (window.x / SIZE[0]).min(window.y / SIZE[1]);
    // Steps, because every size needs its own set of letters.
    ((1. + (fit - 1.) / 2.).clamp(1., 1.4) * 20.).round() / 20.
}
impl Console {
    fn fit(&mut self, ui: &Ui) {
        let zoom = ui.ctx().zoom_factor();
        // Ctrl with plus or minus changes the zoom. Keep that choice.
        let own = zoom / self.growth;
        let next = growth(ui.max_rect().size() * zoom);
        if next != self.growth {
            self.growth = next;
            ui.ctx().set_zoom_factor(own * next);
        }
    }
    fn render(&mut self, ui: &mut Ui) {
        if let Some(result) = self.scan.as_ref().and_then(|r| r.try_recv().ok()) {
            self.scan = None;
            match result {
                Ok(rows) => self.local = rows,
                Err(e) => {
                    self.local.clear();
                    self.scan_error = format!("{} {e}", lang::HARDWARE[self.lang.0]);
                }
            }
        }
        self.answers();
        if let Some(result) = self.worker.as_ref().and_then(|r| r.try_recv().ok()) {
            self.worker = None;
            match result {
                Ok(()) => {
                    self.name.clear();
                    self.navigate(Page::Shared)
                }
                Err(e) => {
                    self.error = if e.kind() == io::ErrorKind::AlreadyExists {
                        lang::EXISTS[self.lang.0].into()
                    } else {
                        e.to_string()
                    }
                }
            }
        }
        self.transferred(ui.ctx());
        if !self.tunnels.is_empty() {
            for i in (0..self.tunnels.len()).rev() {
                if !self.tunnels[i].alive() {
                    let t = &self.tunnels[i];
                    let (host, reason) = (t.host.clone(), t.reason());
                    let link = self.home.links.iter().find(|link| link.alias == host);
                    let name = link.map_or(&t.label, |link| &link.share);
                    self.error = format!("{name}: {}", lang::reason(&reason, self.lang));
                    self.ended.insert(host, reason);
                    self.close(i);
                }
            }
            // Somebody who comes back to the window wants to use it now.
            if ui.input(|i| i.raw.events.contains(&Event::WindowFocused(true))) {
                self.tunnels.iter_mut().for_each(Tunnel::retry);
            }
            ui.ctx().request_repaint_after(Duration::from_secs(2));
        }
        #[cfg(feature = "visual-tests")]
        if let Ok(path) = std::env::var("YS_PREVIEW") {
            self.page = match std::env::var("YS_VIEW").as_deref() {
                Ok("storage") => {
                    self.files.name = "drop".into();
                    self.files.root = if cfg!(target_os = "macos") {
                        "/Volumes/USB/PortRipple"
                    } else {
                        "/media/usb/PortRipple"
                    }
                    .into();
                    self.files.rw = true;
                    self.files.active = true;
                    Page::Add
                }
                Ok(view @ ("listing" | "names")) => {
                    self.files.demo(view == "names");
                    self.adding_link = true;
                    Page::Client
                }
                Ok("browse") => {
                    self.files.active = true;
                    self.adding_link = true;
                    Page::Client
                }
                Ok("picker") => {
                    self.choosing_language = true;
                    Page::Home
                }
                Ok("ask") => {
                    self.home.demo();
                    self.removing = self.shared.iter().find(|r| r.volume.is_none()).cloned();
                    self.live.clients =
                        [("office".to_owned(), ["192.168.1.24".to_owned()].into())].into();
                    Page::Home
                }
                Ok("leave") => {
                    self.home.demo();
                    self.leaving = Some(home::Leaving {
                        alias: "photos-Studio".into(),
                        title: "photos".into(),
                        detail: format!("Studio    {}", lang::FILES[self.lang.0]),
                    });
                    Page::Home
                }
                Ok("shared") => Page::Shared,
                Ok("switching") => {
                    self.live.clients =
                        [("fly-mouse".to_owned(), ["192.168.1.24".to_owned()].into())].into();
                    Page::Shared
                }
                #[cfg(unix)]
                Ok(view @ ("states" | "states-home")) => {
                    self.home.demo();
                    if self.tunnels.is_empty() {
                        (self.tunnels, self.ended) = home::demo_states();
                    }
                    if view == "states" {
                        Page::Client
                    } else {
                        Page::Home
                    }
                }
                Ok("offer") => {
                    let row = model::Row {
                        volume: None,
                        title: "2.4G Fly Mouse".into(),
                        detail: "USB    0627:0001".into(),
                        kind: Kind::Mouse,
                        grant: None,
                        spec: vec![],
                        bus: Some("1-2".into()),
                    };
                    self.sharing.demo(Some(row), None);
                    Page::Local
                }
                Ok("consent") => {
                    self.home.demo();
                    self.sharing.demo(None, self.home.demo_link());
                    Page::Home
                }
                Ok("remove") => {
                    self.removing = self.shared.iter().find(|r| r.volume.is_some()).cloned();
                    Page::Shared
                }
                Ok("paired") => {
                    self.computers.show("office".into(), &self.ctx, &self.dir);
                    Page::Shared
                }
                Ok("error") => {
                    self.error = format!(
                        "{} ssh: connect to host lab-printer port 22: Connection refused",
                        lang::ENDED[self.lang.0]
                    );
                    Page::Shared
                }
                Ok("add") => Page::Add,
                Ok("client") => Page::Client,
                Ok("appearance") => Page::Appearance,
                Ok("update") => {
                    self.update.demo();
                    Page::Appearance
                }
                Ok(view @ ("pair" | "join")) => {
                    self.pairing.demo(view == "join");
                    Page::Guide
                }
                Ok("local") => Page::Local,
                _ => {
                    self.home.demo();
                    self.live.remote = vec![("yubikey-Studio".into(), "1050:0407".into(), true)];
                    self.live.clients =
                        [("archive".to_owned(), ["192.168.1.24".to_owned()].into())].into();
                    Page::Home
                }
            };
            #[cfg(target_os = "linux")]
            let ready = self.wall_job.is_none();
            #[cfg(not(target_os = "linux"))]
            let ready = true;
            if ready && self.scan.is_none() && ui.ctx().cumulative_pass_nr() >= 20 {
                ui.ctx().request_screenshot(move |im| {
                    let pixels: Vec<u8> = im.pixels().iter().flat_map(|p| p.to_array()).collect();
                    image::save_buffer(
                        path,
                        &pixels,
                        im.width() as u32,
                        im.height() as u32,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                    std::process::exit(0);
                });
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(70));
            }
        }
        let box_ = ui.max_rect();
        let p = ui.painter().clone();
        #[cfg(target_os = "macos")]
        self.title_area(ui, box_);
        self.wall.background(&p, box_);
        let rail = box_.width() < RAIL;
        let sidebar = if rail { ICONS } else { FULL };
        let edge = box_.left() + 10.;
        self.wall.sheet(&p, box_, edge + sidebar + 10.);
        let side = r(edge, box_.top() + 10., sidebar, box_.height() - 20.);
        // The language list needs the full width and then lies over the page.
        let over = rail && self.choosing_language;
        if !over {
            self.sidebar(ui, side, rail);
        }
        let paper = r(
            edge + sidebar + 10.,
            box_.top() + 10.,
            box_.width() - sidebar - 30.,
            box_.height() - 20.,
        );
        let a = paper.shrink2(vec2(22., 18.));
        let title = match self.page {
            Page::Home => lang::HOME[self.lang.0],
            Page::Local => lang::LOCAL[self.lang.0],
            Page::Shared => lang::SHARED[self.lang.0],
            Page::Add => lang::ADD[self.lang.0],
            Page::Client => lang::REMOTE[self.lang.0],
            Page::Appearance => lang::APPEARANCE[self.lang.0],
            Page::Guide => lang::GUIDE[self.lang.0],
        };
        label(&p, a.left(), a.top() + 14., title, 22., INK);
        let body = Rect::from_min_max(
            a.min + vec2(0., 40.),
            a.max - vec2(0., if self.error.is_empty() { 0. } else { 50. }),
        );
        // Lists scroll by themselves. These pages scroll when they do not fit.
        let need = match self.page {
            Page::Appearance if cfg!(target_os = "macos") => 350.,
            Page::Appearance if self.login.is_some() => 414.,
            Page::Appearance => 382.,
            Page::Add => 290.,
            Page::Guide => 268.,
            _ => 0.,
        };
        if body.height() < need {
            ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                ScrollArea::vertical()
                    .id_salt("page")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let size = vec2(body.width(), need);
                        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
                        self.page(ui, area);
                    });
            });
        } else {
            self.page(ui, body);
        }
        self.confirm_removal(ui.ctx());
        self.confirm_resume(ui.ctx());
        self.computers(ui.ctx());
        self.confirm_leaving(ui.ctx());
        self.confirm_quit(ui.ctx());
        self.sharing(ui.ctx());
        if !self.error.is_empty() {
            let red = rgb(0x9d1c31);
            let strip = r(a.left(), a.bottom() - 42., a.width(), 42.);
            let resp = ui
                .interact(strip, ui.scope_id().with("error"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, &self.error));
            p.rect(
                strip,
                14,
                rgb(0xfdebee),
                Stroke::new(1., if resp.has_focus() { red } else { ROSE }),
                StrokeKind::Inside,
            );
            let c = pos2(strip.right() - 22., strip.center().y);
            for d in [vec2(4., 4.), vec2(4., -4.)] {
                p.line_segment([c - d, c + d], Stroke::new(1.8, red));
            }
            let text = p.with_clip_rect(strip);
            let at = strip.min + vec2(14., 4.);
            paragraph(&text, at, &self.error, strip.width() - 62., 2, red);
            if resp.on_hover_text(&self.error).clicked() {
                self.error.clear();
            }
        }
        if over {
            let side = side.with_max_x(side.left() + FULL);
            // Nothing below the list may react to a click on it.
            ui.interact(side, ui.scope_id().with("languages"), Sense::click());
            for i in 1..=5 {
                p.rect_filled(side.expand(i as f32 * 2.), 18 + i * 2, shade(6));
            }
            p.rect_filled(side, 18, rgb(0xf1f6fc));
            self.sidebar(ui, side, false);
        }
    }
    /// The page takes the clicks beside the window buttons, so it also moves the
    /// window there. Buttons of the page lie over this area.
    #[cfg(target_os = "macos")]
    fn title_area(&self, ui: &mut Ui, window: Rect) {
        let area = window.with_max_y(window.top() + 2. * cocoa::LIGHTS[0]);
        let id = ui.scope_id().with("title area");
        // Not a stop for the Tab key.
        let resp = ui.interact(area, id, Sense::CLICK | Sense::DRAG);
        if resp.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        if resp.double_clicked() {
            let large = ui.input(|i| i.viewport().maximized == Some(true));
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::Maximized(!large));
        }
    }
    fn page(&mut self, ui: &mut Ui, body: Rect) {
        match self.page {
            Page::Home => self.home(ui, body),
            Page::Local | Page::Shared => self.list(ui, body),
            Page::Client => self.connections(ui, body),
            Page::Add => self.form(ui, body),
            Page::Appearance => self.appearance(ui, body),
            Page::Guide => self.pairing(ui, body),
        }
    }
}
/// The window in points. A laptop at 200 % has about 1280 x 670 of them.
const SIZE: [f32; 2] = [860., 530.];
const LEAST: [f32; 2] = [576., 450.];
/// Width of the sidebar with names, and the window width that has room for it.
const FULL: f32 = 200.;
const RAIL: f32 = 800.;
/// Width of the sidebar with icons only. The window buttons of macOS fit in it.
const ICONS: f32 = 68.;
/// `quiet` starts with the icon alone, as at sign-in. Only Windows has that.
pub fn run(path: Option<&Path>, quiet: bool) -> io::Result<()> {
    let _ = quiet;
    #[cfg(windows)]
    tray::leave_console();
    let dir = match path {
        Some(p) => p.to_path_buf(),
        None => crate::profile::default_dir()?,
    };
    if !dir.is_absolute() {
        return Err(crate::invalid());
    }
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir)?;
    #[cfg(target_os = "macos")]
    if path.is_none()
        && let Err(e) = crate::mac_install::reconcile()
    {
        crate::eprint!("PortRipple migration: {e}");
    }
    #[cfg(target_os = "linux")]
    let listener = if path.is_none() {
        let Some(s) = tray::primary(&dir)? else {
            return Ok(());
        };
        Some(s)
    } else {
        None
    };
    #[cfg(windows)]
    let instance = if path.is_none() {
        let Some(instance) = tray::primary(quiet)? else {
            return Ok(());
        };
        Some(instance)
    } else {
        None
    };
    // Taken before the wait, during which an installer can replace the program.
    #[cfg(windows)]
    let update = update::Update::new();
    #[cfg(windows)]
    let icon = {
        if path.is_none()
            && let Err(e) = tray::login::install_default(&dir)
        {
            crate::eprint!("PortRipple start at sign-in: {e}");
        }
        let icon = tray::Tray::start(Lang::load(&dir), path.is_none());
        // Nothing to show yet, so no window is made until it is asked for.
        if quiet && icon.as_ref().is_some_and(|icon| !icon.wait()) {
            return Ok(());
        }
        icon
    };
    let size = SIZE;
    #[cfg(feature = "visual-tests")]
    let size = std::env::var("YS_SIZE")
        .ok()
        .and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some([w.parse().ok()?, h.parse().ok()?])
        })
        .unwrap_or(size);
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id("portripple")
            .with_title(lang::TITLE[Lang::load(&dir).0])
            .with_transparent(cfg!(any(target_os = "macos", target_os = "linux", windows)))
            .with_icon(app_icon())
            .with_inner_size(size)
            .with_min_inner_size(LEAST),
        ..Default::default()
    };
    // The sidebar shows the name beside the window buttons.
    #[cfg(target_os = "macos")]
    let opts = eframe::NativeOptions {
        viewport: opts
            .viewport
            .with_title_shown(false)
            .with_titlebar_shown(false)
            .with_fullsize_content_view(true),
        ..opts
    };
    #[cfg(target_os = "linux")]
    if let Some(socket) = listener {
        tray::run(opts, dir, socket)?;
        return update::relaunch(path);
    }
    #[cfg(windows)]
    let only = path.is_none();
    eframe::run_native(
        "PortRipple",
        opts,
        Box::new(move |cc| {
            #[cfg_attr(not(windows), allow(unused_mut))]
            let mut app = Console::new(&cc.egui_ctx, dir);
            #[cfg(windows)]
            {
                if let Some(icon) = icon {
                    icon.watch(&cc.egui_ctx);
                    app.tray = Some(icon);
                }
                app.login = only.then(tray::login::enabled);
                app.update = update;
                app.update.replaced();
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| io::Error::other(e.to_string()))?;
    // The new version must not find this one.
    #[cfg(windows)]
    drop(instance);
    update::relaunch(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{self, Volume};
    #[cfg(unix)]
    use crate::{
        messages::Reason,
        model::State,
        pair::{Kind as Way, Link},
    };
    pub(super) fn frame(c: &mut Console, events: Vec<Event>) {
        frame_in(c, vec2(990., 690.), events)
    }
    fn frame_in(c: &mut Console, size: Vec2, events: Vec<Event>) {
        let ctx = c.ctx.clone();
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ui| c.render(ui),
        );
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }
    /// One frame without drawing, and what it asks the window to do.
    #[cfg(unix)]
    pub(super) fn logic(c: &mut Console) -> Vec<ViewportCommand> {
        let ctx = c.ctx.clone();
        let output = ctx.run_logic(&RawInput::default(), |ctx| {
            eframe::App::logic(c, ctx, &mut eframe::Frame::_new_kittest())
        });
        output.viewport_commands.into_values().flatten().collect()
    }
    pub(super) fn click(c: &mut Console, x: f32, y: f32) {
        click_in(c, vec2(990., 690.), pos2(x, y))
    }
    /// Every text in the window with its middle and colour, and a mark when there
    /// is no room for all of it. A dot is an empty text.
    pub(super) fn texts(c: &mut Console, size: Vec2) -> Vec<(String, Pos2, Color32)> {
        fn add(shape: &Shape, all: &mut Vec<(String, Pos2, Color32)>) {
            match shape {
                Shape::Text(t) => {
                    let middle = t.pos + t.galley.rect.center().to_vec2();
                    let mut text = t.galley.text().to_owned();
                    if t.galley.elided {
                        text.push_str(" (cut)");
                    }
                    let color = t.galley.job.sections.first().map(|s| s.format.color);
                    all.push((text, middle, color.unwrap_or_default()));
                }
                Shape::Circle(dot) => all.push((String::new(), dot.center, dot.fill)),
                Shape::Vec(list) => list.iter().for_each(|s| add(s, all)),
                _ => {}
            }
        }
        let ctx = c.ctx.clone();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| c.render(ui));
        output.textures_delta.clear();
        let mut all = vec![];
        output.shapes.iter().for_each(|s| add(&s.shape, &mut all));
        all
    }
    fn place_in(c: &mut Console, size: Vec2, text: &str) -> Option<Pos2> {
        let mut all = texts(c, size).into_iter();
        all.find(|t| t.0 == text).map(|t| t.1)
    }
    pub(super) fn place(c: &mut Console, text: &str) -> Option<Pos2> {
        place_in(c, vec2(990., 690.), text)
    }
    fn shows(c: &mut Console, part: &str) -> bool {
        let all = texts(c, vec2(990., 690.));
        all.iter().any(|t| t.0.contains(part))
    }
    /// Everything that the window says, one text in each line.
    fn said(c: &mut Console) -> String {
        let all = texts(c, vec2(990., 690.)).into_iter();
        all.map(|t| t.0 + "\n").collect()
    }
    pub(super) fn click_on(c: &mut Console, text: &str) {
        let at = place(c, text).unwrap_or_else(|| panic!("no {text:?} in the window"));
        click(c, at.x, at.y)
    }
    fn click_in(c: &mut Console, size: Vec2, pos: Pos2) {
        for pressed in [true, false] {
            frame_in(
                c,
                size,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
    }
    /// Draws until this is true.
    #[track_caller]
    pub(super) fn until(c: &mut Console, what: impl Fn(&mut Console) -> bool) {
        let start = std::time::Instant::now();
        while !what(c) {
            assert!(start.elapsed() < Duration::from_secs(20), "{}", c.error);
            std::thread::sleep(Duration::from_millis(5));
            frame(c, vec![]);
        }
    }
    #[test]
    fn text_grows_with_the_window_and_never_shrinks() {
        assert_eq!(growth(LEAST.into()), 1.);
        assert_eq!(growth(SIZE.into()), 1.);
        // One long side alone gives no room for larger text.
        assert_eq!(growth(vec2(1900., 530.)), 1.);
        assert_eq!(growth(vec2(1290., 795.)), 1.25);
        assert_eq!(growth(vec2(3840., 2100.)), 1.4);
    }
    #[test]
    fn the_smallest_window_keeps_every_control() {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        let size = LEAST.into();
        frame_in(&mut app, size, vec![]);
        for (y, page) in [
            (144., Page::Local),
            (180., Page::Shared),
            (238., Page::Client),
            (274., Page::Guide),
            (310., Page::Appearance),
            (86., Page::Home),
        ] {
            click_in(&mut app, size, pos2(36., y));
            assert!(app.page == page);
            frame_in(&mut app, size, vec![]);
        }
        // The list of languages lies over the page, which must not react.
        click_in(&mut app, size, pos2(36., 389.));
        assert!(app.choosing_language);
        frame_in(&mut app, size, vec![]);
        click_in(&mut app, size, pos2(156., 119.));
        assert_eq!(app.lang.0, 3);
        assert!(!app.choosing_language && app.page == Page::Home);
    }
    #[test]
    fn disk_controls() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.page = Page::Shared;
        app.lang = Lang(2);
        for state in [Volume::Paused, Volume::Online] {
            frame(&mut app, vec![]);
            click(&mut app, 875., 146.);
            until(&mut app, |app| app.shared[0].volume == Some(state));
        }
        click(&mut app, 939., 146.);
        assert!(app.removing.is_some());
        frame(&mut app, vec![]);
        click(&mut app, 150., 500.);
        assert!(app.removing.is_none());
        assert_eq!(app.shared.len(), 1);
    }
    #[test]
    fn the_start_completes_the_grants_of_an_older_version() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        crate::storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let file = t.path().join("share-disk.conf");
        let complete = fs::read_to_string(&file).unwrap();
        let old = complete.split(",\"identity\"").next().unwrap();
        fs::write(&file, format!("{}}}\n", old.trim_end_matches(['}', '\n']))).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        until(&mut app, |app| app.shared[0].volume == Some(Volume::Online));
        assert_eq!(fs::read_to_string(&file).unwrap(), complete);
    }
    #[test]
    fn a_switch_follows_the_pointer_and_changes_once() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("share-mouse.conf");
        fs::write(&file, "input 0627 0001\n").unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Shared, Lang(2));
        let on = |text: &str| text.ends_with(" switching\n");
        let read = || fs::read_to_string(&file).unwrap();
        frame(&mut app, vec![]);
        click(&mut app, 890., 146.);
        assert!(on(&read()));
        // Many frames later it is still the same answer.
        for _ in 0..90 {
            frame(&mut app, vec![]);
        }
        assert!(on(&read()));
        let mut drag = |points: &[f32]| {
            for (i, x) in points.iter().enumerate() {
                let pos = pos2(*x, 146.);
                let mut events = vec![Event::PointerMoved(pos)];
                if i == 0 || i == points.len() - 1 {
                    events.push(Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: i == 0,
                        modifiers: Modifiers::NONE,
                    });
                }
                frame(&mut app, events);
            }
            frame(&mut app, vec![]);
        };
        // Back to the start before the user lets go: nothing changes.
        drag(&[900., 890., 878., 890., 900.]);
        assert!(on(&read()));
        drag(&[900., 890., 878., 870., 870.]);
        assert!(!on(&read()));
    }
    #[test]
    fn a_shared_device_asks_before_it_controls_this_computer() {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        let link = crate::pair::Link {
            alias: "mouse-alpine".into(),
            share: "mouse".into(),
            computer: "alpine".into(),
            kind: crate::pair::Kind::Input,
            port: 0,
        };
        app.open_link(&link);
        frame(&mut app, vec![]);
        assert!(!app.sharing.opening("mouse-alpine"));
        // Outside of the window means no.
        for _ in 0..40 {
            frame(&mut app, vec![]);
        }
        click(&mut app, 60., 600.);
        frame(&mut app, vec![]);
        assert!(!app.sharing.opening("mouse-alpine") && app.tunnels.is_empty());
    }
    #[test]
    fn an_accepted_code_leads_to_the_connection() {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        app.page = Page::Guide;
        app.pairing = pairing::Pairing::joined(crate::pair::Link {
            alias: "mouse-alpine".into(),
            share: "mouse".into(),
            computer: "alpine".into(),
            kind: crate::pair::Kind::Input,
            port: 0,
        });
        frame(&mut app, vec![]);
        assert!(app.page == Page::Client);
        assert!(shows(&mut app, "alpine will control the keyboard"));
        assert!(app.tunnels.is_empty());
    }
    #[test]
    fn a_device_in_use_is_switched_off_only_after_a_question() {
        let t = tempfile::tempdir().unwrap();
        crate::shares::add(t.path(), "office", &["ipp", "8631"]).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        let row = app.shared[0].clone();
        assert!(!app.in_use(&row));
        app.page = Page::Local;
        app.scan = None;
        app.scan_error.clear();
        app.local = vec![row];
        let desk = std::collections::BTreeSet::from(["desk".to_owned()]);
        app.live.clients.insert("office".into(), desk);
        let at = place(&mut app, "office").unwrap();
        click(&mut app, 939., at.y + 10.);
        assert!(app.removing.is_some());
        assert_eq!(model::grants(t.path()).unwrap().len(), 1);
        assert!(shows(&mut app, "disconnected"));
    }
    #[test]
    fn home_removes_only_after_a_question() {
        for (size, button) in [
            (vec2(990., 690.), pos2(566., 116.)),
            (LEAST.into(), pos2(525., 116.)),
        ] {
            let t = tempfile::tempdir().unwrap();
            let d = tempfile::tempdir().unwrap();
            crate::storage::grant(t.path(), "a-disk", "ro", d.path()).unwrap();
            crate::shares::add(t.path(), "b-office", &["ipp", "8631"]).unwrap();
            let mut app = Console::new(&Context::default(), t.path().into());
            app.lang = Lang(2);
            let c = size.to_pos2() / 2.;
            for left in [1, 0] {
                for (answer, rows) in [(c + vec2(9., 59.), left + 1), (c + vec2(133., 59.), left)] {
                    frame_in(&mut app, size, vec![]);
                    click_in(&mut app, size, button);
                    assert!(app.removing.is_some() && app.page == Page::Home);
                    assert_eq!(app.shared.len(), left + 1);
                    frame_in(&mut app, size, vec![]);
                    click_in(&mut app, size, answer);
                    assert!(app.removing.is_none());
                    until(&mut app, |app| !app.busy().1);
                    assert!(app.error.is_empty());
                    assert_eq!(model::grants(t.path()).unwrap().len(), rows);
                }
            }
            assert!(d.path().exists());
        }
    }
    /// The page with the connections of this computer, of which some are open.
    #[cfg(unix)]
    pub(super) fn connected(
        list: Vec<(Way, &str, Option<State>, Reason)>,
    ) -> (tempfile::TempDir, Console, Vec<std::process::ChildStdout>) {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        app.page = Page::Client;
        let mut heard = vec![];
        for (kind, share, state, last) in list {
            let alias = format!("{share}-desk");
            let (tunnel, out) = model::fake(&alias, kind, state, last);
            app.tunnels.push(tunnel);
            heard.push(out);
            app.home.links.push(Link {
                alias,
                share: share.into(),
                computer: "desk".into(),
                kind,
                port: 18631,
            });
        }
        (t, app, heard)
    }
    /// What a connection was told until now.
    #[cfg(unix)]
    fn told(app: &mut Console, mut heard: impl io::Read) -> Vec<u8> {
        app.tunnels.remove(0);
        let mut words = vec![];
        heard.read_to_end(&mut words).unwrap();
        words
    }
    #[cfg(unix)]
    #[test]
    fn a_lost_connection_says_why_and_tries_again_on_request() {
        use crate::messages::AGAIN;
        let since = std::time::Instant::now() - Duration::from_secs(70);
        let paused = Reason::said(shares::PAUSED);
        let lost = Some(State::Lost(since, paused.clone()));
        let (_t, mut app, mut heard) = connected(vec![(Way::Printer, "office", lost, paused)]);
        let line = said(&mut app);
        // The clock goes on while a slow computer draws.
        let line = line.lines().find(|t| t.starts_with("Reconnecting 1:1"));
        assert!(line.is_some_and(|t| t.contains("    desk")), "{line:?}");
        assert!(shows(&mut app, "This share is paused on the computer"));
        click_on(&mut app, "Connect");
        // So does somebody who returns to the window.
        frame(&mut app, vec![Event::WindowFocused(true)]);
        assert_eq!(told(&mut app, heard.remove(0)), [AGAIN, AGAIN]);
    }
    #[cfg(unix)]
    #[test]
    fn only_a_click_asks_for_a_keyboard_that_another_computer_uses() {
        let refused = Reason::said(crate::take::NOT_ALLOWED);
        let away = Some(State::Away(Some(refused.clone())));
        let (_t, mut app, mut heard) = connected(vec![(Way::Input, "fly", away, refused)]);
        assert!(shows(&mut app, "In use elsewhere"));
        assert!(shows(&mut app, "turn on “Allow switching”"));
        frame(&mut app, vec![Event::WindowFocused(true)]);
        click_on(&mut app, "Use here");
        let told = told(&mut app, heard.remove(0));
        assert_eq!(told, [crate::messages::USE_HERE]);
    }
    #[cfg(unix)]
    #[test]
    fn a_double_click_stops_only_one_connection() {
        let up = |name| (Way::Printer, name, Some(State::Up), Reason::said(""));
        let (_t, mut app, _heard) = connected(vec![up("alpha"), up("beta"), up("gamma")]);
        let at = place(&mut app, "Stop").unwrap();
        for _ in 0..3 {
            click(&mut app, at.x, at.y);
        }
        let left: Vec<_> = app.tunnels.iter().map(|t| &t.host[..]).collect();
        assert_eq!(left, ["beta-desk", "gamma-desk"]);
    }
    #[cfg(unix)]
    #[test]
    fn home_tells_everything_and_leads_to_the_connection() {
        let since = std::time::Instant::now() - Duration::from_secs(80);
        let lost = Some(State::Lost(since, Reason::default()));
        let up = |name| (Way::Printer, name, Some(State::Up), Reason::said(""));
        let key = (Way::Key, "key-1050-0406", lost, Reason::said(""));
        let (_t, mut app, _heard) = connected(vec![key, up("office")]);
        app.page = Page::Home;
        let size = SIZE.into();
        // Whole names and states, although there is little room.
        for text in ["key-1050-0406", "Reconnecting 1:2", "Stop"] {
            let all = texts(&mut app, size);
            assert!(
                all.iter().any(|t| t.0.starts_with(text)),
                "{text} is not in {all:?}"
            );
        }
        // A click beside the button does not stop it.
        let at = place_in(&mut app, size, "key-1050-0406").unwrap();
        click_in(&mut app, size, at);
        assert!(app.page == Page::Client && app.tunnels.len() == 2);
    }
    #[cfg(unix)]
    #[test]
    fn home_has_room_for_every_state_in_every_language() {
        let none = || Reason::said("");
        let since = std::time::Instant::now() - Duration::from_secs(754);
        let gone = Reason::said(crate::shares::GONE);
        let (_t, mut app, _heard) = connected(vec![
            (Way::Printer, "office", Some(State::Opening), none()),
            (
                Way::Key,
                "yubikey",
                Some(State::Lost(since, none())),
                none(),
            ),
            (Way::Input, "mouse", Some(State::Away(None)), none()),
        ]);
        app.home.links.push(Link {
            alias: "scanner-desk".into(),
            share: "scanner".into(),
            computer: "desk".into(),
            kind: crate::pair::Kind::Usb,
            port: 0,
        });
        app.ended.insert("scanner-desk".into(), gone);
        app.page = Page::Home;
        let mut cut = vec![];
        for l in 0..lang::NAMES.len() {
            app.lang = Lang(l);
            for size in [SIZE.into(), LEAST.into()] {
                let all = texts(&mut app, size).into_iter().map(|t| t.0);
                cut.extend(all.filter(|t| t.ends_with("(cut)")).map(|t| (l, size.x, t)));
            }
        }
        assert!(cut.is_empty(), "{cut:#?}");
    }
    #[cfg(unix)]
    #[test]
    fn an_ended_connection_keeps_its_reason() {
        let gone = Reason {
            said: false,
            text: "me@desk: Permission denied (publickey).".into(),
        };
        let (_t, mut app, _heard) = connected(vec![(Way::Printer, "office", None, gone.clone())]);
        frame(&mut app, vec![]);
        assert!(app.tunnels.is_empty());
        assert_eq!(app.ended.get("office-desk"), Some(&gone));
        assert_eq!(
            app.error,
            "office: This pairing is no longer valid. Pair again."
        );
        assert!(shows(&mut app, "Disconnected"));
    }
    #[test]
    fn a_share_has_the_same_state_on_every_page() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        for name in ["free", "used", "paused"] {
            crate::storage::grant(t.path(), name, "ro", d.path()).unwrap();
        }
        let file = |name: &str| t.path().join(format!("share-{name}.conf"));
        let spec = fs::read_to_string(file("paused")).unwrap();
        fs::write(file("paused"), format!("paused {spec}")).unwrap();
        fs::write(file("office"), "ipp 8631\n").unwrap();
        fs::write(file("cut"), "ipp 86").unwrap();
        fs::write(file("key"), "fido 1050 0407\n").unwrap();
        fs::write(file("scanner"), "usbip 3240 99-9 pin\n").unwrap();
        let wrong = "PIN verification failed\n192.168.1.9 1766665544\n";
        fs::write(t.path().join("pin-paused"), wrong).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        let client = |name: &str| (name.to_owned(), ["192.168.1.24".to_owned()].into());
        app.live.clients = ["used", "paused", "key"].map(client).into();
        let checked = |r: &Row| r.volume != Some(Volume::Checking);
        until(&mut app, |app| app.shared.iter().all(checked));
        // Only Linux knows whether a USB device is plugged in.
        let scanner = match cfg!(target_os = "linux") {
            true => ("Offline", AMBER),
            false => ("Waiting", MUTED),
        };
        for page in [Page::Home, Page::Shared] {
            app.page = page;
            let found = texts(&mut app, vec2(990., 690.));
            let at = |name: &str| found.iter().find(|t| t.0 == name).unwrap().1.y;
            for (name, (state, color)) in [
                ("free", ("Available", MUTED)),
                ("used", ("192.168.1.24", GREEN)),
                ("paused", ("Paused", MUTED)),
                ("office", ("Waiting", MUTED)),
                ("cut", (lang::DAMAGED[2], AMBER)),
                ("key", ("Paused after a wrong PIN    192.168.1.9", AMBER)),
                ("scanner", scanner),
            ] {
                let mut line = found
                    .iter()
                    .filter(|t| (10. ..50.).contains(&(t.1.y - at(name))));
                let text = line.clone().find(|t| t.0.starts_with(state));
                assert_eq!(text.unwrap_or_else(|| panic!("{name}: {found:?}")).2, color);
                assert!(
                    line.any(|t| t.0.is_empty() && t.2 == color),
                    "{name}: no dot"
                );
            }
        }
        // A printer has its state in front of its kind, and only there.
        let found = texts(&mut app, vec2(990., 690.));
        let alone = found.iter().filter(|t| t.0 == "Waiting").count();
        assert_eq!(alone, usize::from(scanner.0 == "Waiting"));
    }
    #[test]
    fn a_paused_key_goes_on_only_after_a_question() {
        let t = tempfile::tempdir().unwrap();
        let marker = t.path().join("pin-paused");
        fs::write(t.path().join("share-key.conf"), "fido 1050 0407\n").unwrap();
        let c = pos2(990., 690.) / 2.;
        for page in [Page::Local, Page::Shared] {
            fs::write(&marker, "PIN verification failed\n192.168.1.9 1766665544\n").unwrap();
            let mut app = Console::new(&Context::default(), t.path().into());
            (app.page, app.lang) = (page, Lang(2));
            // Instead of the devices of this computer.
            (app.scan, app.local) = (None, app.shared.clone());
            let paused = |app: &mut Console| {
                let words = "Paused after a wrong PIN    192.168.1.9    Security key";
                let found = texts(app, vec2(990., 690.));
                found.iter().any(|t| t.0.starts_with(words) && t.2 == AMBER)
            };
            assert!(paused(&mut app));
            for (answer, on) in [(c + vec2(9., 79.), true), (c + vec2(133., 79.), false)] {
                click_on(&mut app, "Resume");
                frame(&mut app, vec![]);
                for text in [lang::PIN_CHECK[2], lang::PIN_LIMIT[2]] {
                    assert!(place(&mut app, text).is_some());
                }
                assert!(marker.exists());
                click(&mut app, answer.x, answer.y);
                until(&mut app, |app| !app.busy().1);
                assert_eq!((marker.exists(), paused(&mut app)), (on, on));
            }
            assert!(place(&mut app, "Resume").is_none() && app.error.is_empty());
        }
    }
    #[test]
    fn a_connection_leaves_only_after_a_question() {
        let t = tempfile::tempdir().unwrap();
        let list = t.path().join("storage-hosts");
        fs::write(&list, "test-gone\ntest-kept\n").unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        app.page = Page::Client;
        let c = pos2(990., 690.) / 2.;
        for answer in [c + vec2(9., 59.), c + vec2(133., 59.)] {
            assert_eq!(fs::read_to_string(&list).unwrap().lines().count(), 2);
            frame(&mut app, vec![]);
            click(&mut app, 939., 91.);
            assert_eq!(app.leaving.as_ref().unwrap().alias, "test-gone");
            frame(&mut app, vec![]);
            click(&mut app, answer.x, answer.y);
            assert!(app.leaving.is_none());
        }
        for _ in 0..200 {
            frame(&mut app, vec![]);
            if app.leave_job.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            app.leave_job.is_none() && app.error.is_empty(),
            "{}",
            app.error
        );
        assert_eq!(fs::read_to_string(&list).unwrap(), "test-kept\n");
    }
    #[test]
    fn a_mounted_folder_tells_whether_it_works() {
        use serde_json::json;
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("storage-hosts"), "films\n").unwrap();
        let worker = crate::lease(t.path(), "mount-films").unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Client, Lang(2));
        let since = crate::take::now() - 100;
        let lost = |said: bool, text: &str| json!([since, {"said": said, "text": text}]);
        let far = "ssh: connect to host films port 22: Operation timed out";
        let gone = "me@desk: Permission denied (publickey).";
        for (state, status, reason) in [
            (json!({}), "Connected    Folder", ""),
            (
                json!({"version": "0.0.1"}),
                "Connected    Folder",
                "Eject this folder and mount it again to finish the update.",
            ),
            (json!({"opening": true}), "Connecting…    Folder", ""),
            (
                json!({"opening": true, "lost": lost(false, far)}),
                "Connecting…    Folder",
                lang::P_FAR[2],
            ),
            (
                json!({"lost": lost(false, far)}),
                "Reconnecting 1:4",
                lang::P_FAR[2],
            ),
            (
                json!({"lost": lost(true, shares::PAUSED)}),
                "Reconnecting 1:4",
                lang::SHARE_PAUSED[2],
            ),
            (
                json!({"lost": lost(false, gone)}),
                "Disconnected    Folder",
                lang::PAIR_AGAIN[2],
            ),
        ] {
            fs::write(t.path().join("mount-films.state"), state.to_string()).unwrap();
            app.home.reload();
            let said = said(&mut app);
            for text in [status, reason] {
                assert!(said.contains(text), "{state}: {text} in {said}");
            }
        }
        let state = json!({"waiting": 2});
        fs::write(t.path().join("mount-films.state"), state.to_string()).unwrap();
        for page in [Page::Home, Page::Client] {
            app.home.reload();
            app.page = page;
            let said = said(&mut app);
            let waiting = "Keep this computer on. Files still to be sent: 2.";
            assert!(said.contains(waiting), "{said}");
        }
        // Nobody removes the file of a worker that was killed. A program that
        // another test starts can hold the same lock for a moment.
        drop(worker);
        let start = std::time::Instant::now();
        while said(&mut app).contains("Connected") {
            assert!(start.elapsed() < Duration::from_secs(5));
            app.home.reload();
        }
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn files_that_were_not_sent_are_named() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("profile");
        fs::create_dir(&dir).unwrap();
        let mut app = Console::new(&Context::default(), dir);
        (app.page, app.lang) = (Page::Client, Lang(2));
        // The language was another one at that time.
        let folder = t.path().join("PortRipple").join(lang::UNSENT[7]);
        fs::create_dir_all(&folder).unwrap();
        for (names, line) in [
            (vec![".DS_Store"], ""),
            (vec!["film.mov"], "Not sent: film.mov\n"),
            (vec!["b", "c", "a"], "Not sent (4): a, b, c…\n"),
        ] {
            for name in names {
                fs::write(folder.join(name), "").unwrap();
            }
            app.home.reload();
            let said = said(&mut app);
            assert_eq!(said.contains("Not sent"), !line.is_empty(), "{said}");
            assert!(said.contains(line), "{said}");
        }
    }
    #[test]
    fn closing_quits_and_asks_when_something_is_in_use() {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        app.finish.shrink = false;
        assert_eq!(app.on_close(false), Closing::Quit);
        assert_eq!(app.on_close(true), Closing::Ask);
        let c = pos2(990., 690.) / 2.;
        for (x, quits) in [(9., false), (133., true)] {
            app.closing = true;
            frame(&mut app, vec![]);
            frame(&mut app, vec![]);
            click(&mut app, c.x + x, c.y + 59.);
            assert!(!app.closing);
            assert_eq!(app.quitting, quits);
        }
        app.finish.shrink = true;
        let kept = cfg!(not(target_os = "macos"));
        assert_eq!(app.on_close(true) == Closing::Minimize, kept);
    }
    #[test]
    fn the_quit_button_asks_first_as_well() {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        app.navigate(Page::Appearance);
        let transfer = update::Running::start();
        click_on(&mut app, "Quit app");
        assert!(app.closing && !app.quitting);
        app.closing = false;
        drop(transfer);
        click_on(&mut app, "Quit app");
        assert!(!app.closing && app.quitting);
    }
    #[test]
    fn a_message_stays_when_devices_change() {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.error = "Connection ended.".into();
        app.refresh();
        assert_eq!(app.error, "Connection ended.");
        // The next page is a new subject.
        app.navigate(Page::Shared);
        assert!(app.error.is_empty());
    }
    #[test]
    fn desktop_round_trip() {
        let dir = std::env::temp_dir().join(format!("ys-roundtrip-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut app = Console::new(&Context::default(), dir.clone());
        app.lang = Lang(2);
        frame(&mut app, vec![]);
        click(&mut app, 98., 144.);
        assert!(app.page == Page::Local);
        app.navigate(Page::Shared);
        frame(&mut app, vec![]);
        click(&mut app, 300., 646.);
        assert!(app.page == Page::Add);
        frame(&mut app, vec![]);
        click(&mut app, 500., 132.);
        frame(&mut app, vec![Event::Text("office".to_string())]);
        assert_eq!(app.name, "office");
        click(&mut app, 314., 268.);
        for _ in 0..100 {
            frame(&mut app, vec![]);
            if app.worker.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(app.page == Page::Shared, "{}", app.error);
        assert_eq!(app.shared.len(), 1);
        frame(&mut app, vec![]);
        click(&mut app, 939., 109.);
        assert!(app.removing.is_some());
        assert_eq!(model::grants(&dir).unwrap().len(), 1);
        frame(&mut app, vec![]);
        click(&mut app, 628., 404.);
        until(&mut app, |app| !app.busy().1);
        assert!(model::grants(&dir).unwrap().is_empty());
        frame(&mut app, vec![]);
        click(&mut app, 78., 238.);
        assert!(app.page == Page::Client);
        app.live.remote = vec![("lab".into(), "1050:0406".into(), true)];
        frame(&mut app, vec![]);
        click(&mut app, 512., 646.);
        assert!(app.adding_link);
        frame(&mut app, vec![]);
        click(&mut app, 899., 42.);
        assert!(!app.adding_link);
        click(&mut app, 77., 274.);
        assert!(app.page == Page::Guide);
        click(&mut app, 85., 310.);
        assert!(app.page == Page::Appearance);
        #[cfg(target_os = "linux")]
        {
            frame(&mut app, vec![]);
            click(&mut app, 607., 108.);
            assert!(Finish::load(&dir).live);
            click(&mut app, 315., 108.);
            assert!(!Finish::load(&dir).live);
        }
        frame(&mut app, vec![]);
        click(&mut app, 315., 108.);
        assert!(!Finish::load(&dir).desktop);
        frame(&mut app, vec![]);
        click(&mut app, 315., 184.);
        assert!(!Finish::load(&dir).liquid);
        fs::remove_file(dir.join("appearance")).unwrap();
        for i in 0..NAMES.len() {
            app.lang = Lang(i);
            for page in [
                Page::Home,
                Page::Local,
                Page::Shared,
                Page::Add,
                Page::Client,
                Page::Guide,
                Page::Appearance,
            ] {
                app.page = page;
                frame(&mut app, vec![]);
            }
        }
        for i in (0..NAMES.len()).chain([0]) {
            frame(&mut app, vec![]);
            click(&mut app, 112., 629.);
            frame(&mut app, vec![]);
            assert!(app.choosing_language);
            let at = vec2((i % 2) as f32 * 96., (i / 2) as f32 * 36.);
            click(&mut app, 60. + at.x, 83. + at.y);
            assert!(!app.choosing_language);
            assert_eq!(app.lang.0, i);
            assert_eq!(Lang::load(&dir).0, i);
        }
        fs::remove_file(dir.join("language")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    /// Runs the test `name` alone in a process, because a transfer finds ssh and
    /// the home folder in the environment. There this returns the home folder. It
    /// has the share `s` of the folder `data` and a stand-in for ssh.
    #[cfg(unix)]
    fn alone(name: &str) -> Option<PathBuf> {
        use std::{os::unix::fs::PermissionsExt, process::Command};
        if let Some(home) = std::env::var_os("PR_TEST_HOME") {
            return Some(home.into());
        }
        let t = tempfile::tempdir().unwrap();
        let home = t.path().canonicalize().unwrap();
        for folder in ["data", "here", ".portripple"] {
            fs::create_dir(home.join(folder)).unwrap();
        }
        let profile = home.join(".portripple");
        crate::storage::grant(&profile, "s", "rw", &home.join("data")).unwrap();
        let ssh = home.join("ssh");
        fs::write(&ssh, include_str!("../../tests/common/ssh.py")).unwrap();
        fs::set_permissions(ssh, fs::Permissions::from_mode(0o700)).unwrap();
        let test = std::env::current_exe().unwrap();
        let mut folders = test.ancestors().map(|folder| folder.join("portripple"));
        let program = folders
            .find(|p| p.is_file())
            .expect("Run cargo build first");
        let output = Command::new(&test)
            .args(["--exact", &format!("desktop::tests::{name}")])
            .env("HOME", &home)
            .env("PR_TEST_HOME", &home)
            .env("PROGRAM", program)
            // Without the real ssh, whatever happens.
            .env("PATH", &home)
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.contains("1 passed"), "{text}");
        None
    }
    /// Tells the stand-in for ssh what happens. It reads all the time, so it must
    /// never see a file that is still empty.
    #[cfg(unix)]
    fn network(home: &Path, name: &str, text: &str) {
        let next = home.join("next");
        fs::write(&next, text).unwrap();
        fs::rename(next, home.join(name)).unwrap();
    }
    /// The window with the list of files of the share `s`.
    #[cfg(unix)]
    fn browsing(home: &Path) -> Console {
        let mut app = Console::new(&Context::default(), home.join(".portripple"));
        app.lang = Lang(2);
        network(home, "answer", "hold 0");
        app.open_link(&crate::pair::Link {
            alias: "s".into(),
            share: "s".into(),
            computer: "studio".into(),
            kind: crate::pair::Kind::Folder,
            port: 0,
        });
        assert!(place(&mut app, "Connecting…").is_some());
        fs::remove_file(home.join("answer")).unwrap();
        wait_for(&mut app, |texts| texts.contains(&"Refresh"));
        app
    }
    /// Draws the window until its texts are as wanted.
    #[cfg(unix)]
    fn wait_for(c: &mut Console, wanted: impl Fn(&[&str]) -> bool) {
        let start = std::time::Instant::now();
        loop {
            let found = texts(c, vec2(990., 690.));
            let found: Vec<_> = found.iter().map(|t| &t.0[..]).collect();
            if wanted(&found) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{found:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// One and a half of the parts in which a file moves.
    #[cfg(unix)]
    fn film() -> Vec<u8> {
        (0..12_600_000u32).map(|i| (i ^ i >> 9) as u8).collect()
    }
    #[cfg(unix)]
    fn count(folder: &Path) -> usize {
        fs::read_dir(folder).unwrap().count()
    }
    #[cfg(unix)]
    #[test]
    fn a_download_stays_in_sight_until_it_is_stopped() {
        let Some(home) = alone("a_download_stays_in_sight_until_it_is_stopped") else {
            return;
        };
        let film = film();
        fs::create_dir(home.join("data/photos")).unwrap();
        fs::write(home.join("data/photos/tree.jpg"), "tree").unwrap();
        fs::write(home.join("data/film.mov"), &film).unwrap();
        fs::write(home.join("data/notes.txt"), "notes").unwrap();
        let answer = |path: &str| *files::ANSWER.lock().unwrap() = Some(home.join(path));
        let free = || files::ANSWER.lock().unwrap().is_none();
        let here = || count(&home.join("here"));
        let hold = |rule: &str| network(&home, "answer", rule);
        let calls = || fs::read(home.join("calls")).unwrap().len();
        let mut app = browsing(&home);
        hold("hold 2700000");
        answer("here/film.mov");
        click_on(&mut app, "film.mov");
        wait_for(&mut app, |texts| {
            let part = |t: &&&str| t.ends_with(" MB / 12.6 MB") && !t.starts_with("0 ");
            texts.iter().any(|t| part(&t)) && texts.contains(&"Download    film.mov")
        });
        assert_eq!(here(), 1);
        // The list is still there, and a file starts no second transfer.
        answer("here/notes.txt");
        click_on(&mut app, "notes.txt");
        assert!(!free() && place(&mut app, "Upload file").is_none());
        // Another folder can be opened. Until it is here, the page only waits.
        let before = calls();
        hold("hold 0");
        click_on(&mut app, "photos");
        click_on(&mut app, "Refresh");
        assert!(place(&mut app, "notes.txt").is_some());
        hold("hold 2700000");
        wait_for(&mut app, |texts| texts.contains(&"tree.jpg"));
        assert_eq!(calls(), before + 1);
        assert!(place(&mut app, "Download    film.mov").is_some());
        click_on(&mut app, "Up");
        wait_for(&mut app, |texts| {
            assert!(!texts.contains(&"Connecting…"));
            texts.contains(&"notes.txt")
        });
        // It ends with the next data. Until then it is the only one. What the
        // other computer has sent before the pause must be here first.
        wait_for(&mut app, |texts| texts.contains(&"2.7 MB / 12.6 MB"));
        click_on(&mut app, "Stop");
        assert!(place(&mut app, "Stop").is_none());
        click_on(&mut app, "notes.txt");
        assert!(!free() && app.busy().0);
        hold("hold 4000000");
        wait_for(&mut app, |texts| texts.contains(&"Upload file"));
        fs::remove_file(home.join("answer")).unwrap();
        assert!(here() == 0 && !app.busy().0 && app.error.is_empty());
        answer("here/film.mov");
        click_on(&mut app, "film.mov");
        wait_for(&mut app, |texts| texts.contains(&"Transfer complete"));
        assert!(fs::read(home.join("here/film.mov")).unwrap() == film);
        assert_eq!(here(), 1);
        // A stopped one is not asked for again when the connection breaks.
        fs::remove_file(home.join("requests")).unwrap();
        hold("hold 0");
        answer("here/notes.txt");
        click_on(&mut app, "notes.txt");
        wait_for(&mut app, |_| home.join("requests").exists());
        click_on(&mut app, "Stop");
        let before = calls();
        hold("cut 0");
        wait_for(&mut app, |texts| texts.contains(&"Upload file"));
        assert_eq!((calls(), here()), (before, 1));
    }
    #[cfg(unix)]
    #[test]
    fn a_download_waits_for_the_other_computer() {
        let Some(home) = alone("a_download_waits_for_the_other_computer") else {
            return;
        };
        let set = |name: &str, text: &str| network(&home, name, text);
        fs::write(home.join("data/film.mov"), film()).unwrap();
        let mut app = browsing(&home);
        set("answer", "hold 10000000");
        *files::ANSWER.lock().unwrap() = Some(home.join("here/film.mov"));
        click_on(&mut app, "film.mov");
        wait_for(&mut app, |texts| {
            let mut parts = texts.iter().filter_map(|t| t.strip_suffix(" MB / 12.6 MB"));
            parts.any(|t| t.parse::<f32>().unwrap() > 9.)
        });
        set(
            "down",
            "ssh: connect to host studio port 22: Host is down\n",
        );
        set("answer", "cut 0");
        wait_for(&mut app, |texts| texts.contains(&"Reconnecting…"));
        let far = "Cannot reach the other computer. Check that both are on the same network.";
        let line = place(&mut app, "Download    film.mov").unwrap();
        frame(&mut app, vec![Event::PointerMoved(line)]);
        wait_for(&mut app, |texts| {
            texts.contains(&&format!("Download    film.mov\n{far}")[..])
        });
        // The list stays when it cannot be read again.
        click_on(&mut app, "Refresh");
        wait_for(&mut app, |texts| texts.contains(&far));
        assert!(place(&mut app, "film.mov").is_some());
        fs::remove_file(home.join("down")).unwrap();
        wait_for(&mut app, |texts| texts.contains(&"Transfer complete"));
        assert!(fs::read(home.join("here/film.mov")).unwrap() == film());
    }
    #[cfg(unix)]
    #[test]
    fn an_upload_appears_in_the_list_or_leaves_nothing() {
        let Some(home) = alone("an_upload_appears_in_the_list_or_leaves_nothing") else {
            return;
        };
        let (local, there) = (home.join("here/film.mov"), home.join("data"));
        fs::write(&local, film()).unwrap();
        let answer = || *files::ANSWER.lock().unwrap() = Some(local.clone());
        // A third of a second later, a click in the same place is a new one.
        let later = |app: &mut Console| (0..20).for_each(|_| frame(app, vec![]));
        let mut app = browsing(&home);
        network(&home, "request", "hold 3000000");
        answer();
        click_on(&mut app, "Upload file");
        wait_for(&mut app, |texts| texts.contains(&"Upload file    film.mov"));
        wait_for(&mut app, |_| count(&there) == 1);
        let stop = place(&mut app, "Stop").unwrap();
        click(&mut app, stop.x, stop.y);
        network(&home, "request", "hold 4000000");
        let start = std::time::Instant::now();
        while app.busy().0 && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        wait_for(&mut app, |texts| texts.contains(&"Upload file"));
        // The second click of a double click does not send a file.
        answer();
        click(&mut app, stop.x, stop.y);
        assert!(files::ANSWER.lock().unwrap().is_some() && app.error.is_empty());
        wait_for(&mut app, |_| count(&there) == 0);
        fs::remove_file(home.join("request")).unwrap();
        later(&mut app);
        click_on(&mut app, "Upload file");
        wait_for(&mut app, |texts| {
            texts.contains(&"film.mov") && texts.contains(&"Transfer complete")
        });
        assert!(fs::read(there.join("film.mov")).unwrap() == film());
        // A failure is also shown on another page.
        network(&home, "answer", "hold 0");
        answer();
        later(&mut app);
        click_on(&mut app, "Upload file");
        click_on(&mut app, "Home");
        fs::remove_file(home.join("answer")).unwrap();
        wait_for(&mut app, |texts| {
            texts.contains(&"film.mov: That name is in use. Choose another.")
        });
    }
    #[cfg(unix)]
    #[test]
    fn the_end_of_the_app_leaves_no_part_of_a_file() {
        let Some(home) = alone("the_end_of_the_app_leaves_no_part_of_a_file") else {
            return;
        };
        fs::write(home.join("data/film.mov"), film()).unwrap();
        let mut app = browsing(&home);
        network(&home, "answer", "hold 3000000");
        *files::ANSWER.lock().unwrap() = Some(home.join("here/film.mov"));
        click_on(&mut app, "film.mov");
        wait_for(&mut app, |_| count(&home.join("here")) == 1);
        fs::remove_file(home.join("answer")).unwrap();
        drop(app);
        assert_eq!(count(&home.join("here")), 0);
    }
}
