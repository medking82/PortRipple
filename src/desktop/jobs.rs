//! Work on shares that the window does not wait for. A network drive that hangs
//! never answers, and a thread that waits for it cannot be ended.
use super::*;
use crate::storage::{self, Volume};

pub(super) struct Jobs {
    /// Tells the state of a folder from the text of its share.
    look: fn(&str) -> Volume,
    checks: Vec<Check>,
    changes: Vec<Change>,
}
impl Default for Jobs {
    fn default() -> Self {
        Self {
            look: storage::volume,
            checks: vec![],
            changes: vec![],
        }
    }
}
/// A thread that looks at a folder. The same text has one at most.
struct Check {
    spec: String,
    /// The shares were read again since it began, so its answer can be old.
    again: bool,
    answer: Receiver<Volume>,
}
/// A change of a share that still runs.
pub(super) struct Change {
    /// The title of the row that rests until the answer is there.
    title: String,
    /// It opens the folder first and can hang. Then it has changed nothing.
    pub opens: bool,
    /// With the row of a device, which can go back to this computer now.
    answer: Receiver<io::Result<Option<Row>>>,
}
impl Jobs {
    pub fn running(&self, title: &str) -> Option<&Change> {
        self.changes.iter().find(|c| c.title == title)
    }
    /// Work that must finish before the app ends.
    pub fn busy(&self) -> bool {
        self.changes.iter().any(|c| !c.opens)
    }
    fn check(&mut self, ctx: &Context, dir: &Path, row: &Row) {
        let spec = &row.spec[1];
        if let Some(check) = self.checks.iter_mut().find(|c| c.spec == *spec) {
            check.again = true;
            return;
        }
        let (tx, answer) = mpsc::channel();
        let (look, text, ctx) = (self.look, spec.to_owned(), ctx.clone());
        let (dir, name) = (dir.to_owned(), row.title.clone());
        std::thread::spawn(move || {
            let volume = look(text.trim_end());
            // The computer can restart before another one uses this folder.
            if volume == Volume::Online {
                let _ = storage::complete(&dir, &name);
            }
            let _ = tx.send(volume);
            ctx.request_repaint();
        });
        self.checks.push(Check {
            spec: spec.to_owned(),
            again: false,
            answer,
        });
    }
}
impl Console {
    /// Looks at the shared folders. What was known about one stays until the
    /// answer is there.
    pub(super) fn look_at_folders(&mut self, old: &[Row]) {
        for row in &mut self.shared {
            if row.volume == Some(Volume::Checking) {
                if let Some(old) = old.iter().find(|o| o.spec == row.spec) {
                    row.volume = old.volume;
                }
                self.jobs.check(&self.ctx, &self.dir, row);
            }
        }
    }
    /// Where the answer of a change goes.
    fn begin(&mut self, title: &str, opens: bool) -> mpsc::Sender<io::Result<Option<Row>>> {
        self.error.clear();
        // An older one that hangs does not matter any more.
        self.jobs.changes.retain(|c| c.title != title);
        let (tx, answer) = mpsc::channel();
        self.jobs.changes.push(Change {
            title: title.to_owned(),
            opens,
            answer,
        });
        tx
    }
    /// Changes the share of a folder in a thread of its own.
    pub(super) fn change(
        &mut self,
        title: &str,
        opens: bool,
        job: impl FnOnce(&Path) -> io::Result<()> + Send + 'static,
    ) {
        let tx = self.begin(title, opens);
        let (dir, ctx) = (self.dir.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(job(&dir).map(|()| None));
            ctx.request_repaint();
        });
    }
    /// Removes the share of a device, or shares a security key.
    pub(super) fn switch_off_or_on(&mut self, row: Row) {
        let tx = self.begin(&row.title, false);
        let (dir, lang, ctx) = (self.dir.clone(), self.lang, self.ctx.clone());
        hid_job(move || {
            let _ = tx.send(row.toggle(&dir, lang).map(|()| Some(row)));
            ctx.request_repaint();
        });
    }
    /// Pauses, resumes or removes the share of a folder.
    pub(super) fn change_folder(&mut self, row: Row, remove: bool) {
        let opens = !remove && row.volume == Some(Volume::Paused);
        self.change(&row.title.clone(), opens, move |dir| {
            storage::change_share(dir, &row.title, &row.spec[1], remove)
        });
    }
    /// Takes the answers that have arrived.
    pub(super) fn answers(&mut self) {
        for i in (0..self.jobs.checks.len()).rev() {
            let Ok(volume) = self.jobs.checks[i].answer.try_recv() else {
                continue;
            };
            let check = self.jobs.checks.remove(i);
            let mut last = None;
            for row in &mut self.shared {
                if row.spec.get(1) == Some(&check.spec) {
                    row.volume = Some(volume);
                    last = Some(&*row);
                }
            }
            if check.again
                && let Some(row) = last
            {
                self.jobs.check(&self.ctx, &self.dir, row);
            }
        }
        for i in (0..self.jobs.changes.len()).rev() {
            let Ok(result) = self.jobs.changes[i].answer.try_recv() else {
                continue;
            };
            let change = self.jobs.changes.remove(i);
            let form = self.page == Page::Add && self.files.active && change.opens;
            if form && self.files.name.trim() == change.title && result.is_ok() {
                self.files = files::Files::default();
                self.navigate(Page::Shared);
            } else {
                self.refresh();
            }
            match result {
                Ok(Some(row)) => self.give_back(&row),
                Ok(None) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    self.error = lang::EXISTS[self.lang.0].into()
                }
                Err(e) => self.error = lang::error(&e, self.lang),
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::tests::{click, click_on, frame, place, until};
    #[test]
    fn a_folder_that_hangs_does_not_hold_up_the_window() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        static HANGS: AtomicBool = AtomicBool::new(true);
        static LOOKS: AtomicUsize = AtomicUsize::new(0);
        fn look(spec: &str) -> Volume {
            LOOKS.fetch_add(1, SeqCst);
            while HANGS.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            storage::volume(spec)
        }
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.lang, app.jobs.look) = (Lang(2), look);
        storage::grant(t.path(), "archive", "ro", d.path()).unwrap();
        storage::grant(t.path(), "photos", "rw", d.path()).unwrap();
        app.live.clients = [("photos".to_owned(), ["192.168.1.24".to_owned()].into())].into();
        for page in [Page::Home, Page::Shared] {
            app.navigate(page);
            assert!(place(&mut app, "photos").is_some());
            assert!(place(&mut app, "Checking…").is_some());
        }
        // A share goes at once, whatever its folder does.
        click(&mut app, 939., 146.);
        frame(&mut app, vec![]);
        click(&mut app, 628., 404.);
        until(&mut app, |app| app.shared.len() == 1);
        assert_eq!(app.shared[0].title, "photos");
        assert!(app.shared[0].volume == Some(Volume::Checking) && app.error.is_empty());
        HANGS.store(false, SeqCst);
        until(&mut app, |app| app.jobs.checks.is_empty());
        assert_eq!(app.shared[0].volume, Some(Volume::Online));
        app.page = Page::Home;
        assert!(place(&mut app, "192.168.1.24").is_some());
        // The window read the shares three times. A thread that hangs cannot be
        // ended, so each folder had one. The one that is still shared had one
        // more after the answer.
        assert_eq!(LOOKS.load(SeqCst), 3);
    }
    #[test]
    fn an_old_answer_about_a_folder_does_not_stay() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        static HANGS: AtomicBool = AtomicBool::new(false);
        static SEEN: AtomicUsize = AtomicUsize::new(0);
        fn look(spec: &str) -> Volume {
            let volume = storage::volume(spec);
            SEEN.fetch_add(1, SeqCst);
            while HANGS.load(SeqCst) {
                std::thread::sleep(Duration::from_millis(2));
            }
            volume
        }
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.lang, app.page, app.jobs.look) = (Lang(2), Page::Shared, look);
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        app.refresh();
        until(&mut app, |app| app.shared[0].volume == Some(Volume::Online));
        HANGS.store(true, SeqCst);
        app.refresh();
        until(&mut app, |_| SEEN.load(SeqCst) == 2);
        // It goes after the look at it and before the answer.
        drop(d);
        app.refresh();
        assert!(place(&mut app, "Available").is_some());
        HANGS.store(false, SeqCst);
        until(&mut app, |app| {
            app.shared[0].volume == Some(Volume::Offline)
        });
        assert!(place(&mut app, "Offline").is_some());
    }
    #[test]
    fn a_change_of_a_folder_does_not_hold_up_the_window() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Shared, Lang(2));
        until(&mut app, |app| app.shared[0].volume == Some(Volume::Online));
        // A change waits for this.
        let lock = storage::lock(t.path(), "disk").unwrap();
        click(&mut app, 875., 146.);
        assert!(app.busy().1);
        // The row rests until the answer is there, on both pages.
        click(&mut app, 875., 146.);
        click(&mut app, 939., 146.);
        assert!(app.removing.is_none() && place(&mut app, "Pause").is_some());
        app.page = Page::Home;
        frame(&mut app, vec![]);
        click(&mut app, 600., 116.);
        assert!(app.removing.is_none());
        app.page = Page::Shared;
        drop(lock);
        until(&mut app, |app| !app.busy().1);
        assert_eq!(app.shared[0].volume, Some(Volume::Paused));
        assert!(place(&mut app, "Resume").is_some() && app.error.is_empty());
    }
    #[test]
    fn a_share_goes_while_its_folder_hangs() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        let file = t.path().join("share-disk.conf");
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let spec = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("paused {spec}")).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Shared, Lang(2));
        assert!(place(&mut app, "Paused").is_some());
        // The user wants to resume it, and the thread never comes back.
        let (_thread, answer) = mpsc::channel();
        app.jobs.changes.push(Change {
            title: "disk".into(),
            opens: true,
            answer,
        });
        assert!(place(&mut app, "Checking…").is_some() && !app.busy().1);
        click(&mut app, 875., 146.);
        assert_eq!(app.jobs.changes.len(), 1);
        click(&mut app, 939., 146.);
        frame(&mut app, vec![]);
        click(&mut app, 628., 404.);
        until(&mut app, |app| !app.busy().1);
        assert!(!file.exists() && app.shared.is_empty() && app.error.is_empty());
        // Another share gets the name and does not rest.
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        app.refresh();
        until(&mut app, |app| app.shared[0].volume == Some(Volume::Online));
        assert!(place(&mut app, "Available").is_some());
    }
    #[test]
    fn the_form_of_a_folder_does_not_hold_up_the_window() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let spec = || fs::read_to_string(t.path().join("share-disk.conf")).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Shared, Lang(2));
        let online = |app: &mut Console| app.shared[0].volume == Some(Volume::Online);
        until(&mut app, online);
        // The answer finds the user on another page and leaves it there.
        click_on(&mut app, "Read only");
        click_on(&mut app, "Read & write");
        let lock = storage::lock(t.path(), "disk").unwrap();
        click_on(&mut app, "Save access");
        assert!(place(&mut app, "Checking…").is_some());
        assert!(place(&mut app, "Save access").is_none());
        app.navigate(Page::Home);
        drop(lock);
        until(&mut app, |app| app.jobs.changes.is_empty());
        assert!(spec().starts_with("storage rw ") && app.page == Page::Home);
        // It closes its own form.
        app.navigate(Page::Shared);
        until(&mut app, online);
        click_on(&mut app, "Read & write");
        click_on(&mut app, "Read only");
        click_on(&mut app, "Save access");
        until(&mut app, |app| app.page == Page::Shared);
        assert!(spec().starts_with("storage ro ") && app.error.is_empty());
    }
    #[test]
    fn a_folder_that_cannot_be_shared_keeps_its_form() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang, app.files.active) = (Page::Add, Lang(2), true);
        app.files.root = d.path().display().to_string();
        for (name, error) in [("disk", lang::EXISTS[2]), ("photos", "")] {
            app.files.name = name.into();
            click_on(&mut app, "Share folder");
            until(&mut app, |app| app.jobs.changes.is_empty());
            assert_eq!(app.error, error);
        }
        assert!(app.page == Page::Shared && app.files.name.is_empty());
        assert_eq!(app.shared.len(), 2);
    }
    #[test]
    fn a_removal_does_not_close_the_form_for_the_same_name() {
        let t = tempfile::tempdir().unwrap();
        let d = tempfile::tempdir().unwrap();
        storage::grant(t.path(), "disk", "ro", d.path()).unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        app.lang = Lang(2);
        let lock = storage::lock(t.path(), "disk").unwrap();
        app.change_folder(app.shared[0].clone(), true);
        (app.page, app.files.active) = (Page::Add, true);
        app.files.name = "disk".into();
        assert!(place(&mut app, "Share folder").is_none());
        drop(lock);
        until(&mut app, |app| app.shared.is_empty());
        assert!(app.page == Page::Add && app.files.name == "disk");
        assert!(place(&mut app, "Share folder").is_some());
    }
    #[test]
    fn a_device_switch_does_not_hold_up_the_window() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("share-key-1234-5678.conf");
        fs::write(&file, "fido 1234 5678\n").unwrap();
        let mut app = Console::new(&Context::default(), t.path().into());
        (app.page, app.lang) = (Page::Local, Lang(2));
        // The device thread is busy until the clicks are over. So no list of the
        // real devices arrives, and no click can reach a real security key.
        let (free, held) = mpsc::channel::<()>();
        hid_job(move || {
            let _ = held.recv();
        });
        (app.scan, app.local) = (None, app.shared.clone());
        frame(&mut app, vec![]);
        click(&mut app, 930., 109.);
        assert!(app.busy().1 && file.exists());
        // The switch rests. A second change would end with an error.
        click(&mut app, 930., 109.);
        app.page = Page::Shared;
        frame(&mut app, vec![]);
        click(&mut app, 939., 109.);
        assert!(app.removing.is_none());
        free.send(()).unwrap();
        until(&mut app, |app| !app.busy().1);
        assert!(!file.exists() && app.shared.is_empty() && app.error.is_empty());
    }
}
