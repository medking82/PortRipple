//! What this computer shares and what it uses, on one page.
use super::*;
use crate::{
    messages::Reason,
    model::State,
    mount::status::{self, Mounted},
    pair::{self, Link},
};
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

/// Saved pairings and mounted folders. Reading them on every frame would be
/// too slow, so they are kept for a few seconds.
#[derive(Default)]
pub(super) struct Home {
    pub links: Vec<Link>,
    folders: Vec<String>,
    mounted: BTreeMap<String, Mounted>,
    /// Folders whose older worker this window replaces or has tried to replace.
    /// Their rows show this as long as no worker says anything.
    renewals: BTreeMap<String, Arc<Mutex<Mounted>>>,
    /// The folder with files that another computer refused, and their names.
    #[cfg(target_os = "macos")]
    unsent: Option<(PathBuf, Vec<String>)>,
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
            .filter_map(|host| Some((host.clone(), status::of(dir, host)?)))
            .collect();
        #[cfg(target_os = "macos")]
        {
            self.unsent = crate::mount::refused(dir);
        }
        for (host, mounted) in &self.mounted {
            if mounted.old && !self.renewals.contains_key(host) {
                self.renewals.insert(host.clone(), renew(dir, host));
            }
        }
        for (host, renewal) in &self.renewals {
            let mut renewal = renewal.lock().unwrap();
            match self.mounted.get(host) {
                Some(mounted) if !mounted.old => *renewal = Mounted::default(),
                // A program used the folder. The row says what to do.
                Some(_) if renewal.state.is_none() => {}
                _ => {
                    self.mounted.insert(host.clone(), renewal.clone());
                }
            }
        }
    }
    #[cfg(feature = "visual-tests")]
    pub fn demo_link(&self) -> Option<Link> {
        self.links.get(3).cloned()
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
            link("office", "Studio", pair::Kind::Printer, 18633),
            link("yubikey", "Studio", pair::Kind::Key, 18631),
            link("photos", "Studio", pair::Kind::Folder, 18632),
            link("fly-mouse", "alpine", pair::Kind::Input, 0),
            link("scanner", "alpine", pair::Kind::Usb, 13240),
        ];
        self.folders.clear();
        let mounted = Mounted {
            state: Some(State::Up),
            ..Default::default()
        };
        self.mounted = [("photos-Studio".to_owned(), mounted)].into();
        self.read = Some(Instant::now());
    }
}
/// One connection in each state.
#[cfg(all(unix, feature = "visual-tests"))]
pub(super) fn demo_states() -> (Vec<Tunnel>, BTreeMap<String, Reason>) {
    let since = Instant::now() - Duration::from_secs(83);
    let far = Reason::default();
    let list = [
        ("office-Studio", pair::Kind::Printer, State::Up),
        ("yubikey-Studio", pair::Kind::Key, State::Lost(since, far)),
        (
            "fly-mouse-alpine",
            pair::Kind::Input,
            State::Away(Some(Reason::said(crate::take::NOT_ALLOWED))),
        ),
    ];
    let tunnels = list.map(|(host, kind, state)| {
        let last = Reason::said("");
        crate::model::fake(host, kind, Some(state), last).0
    });
    let paused = Reason::said(shares::PAUSED);
    (
        tunnels.into(),
        [("scanner-alpine".to_owned(), paused)].into(),
    )
}
/// Replaces the worker of a mounted folder in the background.
fn renew(dir: &Path, host: &str) -> Arc<Mutex<Mounted>> {
    let renewal = Arc::new(Mutex::new(Mounted::default()));
    // A test must not touch the folders of the person who runs it.
    if cfg!(any(test, feature = "visual-tests")) {
        return renewal;
    }
    renewal.lock().unwrap().state = Some(State::Opening);
    let (dir, host, result) = (dir.to_owned(), host.to_owned(), renewal.clone());
    let running = update::Running::start();
    std::thread::spawn(move || {
        let failed = crate::mount::renew(&host).err();
        let gone = status::of(&dir, &host).is_none();
        *result.lock().unwrap() = Mounted {
            ended: failed.filter(|_| gone).map(|e| Reason::of(&e)),
            ..Default::default()
        };
        drop(running);
    });
    renewal
}
#[derive(Clone)]
enum Act {
    Open(Link),
    Browse(String),
    /// Tries again at once, or asks for a keyboard and mouse.
    Again(usize),
    Stop(usize),
}
struct Use {
    kind: Kind,
    title: String,
    place: String,
    detail: String,
    /// None when it is not connected.
    state: Option<State>,
    /// When it last tried to come back.
    tried: Option<Instant>,
    /// Why the last connection ended, or why the first one takes so long.
    ended: Option<Reason>,
    /// What else the person has to know.
    notes: Vec<String>,
    /// The buttons from left to right.
    acts: Vec<Act>,
    /// The alias of a saved connection, which the user can remove.
    saved: Option<String>,
}
impl Use {
    /// What stands beside the dot, and its colour. A row that nobody connected
    /// has none.
    fn status(&self, l: usize) -> Option<(Color32, String)> {
        let Some(state) = &self.state else {
            let ended = self.ended.as_ref();
            return ended.map(|_| (AMBER, lang::OFFLINE[l].into()));
        };
        let color = match state {
            State::Up => GREEN,
            State::Away(_) => MUTED,
            State::Opening | State::Lost(..) => AMBER,
        };
        Some((color, lang::state(state, Lang(l))))
    }
    /// Why it does not work.
    fn reason(&self) -> Option<&Reason> {
        match &self.state {
            Some(State::Lost(_, reason) | State::Away(Some(reason))) => Some(reason),
            Some(State::Opening) | None => self.ended.as_ref(),
            Some(_) => None,
        }
        .filter(|reason| !reason.said || !reason.text.is_empty())
    }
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
/// The state of a share and its colour, the same on every page. A share in use
/// names its users.
pub(super) fn state(row: &Row, live: &live::Live, l: usize) -> (Color32, String) {
    use crate::storage::Volume;
    if row.kind == Kind::Key
        && let Some(pause) = &live.paused
    {
        return (AMBER, pause.words(l));
    }
    let users = row.grant.as_ref().and_then(|name| live.clients.get(name));
    let (color, text) = match (row.volume, users) {
        _ if row.damaged() => (AMBER, lang::DAMAGED[l]),
        (Some(Volume::Checking), _) => (MUTED, lang::CHECKING[l]),
        (Some(Volume::Paused), _) => (MUTED, lang::PAUSED[l]),
        (Some(Volume::Verify), _) => (AMBER, lang::VERIFY_DISK[l]),
        (Some(Volume::Offline), _) => (AMBER, lang::MISSING[l]),
        (_, Some(users)) => {
            let users: Vec<_> = users.iter().map(String::as_str).collect();
            return (GREEN, users.join(", "));
        }
        (Some(Volume::Online), None) => (MUTED, lang::READY_DISK[l]),
        (None, None) if !sharing::ready(row) => (AMBER, lang::MISSING[l]),
        (None, None) => (MUTED, lang::IDLE[l]),
    };
    (color, text.into())
}
/// The size at which a title fits into the width. Some languages need more room.
fn smaller(p: &Painter, text: &str, size: f32, width: f32) -> f32 {
    let font = FontId::new(size, FontFamily::Name("display".into()));
    let full = p.layout_no_wrap(text.to_owned(), font, INK).size().x;
    (size * width / full.max(1.)).clamp(size * 0.8, size)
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
fn fits(p: &Painter, text: &str, width: f32) -> bool {
    let font = FontId::proportional(14.);
    let galley = p.layout_no_wrap(text.to_owned(), font, INK);
    galley.size().x <= width
}
/// Height of a row on the home page.
const ROW: f32 = 52.;
/// The row under the pointer, on the white page.
const HOVER: Color32 = Color32::from_rgb(232, 240, 252);

impl Console {
    fn uses(&mut self, ctx: &Context) -> Vec<Use> {
        self.home.update(ctx, &self.dir);
        let l = self.lang.0;
        let mut uses = vec![];
        let buttons = |i: usize| match self.tunnels[i].state() {
            State::Lost(..) => vec![Act::Again(i), Act::Stop(i)],
            State::Away(_) => vec![Act::Stop(i), Act::Again(i)],
            _ => vec![Act::Stop(i)],
        };
        for link in &self.home.links {
            let (kind, name) = match link.kind {
                pair::Kind::Printer => (Kind::Printer, lang::PRINTER[l]),
                pair::Kind::Usb => (Kind::Usb, lang::USB_DEVICE[l]),
                pair::Kind::Key => (Kind::Key, lang::SECURITY_KEY[l]),
                pair::Kind::Folder => (Kind::Drive, lang::FILES[l]),
                pair::Kind::Input => (Kind::Mouse, lang::INPUT[l]),
            };
            let running = self.tunnels.iter().position(|t| t.host == link.alias);
            let key = self.live.remote.iter().any(|k| k.0 == link.alias && k.2);
            let mounted = self.home.mounted.get(&link.alias).cloned();
            let mounted = mounted.unwrap_or_default();
            let opening = self.sharing.opening(&link.alias);
            let state = match running {
                Some(i) => Some(self.tunnels[i].state()),
                None if opening => Some(State::Opening),
                None if key => Some(State::Up),
                None => mounted.state.clone(),
            };
            let address = match link.kind {
                pair::Kind::Printer if state == Some(State::Up) => {
                    format!("    ipp://127.0.0.1:{}", link.port)
                }
                pair::Kind::Usb if state == Some(State::Up) => {
                    format!("    127.0.0.1:{}", link.port)
                }
                _ => String::new(),
            };
            uses.push(Use {
                kind,
                title: link.share.clone(),
                place: link.computer.clone(),
                detail: format!("{}    {name}{address}", link.computer),
                acts: match running {
                    _ if opening || self.sharing.closing(&link.alias) => vec![],
                    Some(i) => buttons(i),
                    None if key => vec![],
                    None => vec![Act::Open(link.clone())],
                },
                state,
                tried: running.and_then(|i| self.tunnels[i].tried()),
                notes: mounted.notes(self.lang),
                ended: match link.kind {
                    pair::Kind::Folder => mounted.ended,
                    _ => self.ended.get(&link.alias).cloned(),
                },
                // A system service holds a key that is not a tunnel of ours.
                saved: (running.is_some() || !key).then(|| link.alias.clone()),
            });
        }
        let linked = |host: &str| self.home.links.iter().any(|link| link.alias == host);
        let tunnel = |host: &str| self.tunnels.iter().any(|t| t.label == host);
        for (host, id, online) in &self.live.remote {
            if !linked(host) && !tunnel(host) {
                let yubikey = id.starts_with("1050:");
                let name = lang::SECURITY_KEY[l];
                uses.push(Use {
                    kind: Kind::Key,
                    title: if yubikey { "YubiKey" } else { name }.into(),
                    place: host.clone(),
                    detail: format!("{host}    {name}    {id}"),
                    state: online.then_some(State::Up),
                    tried: None,
                    ended: (!online).then(|| Reason::said("")),
                    notes: vec![],
                    acts: vec![],
                    saved: None,
                });
            }
        }
        for (i, t) in self.tunnels.iter().enumerate() {
            if !linked(&t.host) {
                uses.push(Use {
                    kind: match t.kind {
                        pair::Kind::Key => Kind::Key,
                        _ => Kind::Usb,
                    },
                    title: t.label.clone(),
                    place: t.endpoint.clone(),
                    detail: t.endpoint.clone(),
                    state: Some(t.state()),
                    tried: t.tried(),
                    ended: None,
                    notes: vec![],
                    acts: buttons(i),
                    saved: None,
                });
            }
        }
        for host in &self.home.folders {
            let mounted = self.home.mounted.get(host).cloned();
            let mounted = mounted.unwrap_or_default();
            uses.push(Use {
                kind: Kind::Drive,
                title: host.clone(),
                place: lang::FILES[l].into(),
                detail: lang::FILES[l].into(),
                notes: mounted.notes(self.lang),
                state: mounted.state,
                tried: None,
                ended: mounted.ended,
                acts: vec![Act::Browse(host.clone())],
                saved: Some(host.clone()),
            });
        }
        // Stable, so the rows of one kind keep their order, and a row stays in
        // its place while its connection comes back.
        uses.sort_by_key(|u| u.state.is_none());
        uses
    }
    pub(super) fn open_link(&mut self, link: &Link) {
        if link.kind == pair::Kind::Folder {
            self.browse(&link.alias);
            return;
        }
        if matches!(link.kind, pair::Kind::Usb | pair::Kind::Input) {
            self.use_here(link);
            return;
        }
        self.ended.remove(&link.alias);
        match crate::attach::start(link, self.lang) {
            Ok(t) => {
                self.tunnels.push(t);
                // The address for the settings of the printer is on that page.
                if link.kind == pair::Kind::Printer {
                    self.navigate(Page::Client);
                }
            }
            Err(e) => self.error = lang::error(&e, self.lang),
        }
    }
    /// Names the files that another computer refused, at the end of `area`.
    /// Returns the room above.
    #[cfg(target_os = "macos")]
    pub(super) fn unsent(&mut self, ui: &mut Ui, area: Rect) -> Rect {
        self.home.update(ui.ctx(), &self.dir);
        let Some((folder, names)) = &self.home.unsent else {
            return area;
        };
        let l = self.lang.0;
        let first = names[..names.len().min(3)].join(", ");
        let text = crate::printable(&match names.len() {
            1 => format!("{}: {first}", lang::UNSENT[l]),
            n @ 2..=3 => format!("{} ({n}): {first}", lang::UNSENT[l]),
            n => format!("{} ({n}): {first}…", lang::UNSENT[l]),
        });
        let (p, x, cy) = (ui.painter().clone(), area.left(), area.bottom() - 19.);
        let at = r(area.right() - 100., cy - 15., 96., 30.);
        p.circle_filled(pos2(x + 4., cy), 4., AMBER);
        line(&p, x + 15., cy, &text, 14., at.left() - x - 27., AMBER);
        ui.push_id("unsent", |ui| {
            if button(ui, at, lang::FILES_OPEN[l], false) {
                let file = folder.join(&names[0]);
                std::thread::spawn(move || crate::mount::reveal(&file));
            }
        });
        area.with_max_y(area.bottom() - 38.)
    }
    fn browse(&mut self, host: &str) {
        self.navigate(Page::Client);
        self.adding_link = true;
        self.files = files::Files::default();
        self.files.active = true;
        let ctx = self.ctx.clone();
        self.files.open(&ctx, host);
    }
    /// The rows of everything this computer can use from others. Only the wide
    /// ones have room for a reason. A narrow one shows a note in place of the
    /// other computer.
    pub(super) fn use_rows(&mut self, ui: &mut Ui, area: Rect, wide: bool) -> usize {
        let l = self.lang.0;
        let uses = self.uses(ui.ctx());
        if uses
            .iter()
            .any(|u| matches!(u.state, Some(State::Lost(..))))
        {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let (mut act, mut show) = (None, false);
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ScrollArea::vertical()
                .id_salt(("uses", wide))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    for (i, u) in uses.iter().enumerate() {
                        let high = if wide { 54. } else { ROW };
                        let width = ui.available_width();
                        let reason = u.reason().map(|reason| lang::reason(reason, self.lang));
                        let words: Vec<_> = reason.into_iter().chain(u.notes.clone()).collect();
                        // It is no fault that somebody else uses a device.
                        let tone = match u.state {
                            Some(State::Away(_)) => MUTED,
                            _ => AMBER,
                        };
                        let note = (wide && !words.is_empty()).then(|| {
                            let (all, font) = (words.join("\n"), FontId::proportional(14.));
                            let mut job = text::LayoutJob::simple(all, font, tone, width - 56.);
                            job.wrap.max_rows = 2 * words.len();
                            ui.painter().layout_job(job)
                        });
                        let more = note.as_ref().map_or(0., |note| note.size().y + 8.);
                        let (rect, mut response) =
                            ui.allocate_exact_size(vec2(width, high + more), Sense::hover());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let p = ui.painter().clone();
                        if !wide {
                            response = hit(ui, rect, ("theirs", i), &u.title);
                            show |= response.clicked();
                            if response.hovered() {
                                p.rect_filled(rect, 14, HOVER);
                            }
                        }
                        let (cy, end) = (rect.top() + high / 2., rect.right() - 4.);
                        let x = rect.left() + 48.;
                        if i > 0 {
                            rule(&p, x, end, rect.top());
                        }
                        glyph(&p, pos2(rect.left() + 20., cy), u.kind);
                        let b = if wide { 96. } else { 78. };
                        let bin_at = r(end - BIN, cy - BIN / 2., BIN, BIN);
                        let saved = u.saved.as_ref().filter(|_| wide);
                        let mut right = match saved {
                            Some(_) => bin_at.left() - 8.,
                            None => end,
                        };
                        // A narrow row has room for the last one.
                        let more = if width < 470. { 1 } else { u.acts.len() };
                        let acts = &u.acts[u.acts.len().saturating_sub(more)..];
                        // The same place belongs to another row after a click, so
                        // the second click of two must not count.
                        let id = u.saved.as_deref().unwrap_or(&u.title);
                        ui.push_id((id, wide), |ui| {
                            if let Some(alias) = saved
                                && bin(ui, bin_at, lang::FORGET[l])
                                && self.leave_job.is_none()
                            {
                                self.leaving = Some(Leaving {
                                    alias: alias.clone(),
                                    title: u.title.clone(),
                                    detail: u.detail.clone(),
                                });
                            }
                            for a in acts.iter().rev() {
                                let label = match a {
                                    Act::Stop(_) => lang::STOP[l],
                                    Act::Again(_) if u.kind == Kind::Mouse => lang::USE_HERE[l],
                                    Act::Again(_) => lang::START[l],
                                    Act::Open(link) => match link.kind {
                                        pair::Kind::Usb | pair::Kind::Input => lang::USE_HERE[l],
                                        pair::Kind::Folder => lang::FILES_OPEN[l],
                                        _ => lang::START[l],
                                    },
                                    Act::Browse(_) => lang::FILES_OPEN[l],
                                };
                                let at = r(right - b, cy - 15., b, 30.);
                                let pressed = press(ui, at, label, false);
                                if pressed.clicked()
                                    && !pressed.double_clicked()
                                    && !pressed.triple_clicked()
                                {
                                    act = Some(a.clone());
                                }
                                right -= b + 8.;
                            }
                        });
                        let room = right - x - 2.;
                        line(&p, x, cy - 10., &u.title, 16., room, INK);
                        let detail = if wide {
                            &u.detail
                        } else {
                            u.notes.first().unwrap_or(&u.place)
                        };
                        let status = u.status(l);
                        if let Some((color, state)) = &status {
                            let dot = pos2(x + 4., cy + 11.);
                            p.circle_filled(dot, 4., *color);
                            if let (Some(State::Lost(..)), Some(tried)) = (&u.state, u.tried) {
                                let id = ui.scope_id().with(("ripple", id));
                                motion::ripple(&p, id, dot, *color, tried);
                            }
                            // The green dot alone says that it is connected.
                            let text = match u.state {
                                Some(State::Up) if !wide => detail.clone(),
                                _ => format!("{state}    {detail}"),
                            };
                            // A narrow row leaves out the computer, then the time.
                            let mut words = vec![&text[..]];
                            match u.state {
                                _ if wide => {}
                                Some(State::Up) => {}
                                Some(State::Lost(..)) => {
                                    words.extend([&state[..], lang::RECONNECTING[l]])
                                }
                                _ => words.push(state),
                            }
                            let shown = words.iter().find(|t| fits(&p, t, room - 15.));
                            let shown = shown.unwrap_or(&words[0]);
                            let plain = wide || u.notes.is_empty();
                            let color = if plain { *color } else { AMBER };
                            line(&p, x + 15., cy + 11., shown, 14., room - 15., color);
                        } else {
                            line(&p, x, cy + 11., detail, 14., room, MUTED);
                        }
                        if let Some(note) = note {
                            p.galley(pos2(x, rect.top() + high), note, tone);
                        }
                        let mut tip = format!("{}\n{}", u.title, u.detail);
                        for more in status.map(|s| s.1).into_iter().chain(words) {
                            tip = format!("{tip}\n{more}");
                        }
                        response.on_hover_text(tip);
                    }
                });
        });
        match act {
            // The address, the reason and the waste bin are on that page.
            None if show => self.navigate(Page::Client),
            None => {}
            Some(Act::Open(link)) => {
                self.error.clear();
                self.open_link(&link);
            }
            Some(Act::Browse(host)) => self.browse(&host),
            Some(Act::Again(i)) => self.tunnels[i].again(),
            Some(Act::Stop(i)) => self.close(i),
        }
        uses.len()
    }
    pub(super) fn home(&mut self, ui: &mut Ui, a: Rect) {
        let l = self.lang.0;
        let p = ui.painter().clone();
        // Side by side, or one above the other in a small window.
        let columns = a.width() >= 560.;
        let (left, right) = if columns {
            let w = ((a.width() - 30.) / 2.).round();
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
        let edge = Stroke::new(1., shade(60));
        if columns {
            let x = left.right() + 15.;
            p.line_segment([pos2(x, a.top()), pos2(x, end)], edge);
        } else {
            let y = a.center().y;
            p.line_segment([pos2(a.left(), y), pos2(a.right(), y)], edge);
        }
        let mut go = None;
        let mine = self.shared.len();
        for (area, title, count, action, pairing) in [
            (left, lang::MINE[l], mine, lang::PLUS[l], lang::PAIR_OUT[l]),
            (right, lang::THEIRS[l], theirs, "", lang::PAIR_IN[l]),
        ] {
            let y = area.top() + 8.;
            let room = area.width() - 30.;
            let font = smaller(&p, title, 16., room);
            line(&p, area.left(), y, title, font, room, INK);
            // It can be more than the list shows at once.
            if count > 0 {
                let at = pos2(area.right() - 4., y);
                let font = FontId::proportional(14.);
                p.text(at, Align2::RIGHT_CENTER, count, font, MUTED);
            }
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
                            p.rect_filled(rect, 14, HOVER);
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
                        let (color, mut state) = state(row, &self.live, l);
                        p.circle_filled(pos2(x + 4., cy + 11.), 4., color);
                        line(&p, x + 15., cy + 11., &state, 14., room - 15., color);
                        // In the row, the green dot alone says so.
                        if color == GREEN {
                            state = format!("{}    {state}", lang::CONNECTED[l]);
                        }
                        let tip = format!("{}\n{}\n{state}", row.title, describe(row, l));
                        if response.on_hover_text(tip).clicked() {
                            go = Some(Page::Shared);
                        }
                        ui.push_id(("remove", i), |ui| {
                            if self.jobs.running(&row.title).is_some_and(|c| !c.opens) {
                                ui.disable();
                            }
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
    p.line_segment([pos2(from, y), pos2(to, y)], Stroke::new(1., shade(38)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::tests::{frame, place};
    #[test]
    fn links_come_back_after_an_update() {
        let link = |share: &str, computer: &str, kind| Link {
            alias: format!("{share}-{computer}"),
            share: share.into(),
            computer: computer.into(),
            kind,
            port: 18631,
        };
        let links = [
            link("mouse", "alpine", pair::Kind::Input),
            link("laser", "studio", pair::Kind::Printer),
            link("keys", "attic", pair::Kind::Input),
        ];
        let dir = tempfile::tempdir().unwrap();
        // The pairing of the second one is gone. The last one was entered by hand
        // as a printer, which allows no keyboard.
        let open = "mouse-alpine input\nscan-desk usbip\nlaser-studio ipp\nkeys-attic ipp";
        let text = format!("{}\n{open}", pair::now());
        fs::write(dir.path().join("open-links"), text).unwrap();
        // The second window is a normal start.
        for open in [true, false] {
            let mut app = Console::new(&Context::default(), dir.path().into());
            app.lang = Lang(2);
            app.home.links = links.to_vec();
            app.restore(&links, |_, _| {
                std::thread::sleep(Duration::from_millis(300));
                Err(io::Error::other("not in a test"))
            });
            let opening = links.each_ref().map(|l| app.sharing.opening(&l.alias));
            assert_eq!(opening, [open, open, false]);
            assert_eq!(place(&mut app, "Connecting…    alpine").is_some(), open);
            while app.sharing.busy() {
                frame(&mut app, vec![]);
            }
            // The person allowed it in the last window. A normal start asks.
            assert_eq!(app.sharing.allowed.contains("mouse-alpine"), open);
            if !open {
                app.use_here(&links[0]);
                frame(&mut app, vec![]);
                assert!(place(&mut app, "Keyboard and mouse: alpine").is_some());
            }
        }
    }
}

#[test]
fn a_folder_connects_while_its_worker_is_replaced() {
    let t = tempfile::tempdir().unwrap();
    fs::write(t.path().join("storage-hosts"), "films\n").unwrap();
    let _worker = crate::lease(t.path(), "mount-films").unwrap();
    let file = t.path().join("mount-films.state");
    let says = |version: &str| fs::write(&file, format!(r#"{{"version":"{version}"}}"#)).unwrap();
    let ends = || fs::remove_file(&file).unwrap();
    let ctx = Context::default();
    let mut home = Home::default();
    let look = |home: &mut Home| {
        home.reload();
        home.update(&ctx, t.path());
        home.mounted.get("films").cloned().unwrap_or_default()
    };
    let job = Arc::new(Mutex::new(Mounted {
        state: Some(State::Opening),
        ..Default::default()
    }));
    home.renewals.insert("films".into(), job.clone());
    says("0.0.1");
    let row = look(&mut home);
    assert!(row.state == Some(State::Opening) && !row.old);
    ends();
    assert!(look(&mut home).state == Some(State::Opening));
    let failure = Some(Reason::said("No"));
    *job.lock().unwrap() = Mounted {
        ended: failure.clone(),
        ..Default::default()
    };
    let row = look(&mut home);
    assert!(row.state.is_none() && row.ended == failure);
    // The user mounts it after all and ejects it later.
    says(env!("CARGO_PKG_VERSION"));
    let row = look(&mut home);
    assert!(row.state == Some(State::Up) && !row.old);
    ends();
    let row = look(&mut home);
    assert!(row.state.is_none() && row.ended.is_none());
    // There is no second try. The row says what to do.
    says("0.0.1");
    let row = look(&mut home);
    assert!(row.state == Some(State::Up) && row.old);
}
