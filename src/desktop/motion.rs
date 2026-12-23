//! Springs for the controls. A spring starts from where it is and how fast it
//! moves, so a new target in the middle of a movement never makes it jump.
//! Actions happen on the click and never wait for a movement.
use eframe::egui::{emath::TSTransform, *};

/// How long a movement takes, and how much of it swings back. A damping of 1
/// does not swing.
#[derive(Clone, Copy)]
pub struct Feel(f32, f32);
/// Follows the finger.
pub const TIGHT: Feel = Feel(0.12, 1.);
/// Comes back after a press.
pub const BOUNCE: Feel = Feel(0.34, 0.45);
/// Moves from one place to another.
pub const SLIDE: Feel = Feel(0.32, 0.72);
/// Colours, which must not overshoot.
pub const FADE: Feel = Feel(0.16, 1.);

#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub at: f32,
    pub speed: f32,
    /// The last frame that moved it.
    frame: u64,
}
impl Spring {
    /// Small steps give the same movement at 30 and at 240 frames a second.
    fn step(&mut self, target: f32, feel: Feel, time: f32) {
        let w = std::f32::consts::TAU / feel.0;
        let steps = (time * 960.).ceil().max(1.);
        let dt = time / steps;
        for _ in 0..steps as usize {
            let pull = w * w * (target - self.at) - 2. * feel.1 * w * self.speed;
            self.speed += pull * dt;
            self.at += self.speed * dt;
        }
    }
    fn rests(&self, target: f32) -> bool {
        (self.at - target).abs() < 0.002 && self.speed.abs() < 0.02
    }
}
fn off() -> Id {
    Id::unique("motion-off")
}
/// Whether the user asked the system for less movement.
fn still(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(off())).unwrap_or(false)
}
/// Moves the value of `id` towards `target`. A length of 1 is a whole
/// movement, whatever it means on the screen. New values start at `from`.
fn follow(ctx: &Context, id: Id, from: f32, target: f32, feel: Feel, kick: f32) -> f32 {
    if still(ctx) {
        return target;
    }
    let now = ctx.cumulative_frame_nr();
    let mut s = ctx.data(|d| d.get_temp(id)).unwrap_or(Spring {
        at: from,
        speed: 0.,
        frame: now,
    });
    if s.frame != now {
        // What changed on a hidden page is not a movement to show.
        if now > s.frame + 1 && kick == 0. {
            (s.at, s.speed) = (target, 0.);
        }
        s.step(target, feel, ctx.input(|i| i.stable_dt).min(0.04));
        s.frame = now;
    }
    s.speed += kick;
    if s.rests(target) {
        (s.at, s.speed) = (target, 0.);
    } else {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id, s));
    s.at
}
pub fn to(ctx: &Context, id: Id, target: f32, feel: Feel) -> f32 {
    follow(ctx, id, target, target, feel, 0.)
}
/// Puts the value under the pointer. Its speed stays, for the moment when the
/// user lets go.
pub fn hold(ctx: &Context, id: Id, at: f32) -> f32 {
    let frame = ctx.cumulative_frame_nr();
    let time = ctx.input(|i| i.stable_dt).clamp(0.004, 0.04);
    let old: Option<Spring> = ctx.data(|d| d.get_temp(id));
    let speed = old.map_or(0., |s| ((at - s.at) / time).clamp(-12., 12.));
    ctx.data_mut(|d| d.insert_temp(id, Spring { at, speed, frame }));
    at
}
/// From 0 to 1 every time something appears again.
pub fn appear(ctx: &Context, id: Id) -> f32 {
    let now = ctx.cumulative_frame_nr();
    let seen: Option<Spring> = ctx.data(|d| d.get_temp(id));
    if seen.is_some_and(|s| now > s.frame + 1) {
        ctx.data_mut(|d| d.remove::<Spring>(id));
    }
    let at = follow(ctx, id, 0., 1., SLIDE, 0.);
    // Also at rest, so the next frame knows that it is still visible.
    ctx.data_mut(|d| {
        if let Some(mut s) = d.get_temp::<Spring>(id) {
            s.frame = now;
            d.insert_temp(id, s);
        }
    });
    at
}
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0., 1.))
}
/// How much the pointer is over it, from 0 to 1.
pub fn lit(resp: &Response) -> f32 {
    let on = resp.hovered() || resp.has_focus();
    to(
        &resp.ctx,
        resp.id.with("lit"),
        f32::from(u8::from(on)),
        FADE,
    )
}
/// Draws a control that gives way under the finger, leans towards it, and
/// springs back.
pub fn elastic<R>(ui: &mut Ui, resp: &Response, add: impl FnOnce(&mut Ui) -> R) -> R {
    let ctx = ui.ctx().clone();
    let held = resp.is_pointer_button_down_on();
    let feel = if held { TIGHT } else { BOUNCE };
    // A fast tap ends before the control went down, so push it once.
    let kick = if resp.clicked() { 9. } else { 0. };
    let depth = f32::from(u8::from(held));
    let depth = follow(&ctx, resp.id.with("press"), 0., depth, feel, kick);
    let (rect, centre) = (resp.rect, resp.rect.center());
    let reach = |half: f32, d: f32| (d / half.max(1.)).clamp(-1., 1.);
    let lean = match resp.interact_pointer_pos() {
        Some(at) if held => {
            let d = at - centre;
            vec2(
                reach(rect.width() / 2., d.x),
                reach(rect.height() / 2., d.y),
            )
        }
        _ => Vec2::ZERO,
    };
    let x = to(&ctx, resp.id.with("x"), lean.x, feel);
    let y = to(&ctx, resp.id.with("y"), lean.y, feel);
    // Large surfaces move by as many points as small ones.
    let scale = 1. - depth * (6. / rect.width().max(1.)).min(0.07);
    let layer = ui.layer_id();
    let next = |ctx: &Context| ctx.graphics_mut(|g| g.entry(layer).next_idx());
    let start = next(&ctx);
    let result = add(ui);
    let end = next(&ctx);
    if depth != 0. || x != 0. || y != 0. {
        let shift = centre.to_vec2() * (1. - scale) + vec2(x, y) * 1.6;
        let change = TSTransform::new(shift, scale);
        ctx.graphics_mut(|g| g.entry(layer).transform_range(start, end, change));
    }
    result
}
/// Lets a window over the page grow into its place.
pub fn unfold(ctx: &Context, layer: LayerId, rect: Rect) {
    let scale = 0.94 + 0.06 * appear(ctx, Id::unique("unfold").with(layer.id));
    let shift = rect.center().to_vec2() * (1. - scale);
    ctx.set_transform_layer(layer, TSTransform::new(shift, scale));
}
/// Asks the system once whether the user wants less movement.
pub fn respect(ctx: &Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        if reduced() {
            ctx.data_mut(|d| d.insert_temp(off(), true));
        }
    });
}
#[cfg(target_os = "linux")]
fn reduced() -> bool {
    let mut command = std::process::Command::new("gsettings");
    command.args(["get", "org.gnome.desktop.interface", "enable-animations"]);
    let out = command.output();
    out.is_ok_and(|o| o.stdout.trim_ascii() == b"false")
}
#[cfg(windows)]
fn reduced() -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, data: *mut i32, flags: u32) -> i32;
    }
    let mut on = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL.
    let known = unsafe { SystemParametersInfoW(0x1042, 0, &mut on, 0) } != 0;
    known && on == 0
}
#[cfg(target_os = "macos")]
fn reduced() -> bool {
    let mut command = std::process::Command::new("/usr/bin/defaults");
    command.args(["read", "com.apple.universalaccess", "reduceMotion"]);
    let out = command.output();
    out.is_ok_and(|o| o.stdout.trim_ascii() == b"1")
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(feel: Feel, fps: f32, seconds: f32) -> (f32, f32) {
        let mut s = Spring {
            at: 0.,
            speed: 0.,
            frame: 0,
        };
        let mut most = 0f32;
        for _ in 0..(seconds * fps) as usize {
            s.step(1., feel, 1. / fps);
            most = most.max(s.at);
        }
        (s.at, most)
    }
    #[test]
    fn springs_end_at_the_target_at_any_frame_rate() {
        for feel in [TIGHT, BOUNCE, SLIDE, FADE] {
            for fps in [25., 60., 144.] {
                let (end, most) = run(feel, fps, 1.5);
                assert!((end - 1.).abs() < 0.01, "{end} at {fps}");
                assert!(most < 1.3, "{most} at {fps}");
            }
        }
        // Only a release swings visibly past its end.
        assert!(run(BOUNCE, 60., 1.).1 > 1.1);
        assert!(run(FADE, 60., 1.).1 < 1.001);
    }
    #[test]
    fn a_new_target_keeps_place_and_speed() {
        let mut s = Spring {
            at: 0.,
            speed: 0.,
            frame: 0,
        };
        s.step(1., SLIDE, 0.1);
        let before = s;
        s.step(0., SLIDE, 0.001);
        assert!((s.at - before.at).abs() < 0.02);
        assert!(s.speed > 0. && s.speed < before.speed);
    }
}
