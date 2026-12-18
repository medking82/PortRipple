use super::model::Kind;
use eframe::egui::*;
pub const INK: Color32 = Color32::from_rgb(21, 39, 68);
pub const MUTED: Color32 = Color32::from_rgb(74, 94, 123);
pub const BLUE: Color32 = Color32::from_rgb(0, 100, 231);
pub const PAPER: Color32 = Color32::WHITE;
pub fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn fonts(ctx: &Context) {
    let mut f = FontDefinitions::default();
    let mut bold = f.families[&FontFamily::Proportional].clone();
    for (name, paths) in [
        (
            "latin",
            &[
                "/System/Library/Fonts/Supplemental/Arial.ttf",
                "C:/Windows/Fonts/segoeui.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            ][..],
        ),
        (
            "latin-bold",
            &[
                "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
                "C:/Windows/Fonts/seguisb.ttf",
                "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            ][..],
        ),
    ] {
        if let Some(bytes) = paths.iter().find_map(|p| std::fs::read(p).ok()) {
            let data = FontData::from_owned(bytes);
            f.font_data.insert(name.into(), data.into());
            if name.ends_with("bold") {
                bold.insert(0, name.into());
            } else {
                f.families
                    .get_mut(&FontFamily::Proportional)
                    .unwrap()
                    .insert(0, name.into());
            }
        }
    }
    f.font_data.insert(
        "cjk".into(),
        FontData::from_static(include_bytes!("fonts/Regular.otf")).into(),
    );
    f.font_data.insert(
        "cjk bold".into(),
        FontData::from_static(include_bytes!("fonts/Bold.otf")).into(),
    );
    f.families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .push("cjk".into());
    bold.push("cjk bold".into());
    f.families.insert(FontFamily::Name("display".into()), bold);
    ctx.set_fonts(f);
    ctx.set_visuals(Visuals::light());
}
pub fn label(p: &Painter, x: f32, y: f32, t: &str, size: f32, c: Color32) {
    let font = if size >= 16. {
        FontId::new(size, FontFamily::Name("display".into()))
    } else {
        FontId::proportional(size)
    };
    p.text(pos2(x, y), Align2::LEFT_CENTER, t, font, c);
}
pub fn logo(p: &Painter, c: Pos2) {
    for (dy, dx, ink) in [(-7., 7., BLUE), (7., -7., rgb(0x143d80))] {
        let m = c + vec2(0., dy);
        p.rect_filled(Rect::from_center_size(m, vec2(34., 13.)), 8, ink);
        p.circle_filled(m + vec2(dx, 0.), 4.4, PAPER);
    }
}
pub fn hit(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    t: &str,
) -> Response {
    let resp = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, t));
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.),
            18,
            Stroke::new(2., BLUE),
            StrokeKind::Outside,
        );
    }
    resp
}
pub fn button(ui: &mut Ui, rect: Rect, t: &str, primary: bool) -> bool {
    let resp = hit(ui, rect, t, t);
    let p = ui.painter();
    let bg = match (primary, resp.hovered()) {
        (true, true) => rgb(0x034cb9),
        (true, false) => BLUE,
        (false, true) => rgb(0xdcf0ff),
        _ => PAPER,
    };
    p.rect(
        rect,
        22,
        bg,
        Stroke::new(1., if primary { BLUE } else { rgb(0xd2deef) }),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        t,
        FontId::proportional(14.),
        if primary { PAPER } else { INK },
    );
    resp.clicked()
}
pub fn glyph(p: &Painter, c: Pos2, kind: Kind) {
    let color = match kind {
        Kind::Key => 0x1552a7,
        Kind::Power => 0xcd7300,
        Kind::Printer => 0x1d80a9,
        Kind::Drive => 0x5762c4,
        Kind::Audio => 0x03877e,
        _ => 0x546e91,
    };
    let ink = rgb(color);
    let pt = |x, y| c + vec2(x, y);
    let boxy = |x, y, w, h, rad, color| {
        p.rect_filled(Rect::from_center_size(pt(x, y), vec2(w, h)), rad, color);
    };
    let line = |a, b| {
        p.line_segment([a, b], Stroke::new(2., ink));
    };
    boxy(0., 0., 46., 46., 14, ink.gamma_multiply(0.095));
    match kind {
        Kind::Key => {
            boxy(0., -10., 14., 12., 2, rgb(0xc59232));
            for x in [-4., 0., 4.] {
                boxy(x, -10., 2., 10., 1, rgb(0xffda76))
            }
            boxy(0., 5., 21., 24., 6, INK);
            boxy(0., 4., 21., 24., 6, rgb(0x224878));
            p.circle_stroke(c, 5., Stroke::new(2.6, rgb(0xffcd68)));
            p.circle_filled(pt(0., 12.), 2.4, rgb(0xd9eaff));
        }
        Kind::Power => {
            p.add(Shape::convex_polygon(
                vec![pt(4., -15.), pt(-10., 2.), pt(0., 2.)],
                ink,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![pt(-4., 15.), pt(10., -2.), pt(0., -2.)],
                ink,
                Stroke::NONE,
            ));
        }
        Kind::Keyboard => {
            boxy(0., 0., 32., 21., 5, ink);
            for x in -2..=2 {
                for y in [-5., 0.] {
                    boxy(x as f32 * 5., y, 3., 2., 1, PAPER);
                }
            }
            boxy(0., 5., 15., 2., 1, PAPER);
        }
        Kind::Mouse => {
            boxy(0., 0., 19., 30., 9, ink);
            boxy(0., -6., 2., 6., 1, PAPER);
        }
        Kind::Audio => {
            boxy(0., -5., 12., 20., 6, ink);
            line(pt(0., 6.), pt(0., 14.));
            line(pt(-6., 14.), pt(6., 14.));
            p.add(Shape::line(
                (0..=24)
                    .map(|i| {
                        let a = i as f32 * std::f32::consts::PI / 24.;
                        pt(a.cos() * 10., a.sin() * 10. - 2.)
                    })
                    .collect(),
                Stroke::new(2., ink),
            ));
        }
        Kind::Printer => {
            boxy(0., -8., 19., 12., 2, ink);
            boxy(0., 0., 30., 15., 4, ink);
            boxy(0., 8., 20., 11., 2, PAPER);
            line(pt(-7., 6.), pt(7., 6.));
            line(pt(-7., 10.), pt(3., 10.));
        }
        Kind::Drive => {
            boxy(0., 0., 28., 23., 5, ink);
            boxy(0., 5., 23., 6., 3, PAPER);
            p.circle_filled(pt(7., 5.), 1.7, ink);
        }
        Kind::Usb => {
            boxy(0., -10., 13., 9., 2, ink);
            boxy(0., 1., 20., 14., 4, ink);
            line(pt(0., 6.), pt(0., 15.));
            for x in [-3., 3.] {
                boxy(x, -10., 2., 3., 1, PAPER);
            }
        }
    }
}

// Application mark in physical pixels, with coverage at the rounded edges.
pub fn app_icon() -> IconData {
    let mut rgba = Vec::with_capacity(128 * 128 * 4);
    for y in 0..128 {
        for x in 0..128 {
            let v = vec2(x as f32 - 63.5, y as f32 - 63.5);
            let distance = |v: Vec2, half: Vec2, rad: f32| {
                (v.abs() - half + Vec2::splat(rad)).max(Vec2::ZERO).length() - rad
            };
            let alpha = ((0.5 - distance(v, vec2(62., 62.), 31.)) * 255.).clamp(0., 255.) as u8;
            let mut col = [235, 246, 255, alpha];
            for (dy, dx, base) in [(-19., 20., BLUE), (19., -20., rgb(0x143d80))] {
                let xy = v - vec2(0., dy);
                if distance(xy, vec2(44., 17.), 17.) < 0. {
                    col = base.to_array();
                }
                if (xy - vec2(dx, 0.)).length() < 11.5 {
                    col = PAPER.to_array();
                }
            }
            rgba.extend(col);
        }
    }
    IconData {
        width: 128,
        height: 128,
        rgba,
    }
}
