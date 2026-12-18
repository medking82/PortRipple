// Blur my Shell's application pipeline is shared. Only claim an unused,
// default profile, and never change a profile shared with other applications.
use std::{
    path::{Path, PathBuf},
    process::Command,
};
const EXT: &str = "blur-my-shell@aunetx";
const SCHEMA: &str = "org.gnome.shell.extensions.blur-my-shell.applications";
const KEYS: [&str; 5] = [
    "whitelist",
    "opacity",
    "dynamic-opacity",
    "pipeline",
    "blur",
];
const DEFAULTS: [&str; 5] = ["@as []", "215", "true", "'pipeline_default'", "false"];
const FROST: [&str; 5] = [
    "['portripple']",
    "255",
    "false",
    "'pipeline_default_light'",
    "true",
];
const LIQUID: [&str; 5] = [
    "['portripple']",
    "255",
    "false",
    "'pipeline_liquid_glass'",
    "true",
];

fn schemas() -> Option<PathBuf> {
    let list = Command::new("/usr/bin/gnome-extensions")
        .args(["list", "--active"])
        .output()
        .ok()?;
    if !list.status.success()
        || !String::from_utf8_lossy(&list.stdout)
            .lines()
            .any(|s| s == EXT)
    {
        return None;
    }
    let local = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    [local, PathBuf::from("/usr/share")]
        .into_iter()
        .map(|root| {
            root.join("gnome-shell/extensions")
                .join(EXT)
                .join("schemas")
        })
        .find(|d| d.join("gschemas.compiled").is_file())
}
fn call(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("/usr/bin/gsettings")
        .arg("--schemadir")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}
fn plan(current: &[String], target: [&str; 5]) -> Option<Vec<usize>> {
    if current != DEFAULTS && current != FROST && current != LIQUID {
        return None;
    }
    let mut order: Vec<_> = (0..5).filter(|&i| current[i] != target[i]).collect();
    if target == DEFAULTS {
        order.reverse()
    }
    Some(order)
}
pub fn configure(live: bool, liquid: bool) -> Option<()> {
    let d = schemas()?;
    let get = |k| call(&d, &["get", SCHEMA, k]);
    for k in ["enable-all", "static-blur", "pipeline-auto-mode"] {
        if get(k)? != "false" {
            return None;
        }
    }
    let target = if !live {
        DEFAULTS
    } else if liquid {
        LIQUID
    } else {
        FROST
    };
    let current = KEYS.iter().map(|k| get(k)).collect::<Option<Vec<_>>>()?;
    let order = plan(&current, target)?;
    if live
        && !call(
            &d,
            &[
                "get",
                "org.gnome.shell.extensions.blur-my-shell",
                "pipelines",
            ],
        )?
        .contains(target[3])
    {
        return None;
    }
    let set = |i: usize, value: &str| call(&d, &["set", SCHEMA, KEYS[i], value]);
    for (n, &i) in order.iter().enumerate() {
        if get(KEYS[i]).as_deref() != Some(&current[i]) || set(i, target[i]).is_none() {
            for &j in order[..n].iter().rev() {
                if get(KEYS[j]).as_deref() == Some(target[j]) {
                    let _ = set(j, &current[j]);
                }
            }
            return None;
        }
    }
    Some(())
}

#[test]
fn isolates_port_ripple() {
    let defaults = DEFAULTS.map(String::from);
    assert_eq!(plan(&defaults, FROST).unwrap(), [0, 1, 2, 3, 4]);
    assert_eq!(plan(&FROST.map(String::from), LIQUID).unwrap(), [3]);
    assert_eq!(
        plan(&LIQUID.map(String::from), DEFAULTS).unwrap(),
        [4, 3, 2, 1, 0]
    );
    let mut others = defaults;
    others[0] = "['editor']".into();
    assert!(plan(&others, LIQUID).is_none());
}

#[derive(Default)]
pub struct Controller {
    applied: Option<bool>,
    pending: Option<std::sync::mpsc::Receiver<bool>>,
    pub unavailable: bool,
}
impl Controller {
    pub fn retry(&mut self) {
        if self.unavailable {
            self.applied = None;
        }
    }
    pub fn sync(&mut self, live: bool, liquid: bool, ctx: &eframe::egui::Context) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(ok) => self.unavailable = !ok,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => self.unavailable = true,
            }
            self.pending = None;
        }
        let desired = live.then_some(liquid);
        if self.applied == desired {
            return;
        }
        self.applied = desired;
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(configure(live, liquid).is_some());
            ctx.request_repaint();
        });
    }
}

#[test]
#[ignore = "requires GNOME with Blur my Shell and unused application settings"]
fn backdrop_round_trip() {
    let d = schemas().unwrap();
    let snapshot = || KEYS.map(|k| call(&d, &["get", SCHEMA, k]).unwrap());
    assert_eq!(snapshot(), DEFAULTS);
    for (live, liquid, expected) in [
        (true, false, FROST),
        (true, true, LIQUID),
        (false, true, DEFAULTS),
    ] {
        configure(live, liquid).unwrap();
        assert_eq!(snapshot(), expected);
    }
}
