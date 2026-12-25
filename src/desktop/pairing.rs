//! Pairing in two directions: let another computer use a share, or use one.
use super::*;
use crate::pair::{self, Link};
enum Done {
    Code(String),
    Joined(Link),
}
#[derive(Default)]
pub(super) struct Pairing {
    pub join: bool,
    pub share: Option<String>,
    code: String,
    typed: String,
    /// The computer that used the code.
    peer: Option<String>,
    job: Option<Receiver<io::Result<Done>>>,
}
impl Pairing {
    pub fn joining() -> Self {
        Self {
            join: true,
            ..Self::default()
        }
    }
    fn run(&mut self, ctx: &Context, job: impl FnOnce() -> io::Result<Done> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        self.job = Some(rx);
        let running = update::Running::start();
        std::thread::spawn(move || {
            let result = job();
            drop(running);
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    #[cfg(feature = "visual-tests")]
    pub fn demo(&mut self, join: bool) {
        let code = "me@192.168.1.20/K7QF-29XM-4TRA";
        self.join = join;
        self.share = Some("office".into());
        *if join {
            &mut self.typed
        } else {
            &mut self.code
        } = code.into();
    }
}
#[cfg(test)]
impl Pairing {
    /// As if the other computer had accepted the code.
    pub fn joined(link: Link) -> Self {
        let (tx, rx) = mpsc::channel();
        tx.send(Ok(Done::Joined(link))).unwrap();
        Self {
            job: Some(rx),
            ..Self::joining()
        }
    }
}
impl Console {
    pub(super) fn pairing(&mut self, ui: &mut Ui, a: Rect) {
        let l = self.lang.0;
        if let Some(result) = self.pairing.job.as_ref().and_then(|j| j.try_recv().ok()) {
            self.pairing.job = None;
            match result {
                Ok(Done::Code(code)) => self.pairing.code = code,
                Ok(Done::Joined(link)) => {
                    self.pairing.typed.clear();
                    self.home.reload();
                    // The same name can be a different computer now.
                    self.sharing.forget(&link.alias);
                    self.ended.remove(&link.alias);
                    self.navigate(Page::Client);
                    self.open_link(&link);
                    return;
                }
                Err(e) => self.error = lang::error(&e, self.lang),
            }
        }
        let ways = [lang::PAIR_OUT[l], lang::PAIR_IN[l]];
        let w = 420f32.min(a.width());
        let now = usize::from(self.pairing.join);
        if let Some(n) = segmented(ui, r(a.left(), a.top(), w, 32.), &ways, now)
            && n != now
        {
            self.error.clear();
            self.end_code();
            self.pairing = Pairing {
                join: n == 1,
                ..Pairing::default()
            };
        }
        let body = Rect::from_min_max(a.min + vec2(0., 48.), a.max);
        if self.pairing.join {
            self.join(ui, body);
        } else {
            self.allow(ui, body);
        }
        let link = r(a.left(), a.bottom() - 32., 200., 32.);
        let guide = "https://github.com/medking82/PortRipple#pairing";
        self.copy_button(ui, link, lang::COPYGUIDE[l], guide.into());
        let x = link.right() + 14.;
        let p = ui.painter();
        let font = FontId::proportional(14.);
        let note = p.layout(lang::P_TRUST[l].into(), font, MUTED, a.right() - x);
        p.galley(pos2(x, link.center().y - note.size().y / 2.), note, MUTED);
    }
    /// Nobody can use a code that is no longer on the screen.
    fn end_code(&mut self) {
        if !self.pairing.code.is_empty()
            && let Err(e) = pair::close(&self.dir)
        {
            self.error = e.to_string();
        }
    }
    /// The number and the title. Returns the place for the controls.
    fn step(&self, ui: &Ui, a: Rect, n: usize, title: &str) -> Rect {
        let p = ui.painter();
        let c = a.min + vec2(13., 13. + n as f32 * 84.);
        if n > 0 {
            p.line_segment(
                [c - vec2(0., 66.), c - vec2(0., 18.)],
                Stroke::new(2., rgb(0xa9c4e2)),
            );
        }
        p.circle(c, 13., PAPER, Stroke::new(1.5, BLUE));
        p.text(
            c,
            Align2::CENTER_CENTER,
            n + 1,
            FontId::new(14.5, FontFamily::Name("display".into())),
            BLUE,
        );
        self.heading(ui, a.with_min_x(a.left() + 38.), c.y, title)
    }
    /// A title that gets smaller instead of leaving the page.
    fn heading(&self, ui: &Ui, a: Rect, y: f32, title: &str) -> Rect {
        let p = ui.painter();
        let lay = |size| {
            let font = FontId::new(size, FontFamily::Name("display".into()));
            p.layout_no_wrap(title.to_owned(), font, INK)
        };
        let mut text = lay(16.);
        if text.size().x > a.width() {
            text = lay((16. * a.width() / text.size().x).max(11.));
        }
        p.galley(pos2(a.left(), y - text.size().y / 2.), text, INK);
        r(a.left(), y + 17., a.width(), 32.)
    }
    /// The code, large enough to read from across a desk.
    fn code(&mut self, ui: &mut Ui, at: Rect) {
        let code = self.pairing.code.clone();
        let area = r(at.left(), at.top(), at.width(), 52.);
        let p = ui.painter().clone();
        let edge = Stroke::new(1., EDGE);
        p.rect(area, 14, rgb(0xe9f0f9), edge, StrokeKind::Inside);
        let room = area.width() - 142.;
        let lay = |size| {
            let font = FontId::new(size, FontFamily::Name("display".into()));
            p.layout_no_wrap(code.clone(), font, INK)
        };
        let mut text = lay(22.);
        if text.size().x > room {
            text = lay(22. * room / text.size().x);
        }
        let y = area.center().y - text.size().y / 2.;
        p.galley(pos2(area.left() + 16., y), text, INK);
        let b = r(area.right() - 112., area.center().y - 16., 102., 32.);
        self.copy_button(ui, b, lang::COPY_CODE[self.lang.0], code);
    }
    fn paste(&mut self, ui: &mut Ui, at: Rect, hint: &str) {
        ui.put(
            at,
            TextEdit::singleline(&mut self.pairing.typed)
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
    }
    fn allow(&mut self, ui: &mut Ui, a: Rect) {
        let l = self.lang.0;
        let shares: Vec<String> = self
            .shared
            .iter()
            .filter(|row| !row.damaged())
            .map(|row| row.title.clone())
            .collect();
        let at = self.step(ui, a, 0, lang::P_CHOOSE[l]);
        if shares.is_empty() {
            if button(ui, r(at.left(), at.top(), 160., 32.), lang::PLUS[l], true) {
                self.navigate(Page::Add);
                return;
            }
        } else {
            let old = self.pairing.share.clone();
            let mut share = old.clone().filter(|s| shares.contains(s));
            if share.is_none() {
                share = shares.first().cloned();
            }
            let place = r(at.left(), at.top(), (at.width() - 150.).min(280.), 32.);
            ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
                ui.spacing_mut().interact_size.y = 32.;
                ui.spacing_mut().button_padding = vec2(11., 6.);
                let v = &mut ui.visuals_mut().widgets;
                for w in [&mut v.inactive, &mut v.hovered, &mut v.active, &mut v.open] {
                    w.weak_bg_fill = PAPER;
                    w.bg_stroke = Stroke::new(1., FIELD);
                    w.corner_radius = 12.into();
                    w.fg_stroke = Stroke::new(1.5, INK);
                }
                let shown = share.clone().unwrap_or_default();
                ComboBox::from_id_salt("pair-share")
                    .width(place.width())
                    .selected_text(RichText::new(shown).size(15.))
                    .show_ui(ui, |ui| {
                        for name in &shares {
                            let text = RichText::new(name).size(15.);
                            ui.selectable_value(&mut share, Some(name.clone()), text);
                        }
                    });
            });
            if share != old {
                self.error.clear();
                self.end_code();
                self.pairing = Pairing {
                    share: share.clone(),
                    ..Pairing::default()
                };
            }
            let go = r(place.right() + 10., at.top(), 140., 32.);
            if self.pairing.job.is_none()
                && button(ui, go, lang::P_NEW[l], self.pairing.code.is_empty())
                && let Some(name) = share
            {
                self.error.clear();
                self.pairing.peer = None;
                self.pairing.code.clear();
                let dir = self.dir.clone();
                let ctx = ui.ctx().clone();
                self.pairing
                    .run(&ctx, move || pair::invite(&dir, &name).map(Done::Code));
            }
        }
        if !self.pairing.code.is_empty() {
            // Another process answers the other computer, so look for its note.
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            if let Some(peer) = pair::finished(&self.dir) {
                self.pairing.code.clear();
                self.pairing.peer = Some(peer);
            }
        }
        if !self.pairing.code.is_empty() {
            let at = self.step(ui, a, 1, lang::P_INVITE[l]);
            self.code(ui, at);
            let y = at.top() + 70.;
            let p = ui.painter();
            p.circle_filled(pos2(at.left() + 5., y), 4., BLUE);
            label(p, at.left() + 18., y, lang::IDLE[l], 14., MUTED);
        } else if let Some(peer) = &self.pairing.peer {
            let green = GREEN;
            let text = lang::P_ALLOWED[l].replace("{}", peer);
            let y = at.bottom() + 28.;
            let p = ui.painter();
            p.circle_filled(pos2(at.left() + 6., y), 5., green);
            label(p, at.left() + 22., y, &text, 16., green);
        }
    }
    fn join(&mut self, ui: &mut Ui, a: Rect) {
        let l = self.lang.0;
        let at = self.heading(ui, a, a.top() + 12., lang::P_PASTE[l]);
        let field = at.with_max_x((at.right() - 138.).min(at.left() + 440.));
        self.paste(ui, field, "me@192.168.1.20/XXXX-XXXX-XXXX");
        let go = r(field.right() + 10., at.top(), 128., 32.);
        if self.pairing.job.is_some() {
            fitted(ui.painter(), go, lang::CONNECTING[l], MUTED);
            return;
        }
        let enter = ui.input(|i| i.key_pressed(Key::Enter));
        let ready = !self.pairing.typed.trim().is_empty();
        if (button(ui, go, lang::START[l], ready) || enter) && ready {
            self.error.clear();
            let code = self.pairing.typed.clone();
            let ctx = ui.ctx().clone();
            self.pairing
                .run(&ctx, move || pair::join(&code).map(Done::Joined));
        }
    }
}
