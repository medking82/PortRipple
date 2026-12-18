//! Software-generated optical layers. Only the small perimeter mesh changes
//! with window geometry. The two texture maps are immutable for the session.
use super::paint::{PAPER, r};
use eframe::egui::{epaint::Vertex, *};
use std::f32::consts::FRAC_PI_2;

type Color = [f32; 3];
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0., 1.);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn glow(d: f32) -> f32 {
    1. / (1. + d * d)
}
fn sky(x: f32, y: f32) -> Color {
    let pearl = [243., 253., 255.];
    let mut c = mix([38., 147., 245.], [121., 76., 221.], x + 0.18 * y);
    c = mix(
        c,
        [68., 232., 238.],
        glow((x - 0.08) * 4.) * glow((y - 0.33) * 4.),
    );
    c = mix(
        c,
        [247., 179., 207.],
        glow((x - 0.76) * 4.) * glow((y - 0.76) * 3.),
    );
    // Overlapping curved sheets. Pair a thin bright meniscus with a broader
    // shaded underside, so the same contour is visible through the refracted rim.
    for (d, ink) in [
        (
            y - 0.18 - 0.22 * (x * 5.5 + 0.35).sin() + 0.18 * x,
            [62., 205., 250.],
        ),
        (
            y - 0.49 + 0.23 * (x * 5.4 - 1.3).sin() - 0.08 * x,
            [32., 88., 225.],
        ),
        (y - 0.72 + 0.22 * (x * 6.1 - 0.72).sin(), [85., 71., 218.]),
        (y - 0.92 - 0.18 * (x * 6.8 - 0.12).sin(), [12., 147., 238.]),
    ] {
        c = mix(c, ink, 0.9 * glow((d - 0.065) * 12.));
        c = mix(c, [88., 243., 255.], 0.62 * glow((d + 0.037) * 18.));
        c = mix(c, pearl, 0.85 * glow(d * 160.) + 0.35 * glow(d * 36.));
        c = mix(c, pearl, 0.4 * glow((d - 0.018) * 235.));
    }
    c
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
pub struct Glass {
    pub live: bool,
    pub liquid: bool,
    pub opacity: u8,
    sky: TextureHandle,
    frost: TextureHandle,
}
impl Glass {
    pub fn new(ctx: &Context) -> Self {
        let (w, h) = (960, 660);
        let raw: Vec<_> = (0..w * h)
            .map(|n| sky((n % w) as f32 / w as f32, (n / w) as f32 / h as f32))
            .collect();
        Self::from_pixels(ctx, raw)
    }
    pub(super) fn from_pixels(ctx: &Context, raw: Vec<Color>) -> Self {
        let (w, h) = (960, 660);
        let texture = |name: &str, data: &[Color]| {
            let pixels = data
                .iter()
                .map(|c| Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8))
                .collect();
            ctx.load_texture(
                name,
                ColorImage::new([w, h], pixels),
                TextureOptions::LINEAR,
            )
        };
        let sharp = texture("silk", &raw);
        let mut soft = raw;
        for radius in [15, 17, 18] {
            soft = blur(&blur(&soft, w, h, radius), h, w, radius);
        }
        Self {
            live: false,
            liquid: true,
            opacity: 70,
            sky: sharp,
            frost: texture("diffuse", &soft),
        }
    }
    pub fn background(&self, p: &Painter, area: Rect) {
        if self.live {
            p.rect_filled(area, 0, Color32::from_rgba_unmultiplied(190, 216, 246, 56));
            return;
        }
        p.image(
            if self.liquid {
                self.sky.id()
            } else {
                self.frost.id()
            },
            area,
            r(0., 0., 1., 1.),
            PAPER,
        );
    }
    pub fn pane(&self, p: &Painter, bounds: Rect, rect: Rect, radius: u8, tint: u8) {
        let pill = radius == 21;
        let tint = (i16::from(tint) + (i16::from(self.opacity) - 70) * 2).clamp(103, 250) as u8;
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1., Color32::from_rgba_unmultiplied(28, 58, 99, 122)),
            StrokeKind::Outside,
        );
        if !self.liquid {
            p.rect(
                rect,
                radius,
                Color32::from_white_alpha(tint.saturating_add(14)),
                Stroke::new(1., Color32::from_white_alpha(214)),
                StrokeKind::Inside,
            );
            return;
        }
        let rim = if pill { 6. } else { 12. };
        let pointer = p.ctx().pointer_hover_pos();
        let mut normals = Vec::with_capacity(132);
        let rad = radius as f32;
        let inner = rect.shrink(rad);
        for (corner, origin) in [
            inner.right_bottom(),
            inner.left_bottom(),
            inner.left_top(),
            inner.right_top(),
        ]
        .iter()
        .enumerate()
        {
            for j in 0..=16 {
                let a = FRAC_PI_2 * (corner as f32 + j as f32 / 16.);
                normals.push((*origin, vec2(a.cos(), a.sin())));
            }
            let next = [
                inner.left_bottom(),
                inner.left_top(),
                inner.right_top(),
                inner.right_bottom(),
            ][corner];
            let normal = normals.last().unwrap().1;
            for j in 1..=16 {
                normals.push((origin.lerp(next, j as f32 / 17.), normal));
            }
        }
        for i in (1..=8).rev() {
            p.rect_filled(
                rect.translate(vec2(0., 3.)).expand(i as f32 * 1.65),
                radius + i,
                Color32::from_rgba_unmultiplied(10, 39, 90, 4),
            );
        }
        let n = normals.len() as u32;
        // The edge samples farther inside the image than the flat center.
        // A second pass restores high-frequency reflections at grazing angles.
        if self.live {
            p.rect_filled(rect, radius, Color32::from_white_alpha(tint));
        }
        for sharp in [false, true] {
            if self.live {
                break;
            }
            let mut mesh = Mesh::with_texture(if sharp {
                self.sky.id()
            } else {
                self.frost.id()
            });
            for (ring, (t, bend, reflection)) in [
                (0., 2.7, 125),
                (0.1, 1.75, 85),
                (0.24, 0.86, 39),
                (0.54, 0.22, 9),
                (1., 0., 0),
            ]
            .into_iter()
            .enumerate()
            {
                for (j, (center, normal)) in normals.iter().enumerate() {
                    let pos = *center + *normal * (rad - t * rim);
                    let lens = pointer.map_or(0., |m| glow(m.distance(pos) / 65.));
                    let uv = (pos - bounds.min - *normal * (bend * rim * (1. + lens * 0.36)))
                        / bounds.size();
                    let alpha = if sharp { reflection } else { 255 };
                    mesh.vertices.push(Vertex {
                        pos,
                        uv: pos2(uv.x, uv.y),
                        color: Color32::from_white_alpha(alpha),
                    });
                    if ring > 0 {
                        let a = ring as u32 * n + j as u32;
                        let b = ring as u32 * n + (j as u32 + 1) % n;
                        mesh.indices.extend([a - n, b - n, b, a - n, b, a]);
                    }
                }
            }
            if !sharp {
                let center = mesh.vertices.len() as u32;
                let uv = (rect.center() - bounds.min) / bounds.size();
                mesh.vertices.push(Vertex {
                    pos: rect.center(),
                    uv: pos2(uv.x, uv.y),
                    color: PAPER,
                });
                for j in 0..n {
                    mesh.indices
                        .extend([center, 4 * n + j, 4 * n + (j + 1) % n]);
                }
            }
            p.add(mesh);
            if !sharp {
                p.rect_filled(rect, radius, Color32::from_white_alpha(tint));
            }
        }

        let mut shine = Mesh::default();
        for (j, (center, normal)) in normals.iter().enumerate() {
            let spot = pointer.map_or(0., |m| glow(m.distance(*center + *normal * rad) / 84.));
            let light = ((normal.dot(vec2(-0.55, -0.84))).abs() + spot).min(1.);
            for (offset, alpha) in [
                (0., 0.),
                (1., 0.52 + light * 0.48),
                (3.2, 0.11 + spot * 0.4),
                (rim, 0.),
            ] {
                shine.colored_vertex(
                    *center + *normal * (rad - offset),
                    Color32::from_white_alpha((alpha * 255.) as u8),
                );
            }
            let k = j as u32 * 4;
            let next = (k + 4) % (n * 4);
            for i in 0..3 {
                shine.indices.extend([
                    k + i,
                    next + i,
                    next + i + 1,
                    k + i,
                    next + i + 1,
                    k + i + 1,
                ]);
            }
        }
        p.add(shine);
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(0.85, Color32::from_white_alpha(171)),
            StrokeKind::Inside,
        );
    }
}
#[test]
fn blur_preserves_flat_fields() {
    let src = vec![[12., 100., 240.]; 63];
    let filtered = blur(&blur(&src, 9, 7, 2), 7, 9, 2);
    assert_eq!(filtered, src);
}
