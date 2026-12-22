//! The same immediate-mode Rust UI and device policy run on all three platforms.
mod appearance;
pub(crate) mod files;
mod glyphs;
pub(crate) mod update;
use appearance::Finish;
mod glass;
#[cfg(target_os = "linux")]
mod gnome;
mod lang;
mod live;
#[cfg(target_os = "linux")]
mod tray;
use lang::{Lang, NAMES};
pub(crate) mod model;
mod paint;
use crate::shares;
use eframe::egui::*;
use model::{Kind, Row, Tunnel};
use paint::*;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq)]
enum Page {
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

struct Console {
    live: live::Live,
    #[cfg(target_os = "linux")]
    tray: Option<tray::Tray>,
    #[cfg(target_os = "linux")]
    reopen: bool,
    brand: TextureHandle,
    quitting: bool,
    files: files::Files,
    glyphs: glyphs::Glyphs,
    update: update::Update,
    #[cfg(target_os = "macos")]
    backdrop: Option<objc2::rc::Retained<objc2_app_kit::NSVisualEffectView>>,
    choosing_language: bool,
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
            files: files::Files::default(),
            glyphs: glyphs::Glyphs::new(ctx, lang.0),
            update: update::Update::default(),
            #[cfg(target_os = "macos")]
            backdrop: None,
            finish: Finish::load(&dir),
            applied: (false, true),
            #[cfg(target_os = "linux")]
            compositor: gnome::Controller::default(),
            #[cfg(target_os = "linux")]
            wall_job: None,
            choosing_language: false,
            lang,
            live: live::Live::new(ctx, &dir),
            #[cfg(target_os = "linux")]
            tray: None,
            #[cfg(target_os = "linux")]
            reopen: false,
            dir,
            wall: glass::Glass::new(ctx),
            page: Page::Local,
            local: vec![],
            shared: vec![],
            removing: None,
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
        if !app.live.remote.is_empty() {
            app.page = Page::Client;
        }
        app.refresh();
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
        if matches!(page, Page::Local | Page::Shared) {
            self.refresh()
        }
    }
    fn sidebar(&mut self, ui: &mut Ui, side: Rect) {
        let p = ui.painter().clone();
        let x = side.left();
        let y = side.top();
        self.wall.pane(&p, ui.max_rect(), side, 29, 146);
        p.image(
            self.brand.id(),
            r(x + 15., y + 22., 44., 44.),
            r(0., 0., 1., 1.),
            PAPER,
        );
        label(&p, x + 65., y + 44., "PortRipple", 21., INK);
        let base = side.bottom() - 35.;
        let picker = r(x + 20., base - 73., side.width() - 40., 35.);
        if self.choosing_language {
            for (i, name) in NAMES.iter().enumerate() {
                let w = (side.width() - 40.) / 2.;
                let step = ((picker.top() - y - 96.) / 8.).min(48.);
                let at = vec2((i % 2) as f32 * (w + 8.), (i / 2) as f32 * step);
                let row = r(x + 16. + at.x, y + 92. + at.y, w, step - 8.);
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
            // Tighter rows keep the last item clear of the language picker.
            let step = if side.height() < 600. { 44. } else { 49. };
            let client = 184. + step * 3.;
            for (title, top) in [
                (lang::SERVER[self.lang.0], 103.),
                (lang::CLIENT[self.lang.0], client - 37.),
            ] {
                label(&p, x + 23., y + top, title, 13., MUTED)
            }
            for (i, (page, title, dy)) in [
                (Page::Local, lang::LOCAL[self.lang.0], 140.),
                (Page::Shared, lang::SHARED[self.lang.0], 140. + step),
                (Page::Add, lang::ADD[self.lang.0], 140. + step * 2.),
                (Page::Client, lang::REMOTE[self.lang.0], client),
                (Page::Guide, lang::GUIDE[self.lang.0], client + step),
                (
                    Page::Appearance,
                    lang::APPEARANCE[self.lang.0],
                    client + step * 2.,
                ),
            ]
            .iter()
            .enumerate()
            {
                let cy = y + dy;
                let rect = r(x + 12., cy - 21., side.width() - 24., 42.);
                let resp = hit(ui, rect, ("page", i), title);
                let active = *page == self.page;
                if active {
                    self.wall.pane(&p, ui.max_rect(), rect, 21, 215)
                } else if resp.hovered() {
                    p.rect_filled(rect, 21, Color32::from_white_alpha(100));
                }
                let col = if active { BLUE } else { INK };
                let c = pos2(x + 35., cy);
                let stroke = Stroke::new(1.8, col);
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
                    Page::Add => {
                        p.circle_stroke(c, 9., stroke);
                        line(vec2(0., -5.), vec2(0., 5.));
                        line(vec2(-5., 0.), vec2(5., 0.));
                    }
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
                        p.circle_stroke(c, 9., stroke);
                        line(vec2(0., -1.), vec2(0., 5.));
                        p.circle_filled(c + vec2(0., -5.), 1.3, col);
                    }
                }
                label(&p, x + 56., cy, title, 16., col);
                if *page == Page::Client && !self.live.remote.is_empty() {
                    let ok = self.live.remote.iter().any(|k| k.2);
                    p.circle_filled(
                        pos2(side.right() - 29., cy),
                        4.5,
                        if ok { rgb(0x128851) } else { MUTED },
                    );
                }
                if *page == Page::Shared {
                    p.text(
                        pos2(side.right() - 29., cy),
                        Align2::RIGHT_CENTER,
                        self.shared.len().to_string(),
                        FontId::proportional(14.),
                        col,
                    );
                }
                if resp.clicked() {
                    self.navigate(*page)
                }
            }
        }
        let current = NAMES[self.lang.0];
        if hit(ui, picker, "locale-switch", current).clicked() {
            self.choosing_language = !self.choosing_language;
            ui.ctx().request_repaint();
        }
        p.rect_filled(picker, 18, Color32::from_white_alpha(224));
        label(
            &p,
            picker.left() + 14.,
            picker.center().y,
            current,
            15.,
            INK,
        );
        let arrow = pos2(picker.right() - 19., picker.center().y);
        let dy = if self.choosing_language { -2.5 } else { 2.5 };
        p.line_segment(
            [arrow + vec2(-5., -dy), arrow + vec2(0., dy)],
            Stroke::new(2., INK),
        );
        p.line_segment(
            [arrow + vec2(5., -dy), arrow + vec2(0., dy)],
            Stroke::new(2., INK),
        );
        p.line_segment(
            [
                pos2(x + 22., base - 29.),
                pos2(side.right() - 22., base - 29.),
            ],
            Stroke::new(1., Color32::from_white_alpha(146)),
        );
        label(
            &p,
            x + 23.,
            base,
            if cfg!(windows) {
                "Windows"
            } else if cfg!(target_os = "macos") {
                "macOS"
            } else {
                "Linux"
            },
            16.,
            INK,
        );
        p.text(
            pos2(side.right() - 24., base),
            Align2::RIGHT_CENTER,
            env!("CARGO_PKG_VERSION"),
            FontId::proportional(13.),
            INK,
        );
    }
    fn list(&mut self, ui: &mut Ui, area: Rect) {
        let local = self.page == Page::Local;
        let rows = if local { &self.local } else { &self.shared };
        let p = ui.painter().clone();
        let x = area.left();
        let y = area.top();
        let desc = if local {
            lang::COUNT[self.lang.0]
        } else {
            lang::GRANTED[self.lang.0]
        }
        .replace("{}", &rows.len().to_string());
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
            format!("{} · {count}", lang::CLIENTS[self.lang.0]),
            FontId::proportional(14.),
            if count > 0 { rgb(0x087444) } else { MUTED },
        );
        if button(
            ui,
            r(area.right() - 85., y - 53., 85., 35.),
            lang::REFRESH[self.lang.0],
            false,
        ) {
            self.refresh();
            return;
        }
        let mut storage = None;
        let mut change = None;
        let mut toggle = None;
        let mut add = None;
        if local && self.scan.is_some() && rows.is_empty() {
            label(&p, x, y + 55., lang::WAIT[self.lang.0], 15., MUTED);
            return;
        }
        if local && !self.scan_error.is_empty() {
            p.galley(
                pos2(x, y + 50.),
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
            glyph(&p, c - vec2(0., 62.), Kind::Usb);
            p.text(
                c,
                Align2::CENTER_CENTER,
                if local {
                    lang::EMPTY[self.lang.0]
                } else {
                    lang::NONE[self.lang.0]
                },
                FontId::proportional(18.),
                INK,
            );
            if button(
                ui,
                Rect::from_center_size(c + vec2(0., 52.), vec2(160., 38.)),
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
            UiBuilder::new().max_rect(r(x, y + 24., area.width(), area.height() - 78.)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt(("devices", local))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, row) in rows.iter().enumerate() {
                            let disk = row.volume.is_some();
                            let (rect, _) = ui.allocate_exact_size(
                                vec2(ui.available_width(), if disk { 104. } else { 73. }),
                                Sense::hover(),
                            );
                            if !ui.is_rect_visible(rect) {
                                continue;
                            }
                            let p = ui.painter().clone();
                            let cy = rect.center().y;
                            let end = rect.right() - 8.;
                            if i > 0 {
                                p.line_segment(
                                    [pos2(x + 64., rect.top()), pos2(end, rect.top())],
                                    Stroke::new(1., rgb(0xdce6ef)),
                                );
                            }
                            glyph(&p, pos2(x + 24., cy), row.kind);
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
                                let left = x + 64.;
                                let online = volume == Volume::Online;
                                let rw = row.detail.starts_with("RW");
                                // The button names the access, so do not repeat it.
                                let detail = if online {
                                    row.detail[2..].trim_start()
                                } else {
                                    &row.detail
                                };
                                let clip = r(left, cy - 44., end - left - 134., 57.);
                                let text = p.with_clip_rect(clip.intersect(p.clip_rect()));
                                label(&text, left, cy - 29., &row.title, 17., INK);
                                label(&text, left, cy - 6., detail, 13., MUTED);
                                ui.interact(clip, ui.scope_id().with(("path", i)), Sense::hover())
                                    .on_hover_text(format!("{}\n{}", row.title, row.detail));
                                let status = p.with_clip_rect(
                                    r(left - 6., cy + 10., end - left - 194., 32.)
                                        .intersect(p.clip_rect()),
                                );
                                status.circle_filled(pos2(left + 4., cy + 26.), 4., color);
                                label(&status, left + 16., cy + 26., state, 13., color);
                                ui.push_id(&row.title, |ui| {
                                    if online
                                        && button(
                                            ui,
                                            r(end - 122., cy - 40., 122., 30.),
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
                                        r(end - 190., cy + 10., 92., 32.),
                                        if paused {
                                            lang::RESUME[l]
                                        } else {
                                            lang::PAUSE[l]
                                        },
                                        false,
                                    ) {
                                        change = Some((row.clone(), false));
                                    }
                                    if button(
                                        ui,
                                        r(end - 92., cy + 10., 92., 32.),
                                        lang::REMOVE[l],
                                        false,
                                    ) {
                                        self.removing = Some(row.clone());
                                    }
                                });
                                continue;
                            }
                            let text_rect = r(x + 62., cy - 26., end - x - 204., 54.);
                            let clipped = p.with_clip_rect(text_rect.intersect(p.clip_rect()));
                            label(&clipped, x + 64., cy - 10., &row.title, 17., INK);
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
                                        row.detail.clone()
                                    }
                                },
                                |set| {
                                    format!(
                                        "{}  ·  {}",
                                        row.detail,
                                        set.iter().cloned().collect::<Vec<_>>().join(", ")
                                    )
                                },
                            );
                            label(&clipped, x + 64., cy + 14., &detail, 13., MUTED);
                            ui.interact(
                                text_rect,
                                ui.scope_id().with(("device", i)),
                                Sense::hover(),
                            )
                            .on_hover_text(format!("{}\n{detail}", row.title));
                            if damaged {
                                ui.push_id(&row.title, |ui| {
                                    if button(
                                        ui,
                                        r(end - 92., cy - 16., 92., 32.),
                                        lang::REMOVE[self.lang.0],
                                        false,
                                    ) {
                                        toggle = Some(i)
                                    }
                                });
                            } else if row.spec.is_empty() {
                                let print = row.kind == Kind::Printer;
                                let t = if row.kind == Kind::Drive {
                                    lang::FILES[self.lang.0]
                                } else if print {
                                    lang::IPP[self.lang.0]
                                } else {
                                    lang::USB[self.lang.0]
                                };
                                let b = r(end - 114., cy - 17., 114., 34.);
                                let resp = hit(ui, b, ("backend", i), t);
                                if resp.hovered() {
                                    p.rect_filled(b, 17, rgb(0xdcecff));
                                }
                                p.text(
                                    b.center(),
                                    Align2::CENTER_CENTER,
                                    t,
                                    FontId::proportional(14.),
                                    BLUE,
                                );
                                if resp.clicked() {
                                    if row.kind == Kind::Drive {
                                        storage = Some(i)
                                    } else {
                                        add = Some(!print)
                                    }
                                }
                            } else {
                                let on = row.grant.is_some();
                                let b = r(end - 47., cy - 13., 47., 26.);
                                let resp = ui
                                    .interact(
                                        b.expand(4.),
                                        ui.scope_id().with((
                                            "switch",
                                            local,
                                            &row.title,
                                            &row.detail,
                                        )),
                                        Sense::click(),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                resp.widget_info(|| {
                                    WidgetInfo::selected(Role::Switch, true, on, &row.title)
                                });
                                if resp.has_focus() {
                                    p.rect_stroke(
                                        b.expand(3.),
                                        20,
                                        Stroke::new(2., BLUE),
                                        StrokeKind::Outside,
                                    );
                                }
                                {
                                    let color = if on { rgb(0x13854e) } else { MUTED };
                                    p.text(
                                        pos2(end - 60., cy),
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
                                p.rect_filled(
                                    b,
                                    13,
                                    if on {
                                        rgb(0x28b966)
                                    } else if resp.hovered() {
                                        rgb(0xa4b3c5)
                                    } else {
                                        rgb(0xc6d0dc)
                                    },
                                );
                                let dot =
                                    pos2(if on { b.right() - 13. } else { b.left() + 13. }, cy);
                                p.circle_filled(
                                    dot + vec2(0., 1.),
                                    11.5,
                                    Color32::from_black_alpha(28),
                                );
                                p.circle_filled(dot, 11., PAPER);
                                if resp.clicked() {
                                    toggle = Some(i)
                                }
                            }
                        }
                    });
            },
        );
        if let Some(row) = self.removing.clone() {
            let l = self.lang.0;
            let frame = Frame::new()
                .fill(PAPER)
                .stroke(Stroke::new(1., rgb(0xb7cbe0)))
                .corner_radius(20)
                .inner_margin(24);
            let modal =
                Modal::new(Id::unique("remove-storage"))
                    .frame(frame)
                    .show(ui.ctx(), |ui| {
                        let (a, _) = ui.allocate_exact_size(vec2(400., 164.), Sense::hover());
                        let p = ui.painter().clone();
                        let title = format!("{} · {}", lang::REMOVE[l], row.title);
                        label(
                            &p.with_clip_rect(a),
                            a.left(),
                            a.top() + 12.,
                            &title,
                            19.,
                            INK,
                        );
                        paragraph(&p, a.min + vec2(0., 34.), &row.detail, a.width(), 1, MUTED);
                        let at = a.min + vec2(0., 62.);
                        paragraph(&p, at, lang::KEEP_FILES[l], a.width(), 3, INK);
                        let bottom = a.bottom() - 38.;
                        if button(
                            ui,
                            r(a.right() - 252., bottom, 120., 38.),
                            lang::CANCEL_REMOVE[l],
                            false,
                        ) {
                            self.removing = None;
                        }
                        if danger(ui, r(a.right() - 122., bottom, 122., 38.), lang::REMOVE[l]) {
                            change = Some((row, true));
                            self.removing = None;
                        }
                    });
            if modal.should_close() {
                self.removing = None;
            }
        }
        if let Some((row, remove)) = change {
            let result = crate::storage::change_share(&self.dir, &row.title, &row.spec[1], remove);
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
            let (row, dir, lang) = (rows[i].clone(), self.dir.clone(), self.lang);
            let (tx, rx) = mpsc::channel();
            hid_job(move || {
                let _ = tx.send(row.toggle(&dir, lang));
            });
            let result = rx
                .recv()
                .unwrap_or_else(|_| Err(io::Error::other("HID error")));
            self.refresh();
            if let Err(e) = result {
                self.error = e.to_string()
            }
        }
        if let Some(usb) = add {
            self.mode(usb);
            self.navigate(Page::Add)
        }
        if button(
            ui,
            r(x, area.bottom() - 35., 126., 38.),
            lang::PLUS[self.lang.0],
            true,
        ) {
            self.navigate(Page::Add)
        }
        let path = self.dir.display().to_string();
        let at = r(x + 138., area.bottom() - 35., 120., 38.);
        self.copy_button(ui, at, lang::COPY[self.lang.0], path);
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
                self.key,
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
        let p = ui.painter().clone();
        let x = area.left();
        let y = area.top();
        let l = self.lang.0;
        // The security key client exists on Linux only.
        let mut kinds = vec![if client {
            "IPP / USB/IP"
        } else {
            lang::PRINTER[l]
        }];
        if !client {
            kinds.push("USB/IP");
        } else if cfg!(target_os = "linux") {
            kinds.push("FIDO2");
        }
        kinds.push(lang::FILES[l]);
        let storage = kinds.len() - 1;
        let current = if self.files.active {
            storage
        } else {
            usize::from(if client { self.key } else { self.usb })
        };
        let w = (152. * kinds.len() as f32).min(area.width());
        if let Some(n) = segmented(ui, r(x, y - 5., w, 38.), &kinds, current)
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
            let cy = y + 78. + i as f32 * 53.;
            field_name(&p, pos2(x, cy), t, 120.);
            let resp = ui.put(
                r(x + 128., cy - 19., area.width() - 130., 38.),
                TextEdit::singleline(value)
                    .font(FontId::proportional(16.))
                    .hint_text(hint)
                    .desired_width(f32::INFINITY)
                    .frame(
                        Frame::new()
                            .fill(PAPER)
                            .stroke(Stroke::new(1., rgb(0xb7cbe0)))
                            .corner_radius(12)
                            .inner_margin(vec2(12., 9.)),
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
        let bottom = y + if !client && self.usb { 231. } else { 177. };
        p.add(Shape::galley(
            pos2(x, bottom),
            p.layout(note.into(), FontId::proportional(14.), MUTED, area.width()),
            MUTED,
        ));
        if self.worker.is_none()
            && (button(
                ui,
                r(x, bottom + 51., 145., 38.),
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
            label(&p, x, bottom + 67., lang::WAIT[self.lang.0], 14., MUTED);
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
                r(area.right() - 128., y - 53., 128., 35.),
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
        let count = self.live.remote.iter().filter(|k| k.2).count();
        if !self.live.remote.is_empty() {
            label(
                &p,
                x,
                y,
                &format!("{} · {count}", lang::REMOTE_KEYS[l]),
                14.,
                MUTED,
            );
        }
        let empty = self.live.remote.is_empty() && self.tunnels.is_empty();
        let add = if empty {
            let c = area.center();
            glyph(&p, c - vec2(0., 62.), Kind::Usb);
            p.text(
                c,
                Align2::CENTER_CENTER,
                lang::NO_LINKS[l],
                FontId::proportional(18.),
                INK,
            );
            Rect::from_center_size(c + vec2(0., 52.), vec2(174., 38.))
        } else {
            r(x, area.bottom() - 35., 174., 38.)
        };
        if button(ui, add, lang::NEW_LINK[l], true) {
            self.adding_link = true;
            self.error.clear();
            return;
        }
        let mut stop = None;
        ui.scope_builder(
            UiBuilder::new().max_rect(r(x, y + 24., area.width(), area.height() - 78.)),
            |ui| {
                ScrollArea::vertical()
                    .id_salt("connections")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut row = |kind,
                                       title: &str,
                                       detail: &str,
                                       online: Option<bool>,
                                       index: usize| {
                            let (rect, response) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 73.),
                                Sense::hover(),
                            );
                            if !ui.is_rect_visible(rect) {
                                return;
                            }
                            let p = ui.painter().clone();
                            let cy = rect.center().y;
                            let end = rect.right() - 8.;
                            if index > 0 {
                                p.line_segment(
                                    [pos2(x + 64., rect.top()), pos2(end, rect.top())],
                                    Stroke::new(1., rgb(0xdce6ef)),
                                );
                            }
                            glyph(&p, pos2(x + 24., cy), kind);
                            let clipped = p.with_clip_rect(
                                r(x + 62., cy - 26., end - x - 194., 54.).intersect(p.clip_rect()),
                            );
                            label(&clipped, x + 64., cy - 10., title, 17., INK);
                            label(&clipped, x + 64., cy + 14., detail, 13., MUTED);
                            response.on_hover_text(format!("{title}\n{detail}"));
                            if let Some(ok) = online {
                                let color = if ok { rgb(0x087444) } else { MUTED };
                                let text = if ok {
                                    lang::CONNECTED[l]
                                } else {
                                    lang::OFFLINE[l]
                                };
                                let bounds = p.text(
                                    pos2(end, cy),
                                    Align2::RIGHT_CENTER,
                                    text,
                                    FontId::proportional(14.),
                                    color,
                                );
                                p.circle_filled(pos2(bounds.left() - 10., cy), 4., color);
                            } else {
                                ui.push_id(index, |ui| {
                                    if button(
                                        ui,
                                        r(end - 82., cy - 16., 82., 32.),
                                        lang::STOP[l],
                                        false,
                                    ) {
                                        stop = Some(index - self.live.remote.len())
                                    }
                                });
                            }
                        };
                        for (i, (host, id, online)) in self.live.remote.iter().enumerate() {
                            let name = if id.starts_with("1050:") {
                                "YubiKey"
                            } else {
                                "FIDO2"
                            };
                            row(
                                Kind::Key,
                                name,
                                &format!("{host}    FIDO2    {id}"),
                                Some(*online),
                                i,
                            );
                        }
                        for (i, t) in self.tunnels.iter().enumerate() {
                            row(
                                if t.endpoint.starts_with("FIDO2") {
                                    Kind::Key
                                } else {
                                    Kind::Usb
                                },
                                &t.label,
                                &t.endpoint,
                                None,
                                i + self.live.remote.len(),
                            );
                        }
                    });
            },
        );
        if let Some(i) = stop {
            self.tunnels.remove(i);
        }
    }
    fn guide(&mut self, ui: &mut Ui, a: Rect) {
        let l = self.lang.0;
        let p = ui.painter().clone();
        let left = a.left() + 46.;
        let mut top = a.top() + 14.;
        for (i, (title, body)) in [
            (lang::SELECT[l], lang::SELECTTIP[l]),
            (lang::AUTHORIZE[l], lang::AUTHORTIP[l]),
            (lang::CONNECT[l], lang::CONNECTTIP[l]),
        ]
        .into_iter()
        .enumerate()
        {
            let text = p.layout(
                body.into(),
                FontId::proportional(15.),
                MUTED,
                (a.right() - left).min(560.),
            );
            let next = top + 19. + text.size().y + 44.;
            let c = pos2(a.left() + 15., top);
            if i < 2 {
                p.line_segment(
                    [c + vec2(0., 21.), pos2(c.x, next - 21.)],
                    Stroke::new(2., rgb(0xa9c4e2)),
                );
            }
            p.circle(c, 15., PAPER, Stroke::new(1.5, BLUE));
            p.text(
                c,
                Align2::CENTER_CENTER,
                i + 1,
                FontId::new(15., FontFamily::Name("display".into())),
                BLUE,
            );
            label(&p, left, top, title, 18., INK);
            p.galley(pos2(left, top + 19.), text, MUTED);
            top = next;
        }
        self.copy_button(
            ui,
            r(left, top - 12., 214., 38.),
            lang::COPYGUIDE[l],
            "https://github.com/medking82/PortRipple#pairing".into(),
        );
    }
}
impl eframe::App for Console {
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        [0.; 4]
    }
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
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
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.update_effect(frame);
        self.render(ui);
        self.glyphs.cover(ui.ctx(), self.lang.0);
    }
}
impl Console {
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
            self.tunnels.retain_mut(|t| {
                let alive = t.alive();
                if !alive {
                    ended = Some(t.reason());
                }
                alive
            });
            if let Some(reason) = ended {
                self.error = format!("{} {reason}", lang::ENDED[self.lang.0]);
            }
            ui.ctx().request_repaint_after(Duration::from_secs(2));
        }
        #[cfg(feature = "visual-tests")]
        if let Ok(path) = std::env::var("YS_PREVIEW") {
            self.page = match std::env::var("YS_VIEW").as_deref() {
                Ok("storage") => {
                    self.files.name = "drop".into();
                    self.files.root = "/Volumes/USB/PortRipple".into();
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
                    Page::Local
                }
                Ok("shared") => Page::Shared,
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
                Ok("guide") => Page::Guide,
                _ => Page::Local,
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
        let sidebar = if box_.width() < 860. { 202. } else { 226. };
        let edge = box_.left() + 18.;
        self.sidebar(ui, r(edge, box_.top() + 18., sidebar, box_.height() - 36.));
        let paper = r(
            edge + sidebar + 16.,
            box_.top() + 18.,
            box_.width() - sidebar - 52.,
            box_.height() - 36.,
        );
        self.wall.pane(&p, box_, paper, 30, 216);
        let a = paper.shrink2(vec2(31., 28.));
        let title = match self.page {
            Page::Local => lang::LOCAL[self.lang.0],
            Page::Shared => lang::SHARED[self.lang.0],
            Page::Add => lang::ADD[self.lang.0],
            Page::Client => lang::REMOTE[self.lang.0],
            Page::Appearance => lang::APPEARANCE[self.lang.0],
            Page::Guide => lang::GUIDE[self.lang.0],
        };
        label(&p, a.left(), a.top() + 18., title, 29., INK);
        let body = Rect::from_min_max(
            a.min + vec2(0., 54.),
            a.max - vec2(0., if self.error.is_empty() { 0. } else { 62. }),
        );
        match self.page {
            Page::Local | Page::Shared => self.list(ui, body),
            Page::Client => self.connections(ui, body),
            Page::Add => self.form(ui, body),
            Page::Appearance => self.appearance(ui, body),
            Page::Guide => self.guide(ui, body),
        }
        if !self.error.is_empty() {
            let red = rgb(0x9d1c31);
            let strip = r(a.left(), a.bottom() - 48., a.width(), 48.);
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
            let at = strip.min + vec2(14., 7.);
            paragraph(&text, at, &self.error, strip.width() - 62., 2, red);
            if resp.on_hover_text(&self.error).clicked() {
                self.error.clear();
            }
        }
    }
}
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
    let size = [990., 690.];
    #[cfg(feature = "visual-tests")]
    let size = if std::env::var_os("YS_SMALL").is_some() {
        [780., 590.]
    } else {
        size
    };
    let opts = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_app_id("portripple")
            .with_title(lang::TITLE[Lang::load(&dir).0])
            .with_transparent(cfg!(any(target_os = "macos", target_os = "linux", windows)))
            .with_icon(app_icon())
            .with_inner_size(size)
            .with_min_inner_size([780., 590.]),
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    if let Some(socket) = listener {
        return tray::run(opts, dir, socket);
    }
    eframe::run_native(
        "PortRipple",
        opts,
        Box::new(move |cc| Ok(Box::new(Console::new(&cc.egui_ctx, dir)))),
    )
    .map_err(|e| io::Error::other(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(c: &mut Console, events: Vec<Event>) {
        let ctx = c.ctx.clone();
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(r(0., 0., 990., 690.)),
                events,
                ..Default::default()
            },
            |ui| c.render(ui),
        );
        output.textures_delta.clear();
        assert!(!output.shapes.is_empty());
    }
    fn click(c: &mut Console, x: f32, y: f32) {
        let pos = pos2(x, y);
        for pressed in [true, false] {
            frame(
                c,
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
    fn disk_controls() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        crate::storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.page = Page::Shared;
        app.lang = Lang(2);
        frame(&mut app, vec![]);
        click(&mut app, 790., 202.);
        assert!(app.shared[0].spec[1].starts_with("paused "));
        frame(&mut app, vec![]);
        click(&mut app, 790., 202.);
        assert_eq!(app.shared[0].volume, Some(crate::storage::Volume::Online));
        click(&mut app, 890., 202.);
        assert!(app.removing.is_some());
        frame(&mut app, vec![]);
        click(&mut app, 150., 500.);
        assert!(app.removing.is_none());
        assert_eq!(app.shared.len(), 1);
    }
    #[test]
    fn desktop_round_trip() {
        let dir = std::env::temp_dir().join(format!("ys-roundtrip-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut app = Console::new(&Context::default(), dir.clone());
        app.lang = Lang(2);
        frame(&mut app, vec![]);
        click(&mut app, 98., 256.);
        assert!(app.page == Page::Add);
        frame(&mut app, vec![]);
        click(&mut app, 502., 178.);
        frame(&mut app, vec![Event::Text("office".to_string())]);
        assert_eq!(app.name, "office");
        click(&mut app, 343., 345.);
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
        click(&mut app, 907., 161.);
        assert!(model::grants(&dir).unwrap().is_empty());
        click(&mut app, 78., 350.);
        assert!(app.page == Page::Client);
        app.live.remote = vec![("lab".into(), "1050:0406".into(), true)];
        frame(&mut app, vec![]);
        click(&mut app, 355., 625.);
        assert!(app.adding_link);
        frame(&mut app, vec![]);
        click(&mut app, 860., 65.);
        assert!(!app.adding_link);
        click(&mut app, 77., 398.);
        assert!(app.page == Page::Guide);
        click(&mut app, 85., 442.);
        assert!(app.page == Page::Appearance);
        #[cfg(target_os = "linux")]
        {
            frame(&mut app, vec![]);
            click(&mut app, 670., 157.);
            assert!(Finish::load(&dir).live);
            click(&mut app, 350., 157.);
            assert!(!Finish::load(&dir).live);
        }
        frame(&mut app, vec![]);
        click(&mut app, 350., 296.);
        assert!(!Finish::load(&dir).liquid);
        fs::remove_file(dir.join("appearance")).unwrap();
        for i in 0..NAMES.len() {
            app.lang = Lang(i);
            for page in [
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
            click(&mut app, 112., 581.);
            frame(&mut app, vec![]);
            assert!(app.choosing_language);
            let step = 390. / 8.;
            let step = f32::min(step, 48.);
            let at = vec2((i % 2) as f32 * 95., (i / 2) as f32 * step);
            click(&mut app, 80. + at.x, 128. + at.y);
            assert!(!app.choosing_language);
            assert_eq!(app.lang.0, i);
            assert_eq!(Lang::load(&dir).0, i);
        }
        fs::remove_file(dir.join("language")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
