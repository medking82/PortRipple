//! The same immediate-mode Rust UI and device policy run on all three platforms.
mod appearance;
pub(crate) mod files;
mod glyphs;
pub(crate) mod update;
use appearance::Finish;
mod glass;
#[cfg(target_os = "linux")]
mod gnome;
mod home;
mod live;
mod motion;
mod paint;
mod pairing;
mod sharing;
#[cfg(target_os = "linux")]
mod tray;
use crate::{
    lang::{self, Lang, NAMES},
    model::{self, Kind, Row, Tunnel},
    shares,
};
use eframe::egui::*;
use paint::*;
use std::{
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
    Ask,
}
struct Console {
    live: live::Live,
    #[cfg(target_os = "linux")]
    tray: Option<tray::Tray>,
    #[cfg(target_os = "linux")]
    reopen: bool,
    brand: TextureHandle,
    quitting: bool,
    /// The user closed the window while it has connections.
    closing: bool,
    files: files::Files,
    pairing: pairing::Pairing,
    sharing: sharing::Sharing,
    home: home::Home,
    glyphs: glyphs::Glyphs,
    update: update::Update,
    #[cfg(target_os = "macos")]
    backdrop: Option<objc2::rc::Retained<objc2_app_kit::NSVisualEffectView>>,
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
            closing: false,
            files: files::Files::default(),
            pairing: pairing::Pairing::default(),
            sharing: sharing::Sharing::default(),
            home: home::Home::default(),
            glyphs: glyphs::Glyphs::new(ctx, lang.0),
            update: update::Update::new(),
            #[cfg(target_os = "macos")]
            backdrop: None,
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
            #[cfg(target_os = "linux")]
            tray: None,
            #[cfg(target_os = "linux")]
            reopen: false,
            dir,
            wall: glass::Glass::new(ctx),
            page: Page::Home,
            local: vec![],
            shared: vec![],
            removing: None,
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
            ctx: ctx.clone(),
            scan: None,
            worker: None,
        };
        app.refresh();
        if !cfg!(any(test, feature = "visual-tests")) {
            motion::respect();
        }
        app
    }
    fn refresh(&mut self) {
        self.error.clear();
        match model::grants(&self.dir) {
            Ok(g) => self.shared = g,
            Err(e) => {
                self.error = e.to_string();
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
        self.wall.pane(&p, ui.max_rect(), side, 22, 146);
        let logo = r(x + 11., y + 15., 30., 30.);
        p.image(self.brand.id(), logo, r(0., 0., 1., 1.), PAPER);
        if rail {
            let version = concat!("PortRipple ", env!("CARGO_PKG_VERSION"));
            ui.interact(logo, ui.scope_id().with("logo"), Sense::hover())
                .on_hover_text(version);
        } else {
            label(&p, x + 48., y + 30., "PortRipple", 18., INK);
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
                            #[cfg(target_os = "linux")]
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
                    let line = [pos2(x + 14., y + top), pos2(x + 38., y + top)];
                    p.line_segment(line, Stroke::new(1., rgb(0x9fb6d2)));
                } else {
                    label(&p, x + 17., y + top, title, 13., MUTED)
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
                self.wall.pane(&p, ui.max_rect(), rect, 17, 215);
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
                let col = if active { BLUE } else { INK };
                let c = pos2(x + 26., cy);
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
                    p.circle_filled(at, 4., if ok { rgb(0x128851) } else { MUTED });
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
        p.rect_filled(picker, 15, Color32::from_white_alpha(224));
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
                r(x + 8., base - 11., 36., 24.)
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
            if count > 0 { rgb(0x087444) } else { MUTED },
        );
        if button(
            ui,
            r(area.right() - 104., y - 41., 104., 30.),
            lang::REFRESH[self.lang.0],
            false,
        ) {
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
        let (mut offer, mut open, mut move_, mut give, mut resume) =
            (None, false, None, None, None);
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
                                    Stroke::new(1., rgb(0xdce6ef)),
                                );
                            }
                            glyph(&p, pos2(x + 20., cy), row.kind);
                            if let Some(volume) = row.volume {
                                use crate::storage::Volume;
                                let l = self.lang.0;
                                let paused = volume == Volume::Paused;
                                let (state, color) = if paused {
                                    (lang::PAUSED[l], MUTED)
                                } else if volume == Volume::Verify {
                                    (lang::VERIFY_DISK[l], rgb(0x9b4d05))
                                } else if volume == Volume::Offline {
                                    (lang::MISSING[l], rgb(0x9b4d05))
                                } else if self.live.clients.contains_key(&row.title) {
                                    (lang::CONNECTED[l], rgb(0x087444))
                                } else {
                                    (lang::READY_DISK[l], rgb(0x087444))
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
                                label(&text, left, cy - 25., &row.title, 16., INK);
                                label(&text, left, cy - 5., detail, 14., MUTED);
                                ui.interact(clip, ui.scope_id().with(("path", i)), Sense::hover())
                                    .on_hover_text(format!("{}\n{}", row.title, row.detail));
                                let (access, small) = (132., 86.);
                                let mut taken = small + 6. + BIN;
                                if online {
                                    taken += access + 6.;
                                }
                                let status = p.with_clip_rect(
                                    r(left - 6., cy + 6., end - left - taken, 30.)
                                        .intersect(p.clip_rect()),
                                );
                                status.circle_filled(pos2(left + 4., cy + 21.), 4., color);
                                label(&status, left + 16., cy + 21., state, 14., color);
                                ui.push_id(&row.title, |ui| {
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
                                    if bin(ui, r(end - BIN, cy + 6., BIN, BIN), lang::REMOVE[l]) {
                                        self.removing = Some(row.clone());
                                    }
                                });
                                continue;
                            }
                            if movable {
                                let l = self.lang.0;
                                let (left, low) = (x + 48., cy + 21.);
                                let detail = home::describe(row, l);
                                let wide = end - left;
                                home::line(&p, left, cy - 25., &row.title, 16., wide, INK);
                                home::line(&p, left, cy - 5., &detail, 14., wide, MUTED);
                                let peers = self.live.clients.get(&row.title);
                                let ready = sharing::ready(row);
                                let names = |set: &std::collections::BTreeSet<String>| {
                                    set.iter().cloned().collect::<Vec<_>>().join(", ")
                                };
                                let (state, color) = match peers {
                                    Some(set) => (names(set), home::GREEN),
                                    None if ready => (lang::IDLE[l].into(), MUTED),
                                    None => (lang::MISSING[l].into(), home::AMBER),
                                };
                                ui.push_id(&row.title, |ui| {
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
                                    if row.spec[0] == "input" && peers.is_some() {
                                        stop = action.left();
                                        if button(ui, action, lang::GIVE[l], false) {
                                            give = Some(row.title.clone());
                                        }
                                    } else if peers.is_none() && !ready {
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
                            let text_rect = r(x + 46., cy - 24., end - x - 180., 48.);
                            let clipped = p.with_clip_rect(text_rect.intersect(p.clip_rect()));
                            label(&clipped, x + 48., cy - 10., &row.title, 16., INK);
                            let peers = row
                                .grant
                                .as_ref()
                                .and_then(|name| self.live.clients.get(name));
                            let damaged = row.damaged();
                            let detail = peers.map_or_else(
                                || {
                                    if damaged {
                                        lang::DAMAGED[self.lang.0].into()
                                    } else {
                                        home::describe(row, self.lang.0)
                                    }
                                },
                                |set| {
                                    format!(
                                        "{}    {}",
                                        home::describe(row, self.lang.0),
                                        set.iter().cloned().collect::<Vec<_>>().join(", ")
                                    )
                                },
                            );
                            label(&clipped, x + 48., cy + 11., &detail, 14., MUTED);
                            ui.interact(
                                text_rect,
                                ui.scope_id().with(("device", i)),
                                Sense::hover(),
                            )
                            .on_hover_text(format!("{}\n{detail}", row.title));
                            if damaged {
                                ui.push_id(&row.title, |ui| {
                                    if bin(
                                        ui,
                                        r(end - BIN, cy - BIN / 2., BIN, BIN),
                                        lang::REMOVE[self.lang.0],
                                    ) {
                                        self.removing = Some(row.clone());
                                    }
                                });
                            } else if row.spec.is_empty() {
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
                                let b = r(end - 47., cy - 13., 47., 26.);
                                let edge = if local { end - 60. } else { end - BIN - 12. };
                                {
                                    let color = if on { rgb(0x13854e) } else { MUTED };
                                    p.text(
                                        pos2(edge, cy),
                                        Align2::RIGHT_CENTER,
                                        if peers.is_some() {
                                            lang::CONNECTED[self.lang.0]
                                        } else if on {
                                            lang::IDLE[self.lang.0]
                                        } else {
                                            lang::OFF[self.lang.0]
                                        },
                                        FontId::proportional(14.),
                                        color,
                                    );
                                }
                                let id = (local, &row.title, &row.detail);
                                // A saved share is gone when it is off, so ask first.
                                if !local {
                                    let b = r(end - BIN, cy - BIN / 2., BIN, BIN);
                                    ui.push_id(&row.title, |ui| {
                                        if bin(ui, b, lang::REMOVE[self.lang.0]) {
                                            self.removing = Some(row.clone());
                                        }
                                    });
                                } else if switch(ui, b, id, &row.title, on) {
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
        if let Some(row) = resume {
            self.resume(&row);
            return;
        }
        if open {
            self.navigate(Page::Shared);
            return;
        }
        if let Some(row) = change {
            let result = crate::storage::change_share(&self.dir, &row.title, &row.spec[1], false);
            self.refresh();
            if let Err(e) = result {
                self.error = e.to_string();
            }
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
            self.switch_off_or_on(rows[i].clone());
        }
        if let Some(usb) = add {
            self.mode(usb);
            self.navigate(Page::Add)
        }
    }
    fn switch_off_or_on(&mut self, row: Row) {
        let (dir, lang) = (self.dir.clone(), self.lang);
        let (tx, rx) = mpsc::channel();
        hid_job(move || {
            let _ = tx.send(row.toggle(&dir, lang).map(|()| row));
        });
        let result = rx
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("HID error")));
        self.refresh();
        match result {
            Ok(row) => self.give_back(&row),
            Err(e) => self.error = e.to_string(),
        }
    }
    /// Asks before a share is removed, on every page that has the button.
    fn confirm_removal(&mut self, ctx: &Context) {
        let Some(row) = self.removing.clone() else {
            return;
        };
        let l = self.lang.0;
        // A folder stops at once. Other sessions run until they end.
        let live = row.volume.is_none() && self.live.clients.contains_key(&row.title);
        let answer = question(
            ctx,
            lang::REMOVE[l],
            lang::CANCEL_REMOVE[l],
            &row.title,
            &home::describe(&row, l),
            lang::KEEP_FILES[l],
            live.then_some(lang::REMOVE_LIVE[l]),
        );
        if answer.is_some() {
            self.removing = None;
        }
        if answer == Some(true) {
            if row.volume.is_some() {
                let result =
                    crate::storage::change_share(&self.dir, &row.title, &row.spec[1], true);
                self.refresh();
                if let Err(e) = result {
                    self.error = e.to_string();
                }
            } else {
                self.switch_off_or_on(row);
            }
        }
    }
    /// What the close button of the window does.
    fn on_close(&self, busy: bool) -> Closing {
        if self.finish.shrink && cfg!(not(target_os = "macos")) {
            Closing::Minimize
        } else if busy {
            Closing::Ask
        } else {
            Closing::Quit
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
            lang::QUIT[l],
            lang::CANCEL_REMOVE[l],
            "PortRipple",
            "",
            lang::QUIT_NOTE[l],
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
            lang::FORGET[l],
            lang::CANCEL_REMOVE[l],
            &link.title,
            &link.detail,
            lang::FORGET_NOTE[l],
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
            ) {
                Ok(t) => {
                    self.tunnels.push(t);
                    self.adding_link = false;
                }
                Err(e) => self.error = e.to_string(),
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
            self.files_form(ui, area);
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
                            .stroke(Stroke::new(1., rgb(0xb7cbe0)))
                            .corner_radius(12)
                            .inner_margin(vec2(11., 6.)),
                    ),
            );
            enter |= resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        }
        let note = if client {
            if self.key {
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
        if self.use_rows(ui, r(x, y - 4., area.width(), area.height() - 38.), true) == 0 {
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
/// Asks before something is removed. None while there is no answer.
fn question(
    ctx: &Context,
    remove: &str,
    cancel: &str,
    title: &str,
    what: &str,
    note: &str,
    warning: Option<&str>,
) -> Option<bool> {
    let frame = Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1., rgb(0xb7cbe0)))
        .corner_radius(20)
        .inner_margin(20);
    let mut answer = None;
    let modal = Modal::new(Id::unique("remove-share"))
        .frame(frame)
        .show(ctx, |ui| {
            let height = if warning.is_some() { 190. } else { 150. };
            let (a, _) = ui.allocate_exact_size(vec2(380., height), Sense::hover());
            let p = ui.painter().clone();
            let title = format!("{remove}: {title}");
            home::line(&p, a.left(), a.top() + 12., &title, 17., a.width(), INK);
            paragraph(&p, a.min + vec2(0., 30.), what, a.width(), 1, MUTED);
            let mut at = a.min + vec2(0., 54.);
            let font = FontId::proportional(14.);
            let note = p.layout(note.into(), font, INK, a.width());
            let below = note.size().y + 8.;
            p.galley(at, note, INK);
            if let Some(warning) = warning {
                at.y += below;
                paragraph(&p, at, warning, a.width(), 3, rgb(0x9b4d05));
            }
            let bottom = a.bottom() - 32.;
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
        let connected = !self.tunnels.is_empty() || update::Running::any();
        let working = self.sharing.busy() || self.leave_job.is_some() || self.worker.is_some();
        if !self.quitting && self.update.finish(ctx, connected, working) {
            self.update.relaunch();
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if self.live.changes(ctx, &self.dir) {
            self.refresh();
        }
        #[cfg(target_os = "linux")]
        if let Some(t) = &mut self.tray {
            t.sync(&self.live.remote);
        }
        #[cfg(target_os = "linux")]
        if self.tray.as_ref().is_some_and(tray::Tray::exiting) {
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            match self.on_close(connected || working) {
                Closing::Quit => self.quitting = true,
                Closing::Minimize => {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                // The question must be seen when the Dock or the taskbar closes it.
                Closing::Ask => {
                    ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    self.closing = true;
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
        if !self.tunnels.is_empty() {
            let mut ended = None;
            for i in (0..self.tunnels.len()).rev() {
                if !self.tunnels[i].alive() {
                    let reason = self.tunnels[i].reason();
                    // The advice about ports does not help with a device that
                    // another computer uses.
                    ended = Some(match self.tunnels[i].keeper.over() {
                        Some(_) => reason,
                        None => format!("{} {reason}", lang::ENDED[self.lang.0]),
                    });
                    self.close(i);
                }
            }
            if let Some(reason) = ended {
                self.error = reason;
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
        self.wall.background(&p, box_);
        p.rect_stroke(box_, 14, Stroke::new(1., rgb(0x637991)), StrokeKind::Inside);
        p.rect_stroke(
            box_.shrink(1.),
            13,
            Stroke::new(1., Color32::from_white_alpha(185)),
            StrokeKind::Inside,
        );
        let rail = box_.width() < RAIL;
        let sidebar = if rail { 52. } else { FULL };
        let edge = box_.left() + 10.;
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
        self.wall.pane(&p, box_, paper, 22, 216);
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
                Stroke::new(1., if resp.has_focus() { red } else { rgb(0xeeb4be) }),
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
            p.rect_filled(side, 22, rgb(0xc9defa));
            self.sidebar(ui, side, false);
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
const LEAST: [f32; 2] = [560., 450.];
/// Width of the sidebar with names, and the window width that has room for it.
const FULL: f32 = 200.;
const RAIL: f32 = 800.;
pub fn run(path: Option<&Path>) -> io::Result<()> {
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
    let program = update::program();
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
    // The glass view sits in the window frame, where macOS then draws the title
    // over the three buttons. The sidebar shows the name anyway.
    #[cfg(target_os = "macos")]
    let opts = eframe::NativeOptions {
        viewport: opts.viewport.with_title_shown(false),
        ..opts
    };
    #[cfg(target_os = "linux")]
    if let Some(socket) = listener {
        tray::run(opts, dir, socket)?;
        return update::relaunch(path, program);
    }
    eframe::run_native(
        "PortRipple",
        opts,
        Box::new(move |cc| Ok(Box::new(Console::new(&cc.egui_ctx, dir)))),
    )
    .map_err(|e| io::Error::other(e.to_string()))?;
    update::relaunch(path, program)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(c: &mut Console, events: Vec<Event>) {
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
    fn click(c: &mut Console, x: f32, y: f32) {
        click_in(c, vec2(990., 690.), pos2(x, y))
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
        crate::storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.page = Page::Shared;
        app.lang = Lang(2);
        frame(&mut app, vec![]);
        click(&mut app, 875., 146.);
        assert!(app.shared[0].spec[1].starts_with("paused "));
        frame(&mut app, vec![]);
        click(&mut app, 875., 146.);
        assert_eq!(app.shared[0].volume, Some(crate::storage::Volume::Online));
        click(&mut app, 939., 146.);
        assert!(app.removing.is_some());
        frame(&mut app, vec![]);
        click(&mut app, 150., 500.);
        assert!(app.removing.is_none());
        assert_eq!(app.shared.len(), 1);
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
    fn home_removes_only_after_a_question() {
        for (size, button) in [
            (vec2(990., 690.), pos2(600., 116.)),
            (LEAST.into(), pos2(509., 116.)),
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
                    assert!(app.removing.is_none() && app.error.is_empty());
                    assert_eq!(model::grants(t.path()).unwrap().len(), rows);
                }
            }
            assert!(d.path().exists());
        }
    }
    #[test]
    fn a_connection_leaves_only_after_a_question() {
        let t = tempfile::tempdir().unwrap();
        let list = t.path().join("storage-hosts");
        fs::write(&list, "test-gone\ntest-kept\n").unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        let c = pos2(990., 690.) / 2.;
        for answer in [c + vec2(9., 59.), c + vec2(133., 59.)] {
            assert_eq!(fs::read_to_string(&list).unwrap().lines().count(), 2);
            frame(&mut app, vec![]);
            click(&mut app, 939., 116.);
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
    fn closing_quits_and_asks_when_something_is_in_use() {
        let t = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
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
}
