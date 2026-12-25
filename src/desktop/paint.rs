use super::motion;
use crate::model::Kind;
use eframe::egui::*;
pub const INK: Color32 = Color32::from_rgb(21, 39, 68);
pub const MUTED: Color32 = Color32::from_rgb(56, 75, 104);
/// `MUTED` for text on glass, which can be much darker than the page.
pub const QUIET: Color32 = Color32::from_rgb(38, 54, 82);
pub const BLUE: Color32 = Color32::from_rgb(0, 100, 231);
/// `BLUE` for text on the page.
pub const LINK: Color32 = Color32::from_rgb(0, 84, 200);
pub const GREEN: Color32 = Color32::from_rgb(6, 104, 60);
pub const AMBER: Color32 = Color32::from_rgb(142, 68, 4);
pub const PAPER: Color32 = Color32::WHITE;
/// Around a white button. The page behind it is white or up to 38 levels darker,
/// and this stands out from both.
pub const EDGE: Color32 = Color32::from_rgb(147, 167, 192);
/// Around an input field, which only its edge marks.
pub const FIELD: Color32 = Color32::from_rgb(125, 147, 176);
/// Around something that is about a mistake or a removal.
pub const ROSE: Color32 = Color32::from_rgb(217, 138, 152);
pub fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
/// Darkens what lies below it, so a line of it is seen at any opacity.
pub fn shade(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(12, 40, 84, alpha)
}
pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
/// Languages count as in `lang::Lang`. Chinese and Japanese share code points
/// but draw many of them differently.
pub fn fonts(ctx: &Context, lang: usize) {
    // The same fonts and order as egui's defaults, without its unused
    // monospace font.
    let mut f = FontDefinitions::empty();
    let packed = include_bytes!(concat!(env!("OUT_DIR"), "/ubuntu"));
    let ubuntu = miniz_oxide::inflate::decompress_to_vec(packed).unwrap_or_default();
    let icons = FontData::from_static(epaint_default_fonts::EGUI_ICONS).tweak(FontTweak {
        scale: 0.9,
        ..Default::default()
    });
    f.font_data
        .insert("ubuntu".into(), FontData::from_owned(ubuntu).into());
    f.font_data.insert("icons".into(), icons.into());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        f.families
            .insert(family, vec!["ubuntu".into(), "icons".into()]);
    }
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
    let region: Option<[&'static [u8]; 2]> = match lang {
        1 => Some([
            include_bytes!("fonts/TC-Regular.otf"),
            include_bytes!("fonts/TC-Bold.otf"),
        ]),
        3 => Some([
            include_bytes!("fonts/JP-Regular.otf"),
            include_bytes!("fonts/JP-Bold.otf"),
        ]),
        _ => None,
    };
    let text = f.families.get_mut(&FontFamily::Proportional).unwrap();
    if let Some([regular, heavy]) = region {
        f.font_data
            .insert("region".into(), FontData::from_static(regular).into());
        f.font_data
            .insert("region bold".into(), FontData::from_static(heavy).into());
        text.push("region".into());
        bold.push("region bold".into());
    }
    text.push("cjk".into());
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
pub fn hit(
    ui: &mut Ui,
    rect: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    t: &str,
) -> Response {
    let resp = ui
        .interact(rect, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), t));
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
    press(ui, rect, t, primary).clicked()
}
pub fn press(ui: &mut Ui, rect: Rect, t: &str, primary: bool) -> Response {
    let resp = hit(ui, rect, t, t);
    let lit = motion::lit(&resp);
    let bg = match (primary, resp.is_pointer_button_down_on()) {
        (true, true) => rgb(0x023c94),
        (false, true) => rgb(0xc4e2fb),
        (true, false) => motion::mix(BLUE, rgb(0x034cb9), lit),
        (false, false) => motion::mix(PAPER, rgb(0xdcf0ff), lit),
    };
    motion::elastic(ui, &resp, |ui| {
        let p = ui.painter();
        let edge = Stroke::new(1., if primary { BLUE } else { EDGE });
        p.rect(rect, 22, bg, edge, StrokeKind::Inside);
        fitted(p, rect, t, if primary { PAPER } else { INK });
    });
    resp
}
/// Text that acts like a button and has no edge.
pub fn link(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash + std::fmt::Debug, t: &str) -> bool {
    let resp = hit(ui, rect, id, t);
    let fill = rgb(0xdcecff).gamma_multiply(motion::lit(&resp));
    motion::elastic(ui, &resp, |ui| {
        ui.painter().rect_filled(rect, 17, fill);
        fitted(ui.painter(), rect, t, LINK);
    });
    resp.clicked()
}
/// A large choice with a title and a note.
pub fn card(ui: &mut Ui, rect: Rect, t: &str, note: &str, first: bool) -> bool {
    let resp = hit(ui, rect, ("card", t), t);
    let fill = if resp.is_pointer_button_down_on() {
        rgb(0xc4e2fb)
    } else {
        motion::mix(rgb(0xf3f7fc), rgb(0xdcf0ff), motion::lit(&resp))
    };
    let edge = Stroke::new(1., if first { BLUE } else { EDGE });
    motion::elastic(ui, &resp, |ui| {
        let p = ui.painter();
        p.rect(rect, 16, fill, edge, StrokeKind::Inside);
        let room = rect.width() - 32.;
        super::home::line(p, rect.left() + 16., rect.top() + 20., t, 15., room, BLUE);
        paragraph(p, rect.min + vec2(16., 36.), note, room, 3, INK);
    });
    resp.on_hover_text(note).clicked()
}
/// Side of the square button with a waste bin.
pub const BIN: f32 = 30.;
/// A waste bin without text. `t` names it in the tooltip and for screen readers.
pub fn bin(ui: &mut Ui, rect: Rect, t: &str) -> bool {
    let resp = hit(ui, rect, "bin", t);
    let lit = motion::lit(&resp);
    let fill = if resp.is_pointer_button_down_on() {
        rgb(0xf9d3d9)
    } else {
        motion::mix(PAPER, rgb(0xfdebee), lit)
    };
    let edge = motion::mix(EDGE, ROSE, lit);
    let pen = Stroke::new(1.5, motion::mix(rgb(0x3f5876), rgb(0x9d1c31), lit));
    motion::elastic(ui, &resp, |ui| {
        let p = ui.painter();
        p.rect(rect, 15, fill, Stroke::new(1., edge), StrokeKind::Inside);
        let c = rect.center();
        let path = |points: &[(f32, f32)]| {
            let points = points.iter().map(|(x, y)| c + vec2(*x, *y)).collect();
            p.add(Shape::line(points, pen));
        };
        path(&[(-6.5, -4.), (6.5, -4.)]);
        path(&[(-2.5, -4.), (-2.5, -6.5), (2.5, -6.5), (2.5, -4.)]);
        path(&[(-5., -4.), (-4.2, 6.5), (4.2, 6.5), (5., -4.)]);
        path(&[(-1.6, -1.2), (-1.6, 3.8)]);
        path(&[(1.6, -1.2), (1.6, 3.8)]);
    });
    resp.on_hover_text(t).clicked()
}
/// The name in front of an input. It stays clear of the input.
pub fn field_name(p: &Painter, at: Pos2, t: &str, room: f32) {
    let lay = |size| p.layout_no_wrap(t.to_owned(), FontId::proportional(size), INK);
    let mut text = lay(15.);
    if text.size().x > room {
        text = lay((15. * room / text.size().x).max(9.5));
    }
    p.galley(at - vec2(0., text.size().y / 2.), text, INK);
}
/// Centred text that gets smaller when a language needs more room.
pub fn fitted(p: &Painter, rect: Rect, t: &str, c: Color32) {
    let lay = |size| p.layout_no_wrap(t.to_owned(), FontId::proportional(size), c);
    let mut text = lay(14.);
    let room = rect.width() - 14.;
    if text.size().x > room {
        text = lay((14. * room / text.size().x).max(9.5));
    }
    p.galley(rect.center() - text.size() / 2., text, c);
}
/// Returns whether the user changed it, with a click or by moving the knob.
pub fn switch(
    ui: &mut Ui,
    b: Rect,
    id: impl std::hash::Hash + std::fmt::Debug,
    name: &str,
    on: bool,
) -> bool {
    let id = ui.scope_id().with(("switch", id));
    let resp = ui
        .interact(b.expand(4.), id, Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, ui.is_enabled(), on, name));
    let ctx = ui.ctx().clone();
    let (knob, start) = (id.with("knob"), id.with("start"));
    let rest = f32::from(u8::from(on));
    let track = b.width() - 26.;
    let mut moved = false;
    // The knob keeps its distance from the pointer.
    let at = if let Some(x) = resp.interact_pointer_pos().filter(|_| resp.dragged()) {
        let from = x.x - rest * track;
        let from = ctx.data_mut(|d| *d.get_temp_mut_or(start, from));
        motion::hold(&ctx, knob, ((x.x - from) / track).clamp(0., 1.))
    } else {
        if resp.drag_stopped() {
            let last = ctx.data(|d| d.get_temp::<motion::Spring>(knob));
            moved = last.is_some_and(|s| (s.at > 0.5) != on);
        }
        ctx.data_mut(|d| d.remove::<f32>(start));
        let goal = if moved { 1. - rest } else { rest };
        motion::to(&ctx, knob, goal, motion::SLIDE)
    };
    let held = f32::from(u8::from(resp.is_pointer_button_down_on()));
    let wide = motion::to(&ctx, id.with("wide"), held, motion::SLIDE);
    let idle = motion::mix(EDGE, FIELD, motion::lit(&resp));
    let p = ui.painter();
    if resp.has_focus() {
        p.rect_stroke(b.expand(3.), 20, Stroke::new(2., BLUE), StrokeKind::Outside);
    }
    p.rect_filled(b, 13, motion::mix(idle, rgb(0x28b966), at));
    // It grows towards the free side, so it never leaves the track.
    let size = vec2(22. + 5. * wide.clamp(0., 1.), 22.);
    let room = b.width() - 4. - size.x;
    let left = b.left() + 2. + room * at.clamp(-0.04, 1.04);
    let dot = Rect::from_min_size(pos2(left, b.center().y - 11.), size);
    p.rect_filled(
        dot.translate(vec2(0., 1.)).expand(0.5),
        12,
        Color32::from_black_alpha(28),
    );
    p.rect_filled(dot, 11, PAPER);
    resp.clicked() || moved
}
/// An action that cannot be undone.
pub fn danger(ui: &mut Ui, rect: Rect, t: &str) -> bool {
    let resp = hit(ui, rect, ("danger", t), t);
    let bg = motion::mix(rgb(0xbf2a41), rgb(0x9d1c31), motion::lit(&resp));
    motion::elastic(ui, &resp, |ui| {
        ui.painter().rect_filled(rect, 22, bg);
        fitted(ui.painter(), rect, t, PAPER);
    });
    resp.clicked()
}
/// One choice out of a few. It looks different from `button`, so filled blue
/// always means an action. Returns the option that was clicked.
pub fn segmented(ui: &mut Ui, rect: Rect, options: &[&str], selected: usize) -> Option<usize> {
    let p = ui.painter().clone();
    p.rect(
        rect,
        19,
        rgb(0xd3e0ef),
        Stroke::new(1., EDGE),
        StrokeKind::Inside,
    );
    let w = rect.width() / options.len() as f32;
    let part = |i: f32| r(rect.left() + w * i, rect.top(), w, rect.height());
    let id = ui.scope_id().with(("segmented", options.len(), options[0]));
    let at = motion::to(ui.ctx(), id, selected as f32, motion::SLIDE);
    let last = options.len() as f32 - 1.;
    let pill = part(at.clamp(-0.02, last + 0.02)).shrink(3.);
    let shade = Color32::from_black_alpha(30);
    p.rect_filled(pill.translate(vec2(0., 1.)), 16, shade);
    p.rect_filled(pill, 16, PAPER);
    let mut picked = None;
    for (i, text) in options.iter().enumerate() {
        let part = part(i as f32);
        let on = i == selected;
        let resp = hit(ui, part, ("option", *text), text);
        resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, *text));
        if !on {
            let glow = Color32::from_white_alpha(120).gamma_multiply(motion::lit(&resp));
            p.rect_filled(part.shrink(3.), 16, glow);
        }
        let near = 1. - (at - i as f32).abs();
        let ink = motion::mix(INK, BLUE, near);
        motion::elastic(ui, &resp, |ui| fitted(ui.painter(), part, text, ink));
        if resp.clicked() {
            picked = Some(i);
        }
    }
    picked
}
/// Up to `rows` lines, cut with an ellipsis. Returns whether text was cut.
pub fn paragraph(p: &Painter, at: Pos2, t: &str, width: f32, rows: usize, c: Color32) -> bool {
    let mut job = text::LayoutJob::simple(t.to_owned(), FontId::proportional(14.), c, width);
    job.wrap.max_rows = rows;
    let galley = p.layout_job(job);
    let cut = galley.elided;
    p.galley(at, galley, c);
    cut
}
pub fn entry_glyph(p: &Painter, c: Pos2, folder: bool) {
    let part = |x, y, w, h, rad, color| {
        p.rect_filled(
            Rect::from_center_size(c + vec2(x, y), vec2(w, h)),
            rad,
            color,
        );
    };
    if folder {
        part(-4., -6., 10., 6., 2, rgb(0x3f7fd0));
        part(0., 1., 20., 14., 3, rgb(0x5c9bea));
    } else {
        part(0., 0., 15., 19., 3, rgb(0x8298b3));
        part(0., 0., 12.5, 16.5, 2, PAPER);
        for y in [-3., 0.5, 4.] {
            part(0., y, 7., 1.5, 0, rgb(0x8298b3));
        }
    }
}
/// Device pictures are drawn on a tile of 46 points and shown at 36.
const GLYPH: f32 = 36. / 46.;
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
    let pt = |x, y| c + vec2(x, y) * GLYPH;
    let boxy = |x, y, w, h, rad: u8, color| {
        let rad = f32::from(rad) * GLYPH;
        p.rect_filled(
            Rect::from_center_size(pt(x, y), vec2(w, h) * GLYPH),
            rad,
            color,
        );
    };
    let line = |a, b| {
        p.line_segment([a, b], Stroke::new(2. * GLYPH, ink));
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
            p.circle_stroke(c, 5. * GLYPH, Stroke::new(2.6 * GLYPH, rgb(0xffcd68)));
            p.circle_filled(pt(0., 12.), 2.4 * GLYPH, rgb(0xd9eaff));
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
                Stroke::new(2. * GLYPH, ink),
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
            p.circle_filled(pt(7., 5.), 1.7 * GLYPH, ink);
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

pub fn app_icon() -> IconData {
    let img = image::load_from_memory(include_bytes!("../../assets/symbol.png"))
        .expect("embedded app icon")
        .to_rgba8();
    IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    }
}
