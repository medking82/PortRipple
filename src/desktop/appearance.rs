#[cfg(target_os = "linux")]
use super::glass::Glass;
use super::{Console, lang, paint::*};
use eframe::egui::*;
use std::{fs, path::Path};
#[derive(Clone, Copy, PartialEq)]
pub struct Finish {
    pub desktop: bool,
    #[cfg(target_os = "linux")]
    pub live: bool,
    pub liquid: bool,
    pub opacity: u8,
    /// Look for updates at the start and once a day.
    pub check: bool,
    /// Closing the window minimizes it. macOS has no such option.
    pub shrink: bool,
}
impl Default for Finish {
    fn default() -> Self {
        Self {
            desktop: false,
            #[cfg(target_os = "linux")]
            live: false,
            liquid: true,
            opacity: 70,
            check: true,
            shrink: false,
        }
    }
}
impl Finish {
    pub fn load(dir: &Path) -> Self {
        let data = fs::read_to_string(dir.join("appearance")).unwrap_or_default();
        let mut fields = data.split_whitespace();
        let source = fields.next();
        Self {
            desktop: source == Some("desktop"),
            #[cfg(target_os = "linux")]
            live: source == Some("live"),
            liquid: fields.next() != Some("frost"),
            opacity: fields
                .next()
                .and_then(|v| v.parse().ok())
                .unwrap_or(70u8)
                .clamp(45, 95),
            check: fields.next() != Some("manual"),
            shrink: fields.next() == Some("shrink"),
        }
    }
    fn save(self, dir: &Path) -> std::io::Result<()> {
        let source = if self.desktop { "desktop" } else { "aurora" };
        #[cfg(target_os = "linux")]
        let source = if self.live { "live" } else { source };
        fs::write(
            dir.join("appearance"),
            format!(
                "{} {} {}{}{}\n",
                source,
                if self.liquid { "liquid" } else { "frost" },
                self.opacity,
                match (self.check, self.shrink) {
                    (true, false) => "",
                    (true, true) => " auto",
                    (false, _) => " manual",
                },
                if self.shrink { " shrink" } else { "" }
            ),
        )
    }
}
#[cfg(target_os = "linux")]
fn wallpaper(ctx: &Context) -> Option<Glass> {
    fn read(group: &str, key: &str) -> Option<String> {
        let out = std::process::Command::new("gsettings")
            .args(["get", group, key])
            .output()
            .ok()?;
        out.status.success().then(|| {
            String::from_utf8_lossy(&out.stdout)
                .trim()
                .trim_matches('\'')
                .to_owned()
        })
    }
    let dark =
        read("org.gnome.desktop.interface", "color-scheme").as_deref() == Some("prefer-dark");
    let uri = read(
        "org.gnome.desktop.background",
        if dark {
            "picture-uri-dark"
        } else {
            "picture-uri"
        },
    )?;
    let path = url::Url::parse(&uri).ok()?.to_file_path().ok()?;
    if !path.is_file() || fs::metadata(&path).ok()?.len() > 48_000_000 {
        return None;
    }
    let mut decoder = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12000);
    limits.max_image_height = Some(12000);
    limits.max_alloc = Some(256_000_000);
    decoder.limits(limits);
    let im = decoder
        .decode()
        .ok()?
        .resize_to_fill(960, 660, image::imageops::FilterType::Triangle)
        .to_rgb8();
    Some(Glass::from_pixels(
        ctx,
        im.pixels().map(|p| p.0.map(|v| v as f32)).collect(),
    ))
}
impl Console {
    pub fn update_effect(&mut self, frame: &eframe::Frame) {
        let _ = frame;
        let target = (self.finish.desktop, self.finish.liquid);
        if self.applied != target {
            #[cfg(target_os = "linux")]
            if target.0 != self.applied.0 {
                if target.0 {
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.wall_job = Some(rx);
                    let ctx = self.ctx.clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(wallpaper(&ctx));
                        ctx.request_repaint();
                    });
                } else {
                    self.wall_job = None;
                    self.wall = Glass::new(&self.ctx);
                }
            }
            #[cfg(target_os = "macos")]
            {
                if let Some(old) = self.backdrop.take() {
                    old.removeFromSuperview();
                }
                if target.0 {
                    self.backdrop = mac_backdrop(frame, target.1);
                    if self.backdrop.is_none() {
                        self.fallback();
                    }
                }
            }
            #[cfg(windows)]
            {
                if self.applied.0 {
                    let _ = window_vibrancy::clear_acrylic(frame);
                }
                if target.0
                    && window_vibrancy::apply_acrylic(
                        frame,
                        Some((205, 230, 255, if target.1 { 65 } else { 155 })),
                    )
                    .is_err()
                {
                    self.fallback();
                }
            }
            self.applied = (self.finish.desktop, self.finish.liquid);
        }
        #[cfg(target_os = "linux")]
        if let Some(result) = self.wall_job.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.wall_job = None;
            if let Some(wall) = result {
                self.wall = wall;
            } else {
                self.fallback();
                self.applied.0 = false;
            }
        }
        self.wall.live = self.finish.desktop && cfg!(any(target_os = "macos", windows));
        #[cfg(target_os = "linux")]
        {
            self.wall.live = self.finish.live;
            self.compositor
                .sync(self.finish.live, self.finish.liquid, &self.ctx);
        }
        self.wall.liquid = self.finish.liquid;
        self.wall.opacity = self.finish.opacity;
    }
    fn fallback(&mut self) {
        self.finish.desktop = false;
        self.error = lang::UNAVAILABLE[self.lang.0].into();
        let _ = self.finish.save(&self.dir);
    }
    pub fn appearance(&mut self, ui: &mut Ui, a: Rect) {
        let i = self.lang.0;
        let x = a.left();
        let y = a.top();
        let before = self.finish;
        let p = ui.painter().clone();
        let note = |t: &str, dy: f32| {
            p.galley(
                pos2(x, y + dy),
                p.layout(t.to_owned(), FontId::proportional(14.), MUTED, a.width()),
                MUTED,
            );
        };
        label(&p, x, y + 8., lang::SOURCE[i], 16., INK);
        #[cfg(target_os = "linux")]
        let live = self.finish.live;
        #[cfg(not(target_os = "linux"))]
        let live = false;
        let sources = [
            lang::BUILTIN[i],
            lang::DESKTOP[i],
            #[cfg(target_os = "linux")]
            lang::LIVE[i],
        ];
        let current = if live {
            2
        } else {
            usize::from(self.finish.desktop)
        };
        let w = (146. * sources.len() as f32).min(a.width());
        if let Some(n) = segmented(ui, r(x, y + 24., w, 32.), &sources, current) {
            self.finish.desktop = n == 1;
            #[cfg(target_os = "linux")]
            {
                self.finish.live = n == 2;
                if n == 2 {
                    self.compositor.retry();
                }
            }
        }
        // The built-in background needs no explanation.
        #[cfg(target_os = "linux")]
        if self.finish.live {
            note(
                if self.compositor.unavailable {
                    lang::CLEAR_NOTE[i]
                } else {
                    lang::LIVE_NOTE[i]
                },
                64.,
            );
        } else if self.finish.desktop {
            note(lang::WALLNOTE[i], 64.);
        }
        #[cfg(not(target_os = "linux"))]
        if self.finish.desktop {
            note(lang::SYSNOTE[i], 64.);
        }
        // Without that explanation the rest moves up.
        #[cfg(target_os = "linux")]
        let noted = self.finish.live || self.finish.desktop;
        #[cfg(not(target_os = "linux"))]
        let noted = self.finish.desktop;
        let lift = if noted { 0. } else { 36. };
        let y = y - lift;
        label(&p, x, y + 120., lang::MATERIAL[i], 16., INK);
        if let Some(n) = segmented(
            ui,
            r(x, y + 136., 292., 32.),
            &[lang::FROSTED[i], lang::LIQUID[i]],
            usize::from(self.finish.liquid),
        ) {
            self.finish.liquid = n == 1
        }
        note(
            if self.finish.liquid {
                lang::LENSNOTE[i]
            } else {
                lang::FROSTNOTE[i]
            },
            176. - lift,
        );
        label(&p, x, y + 232., lang::STRENGTH[i], 16., INK);
        ui.scope_builder(
            UiBuilder::new().max_rect(r(x, y + 246., a.width(), 30.)),
            |ui| {
                ui.spacing_mut().slider_width = a.width() - 95.;
                ui.spacing_mut().interact_size.y = 26.;
                ui.horizontal(|ui| {
                    ui.scope(|ui| {
                        ui.spacing_mut().slider_rail_height = 7.;
                        let v = ui.visuals_mut();
                        v.selection.bg_fill = BLUE;
                        v.widgets.inactive.bg_fill = rgb(0x7489a3);
                        v.widgets.inactive.corner_radius = 5.into();
                        v.widgets.inactive.fg_stroke = Stroke::new(2.5, PAPER);
                        for w in [&mut v.widgets.hovered, &mut v.widgets.active] {
                            w.bg_fill = BLUE;
                            w.fg_stroke = Stroke::new(2.5, PAPER);
                        }
                        ui.add(
                            Slider::new(&mut self.finish.opacity, 45..=95)
                                .handle_shape(eframe::egui::style::HandleShape::Circle)
                                .show_value(false)
                                .trailing_fill(true),
                        );
                    });
                    ui.visuals_mut().widgets.inactive.bg_fill = PAPER;
                    ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1., rgb(0x8298b3));
                    ui.add(
                        DragValue::new(&mut self.finish.opacity)
                            .range(45..=95)
                            .suffix("%"),
                    );
                });
            },
        );
        self.update.draw(ui, r(x, y + 284., 264., 32.), i);
        if button(
            ui,
            r(a.right() - 136., y + 284., 136., 32.),
            lang::QUIT[i],
            false,
        ) {
            self.quitting = true;
            self.ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        let name = lang::AUTO_CHECK[i];
        let row = r(x, y + 322., 264., 28.);
        label(&p, x, row.center().y, name, 14., INK);
        if switch(
            ui,
            r(row.right() - 46., row.top() + 1., 46., 26.),
            "update",
            name,
            self.finish.check,
        ) {
            self.finish.check ^= true;
        }
        if cfg!(not(target_os = "macos")) {
            let name = lang::SHRINK[i];
            let row = row.translate(vec2(0., 32.));
            label(&p, x, row.center().y, name, 14., INK);
            if switch(
                ui,
                r(row.right() - 46., row.top() + 1., 46., 26.),
                "shrink",
                name,
                self.finish.shrink,
            ) {
                self.finish.shrink ^= true;
            }
        }
        if before != self.finish {
            self.error.clear();
            if let Err(e) = self.finish.save(&self.dir) {
                self.error = e.to_string();
            }
            self.ctx.request_repaint();
        }
    }
}
#[test]
fn preference_round_trip() {
    let d = std::env::temp_dir().join(format!("ys-glass-{}", std::process::id()));
    fs::create_dir(&d).unwrap();
    for (check, shrink) in [(true, true), (true, false), (false, true), (false, false)] {
        let f = Finish {
            desktop: true,
            #[cfg(target_os = "linux")]
            live: false,
            liquid: false,
            opacity: 62,
            check,
            shrink,
        };
        f.save(&d).unwrap();
        assert!(Finish::load(&d) == f);
    }
    fs::remove_file(d.join("appearance")).unwrap();
    fs::remove_dir(d).unwrap();
}

#[cfg(target_os = "macos")]
fn mac_backdrop(
    frame: &eframe::Frame,
    liquid: bool,
) -> Option<objc2::rc::Retained<objc2_app_kit::NSVisualEffectView>> {
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let mt = MainThreadMarker::new()?;
    let RawWindowHandle::AppKit(h) = frame.window_handle().ok()?.as_raw() else {
        return None;
    };
    // The frame keeps this NSView alive for the call. A child of the GL view
    // would blur the controls themselves, so insert a sibling behind it.
    let view = unsafe { h.ns_view.cast::<NSView>().as_ref() };
    let parent = unsafe { view.superview() }?;
    view.window()?.setTitlebarAppearsTransparent(false);
    let blur = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mt), parent.bounds());
    let mask =
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable;
    blur.setAutoresizingMask(mask);
    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    blur.setMaterial(NSVisualEffectMaterial::Sidebar);
    blur.setState(NSVisualEffectState::Active);
    if liquid && objc2::runtime::AnyClass::get(c"NSGlassEffectView").is_some() {
        let glass = NSGlassEffectView::initWithFrame(NSGlassEffectView::alloc(mt), blur.bounds());
        glass.setAutoresizingMask(mask);
        glass.setCornerRadius(16.);
        blur.addSubview(&glass);
    }
    parent.addSubview_positioned_relativeTo(&blur, NSWindowOrderingMode::Below, Some(view));
    Some(blur)
}
