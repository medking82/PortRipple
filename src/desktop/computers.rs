//! The computers that are paired with the shares of this one.
use super::{sharing::dialog, *};
use crate::pair::{self, Peer};

#[derive(Default)]
pub(super) struct Computers {
    /// None until it was read once.
    list: Option<io::Result<Vec<Peer>>>,
    job: Option<Receiver<io::Result<Vec<Peer>>>>,
    /// The share whose computers the user looks at.
    share: Option<String>,
    leaving: Option<Peer>,
    /// The switch in the question before a share is removed.
    pub forget: bool,
    /// The share that is removed with its computers.
    pub going: Option<String>,
}
impl Computers {
    /// On Windows another program tells where the keys are. That takes a moment.
    pub fn load(&mut self, ctx: &Context, dir: &Path) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        let (dir, ctx) = (dir.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(pair::peers(&dir));
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, share: String, ctx: &Context, dir: &Path) {
        self.share = Some(share);
        self.load(ctx, dir);
    }
    /// The known computers of a share.
    pub fn of(&self, share: &str) -> impl Iterator<Item = &Peer> {
        let all = self.list.iter().flatten().flatten();
        all.filter(move |p| p.share == share)
    }
    /// A link with their number that ends at `at`. Returns its left end, and
    /// whether the user clicked on it.
    pub fn link(&self, ui: &mut Ui, at: Pos2, share: &str, l: usize) -> (f32, bool) {
        let count = match &self.list {
            None => return (at.x, false),
            Some(Ok(_)) => self.of(share).count().to_string(),
            Some(Err(_)) => "?".into(),
        };
        let text = lang::PAIRED[l].replace("{}", &count);
        let font = FontId::proportional(14.);
        let wide = ui.painter().layout_no_wrap(text.clone(), font, LINK);
        let wide = wide.size().x.ceil() + 14.;
        let at = r(at.x - wide, at.y - 12., wide, 24.);
        (at.left(), link(ui, at, ("paired", share), &text))
    }
}
impl Console {
    /// The list of the computers of one share, and what the user decided about
    /// them.
    pub(super) fn computers(&mut self, ctx: &Context) {
        if let Some(list) = self.computers.job.as_ref().and_then(|j| j.try_recv().ok()) {
            self.computers.job = None;
            self.computers.list = Some(list);
        }
        // The share goes first. If that fails, its computers stay as well.
        if let Some(share) = self.computers.going.take() {
            let file = shares::path(&self.dir, &share);
            if file.is_ok_and(|file| matches!(file.try_exists(), Ok(false))) {
                self.unpair(&share, |_| true);
            } else if self.busy().1 {
                self.computers.going = Some(share);
            }
        }
        let Some(share) = self.computers.share.clone() else {
            return;
        };
        match self.computers.leaving.clone() {
            Some(peer) => self.confirm_unpairing(ctx, &share, &peer),
            None => self.list_computers(ctx, &share),
        }
    }
    fn unpair(&mut self, share: &str, gone: impl Fn(&Peer) -> bool) {
        if let Err(e) = pair::unpair(&self.dir, share, gone) {
            self.error = lang::error(&e, self.lang);
            // The list would hide the message.
            self.computers.share = None;
        }
        self.computers.load(&self.ctx, &self.dir);
    }
    fn confirm_unpairing(&mut self, ctx: &Context, share: &str, peer: &Peer) {
        let l = self.lang.0;
        let live = self.live.clients.contains_key(share);
        let answer = question(
            ctx,
            [lang::UNPAIR[l], lang::CANCEL_REMOVE[l]],
            &peer.computer,
            &format!("{}    {share}", peer.end()),
            &lang::UNPAIR_NOTE[l].replace("{}", &peer.computer),
            live.then_some(lang::UNPAIR_LIVE[l]),
            None,
        );
        if answer.is_some() {
            self.computers.leaving = None;
        }
        if answer == Some(true) {
            self.error.clear();
            self.unpair(share, |p| p == peer);
        }
    }
    fn list_computers(&mut self, ctx: &Context, share: &str) {
        const WIDE: f32 = 380.;
        const ROW: f32 = 40.;
        let l = self.lang.0;
        let peers: Vec<_> = self.computers.of(share).cloned().collect();
        let words = match &self.computers.list {
            Some(Err(e)) => lang::error(e, self.lang),
            _ if peers.is_empty() => lang::NO_PAIRED[l].into(),
            _ => String::new(),
        };
        let words = ctx.fonts_mut(|f| f.layout(words, FontId::proportional(14.), INK, WIDE));
        let high = words.size().y.max(ROW * peers.len().min(6) as f32);
        let mut leaving = None;
        let (done, close) = dialog(ctx, "computers", vec2(WIDE, high + 88.), |ui, a| {
            let p = ui.painter().clone();
            let title = format!("{}: {share}", lang::PAIRED_LIST[l]);
            home::line(&p, a.left(), a.top() + 12., &title, 17., a.width(), INK);
            p.galley(a.min + vec2(0., 36.), words, INK);
            let list = r(a.left(), a.top() + 36., a.width(), high);
            ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        for (i, peer) in peers.iter().enumerate() {
                            let size = vec2(ui.available_width(), ROW);
                            let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                            if !ui.is_rect_visible(row) {
                                continue;
                            }
                            let (x, y) = (row.left(), row.center().y);
                            let b = r(row.right() - BIN - 4., y - BIN / 2., BIN, BIN);
                            let p = ui.painter().clone();
                            let end = p.text(
                                pos2(b.left() - 12., y),
                                Align2::RIGHT_CENTER,
                                peer.end(),
                                FontId::proportional(14.),
                                MUTED,
                            );
                            let room = end.left() - x - 12.;
                            home::line(&p, x, y, &peer.computer, 15., room, INK);
                            ui.push_id(i, |ui| {
                                if bin(ui, b, lang::UNPAIR[l]) {
                                    leaving = Some(peer.clone());
                                }
                            });
                        }
                    });
            });
            let b = r(a.right() - 114., a.bottom() - 32., 114., 32.);
            button(ui, b, lang::CLOSE[l], false)
        });
        self.computers.leaving = leaving;
        if done || close {
            self.computers.share = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::tests::{click, click_on, frame, place, until};
    /// The line that a pairing adds to the keys. A test keeps them in the profile.
    fn line(dir: &Path, share: &str, name: &str, end: &str) -> String {
        let dir = dir.display();
        format!(
            "command=\"portripple serve '{dir}' {share}\" ssh-ed25519 AAAA{end} PortRipple:{share}:{name}\n"
        )
    }
    #[track_caller]
    fn wait(app: &mut Console, text: &str) {
        until(app, |app| place(app, text).is_some());
    }
    /// A panel moves into its place first.
    fn settle(app: &mut Console) {
        for _ in 0..60 {
            frame(app, vec![]);
        }
    }
    /// No text may cover another one or leave the window, and one that is cut
    /// uses its room. Returns the texts.
    fn check(app: &mut Console, size: Vec2, draw: impl Fn(&mut Console, &mut Ui)) -> Vec<String> {
        fn read(shape: &Shape, clip: Rect, all: &mut Vec<(String, Rect)>) {
            match shape {
                Shape::Text(t) => {
                    let short = t.galley.size().x < 0.85 * t.galley.job.wrap.max_width;
                    assert!(!(t.galley.elided && short), "{:?}", t.galley.text());
                    let at = t.visual_bounding_rect().intersect(clip);
                    all.push((t.galley.text().into(), at));
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|s| read(s, clip, all)),
                _ => {}
            }
        }
        let window = Rect::from_min_size(Pos2::ZERO, size);
        let mut all = vec![];
        // A panel is empty until it knows its size.
        for _ in 0..2 {
            let input = RawInput {
                screen_rect: Some(window),
                ..Default::default()
            };
            let mut output = app.ctx.clone().run_ui(input, |ui| draw(app, ui));
            output.textures_delta.clear();
            all.clear();
            for s in &output.shapes {
                read(&s.shape, s.clip_rect, &mut all);
            }
        }
        all.retain(|(text, at)| !text.is_empty() && at.is_positive());
        for (i, (one, a)) in all.iter().enumerate() {
            let language = NAMES[app.lang.0];
            assert!(
                window.contains_rect(*a),
                "{one:?} leaves the window in {language}"
            );
            for (other, b) in &all[..i] {
                let both = a.intersect(*b);
                assert!(
                    both.width() < 1. || both.height() < 1.,
                    "{one:?} lies over {other:?} in {language}"
                );
            }
        }
        all.into_iter().map(|(text, _)| text).collect()
    }
    const LONG: &str = "a-very-long-name-of-a-share-that-somebody-has-01";
    #[test]
    fn every_row_has_room_for_the_link_to_its_computers() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        crate::storage::grant(t.path(), "archive", "rw", d.path()).unwrap();
        for (name, spec) in [
            ("broken", "ipp 86"),
            ("key", "fido 1050 0407\n"),
            ("mouse", "input 0627 0001\n"),
            (LONG, "ipp 8631\n"),
        ] {
            fs::write(t.path().join(format!("share-{name}.conf")), spec).unwrap();
        }
        // The first share has no computer, the second one has one, and so on.
        let shares = [LONG, "archive", "broken", "key", "mouse"];
        let mut keys = String::new();
        for (n, share) in shares.iter().enumerate() {
            keys.extend((0..n).map(|i| line(t.path(), share, "laptop", &format!("{i:08}"))));
        }
        fs::write(t.path().join("authorized_keys"), keys).unwrap();
        // The row of a paused key has one more button.
        let pause = "PIN verification failed\n192.168.1.9 1766665544\n";
        fs::write(t.path().join("pin-paused"), pause).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Shared, Lang(2));
        wait(&mut app, "Paired: 4");
        assert!(place(&mut app, lang::RESUME[2]).is_some());
        for (n, share) in shares.iter().enumerate() {
            let link = format!("Paired: {n}");
            let at = place(&mut app, &link).unwrap();
            // The tooltip of the row must not lie over it. It waits for a pointer
            // that rests.
            frame(&mut app, vec![Event::PointerMoved(at)]);
            settle(&mut app);
            let texts = check(&mut app, vec2(990., 690.), |app, ui| app.render(ui));
            assert!(!texts.iter().any(|t| t.starts_with(&format!("{share}\n"))));
            click_on(&mut app, &link);
            assert_eq!(app.computers.share.as_deref(), Some(*share));
            settle(&mut app);
            click_on(&mut app, "Close");
            settle(&mut app);
        }
        for l in 0..NAMES.len() {
            app.lang = Lang(l);
            for (size, rows) in [(vec2(860., 900.), 5), (LEAST.into(), 3)] {
                let texts = check(&mut app, size, |app, ui| app.render(ui));
                for n in 0..rows {
                    let link = lang::PAIRED[l].replace("{}", &n.to_string());
                    assert!(texts.contains(&link), "{link}");
                }
            }
        }
    }
    #[test]
    fn the_panel_and_the_questions_fit_in_every_language() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join(format!("share-{LONG}.conf")), "ipp 8631\n").unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.live.clients = [(LONG.into(), ["192.168.1.24".into()].into())].into();
        let peer = |i| Peer {
            share: LONG.into(),
            computer: format!("{i}-a-computer-with-a-very-long-name-for-a-small-panel"),
            key: "WWWWWWWW".into(),
        };
        let small: Vec2 = LEAST.into();
        // A translation can need more lines than the English text.
        let long = lang::FORGET_THEM_NOTE[2].repeat(2);
        check(&mut app, small, |_, ui| {
            let option = Some((&long[..], &mut true));
            question(
                ui.ctx(),
                ["Remove"; 2],
                LONG,
                LONG,
                &long,
                Some(&long),
                option,
            );
        });
        for l in 0..NAMES.len() {
            app.lang = Lang(l);
            let panel = |app: &mut Console, list| {
                app.computers.list = Some(list);
                app.computers.share = Some(LONG.into());
                let texts = check(app, small, |app, ui| app.computers(ui.ctx()));
                assert!(texts.contains(&lang::CLOSE[l].into()));
                texts
            };
            assert!(panel(&mut app, Ok(vec![])).contains(&lang::NO_PAIRED[l].into()));
            panel(&mut app, Err(io::Error::other(pair::HIDDEN)));
            panel(&mut app, Ok((0..12).map(peer).collect()));
            app.computers.leaving = Some(peer(1));
            let texts = check(&mut app, small, |app, ui| app.computers(ui.ctx()));
            assert!(texts.contains(&lang::UNPAIR_LIVE[l].into()));
            app.computers.leaving = None;
            app.removing = Some(app.shared[0].clone());
            for (forget, note) in [
                (false, lang::KEEP_FILES[l]),
                (true, lang::FORGET_THEM_NOTE[l]),
            ] {
                app.computers.forget = forget;
                let texts = check(&mut app, small, |app, ui| app.confirm_removal(ui.ctx()));
                for text in [note, lang::REMOVE_LIVE[l], lang::FORGET_THEM[l]] {
                    assert!(texts.contains(&text.into()), "{text}");
                }
            }
        }
    }
    /// A profile with one share and one computer, and its page Shared.
    fn office(dir: &Path) -> (Console, String) {
        fs::write(dir.join("share-office.conf"), "ipp 8631\n").unwrap();
        let laptop = line(dir, "office", "laptop", "firstkey");
        fs::write(dir.join("authorized_keys"), &laptop).unwrap();
        let mut app = Console::new(&Context::default(), dir.into());
        (app.page, app.lang) = (Page::Shared, Lang(2));
        wait(&mut app, "Paired: 1");
        (app, laptop)
    }
    /// The bin of the first share, and the switch in the question.
    fn ask(app: &mut Console, forget: bool) {
        click(app, 939., 109.);
        settle(app);
        assert!(place(app, lang::KEEP_FILES[2]).is_some());
        let option = place(app, "Also forget its computers").unwrap();
        if forget {
            click(app, 662., option.y);
            settle(app);
            assert!(place(app, lang::FORGET_THEM_NOTE[2]).is_some());
        }
    }
    #[test]
    fn a_removed_share_forgets_its_computers_only_on_request() {
        for forget in [false, true] {
            let t = tempfile::tempdir().unwrap();
            let (mut app, laptop) = office(t.path());
            // An answer does not stay for the next question.
            ask(&mut app, true);
            click_on(&mut app, "Cancel");
            settle(&mut app);
            ask(&mut app, forget);
            click_on(&mut app, "Remove");
            let left = || fs::read_to_string(t.path().join("authorized_keys")).unwrap();
            let gone = |_: &mut Console| !t.path().join("share-office.conf").exists();
            until(&mut app, gone);
            if forget {
                until(&mut app, |_| left().is_empty());
            } else {
                settle(&mut app);
                assert_eq!(left(), laptop);
            }
            assert_eq!(app.error, "");
        }
    }
    #[test]
    fn a_share_that_stays_keeps_its_computers() {
        let t = tempfile::tempdir().unwrap();
        let (mut app, laptop) = office(t.path());
        ask(&mut app, true);
        // Somebody else changed it, so it is not removed.
        let share = t.path().join("share-office.conf");
        fs::write(&share, "ipp 8632\n").unwrap();
        click_on(&mut app, "Remove");
        until(&mut app, |app| app.error == lang::CHANGED[2]);
        shares::remove(t.path(), "office").unwrap();
        settle(&mut app);
        let left = fs::read_to_string(t.path().join("authorized_keys")).unwrap();
        assert_eq!(left, laptop);
    }
    #[cfg(unix)]
    #[test]
    fn a_list_that_cannot_be_read_does_not_look_empty() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let t = tempfile::tempdir().unwrap();
        let (mut app, _) = office(t.path());
        let keys = t.path().join("authorized_keys");
        // Root can open every file.
        if keys.metadata().unwrap().uid() == 0 {
            return;
        }
        fs::set_permissions(&keys, fs::Permissions::from_mode(0o000)).unwrap();
        click_on(&mut app, "Paired: 1");
        wait(&mut app, "Paired: ?");
        let help = lang::error(&io::Error::other(pair::HIDDEN), app.lang);
        assert!(help.starts_with(lang::LIST_CLOSED[2]) && place(&mut app, &help).is_some());
        click_on(&mut app, "Close");
        settle(&mut app);
        // Nothing to offer in the question before a share is removed.
        click(&mut app, 939., 109.);
        settle(&mut app);
        assert!(place(&mut app, lang::KEEP_FILES[2]).is_some());
        assert!(place(&mut app, "Also forget its computers").is_none());
    }
    #[test]
    fn a_computer_loses_its_pairing_after_a_question() {
        let t = tempfile::tempdir().unwrap();
        let keys = t.path().join("authorized_keys");
        fs::write(t.path().join("share-office.conf"), "ipp 8631\n").unwrap();
        fs::write(t.path().join("share-scanner.conf"), "usbip 3240 9-9 pin\n").unwrap();
        let laptop = line(t.path(), "office", "laptop", "firstkey");
        let phone = line(t.path(), "office", "phone", "otherkey");
        fs::write(&keys, format!("{laptop}{phone}")).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Shared, Lang(2));
        wait(&mut app, "Paired: 2");
        assert!(place(&mut app, "Paired: 0").is_some());
        click_on(&mut app, "Paired: 2");
        settle(&mut app);
        assert!(place(&mut app, "Paired computers: office").is_some());
        for text in ["laptop", "phone", "…otherkey"] {
            assert!(place(&mut app, text).is_some(), "{text}");
        }
        for answer in ["Cancel", "Remove"] {
            assert_eq!(
                fs::read_to_string(&keys).unwrap(),
                format!("{laptop}{phone}")
            );
            let row = place(&mut app, "…firstkey").unwrap();
            click(&mut app, 670., row.y);
            settle(&mut app);
            assert!(place(&mut app, "Remove: laptop").is_some());
            assert!(place(&mut app, "…firstkey    office").is_some());
            let note = "laptop needs a new code to use this share again.";
            assert!(place(&mut app, note).is_some());
            click_on(&mut app, answer);
            settle(&mut app);
            // The panel is there again.
            assert!(place(&mut app, "…otherkey").is_some());
        }
        assert_eq!(fs::read_to_string(&keys).unwrap(), phone);
        wait(&mut app, "Paired: 1");
        assert!(place(&mut app, "laptop").is_none() && app.error.is_empty());
        click_on(&mut app, "Close");
        assert!(place(&mut app, "Paired computers: office").is_none());
    }
}
