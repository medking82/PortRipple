//! What lies behind the page: a picture, or a material of the system that shows
//! the desktop. The names of the pages lie on it, and the page on a white sheet.
use super::paint::{PAPER, r, shade};
use eframe::egui::*;
use std::{cell::OnceCell, f32::consts::TAU};

type Color = [f32; 3];
/// The built-in picture has no detail, so it can be small.
const SMALL: [usize; 2] = [480, 330];
/// The white below the name of the open page.
const OPEN: [u8; 2] = [150, 230];
/// The edge around it.
fn rim() -> Color32 {
    shade(90)
}
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn ease(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
/// Still water with two rings that meet, one from each computer.
fn water(x: f32, y: f32) -> Color {
    let wide = SMALL[0] as f32 / SMALL[1] as f32;
    let far = |cx: f32, cy: f32| ((x - cx) * wide).hypot(y - cy);
    let mut c = mix([95., 143., 216.], [134., 177., 232.], ease(y * 1.5));
    c = mix(c, [47., 95., 174.], ease((y - 0.35) * 1.45));
    let light = (-far(0.22, 0.25).powi(2) / 0.22).exp();
    c = mix(c, [191., 227., 247.], 0.85 * light);
    let ring = |d: f32, start: f32| (d * 4.6 * TAU - start).cos() * (-d * 1.25).exp();
    let rise = ring(far(0.16, 0.86), 0.4) + ring(far(0.93, 0.12), 0.9);
    c.map(|v| (v + 9. * rise).clamp(0., 255.))
}
// Sliding window blur, transposed after each pass for contiguous reads.
fn blur(src: &[Color], w: usize, h: usize, radius: usize) -> Vec<Color> {
    let mut out = vec![[0.; 3]; src.len()];
    let scale = 1. / (radius * 2 + 1) as f32;
    for (y, row) in src.chunks_exact(w).enumerate() {
        let mut sum = row[0].map(|v| v * radius as f32);
        for value in &row[..=radius] {
            for i in 0..3 {
                sum[i] += value[i];
            }
        }
        for x in 0..w {
            out[x * h + y] = sum.map(|v| v * scale);
            let add = row[(x + radius + 1).min(w - 1)];
            let remove = row[x.saturating_sub(radius)];
            for i in 0..3 {
                sum[i] += add[i] - remove[i];
            }
        }
    }
    out
}
fn soften(mut raw: Vec<Color>, [w, h]: [usize; 2], radii: &[usize]) -> Vec<Color> {
    for radius in radii {
        raw = blur(&blur(&raw, w, h, *radius), h, w, *radius);
    }
    raw
}
/// The picture as liquid glass shows it, and as frosted glass does.
struct Maps {
    clear: TextureHandle,
    soft: TextureHandle,
}
impl Maps {
    fn new(ctx: &Context, clear: Vec<Color>, size: [usize; 2], radii: &[usize]) -> Self {
        let texture = |name: &str, data: &[Color]| {
            let pixel = |c: &Color| Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8);
            let image = ColorImage::new(size, data.iter().map(pixel).collect());
            ctx.load_texture(name, image, TextureOptions::LINEAR)
        };
        Self {
            clear: texture("clear", &clear),
            soft: texture("soft", &soften(clear, size, radii)),
        }
    }
}
pub struct Glass {
    /// The system shows the desktop behind the window. No picture is needed.
    pub live: bool,
    pub liquid: bool,
    pub opacity: u8,
    /// The picture is the wallpaper of the user.
    photo: bool,
    ctx: Context,
    maps: OnceCell<Maps>,
}
impl Glass {
    pub fn new(ctx: &Context) -> Self {
        Self {
            live: false,
            liquid: true,
            opacity: 70,
            photo: false,
            ctx: ctx.clone(),
            maps: OnceCell::new(),
        }
    }
    /// Takes a photograph, which needs a blur also for clear glass: text lies on it.
    #[cfg(target_os = "linux")]
    pub(super) fn from_pixels(ctx: &Context, raw: Vec<Color>, size: [usize; 2]) -> Self {
        let clear = soften(raw, size, &[5, 6]);
        let maps = Maps::new(ctx, clear, size, &[14, 16, 17]);
        Self {
            photo: true,
            maps: OnceCell::from(maps),
            ..Self::new(ctx)
        }
    }
    fn maps(&self) -> &Maps {
        self.maps.get_or_init(|| {
            let [w, h] = SMALL;
            let at = |n: usize| water((n % w) as f32 / w as f32, (n / w) as f32 / h as f32);
            Maps::new(&self.ctx, (0..w * h).map(at).collect(), SMALL, &[8, 9])
        })
    }
    /// The white over the glass, from the thinnest to the thickest the user can
    /// choose. Text on the thinnest has a contrast of 4.5 also on a black desktop.
    fn white(&self, [thin, thick]: [u8; 2]) -> Color32 {
        let t = (f32::from(self.opacity) - 45.) / 50.;
        let alpha = lerp(f32::from(thin)..=f32::from(thick), t);
        Color32::from_white_alpha(alpha.round() as u8)
    }
    /// Nothing but the white keeps a dark desktop away from the text. The glass of
    /// macOS is bright by itself, and so is the built-in picture.
    fn bare(&self) -> bool {
        cfg!(not(target_os = "macos")) && (self.live || self.photo)
    }
    /// Fills the window.
    pub fn background(&self, p: &Painter, area: Rect) {
        if !self.live {
            let maps = self.maps();
            let map = if self.liquid { &maps.clear } else { &maps.soft };
            p.image(map.id(), area, r(0., 0., 1., 1.), PAPER);
        }
        p.rect_filled(area, 0, self.white(self.thin()));
    }
    /// The white below the names of the pages, and below the page.
    fn thin(&self) -> [u8; 2] {
        if self.bare() { [160, 215] } else { [92, 150] }
    }
    fn thick(&self) -> [u8; 2] {
        let glass = self.live && !self.bare();
        if glass { [156, 250] } else { [215, 250] }
    }
    /// The sheet for the page. It reaches from `left` to the edge of the window.
    pub fn sheet(&self, p: &Painter, area: Rect, left: f32) {
        let rect = area.with_min_x(left);
        // The sheet lies a little higher and shades the glass beside it.
        let mut side = Mesh::default();
        for (x, alpha) in [(left - 16., 0), (left - 5., 7), (left, 22)] {
            side.colored_vertex(pos2(x, area.top()), shade(alpha));
            side.colored_vertex(pos2(x, area.bottom()), shade(alpha));
        }
        side.indices.extend([0, 1, 2, 1, 2, 3, 2, 3, 4, 3, 4, 5]);
        p.add(side);
        p.vline(left - 0.5, area.y_range(), Stroke::new(1., shade(40)));
        if !self.live {
            let from = pos2((left - area.left()) / area.width(), 0.);
            let part = Rect::from_min_max(from, pos2(1., 1.));
            p.image(self.maps().soft.id(), rect, part, PAPER);
        }
        p.rect_filled(rect, 0, self.white(self.thick()));
        // Its bright edge. On liquid glass it shines more next to the pointer.
        let pointer = p.ctx().pointer_hover_pos().filter(|_| self.liquid);
        let mut line = Mesh::default();
        let steps = (area.height() / 12.).ceil() as u32;
        for i in 0..=steps {
            let y = area.top() + area.height() * i as f32 / steps as f32;
            let near = pointer.map_or(0., |m| {
                1. / (1. + (m.distance(pos2(left, y)) / 70.).powi(2))
            });
            let color = Color32::from_white_alpha((150. + 105. * near) as u8);
            line.colored_vertex(pos2(left, y), color);
            line.colored_vertex(pos2(left + 1. + near, y), color);
            if i > 0 {
                let k = i * 2;
                line.indices.extend([k - 2, k - 1, k, k - 1, k, k + 1]);
            }
        }
        p.add(line);
    }
    /// Marks the open page in the sidebar.
    pub fn pill(&self, p: &Painter, rect: Rect) {
        for i in 1..=3 {
            let below = rect.translate(vec2(0., 1.)).expand(i as f32);
            p.rect_filled(below, 17 + i, shade(5));
        }
        let edge = Stroke::new(1., rim());
        p.rect(rect, 17, self.white(OPEN), edge, StrokeKind::Inside);
    }
}
#[test]
fn blur_preserves_flat_fields() {
    let src = vec![[12., 100., 240.]; 63];
    assert_eq!(soften(src.clone(), [9, 7], &[2]), src);
}
#[cfg(test)]
mod tests {
    use super::super::paint::{EDGE, FIELD};
    use super::*;

    /// Contrast as WCAG 2 defines it.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let [r, g, b, _] = Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }
    /// How well a control is seen on `page`: by its fill or by its edge, which has
    /// to stand out from both sides.
    fn seen(edge: Color32, fill: Color32, page: Color32) -> f32 {
        contrast(fill, page).max(contrast(edge, fill).min(contrast(edge, page)))
    }
    #[test]
    fn edges_are_seen_at_every_opacity() {
        let mut glass = Glass::new(&Context::default());
        glass.live = true;
        // Liquid glass of macOS shows a black desktop as this grey.
        let dark = if glass.bare() { 0 } else { 105 };
        for under in (dark..=255).step_by(5).map(Color32::from_gray) {
            for opacity in 45..=95 {
                glass.opacity = opacity;
                let side = under.blend(glass.white(glass.thin()));
                let page = side.blend(glass.white(glass.thick()));
                let told = format!("{opacity} % on {under:?}, side {side:?}, page {page:?}");
                let button = seen(EDGE, PAPER, page);
                assert!(button >= 1.75, "button {button} at {told}");
                let field = contrast(FIELD, PAPER);
                assert!(field >= 3., "field {field} at {told}");
                let list = seen(FIELD, PAPER, side);
                assert!(list >= 1.75, "language list {list} at {told}");
                let open = side.blend(glass.white(OPEN));
                let pill = seen(open.blend(rim()), open, side);
                assert!(pill >= 1.4, "open page {pill} at {told}");
            }
        }
    }
}
