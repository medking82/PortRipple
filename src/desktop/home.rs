//! What this computer shares and what it uses, on one page.
use super::*;
use crate::pair::{self, Link};
use std::{collections::BTreeSet, time::Instant};

/// Saved pairings and mounted folders. Reading them on every frame would be
/// too slow, so they are kept for a few seconds.
#[derive(Default)]
pub(super) struct Home {
    links: Vec<Link>,
    folders: Vec<String>,
    mounted: BTreeSet<String>,
    read: Option<Instant>,
}
impl Home {
    pub fn reload(&mut self) {
        self.read = None;
    }
    fn update(&mut self, ctx: &Context, dir: &Path) {
        const KEEP: Duration = Duration::from_secs(4);
        ctx.request_repaint_after(KEEP);
        if self.read.is_some_and(|t| t.elapsed() < KEEP) {
            return;
        }
        self.read = Some(Instant::now());
        // A test must not show the pairings of the person who runs it.
        if !cfg!(any(test, feature = "visual-tests")) {
            self.links = pair::links();
        }
        self.folders = fs::read_to_string(dir.join("storage-hosts"))
            .unwrap_or_default()
            .lines()
            .filter(|s| s.len() <= 48 && crate::alias(s).is_ok())
            .filter(|s| self.links.iter().all(|l| l.alias != *s))
            .map(str::to_owned)
            .collect();
        let folders = self
            .links
            .iter()
            .filter(|l| l.kind == pair::Kind::Folder)
            .map(|l| &l.alias)
            .chain(&self.folders);
        self.mounted = folders
            .filter(|host| crate::mount::active(dir, host))
            .cloned()
            .collect();
    }
    #[cfg(feature = "visual-tests")]
    pub fn demo_link(&self) -> Option<Link> {
        self.links.get(2).cloned()
    }
    #[cfg(feature = "visual-tests")]
    pub fn demo(&mut self) {
        let link = |share: &str, computer: &str, kind, port| Link {
            alias: format!("{share}-{computer}"),
            share: share.into(),
            computer: computer.into(),
            kind,
            port,
        };
        self.links = vec![
            link("yubikey", "Studio", pair::Kind::Key, 18631),
            link("photos", "Studio", pair::Kind::Folder, 18632),
            link("fly-mouse", "alpine", pair::Kind::Input, 0),
            link("scanner", "alpine", pair::Kind::Usb, 13240),
        ];
        self.folders.clear();
        self.mounted = ["photos-Studio".to_owned()].into();
        self.read = Some(Instant::now());
    }
}
#[derive(Clone)]
enum Act {
    None,
    /// It connects.
    Wait,
    Open(Link),
    Browse(String),
    Stop(usize),
}
struct Use {
    kind: Kind,
    title: String,
    place: String,
    detail: String,
    online: bool,
    /// The device is away and connects again by itself.
    waiting: bool,
    act: Act,
    /// The alias of a saved connection, which the user can remove.
    saved: Option<String>,
}
/// A connection that the user wants to remove.
#[derive(Clone)]
pub(super) struct Leaving {
    pub alias: String,
    pub title: String,
    pub detail: String,
}
/// The kind of a share in the user's words, with what tells two apart.
pub(super) fn describe(row: &Row, l: usize) -> String {
    match row.spec.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["ipp", port, ..] => format!("{}    {port}", lang::PRINTER[l]),
        ["usbip", _, bus, ..] => format!("{}    {bus}", lang::USB_DEVICE[l]),
        ["input", v, p, ..] => format!("{}    {v}:{p}", lang::INPUT[l]),
        ["fido", v, p] => format!("{}    {v}:{p}", lang::SECURITY_KEY[l]),
        _ => row.detail.clone(),
    }
}
/// One line, cut with an ellipsis.
pub(super) fn line(p: &Painter, x: f32, y: f32, text: &str, size: f32, width: f32, c: Color32) {
    let family = if size > 14. {
        FontFamily::Name("display".into())
    } else {
        FontFamily::Proportional
    };
    let font = FontId::new(size, family);
    let mut job = text::LayoutJob::simple(text.to_owned(), font, c, width.max(20.));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    p.galley(pos2(x, y - galley.size().y / 2.), galley, c);
}
/// Height of a row on the home page.
const ROW: f32 = 52.;
pub(super) const GREEN: Color32 = Color32::from_rgb(8, 116, 68);
pub(super) const AMBER: Color32 = Color32::from_rgb(155, 77, 5);

impl Console {
    fn uses(&mut self, ctx: &Context) -> Vec<Use> {
        self.home.update(ctx, &self.dir);
        let l = self.lang.0;
        let mut uses = vec![];
        let tunnel = |alias: &str| self.tunnels.iter().position(|t| t.host == alias);
        for link in &self.home.links {
            let (kind, name) = match link.kind {
                pair::Kind::Printer => (Kind::Printer, lang::PRINTER[l]),
                pair::Kind::Usb => (Kind::Usb, lang::USB_DEVICE[l]),
                pair::Kind::Key => (Kind::Key, lang::SECURITY_KEY[l]),
                pair::Kind::Folder => (Kind::Drive, lang::FILES[l]),
                pair::Kind::Input => (Kind::Mouse, lang::INPUT[l]),
            };
            let running = tunnel(&link.alias);
            let key = self.live.remote.iter().any(|k| k.0 == link.alias && k.2);
            let waiting = running.is_some_and(|i| self.tunnels[i].reconnecting());
            let online =
                running.is_some() && !waiting || key || self.home.mounted.contains(&link.alias);
            let address = match link.kind {
                pair::Kind::Printer if online => format!("    ipp://127.0.0.1:{}", link.port),
                pair::Kind::Usb if online => format!("    127.0.0.1:{}", link.port),
                _ => String::new(),
            };
            uses.push(Use {
                kind,
                title: link.share.clone(),
                place: link.computer.clone(),
                detail: format!("{}    {name}{address}", link.computer),
                online,
                waiting,
                act: match running {
                    _ if self.sharing.opening(&link.alias) => Act::Wait,
                    _ if self.sharing.closing(&link.alias) => Act::None,
                    Some(i) => Act::Stop(i),
                    None if key => Act::None,
                    None => Act::Open(link.clone()),
                },
                // A system service holds a key that is not a tunnel of ours.
                saved: (running.is_some() || !key).then(|| link.alias.clone()),
            });
        }
        let linked = |host: &str| self.home.links.iter().any(|link| link.alias == host);
        for (host, id, online) in &self.live.remote {
            if !linked(host) {
                let yubikey = id.starts_with("1050:");
                let name = lang::SECURITY_KEY[l];
                uses.push(Use {
                    kind: Kind::Key,
                    title: if yubikey { "YubiKey" } else { name }.into(),
                    place: host.clone(),
                    detail: format!("{host}    {name}    {id}"),
                    online: *online,
                    waiting: false,
                    act: Act::None,
                    saved: None,
                });
            }
        }
        for (i, t) in self.tunnels.iter().enumerate() {
            if !linked(&t.host) {
                let key = t.endpoint.starts_with("FIDO2");
                uses.push(Use {
                    kind: if key { Kind::Key } else { Kind::Usb },
                    title: t.label.clone(),
                    place: t.endpoint.clone(),
                    detail: t.endpoint.clone(),
                    online: true,
                    waiting: false,
                    act: Act::Stop(i),
                    saved: None,
                });
            }
        }
        for host in &self.home.folders {
            uses.push(Use {
                kind: Kind::Drive,
                title: host.clone(),
                place: lang::FILES[l].into(),
                detail: lang::FILES[l].into(),
                online: self.home.mounted.contains(host),
                waiting: false,
                act: Act::Browse(host.clone()),
                saved: Some(host.clone()),
            });
        }
        // Stable, so the rows of one kind keep their order.
        uses.sort_by_key(|u| !u.online);
        uses
    }
    pub(super) fn open_link(&mut self, link: &Link) {
        if link.kind == pair::Kind::Folder {
            self.browse(&link.alias);
            return;
        }
        if matches!(link.kind, pair::Kind::Usb | pair::Kind::Input) {
            self.navigate(Page::Client);
            self.use_here(link);
            return;
        }
        match Tunnel::start(&link.alias, &link.port.to_string(), link.kind, self.lang) {
            Ok(t) => {
                self.tunnels.push(t);
                self.navigate(Page::Client);
            }
            Err(e) => self.error = e.to_string(),
        }
    }
    fn browse(&mut self, host: &str) {
        self.navigate(Page::Client);
        self.adding_link = true;
        self.files = files::Files::default();
        self.files.active = true;
        let ctx = self.ctx.clone();
        self.files.open(&ctx, host);
    }
    /// The rows of everything this computer can use from others.
    pub(super) fn use_rows(&mut self, ui: &mut Ui, area: Rect, wide: bool) -> usize {
        let l = self.lang.0;
        let uses = self.uses(ui.ctx());
        let mut act = Act::None;
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ScrollArea::vertical()
                .id_salt(("uses", wide))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (i, u) in uses.iter().enumerate() {
                        let (rect, response) = ui.allocate_exact_size(
                            vec2(ui.available_width(), if wide { 54. } else { ROW }),
                            Sense::hover(),
                        );
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let p = ui.painter().clone();
                        let (cy, end) = (rect.center().y, rect.right() - 4.);
                        let x = rect.left() + 48.;
                        if i > 0 {
                            rule(&p, x, end, rect.top());
                        }
                        glyph(&p, pos2(rect.left() + 20., cy), u.kind);
                        let label = match &u.act {
                            Act::None | Act::Wait => "",
                            Act::Stop(_) => lang::STOP[l],
                            Act::Open(link) => match link.kind {
                                pair::Kind::Usb | pair::Kind::Input => lang::USE_HERE[l],
                                pair::Kind::Folder => lang::FILES_OPEN[l],
                                _ => lang::START[l],
                            },
                            _ => lang::FILES_OPEN[l],
                        };
                        let b = if wide { 96. } else { 78. };
                        let bin_at = r(end - BIN, cy - BIN / 2., BIN, BIN);
                        let right = match u.saved {
                            Some(_) => bin_at.left() - 8.,
                            None => end,
                        };
                        let room = right - x - if label.is_empty() { 0. } else { b + 10. };
                        let detail = if wide { &u.detail } else { &u.place };
                        line(&p, x, cy - 10., &u.title, 16., room, INK);
                        let (color, state) = if u.online {
                            (GREEN, lang::CONNECTED[l])
                        } else if u.waiting || matches!(u.act, Act::Wait) {
                            (AMBER, lang::CONNECTING[l])
                        } else {
                            (MUTED, lang::OFFLINE[l])
                        };
                        if wide || label.is_empty() || u.online || u.waiting {
                            p.circle_filled(pos2(x + 4., cy + 11.), 4., color);
                            let text = if wide || !u.online {
                                format!("{state}    {detail}")
                            } else {
                                detail.clone()
                            };
                            line(&p, x + 15., cy + 11., &text, 14., room - 15., color);
                        } else {
                            line(&p, x, cy + 11., detail, 14., room, MUTED);
                        }
                        response.on_hover_text(format!("{}\n{}", u.title, u.detail));
                        let at = r(right - b, cy - 15., b, 30.);
                        ui.push_id((i, wide), |ui| {
                            if let Some(alias) = &u.saved
                                && bin(ui, bin_at, lang::FORGET[l])
                                && self.leave_job.is_none()
                            {
                                self.leaving = Some(Leaving {
                                    alias: alias.clone(),
                                    title: u.title.clone(),
                                    detail: u.detail.clone(),
                                });
                            }
                            if !label.is_empty() && button(ui, at, label, false) {
                                act = u.act.clone();
                            }
                        });
                    }
                });
        });
        match act {
            Act::None | Act::Wait => {}
            Act::Open(link) => {
                self.error.clear();
                self.open_link(&link);
            }
            Act::Browse(host) => self.browse(&host),
            Act::Stop(i) => {
                self.close(i);
            }
        }
        uses.len()
    }
    pub(super) fn home(&mut self, ui: &mut Ui, a: Rect) {
        let l = self.lang.0;
        let p = ui.painter().clone();
        // Side by side, or one above the other in a small window.
        let columns = a.width() >= 560.;
        let (left, right) = if columns {
            // The left side has two buttons and needs more room.
            let w = ((a.width() - 30.) * 0.55).round();
            (r(a.left(), a.top(), w, a.height()), {
                r(a.left() + w + 30., a.top(), a.width() - w - 30., a.height())
            })
        } else {
            let h = (a.height() - 22.) / 2.;
            (r(a.left(), a.top(), a.width(), h), {
                r(a.left(), a.top() + h + 22., a.width(), h)
            })
        };
        let rows = |a: Rect| Rect::from_min_max(a.min + vec2(0., 22.), a.max - vec2(0., 40.));
        let theirs = self.use_rows(ui, rows(right), false);
        // The buttons follow the lists, so a large window has no gap in between.
        let list = theirs.max(self.shared.len()).max(2) as f32 * ROW;
        let end = if columns {
            a.bottom().min(a.top() + 22. + list + 48.)
        } else {
            a.bottom()
        };
        let edge = Stroke::new(1., rgb(0xc3d2e4));
        if columns {
            let x = left.right() + 15.;
            p.line_segment([pos2(x, a.top()), pos2(x, end)], edge);
        } else {
            let y = a.center().y;
            p.line_segment([pos2(a.left(), y), pos2(a.right(), y)], edge);
        }
        let mut go = None;
        for (area, title, action, pairing) in [
            (left, lang::MINE[l], lang::PLUS[l], lang::PAIR_OUT[l]),
            (right, lang::THEIRS[l], "", lang::PAIR_IN[l]),
        ] {
            line(
                &p,
                area.left(),
                area.top() + 8.,
                title,
                16.,
                area.width(),
                INK,
            );
            let y = area.bottom().min(end) - 32.;
            let mut x = area.left();
            if !action.is_empty() {
                if button(ui, r(x, y, 104., 32.), action, true) {
                    go = Some(Page::Local);
                }
                x += 112.;
            }
            let w = (area.right() - x).min(188.);
            if button(ui, r(x, y, w, 32.), pairing, action.is_empty()) {
                self.pairing = if action.is_empty() {
                    pairing::Pairing::joining()
                } else {
                    pairing::Pairing::default()
                };
                go = Some(Page::Guide);
            }
        }
        if theirs == 0 {
            let at = rows(right).min + vec2(0., 8.);
            paragraph(&p, at, lang::NO_THEIRS[l], right.width(), 3, MUTED);
        }
        if self.shared.is_empty() {
            let at = rows(left).min + vec2(0., 8.);
            paragraph(&p, at, lang::NONE[l], left.width(), 3, MUTED);
        }
        ui.scope_builder(UiBuilder::new().max_rect(rows(left)), |ui| {
            ScrollArea::vertical()
                .id_salt("mine")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (i, row) in self.shared.iter().enumerate() {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let response = hit(ui, rect, ("mine", i), &row.title);
                        let p = ui.painter().clone();
                        if response.hovered() {
                            p.rect_filled(rect, 14, Color32::from_white_alpha(150));
                        }
                        let (cy, end) = (rect.center().y, rect.right() - 4.);
                        let x = rect.left() + 48.;
                        if i > 0 {
                            rule(&p, x, end, rect.top());
                        }
                        glyph(&p, pos2(rect.left() + 20., cy), row.kind);
                        let button_at = r(end - BIN, cy - BIN / 2., BIN, BIN);
                        let room = button_at.left() - 10. - x;
                        line(&p, x, cy - 10., &row.title, 16., room, INK);
                        use crate::storage::Volume;
                        let peers = self.live.clients.get(&row.title);
                        let mut full = None;
                        let (state, color) = match row.volume {
                            _ if row.damaged() => (lang::DAMAGED[l].into(), AMBER),
                            Some(Volume::Paused) => (lang::PAUSED[l].into(), MUTED),
                            Some(Volume::Verify) => (lang::VERIFY_DISK[l].into(), AMBER),
                            Some(Volume::Offline) => (lang::MISSING[l].into(), AMBER),
                            _ => match peers {
                                Some(set) => {
                                    // The green dot says that they are connected.
                                    let names = set.iter().cloned().collect::<Vec<_>>().join(", ");
                                    full = Some(format!("{}    {names}", lang::CONNECTED[l]));
                                    (names, GREEN)
                                }
                                None => (lang::IDLE[l].into(), MUTED),
                            },
                        };
                        p.circle_filled(pos2(x + 4., cy + 11.), 4., color);
                        line(&p, x + 15., cy + 11., &state, 14., room - 15., color);
                        let state = full.unwrap_or(state);
                        let tip = format!("{}\n{}\n{state}", row.title, describe(row, l));
                        if response.on_hover_text(tip).clicked() {
                            go = Some(Page::Shared);
                        }
                        ui.push_id(("remove", i), |ui| {
                            if bin(ui, button_at, lang::REMOVE[l]) {
                                self.removing = Some(row.clone());
                            }
                        });
                    }
                });
        });
        if let Some(page) = go {
            self.navigate(page);
        }
    }
}
fn rule(p: &Painter, from: f32, to: f32, y: f32) {
    p.line_segment([pos2(from, y), pos2(to, y)], Stroke::new(1., rgb(0xdce6ef)));
}
