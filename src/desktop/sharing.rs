//! USB devices and keyboards for several computers: share with one click, use
//! here, and choose who may take over.
use super::*;
use crate::{
    attach, input,
    messages::Reason,
    pair::{self, Link},
};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Sharing {
    /// The device that the user wants to share.
    offer: Option<Row>,
    job: Option<Receiver<io::Result<String>>>,
    /// An input share that waits for the consent of the user.
    ask: Option<Link>,
    pub(super) allowed: BTreeSet<String>,
    opening: Vec<(Link, Receiver<io::Result<Tunnel>>)>,
    /// Connections that still give their device back. They hold the local port.
    closing: Vec<(String, Receiver<()>)>,
    /// The input share for which the user chooses a computer.
    giving: Option<String>,
}
impl Sharing {
    pub fn offer(&mut self, row: Row) {
        self.offer = Some(row);
    }
    pub fn give(&mut self, share: &str) {
        self.giving = Some(share.to_owned());
    }
    pub fn opening(&self, alias: &str) -> bool {
        self.opening.iter().any(|o| o.0.alias == alias)
    }
    pub fn closing(&self, alias: &str) -> bool {
        self.closing.iter().any(|c| c.0 == alias)
    }
    /// A connection begins or ends, or a share is made.
    pub fn busy(&self) -> bool {
        self.job.is_some() || !self.opening.is_empty() || !self.closing.is_empty()
    }
    /// Nothing that the user allowed for this pairing stays, and a connection
    /// that opens now ends at once.
    pub fn forget(&mut self, alias: &str) {
        self.allowed.remove(alias);
        self.opening.retain(|o| o.0.alias != alias);
        self.ask.take_if(|link| link.alias == alias);
    }
    #[cfg(feature = "visual-tests")]
    pub fn demo(&mut self, row: Option<Row>, link: Option<Link>) {
        (self.offer, self.ask) = (row, link);
    }
}
/// A share that can move from one computer to another.
pub(super) fn movable(row: &Row) -> bool {
    matches!(row.spec.first().map(|s| &s[..]), Some("usbip" | "input"))
}
pub(super) fn switches(row: &Row) -> bool {
    row.spec.last().is_some_and(|w| w == shares::SWITCHING)
}
/// Whether usbipd has the device now. It loses it when the device is unplugged.
pub(super) fn ready(row: &Row) -> bool {
    #[cfg(target_os = "linux")]
    if let [kind, port, bus, ..] = &row.spec[..]
        && kind == "usbip"
        && port == "3240"
    {
        return crate::usbhost::ready(bus);
    }
    let _ = row;
    true
}
pub(super) fn dialog<T>(
    ctx: &Context,
    id: &str,
    size: Vec2,
    add: impl FnOnce(&mut Ui, Rect) -> T,
) -> (T, bool) {
    let frame = Frame::new()
        .fill(PAPER)
        .stroke(Stroke::new(1., EDGE))
        .corner_radius(20)
        .inner_margin(20);
    let modal = Modal::new(Id::unique(id)).frame(frame).show(ctx, |ui| {
        let (a, _) = ui.allocate_exact_size(size, Sense::hover());
        add(ui, a)
    });
    motion::unfold(ctx, modal.response.layer_id, modal.response.rect);
    let close = modal.should_close();
    (modal.inner, close)
}
impl Console {
    /// Detaching asks the operating system and can take a moment.
    pub(super) fn close(&mut self, i: usize) {
        let tunnel = self.tunnels.remove(i);
        let (tx, rx) = mpsc::channel();
        self.sharing.closing.push((tunnel.host.clone(), rx));
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            drop(tunnel);
            let _ = tx.send(());
            ctx.request_repaint();
        });
    }
    /// Uses a USB device or a keyboard and mouse of another computer here.
    pub(super) fn use_here(&mut self, link: &Link) {
        if self.sharing.opening(&link.alias) || self.sharing.closing(&link.alias) {
            return;
        }
        // The other computer types and clicks here from then on.
        if link.kind == pair::Kind::Input && !self.sharing.allowed.contains(&link.alias) {
            self.sharing.ask = Some(link.clone());
            return;
        }
        self.error.clear();
        self.connect(link, attach::open);
    }
    fn connect(&mut self, link: &Link, open: fn(&Link, Lang) -> io::Result<Tunnel>) {
        let (tx, rx) = mpsc::channel();
        self.sharing.opening.push((link.clone(), rx));
        self.ended.remove(&link.alias);
        let (link, lang, ctx) = (link.clone(), self.lang, self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(open(&link, lang));
            ctx.request_repaint();
        });
    }
    /// Opens the links again that the last window had when it closed for an
    /// update. `links` are the pairings of this computer.
    pub(super) fn restore(
        &mut self,
        links: &[Link],
        reopen: fn(&Link, Lang) -> io::Result<Tunnel>,
    ) {
        let before = update::links(&self.dir);
        let open = |link: &&Link| before.contains(&update::entry(&link.alias, link.kind));
        for link in links.iter().filter(open) {
            // The person has allowed a keyboard and mouse in that window.
            self.sharing.allowed.insert(link.alias.clone());
            self.connect(link, reopen);
        }
    }
    #[cfg(target_os = "linux")]
    fn share_device(&mut self, row: &Row, as_input: bool) {
        self.error.clear();
        let (tx, rx) = mpsc::channel();
        self.sharing.job = Some(rx);
        let (dir, ctx, row) = (self.dir.clone(), self.ctx.clone(), row.clone());
        std::thread::spawn(move || {
            let _ = tx.send(crate::usbhost::share_row(&dir, &row, as_input));
            ctx.request_repaint();
        });
    }
    #[cfg(not(target_os = "linux"))]
    fn share_device(&mut self, _: &Row, _: bool) {}
    /// Gives the device to usbipd again after it was plugged in.
    pub(super) fn resume(&mut self, row: &Row) {
        #[cfg(target_os = "linux")]
        if let [_, _, bus, pin, ..] = &row.spec[..]
            && self.leave_job.is_none()
        {
            let (bus, pin) = (bus.clone(), pin.clone());
            self.background(move || crate::usbhost::resume(&bus, &pin));
        }
        let _ = row;
    }
    /// Returns the device to this computer when its last share is gone.
    pub(super) fn give_back(&mut self, row: &Row) {
        #[cfg(target_os = "linux")]
        if let [kind, port, bus, ..] = &row.spec[..]
            && kind == "usbip"
            && port == "3240"
        {
            let (dir, bus) = (self.dir.clone(), bus.clone());
            self.background(move || crate::usbhost::release(&dir, &bus));
        }
        let _ = row;
    }
    #[cfg(target_os = "linux")]
    fn background(&mut self, job: impl FnOnce() -> io::Result<()> + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.leave_job = Some(rx);
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job());
            ctx.request_repaint();
        });
    }
    pub(super) fn set_switching(&mut self, share: &str, on: bool) {
        self.error.clear();
        let result = shares::set_switching(&self.dir, share, on);
        self.refresh();
        if let Err(e) = result {
            self.error = lang::error(&e, self.lang);
        }
    }
    /// Results of the work in the background, and the open question.
    pub(super) fn sharing(&mut self, ctx: &Context) {
        if let Some(result) = self.sharing.job.as_ref().and_then(|j| j.try_recv().ok()) {
            self.sharing.job = None;
            self.refresh();
            match result {
                // The next thing to do is to let the other computer in.
                Ok(name) => {
                    self.pairing = pairing::Pairing::default();
                    self.pairing.share = Some(name);
                    self.navigate(Page::Guide);
                }
                Err(e) => self.error = lang::error(&e, self.lang),
            }
        }
        let over = |rx: &Receiver<()>| rx.try_recv() != Err(mpsc::TryRecvError::Empty);
        self.sharing.closing.retain(|c| !over(&c.1));
        let mut done = vec![];
        self.sharing
            .opening
            .retain(|(link, rx)| match rx.try_recv() {
                Ok(result) => {
                    done.push((link.clone(), result));
                    false
                }
                Err(mpsc::TryRecvError::Disconnected) => false,
                Err(mpsc::TryRecvError::Empty) => true,
            });
        for (link, result) in done {
            match result {
                Ok(tunnel) => self.tunnels.push(tunnel),
                Err(e) => {
                    self.error = format!("{}: {}", link.share, lang::error(&e, self.lang));
                    self.ended.insert(link.alias, Reason::of(&e));
                }
            }
        }
        self.confirm_offer(ctx);
        self.confirm_input(ctx);
        self.choose_user(ctx);
    }
    fn confirm_offer(&mut self, ctx: &Context) {
        let Some(row) = self.sharing.offer.clone() else {
            return;
        };
        let l = self.lang.0;
        let mut ways = vec![(false, lang::USB_DEVICE[l], lang::USB_PICK[l])];
        if matches!(row.kind, Kind::Mouse | Kind::Keyboard) {
            ways.insert(0, (true, lang::INPUT[l], lang::INPUT_NOTE[l]));
        }
        let size = vec2(420., 76. + 100. * ways.len() as f32);
        let (answer, close) = dialog(ctx, "offer", size, |ui, a| {
            let p = ui.painter().clone();
            home::line(&p, a.left(), a.top() + 12., &row.title, 17., a.width(), INK);
            let mut answer = None;
            for (i, (input, title, note)) in ways.iter().enumerate() {
                let at = r(a.left(), a.top() + 34. + 100. * i as f32, a.width(), 90.);
                if card(ui, at, title, note, i == 0) {
                    answer = Some(Some(*input));
                }
            }
            let cancel = r(a.right() - 114., a.bottom() - 32., 114., 32.);
            if button(ui, cancel, lang::CANCEL_REMOVE[l], false) {
                answer = Some(None);
            }
            answer
        });
        if close || answer.is_some() {
            self.sharing.offer = None;
        }
        if let Some(Some(input)) = answer {
            self.share_device(&row, input);
        }
    }
    fn confirm_input(&mut self, ctx: &Context) {
        let Some(link) = self.sharing.ask.clone() else {
            return;
        };
        let l = self.lang.0;
        let (answer, close) = dialog(ctx, "input", vec2(380., 140.), |ui, a| {
            let p = ui.painter().clone();
            let title = format!("{}: {}", lang::INPUT[l], link.computer);
            home::line(&p, a.left(), a.top() + 12., &title, 17., a.width(), INK);
            let note = lang::INPUT_ASK[l].replace("{}", &link.computer);
            paragraph(&p, a.min + vec2(0., 34.), &note, a.width(), 5, INK);
            let y = a.bottom() - 32.;
            let cancel = r(a.right() - 238., y, 114., 32.);
            let go = r(a.right() - 114., y, 114., 32.);
            if button(ui, cancel, lang::CANCEL_REMOVE[l], false) {
                Some(false)
            } else {
                button(ui, go, lang::START[l], true).then_some(true)
            }
        });
        if close || answer.is_some() {
            self.sharing.ask = None;
        }
        if answer == Some(true) {
            self.sharing.allowed.insert(link.alias.clone());
            self.use_here(&link);
        }
    }
    fn choose_user(&mut self, ctx: &Context) {
        let Some(share) = self.sharing.giving.clone() else {
            return;
        };
        let l = self.lang.0;
        let choice = input::Choice::new(&self.dir, &share);
        let (now, live) = choice.read();
        let mut users = vec![(None, lang::THIS_ONE[l].to_owned())];
        users.extend(live.into_iter().map(|(pid, peer)| (Some(pid), peer)));
        let size = vec2(320., 76. + 40. * users.len() as f32);
        let (answer, close) = dialog(ctx, "give", size, |ui, a| {
            let p = ui.painter().clone();
            home::line(
                &p,
                a.left(),
                a.top() + 12.,
                lang::GIVE[l],
                17.,
                a.width(),
                INK,
            );
            let mut answer = None;
            for (i, (user, name)) in users.iter().enumerate() {
                let at = r(a.left(), a.top() + 34. + 40. * i as f32, a.width(), 34.);
                ui.push_id(i, |ui| {
                    if button(ui, at, name, *user == now) {
                        answer = Some(Some(*user));
                    }
                });
            }
            let cancel = r(a.right() - 114., a.bottom() - 30., 114., 30.);
            if button(ui, cancel, lang::CANCEL_REMOVE[l], false) {
                answer = Some(None);
            }
            answer
        });
        if close || answer.is_some() {
            self.sharing.giving = None;
        }
        if let Some(Some(user)) = answer
            && let Err(e) = choice.write(user)
        {
            self.error = lang::error(&e, self.lang);
        }
    }
}
