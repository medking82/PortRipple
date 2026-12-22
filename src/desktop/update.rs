use super::{lang, paint::*};
use ed25519_compact::{PublicKey, Signature};
use eframe::egui::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::Path,
    process::Command,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
const ROOT: &str = "https://github.com/medking82/PortRipple/releases";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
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
fn version(s: &str) -> Option<[u32; 3]> {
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
fn download(url: String, path: &Path, max: u64) -> Option<()> {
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
    let status = cmd
        .args([
            "-q",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-fsSL",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "--max-filesize",
            &max.to_string(),
            "-o",
        ])
        .arg(path)
        .arg(url)
        .status()
        .ok()?;
    (status.success() && fs::metadata(path).ok()?.len() <= max).then_some(())
}
fn check() -> Option<State> {
    let temp = tempfile::tempdir().ok()?;
    let data = temp.path().join("update.bin");
    download(format!("{ROOT}/latest/download/update.bin"), &data, 16384)?;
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
fn install(r: Release) -> Option<State> {
    let dir = tempfile::tempdir().ok()?;
    let file = dir.path().join(r.asset);
    download(
        format!("{ROOT}/download/{}/{}", r.tag, r.asset),
        &file,
        100_000_000,
    )?;
    if format!("{:x}", Sha256::digest(fs::read(&file).ok()?)) != r.hash {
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
        return Some(State::Complete(true));
    }
    #[cfg(target_os = "macos")]
    let mut run = Command::new("/usr/bin/open");
    #[cfg(target_os = "linux")]
    let mut run = Command::new("/usr/bin/xdg-open");
    #[cfg(windows)]
    let mut run = Command::new(&file);
    // An installed copy updates in place. A copy from the ZIP file opens the
    // installer, because it may sit in any folder.
    #[cfg(windows)]
    if let Some(folder) = std::env::current_exe().ok()?.parent()
        && folder.join("Uninstall.exe").is_file()
    {
        use std::os::windows::process::CommandExt;
        // The installer wants the folder last and without quotes.
        run.arg("/S").raw_arg(format!("/D={}", folder.display()));
        return run
            .status()
            .ok()?
            .success()
            .then_some(State::Complete(true));
    }
    #[cfg(not(windows))]
    run.arg(&file);
    #[cfg(not(windows))]
    if !run.status().ok()?.success() {
        return None;
    }
    #[cfg(windows)]
    run.spawn().ok()?;
    let _ = dir.keep();
    Some(State::Complete(false))
}
#[derive(Default)]
enum State {
    #[default]
    Idle,
    Current,
    Available(Release),
    Failed,
    Complete(bool),
}
#[derive(Default)]
pub struct Update {
    state: State,
    job: Option<Receiver<Option<State>>>,
    /// The running job was not asked for, so its failure stays silent.
    quiet: bool,
    next: Option<Instant>,
}
impl Update {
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
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(match release {
                Some(r) => install(r),
                None => check(),
            });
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
            "…".into()
        } else {
            match &self.state {
                State::Idle => lang::CHECK[i].into(),
                State::Current => lang::CURRENT[i].into(),
                State::Failed => lang::FAILED[i].into(),
                State::Complete(true) => lang::REOPEN[i].into(),
                State::Complete(false) => lang::INSTALLER[i].into(),
                State::Available(r) => format!("{} {}", lang::UPDATE[i], r.tag),
            }
        };
        if button(ui, a, &text, matches!(self.state, State::Available(_)))
            && !busy
            && !matches!(self.state, State::Complete(_))
        {
            self.quiet = false;
            let release = match std::mem::take(&mut self.state) {
                State::Available(r) => Some(r),
                _ => None,
            };
            // A daily check that is already running answers this click too.
            if self.job.is_none() {
                self.start(ui.ctx(), release);
            }
        }
    }
}
pub(crate) fn agent_update(apply: bool) -> std::io::Result<serde_json::Value> {
    use serde_json::json;
    match check() {
        Some(State::Current) => Ok(json!({"state":"current"})),
        Some(State::Available(r)) => {
            let state = if apply {
                match install(r.clone()) {
                    Some(State::Complete(true)) => "restart_required",
                    Some(State::Complete(false)) => "installer_opened",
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
