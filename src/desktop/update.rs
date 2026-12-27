use super::{lang, paint::*};
use ed25519_compact::{PublicKey, Signature};
use eframe::egui::*;
use sha2::{Digest, Sha256};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant, SystemTime},
};
const ROOT: &str = "https://github.com/medking82/PortRipple/releases";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const SECOND: Duration = Duration::from_secs(1);
/// The window closed so that the new version can start: its profile, and the
/// links that it had open.
static RESTART: Mutex<Option<(PathBuf, Vec<String>)>> = Mutex::new(None);
/// The file that tells the new version about them. The first line is the time in
/// seconds, and each other line is an `entry`.
const LINKS: &str = "open-links";
/// One link in that file. Somebody can enter the alias of a keyboard and mouse
/// by hand as a printer, so the kind tells what the person allowed.
pub fn entry(alias: &str, kind: crate::pair::Kind) -> String {
    format!("{alias} {}", kind.name())
}
/// Transfers and pairings that run now. Their page may be closed already, so
/// the threads themselves are counted.
static RUNNING: AtomicU64 = AtomicU64::new(0);
pub struct Running(());
impl Running {
    pub fn start() -> Self {
        RUNNING.fetch_add(1, Relaxed);
        Self(())
    }
    pub fn any() -> bool {
        RUNNING.load(Relaxed) > 0
    }
}
impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Relaxed);
    }
}
#[derive(Clone)]
struct Release {
    tag: String,
    asset: &'static str,
    hash: String,
}
fn asset() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some("PortRipple-Windows-x64-Setup.exe"),
        ("macos", "aarch64") => Some("PortRipple-macOS-arm64.pkg"),
        ("linux", "x86_64") if std::env::var_os("APPIMAGE").is_some() => {
            Some("PortRipple-x86_64.AppImage")
        }
        ("linux", "x86_64") => Some("PortRipple-Ubuntu-amd64.deb"),
        _ => None,
    }
}
pub fn version(s: &str) -> Option<[u32; 3]> {
    let mut n = s.split('.');
    let mut v = [0; 3];
    for x in &mut v {
        let part = n.next()?;
        *x = part.parse().ok()?;
        if x.to_string() != part {
            return None;
        }
    }
    n.next().is_none().then_some(v)
}
fn parse(data: &[u8], key: &[u8], asset: &'static str) -> Option<Release> {
    let body = data.get(64..)?;
    PublicKey::from_slice(key)
        .ok()?
        .verify(body, &Signature::from_slice(&data[..64]).ok()?)
        .ok()?;
    let mut lines = std::str::from_utf8(body).ok()?.lines();
    let tag = lines.next()?;
    version(tag.strip_prefix('v')?)?;
    let hash = lines.find_map(|s| s.strip_suffix(&format!("  {asset}")))?;
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(Release {
        tag: tag.to_owned(),
        asset,
        hash: hash.into(),
    })
}
/// `got` follows the size of the file while it arrives.
fn download(url: String, path: &Path, max: u64, got: &AtomicU64) -> Option<()> {
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new(
            std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/curl.exe"),
        );
        c.creation_flags(0x08000000);
        c
    };
    #[cfg(not(windows))]
    let mut cmd = Command::new("/usr/bin/curl");
    let mut run = cmd
        .args([
            "-q",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-fsSL",
            "--connect-timeout",
            "10",
            // A slow line may take long. Only one that stands still fails.
            "--speed-limit",
            "1000",
            "--speed-time",
            "30",
            "--max-time",
            "1800",
            "--max-filesize",
            &max.to_string(),
            "-o",
        ])
        .arg(path)
        .arg(url)
        .spawn()
        .ok()?;
    let status = loop {
        if let Some(status) = run.try_wait().ok()? {
            break status;
        }
        got.store(fs::metadata(path).map_or(0, |m| m.len()), Relaxed);
        std::thread::sleep(Duration::from_millis(50));
    };
    (status.success() && fs::metadata(path).ok()?.len() <= max).then_some(())
}
fn check() -> Option<State> {
    let temp = tempfile::tempdir().ok()?;
    let data = temp.path().join("update.bin");
    download(
        format!("{ROOT}/latest/download/update.bin"),
        &data,
        16384,
        &AtomicU64::new(0),
    )?;
    let r = parse(
        &fs::read(data).ok()?,
        include_bytes!("release.pub"),
        asset()?,
    )?;
    Some(
        if version(&r.tag[1..])? > version(env!("CARGO_PKG_VERSION"))? {
            State::Available(r)
        } else {
            State::Current
        },
    )
}
fn install(r: Release, got: &AtomicU64) -> Option<State> {
    let dir = tempfile::Builder::new()
        .prefix("portripple-update-")
        .tempdir()
        .ok()?;
    let file = dir.path().join(r.asset);
    download(
        format!("{ROOT}/download/{}/{}", r.tag, r.asset),
        &file,
        100_000_000,
        got,
    )?;
    if !matches(&r, &file) {
        return None;
    }
    #[cfg(target_os = "linux")]
    if r.asset.ends_with(".AppImage") {
        use std::os::unix::fs::PermissionsExt;
        let target = std::path::PathBuf::from(std::env::var_os("APPIMAGE")?);
        if !target.is_absolute()
            || target.is_symlink()
            || !target.is_file()
            || target.extension()? != "AppImage"
        {
            return None;
        }
        let next = tempfile::NamedTempFile::new_in(target.parent()?).ok()?;
        fs::copy(file, next.path()).ok()?;
        next.as_file()
            .set_permissions(fs::Permissions::from_mode(0o755))
            .ok()?;
        next.as_file().sync_all().ok()?;
        next.persist(target).ok()?;
        return Some(State::Ready);
    }
    // An installed copy updates in place. A copy from the ZIP file opens the
    // installer, because it may sit in any folder.
    #[cfg(windows)]
    if let Some(folder) = crate::program().ok()?.parent()
        && folder.join("Uninstall.exe").is_file()
    {
        use std::os::windows::process::CommandExt;
        // The installer wants the folder last and without quotes.
        return Command::new(&file)
            .arg("/S")
            .raw_arg(format!("/D={}", folder.display()))
            .status()
            .ok()?
            .success()
            .then_some(State::Ready);
    }
    open(&file)?;
    let _ = dir.keep();
    Some(State::Installer(r, file))
}
fn matches(r: &Release, file: &Path) -> bool {
    fs::read(file).is_ok_and(|data| format!("{:x}", Sha256::digest(data)) == r.hash)
}
/// Shows the installer again. Days may have passed, so the file is checked, and
/// downloaded once more if it is gone.
fn reopen(r: Release, file: PathBuf, got: &AtomicU64) -> Option<State> {
    if matches(&r, &file) && open(&file).is_some() {
        return Some(State::Installer(r, file));
    }
    install(r, got)
}
/// Shows the installer. The user finishes it.
fn open(file: &Path) -> Option<()> {
    #[cfg(windows)]
    return Command::new(file).spawn().ok().map(drop);
    #[cfg(not(windows))]
    Command::new(if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else {
        "/usr/bin/xdg-open"
    })
    .arg(file)
    .status()
    .ok()?
    .success()
    .then_some(())
}
/// The file that an update replaces.
fn program() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(image) = std::env::var_os("APPIMAGE") {
        return Some(image.into());
    }
    crate::program().ok()
}
type Stamp = Option<(u64, SystemTime)>;
fn stamp(path: &Path) -> Stamp {
    let m = fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()?))
}
#[derive(Default)]
enum State {
    #[default]
    Idle,
    Current,
    Available(Release),
    Failed,
    /// The installer is open or was closed again.
    Installer(Release, PathBuf),
    /// The new version is in place and this one still runs.
    Ready,
}
#[derive(Default)]
pub struct Update {
    state: State,
    job: Option<Receiver<Option<State>>>,
    /// The running job was not asked for, so its failure stays silent.
    quiet: bool,
    next: Option<Instant>,
    /// Bytes of the running download.
    got: Arc<AtomicU64>,
    /// The program file, how it was at the start and at the last look.
    program: Option<(PathBuf, Stamp, Stamp)>,
    looked: Option<Instant>,
    /// The window had connections when the new version was ready, so the user
    /// decides when it restarts.
    hold: bool,
    restart: bool,
}
impl Update {
    pub fn new() -> Self {
        Self {
            program: program().map(|p| {
                let now = stamp(&p);
                (p, now, now)
            }),
            ..Self::default()
        }
    }
    /// Notices the end of an installer, and says when to restart. A window with
    /// connections waits for the user. `working` is a short job, such as
    /// connecting or disconnecting, that must end first in any case.
    pub fn finish(&mut self, ctx: &Context, connected: bool, working: bool) -> bool {
        self.receive();
        if matches!(self.state, State::Installer(..)) {
            ctx.request_repaint_after(SECOND);
            if self.looked.is_none_or(|t| t.elapsed() >= SECOND) {
                self.looked = Some(Instant::now());
                self.look();
            }
        }
        if !matches!(self.state, State::Ready) {
            return false;
        }
        self.hold |= connected;
        (self.restart || !self.hold) && !working
    }
    /// The same new file twice means that the installer has written it.
    fn look(&mut self) {
        if let Some((path, first, last)) = &mut self.program {
            let now = stamp(path);
            if now.is_some() && now != *first && now == *last {
                self.state = State::Ready;
            }
            *last = now;
        }
    }
    /// Somebody started PortRipple again. If the file of this program has
    /// changed since it started, an installer has put another version there.
    #[cfg(windows)]
    pub fn replaced(&mut self) {
        if let Some((path, first, _)) = &self.program
            && let now = stamp(path)
            && now.is_some()
            && now != *first
            && self.job.is_none()
        {
            self.state = State::Ready;
        }
    }
    /// Starts the new version after the window has closed.
    pub fn relaunch(&self, dir: &Path, links: Vec<String>) {
        *RESTART.lock().unwrap() = Some((dir.into(), links));
    }
    /// Looks for a new version once a day. Nothing is downloaded or installed
    /// until the user asks for it.
    pub fn poll(&mut self, ctx: &Context) {
        self.receive();
        let now = Instant::now();
        if self.job.is_some()
            || !matches!(self.state, State::Idle | State::Current)
            || self.next.is_some_and(|next| now < next)
        {
            return;
        }
        self.next = Some(now + DAY);
        ctx.request_repaint_after(DAY);
        self.quiet = true;
        self.start(ctx, None);
    }
    /// The version that waits for the user.
    pub fn available(&self) -> Option<&str> {
        match &self.state {
            State::Available(r) => Some(&r.tag),
            _ => None,
        }
    }
    #[cfg(any(test, feature = "visual-tests"))]
    pub fn demo(&mut self) {
        self.state = State::Available(Release {
            tag: "v9.9.9".into(),
            asset: "",
            hash: String::new(),
        });
    }
    fn start(&mut self, ctx: &Context, release: Option<Release>) {
        self.run(ctx, move |got| match release {
            Some(r) => install(r, got),
            None => check(),
        });
    }
    fn run(
        &mut self,
        ctx: &Context,
        job: impl FnOnce(&AtomicU64) -> Option<State> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        let ctx = ctx.clone();
        self.got.store(0, Relaxed);
        let got = self.got.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job(&got));
            ctx.request_repaint();
        });
    }
    fn receive(&mut self) {
        let Some(rx) = &self.job else { return };
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            result => result.ok().flatten(),
        };
        self.job = None;
        self.state = match result {
            Some(state) => state,
            None if self.quiet => {
                // Offline, most likely.
                self.next = Some(Instant::now() + DAY / 24);
                State::Idle
            }
            None => State::Failed,
        };
    }
    pub fn draw(&mut self, ui: &mut Ui, a: Rect, i: usize) {
        self.receive();
        let busy = self.job.is_some() && !self.quiet;
        let text = if busy {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            match self.got.load(Relaxed) {
                0 => "…".into(),
                n => format!("{:.1} MB …", n as f64 / 1e6),
            }
        } else {
            match &self.state {
                State::Idle => lang::CHECK[i].into(),
                State::Current => lang::CURRENT[i].into(),
                State::Failed => lang::FAILED[i].into(),
                State::Ready => lang::REOPEN[i].into(),
                State::Installer(..) => lang::INSTALLER[i].into(),
                State::Available(r) => format!("{} {}", lang::UPDATE[i], r.tag),
            }
        };
        let primary = matches!(self.state, State::Available(_) | State::Ready);
        if button(ui, a, &text, primary) {
            self.go(ui.ctx());
        }
    }
    /// The next step of the update: look, install, show the installer again or
    /// restart.
    pub fn go(&mut self, ctx: &Context) {
        if self.job.is_some() && !self.quiet {
            return;
        }
        if matches!(self.state, State::Ready) {
            self.restart = true;
            ctx.request_repaint();
            return;
        }
        self.quiet = false;
        let release = match std::mem::take(&mut self.state) {
            State::Available(r) => Some(r),
            State::Installer(r, file) => {
                self.run(ctx, move |got| reopen(r, file, got));
                return;
            }
            _ => None,
        };
        // A daily check that is already running answers this click too.
        if self.job.is_none() {
            self.start(ctx, release);
        }
    }
}
/// The links that the last window had when it closed for an update. Only the
/// first window after that gets them, and only if it starts soon.
pub fn links(dir: &Path) -> Vec<String> {
    let file = dir.join(LINKS);
    let text = fs::read_to_string(&file).unwrap_or_default();
    let _ = fs::remove_file(file);
    let mut lines = text.lines().map(str::to_owned);
    let closed = lines.next().and_then(|time| time.parse().ok());
    match closed.and_then(|time| crate::pair::now().checked_sub(time)) {
        Some(0..=120) => lines.collect(),
        _ => vec![],
    }
}
/// Runs after the window has closed and everything it held is gone.
pub fn relaunch(dir: Option<&Path>) -> io::Result<()> {
    let closed = RESTART.lock().unwrap().take();
    let (Some((profile, links)), Some(program)) = (closed, program()) else {
        return Ok(());
    };
    // The new version has to start in any case.
    let text = [vec![crate::pair::now().to_string()], links].concat();
    let _ = crate::pair::replace(&profile.join(LINKS), text.join("\n").as_bytes());
    #[cfg(target_os = "macos")]
    if let Some(app) = program.ancestors().nth(3)
        && app.extension().is_some_and(|e| e == "app")
        && dir.is_none()
    {
        // macOS can refuse the first start of a program that has just changed.
        for _ in 0..5 {
            let mut run = Command::new("/usr/bin/open");
            if run.arg("-n").arg(app).status()?.success() {
                return Ok(());
            }
            std::thread::sleep(SECOND);
        }
        return Err(io::Error::other("Could not start the new version"));
    }
    let mut run = Command::new(program);
    run.arg("gui").args(dir);
    run.env_remove("PORTRIPPLE_START_MINIMIZED");
    // The same process continues, so a system service keeps track of it.
    #[cfg(unix)]
    return Err(std::os::unix::process::CommandExt::exec(&mut run));
    // Without this, a console window would open for the new one.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        run.creation_flags(0x08000000).spawn().map(drop)
    }
}
pub(crate) fn agent_update(apply: bool) -> std::io::Result<serde_json::Value> {
    use serde_json::json;
    match check() {
        Some(State::Current) => Ok(json!({"state":"current"})),
        Some(State::Available(r)) => {
            let state = if apply {
                match install(r.clone(), &AtomicU64::new(0)) {
                    Some(State::Ready) => "restart_required",
                    Some(State::Installer(..)) => "installer_opened",
                    _ => {
                        return Err(std::io::Error::other(
                            "Download, verification or installer failed",
                        ));
                    }
                }
            } else {
                "available"
            };
            Ok(json!({"state":state,"release":r.tag,"asset":r.asset}))
        }
        _ => Err(std::io::Error::other(
            "Could not verify update manifest for this platform",
        )),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_silent_check_never_shows_a_failure() {
        let mut update = Update::default();
        for quiet in [true, false] {
            let (tx, rx) = mpsc::channel();
            tx.send(None).unwrap();
            update.job = Some(rx);
            update.quiet = quiet;
            update.receive();
            assert!(update.job.is_none());
            assert_eq!(matches!(update.state, State::Failed), !quiet);
        }
        update.demo();
        assert_eq!(update.available(), Some("v9.9.9"));
        // A known version waits for the user without another request.
        update.poll(&Context::default());
        assert!(update.job.is_none());
    }
    #[test]
    fn a_finished_installer_restarts_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("portripple");
        fs::write(&file, "old").unwrap();
        let first = stamp(&file);
        let release = Release {
            tag: "v9.9.9".into(),
            asset: "",
            hash: format!("{:x}", Sha256::digest("old")),
        };
        // A changed or missing installer is never opened again.
        assert!(matches(&release, &file));
        assert!(!matches(&release, dir.path()));
        let mut update = Update {
            state: State::Installer(release.clone(), PathBuf::new()),
            program: Some((file.clone(), first, first)),
            ..Update::default()
        };
        update.look();
        fs::remove_file(&file).unwrap();
        update.look();
        update.look();
        // A file that still grows is not finished.
        for text in ["newer", "newer one"] {
            fs::write(&file, text).unwrap();
            update.look();
            assert!(matches!(update.state, State::Installer(..)));
            assert!(!matches(&release, &file));
        }
        update.look();
        assert!(matches!(update.state, State::Ready));
        // A short job ends first. Then nothing is in the way.
        let ctx = Context::default();
        assert!(!update.finish(&ctx, false, true));
        assert!(update.finish(&ctx, false, false));
        // With a connection the user decides, also after it has ended.
        assert!(!update.finish(&ctx, true, false));
        assert!(!update.finish(&ctx, false, false));
        update.go(&ctx);
        assert!(!update.finish(&ctx, true, true));
        assert!(update.finish(&ctx, true, false));
    }
    #[cfg(unix)]
    #[test]
    fn the_restart_button_keeps_the_open_links() {
        use crate::{
            desktop::{
                Page,
                tests::{click_on, connected, logic},
            },
            messages::Reason,
            model::State as Link,
            pair::Kind,
        };
        let none = || Reason::said("");
        let (dir, mut app, _heard) = connected(vec![
            (Kind::Printer, "office", Some(Link::Up), none()),
            (Kind::Input, "mouse", Some(Link::Up), none()),
            // Another computer uses this one now, and keeps it.
            (Kind::Input, "keyboard", Some(Link::Away(None)), none()),
        ]);
        app.page = Page::Appearance;
        app.update.state = State::Ready;
        click_on(&mut app, "Restart to finish updating");
        assert!(logic(&mut app).contains(&ViewportCommand::Close));
        let (profile, links) = RESTART.lock().unwrap().take().unwrap();
        assert_eq!(profile, dir.path());
        assert_eq!(links, ["office-desk ipp", "mouse-desk input"]);
    }
    /// The new version takes the place of the process, so another one does it.
    #[cfg(unix)]
    #[test]
    fn the_new_version_starts_and_learns_the_links() {
        use std::os::unix::fs::PermissionsExt;
        const PROFILE: &str = "PORTRIPPLE_TEST_PROFILE";
        const THIS: &str = "desktop::update::tests::the_new_version_starts_and_learns_the_links";
        if let Some(dir) = std::env::var_os(PROFILE) {
            let links = vec!["office ipp".into(), "mouse input".into()];
            Update::default().relaunch(Path::new(&dir), links);
            panic!("{:?}", relaunch(None));
        }
        let dir = tempfile::tempdir().unwrap();
        let restart = |profile: &Path| {
            let mut run = Command::new(crate::program().unwrap());
            run.args(["--exact", THIS]).env("HOME", dir.path());
            let out = run.env(PROFILE, profile).output().unwrap();
            // This test and then the new version, which is the same program here.
            let text = String::from_utf8_lossy(&out.stdout);
            assert_eq!(text.matches("running ").count(), 2, "{text}");
        };
        restart(dir.path());
        let file = fs::metadata(dir.path().join(LINKS)).unwrap();
        assert_eq!(file.permissions().mode() & 0o777, 0o600);
        assert_eq!(links(dir.path()), ["office ipp", "mouse input"]);
        // Only the first window gets them.
        assert!(links(dir.path()).is_empty());
        // The new version starts as well when the file cannot be written.
        restart(&dir.path().join("gone"));
    }
    #[test]
    fn an_old_or_damaged_list_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(LINKS);
        let now = crate::pair::now();
        for (text, good) in [
            (format!("{}\noffice ipp\n", now - 100), true),
            (format!("{}\noffice ipp\n", now - 130), false),
            // The clock was wrong.
            (format!("{}\noffice ipp\n", now + 100), false),
            ("office ipp\n".into(), false),
            (String::new(), false),
        ] {
            fs::write(&file, &text).unwrap();
            assert_eq!(links(dir.path()) == ["office ipp"], good, "{text}");
            assert!(!file.exists());
        }
        fs::write(&file, b"\xff\n").unwrap();
        assert!(links(dir.path()).is_empty() && !file.exists());
    }
    #[test]
    fn signed_metadata() {
        use ed25519_compact::{KeyPair, Seed};
        let k = KeyPair::from_seed(Seed::new([7; 32]));
        let body = format!("v0.2.0\n{}  test.exe\n", "a".repeat(64));
        let mut data = [k.sk.sign(&body, None).as_ref(), body.as_bytes()].concat();
        assert_eq!(parse(&data, &k.pk[..], "test.exe").unwrap().tag, "v0.2.0");
        assert!(parse(&data, &k.pk[..], "other.exe").is_none());
        assert!(parse(&data, include_bytes!("release.pub"), "test.exe").is_none());
        data[65] ^= 1;
        assert!(parse(&data, &k.pk[..], "test.exe").is_none());
        assert!(version("1.2.3/..").is_none());
        assert!(version("0.10.0") > version("0.9.0"));
    }
}
