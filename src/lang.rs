//! The texts are in `lang/*.txt`, one file for each language.
use crate::{messages::Reason, model::State};
use std::path::Path;
include!(concat!(env!("OUT_DIR"), "/lang.rs"));
/// The position in `CODES`.
#[derive(Clone, Copy, PartialEq)]
pub struct Lang(pub usize);
impl Lang {
    pub fn detect(tag: &str) -> Self {
        // Linux adds an encoding: "zh_TW.UTF-8".
        let tag = tag.split(['.', '@']).next().unwrap_or_default();
        let tag = tag.replace('_', "-").to_lowercase();
        Self(match tag.split('-').next() {
            Some("zh")
                if tag.contains("hant")
                    || tag
                        .split('-')
                        .any(|region| matches!(region, "tw" | "hk" | "mo")) =>
            {
                1
            }
            Some("zh") => 0,
            // Older systems report Indonesian as "in".
            Some("in") => return Self::detect("id"),
            Some(language) => CODES
                .iter()
                .position(|code| code.split('-').next() == Some(language))
                .unwrap_or(2),
            None => 2,
        })
    }
    pub fn load(dir: &Path) -> Self {
        let saved = std::fs::read_to_string(dir.join("language")).ok();
        saved
            .and_then(|s| CODES.iter().position(|c| *c == s.trim()))
            .map(Self)
            .unwrap_or_else(|| Self::detect(&locale()))
    }
    pub fn save(self, dir: &Path) -> std::io::Result<()> {
        std::fs::write(dir.join("language"), CODES[self.0])
    }
}
/// The text for an error that the user can act on, in their language.
pub fn error(e: &std::io::Error, language: Lang) -> String {
    reason(&Reason::of(e), language)
}
/// Why a connection failed and what to do, in the language of the user.
pub fn reason(reason: &Reason, language: Lang) -> String {
    use crate::{attach, pair, shares, storage, take, usbip};
    let l = language.0;
    let text = &reason.text[..];
    if let Some(port) = text.strip_prefix(crate::PORT_USED) {
        return PORT_USED[l].replace("{}", &crate::printable(port));
    }
    // The words of ssh are in English and about its own work.
    if !reason.said {
        return if reason.unpaired() { PAIR_AGAIN } else { P_FAR }[l].into();
    }
    match text {
        "" => ENDED[l].into(),
        pair::WRONG_CODE => P_WRONG[l].into(),
        pair::NO_SSH => P_OFF[l].into(),
        pair::NOT_ALLOWED => P_DENIED[l].into(),
        pair::UNREACHABLE => P_FAR[l].into(),
        pair::HIDDEN => {
            // The installer for Windows does not add the program to the path.
            let program = crate::program().unwrap_or_default();
            let folder = program.parent().unwrap_or(&program).display();
            let run = format!(".{}portripple pair", std::path::MAIN_SEPARATOR);
            let how = format!("cd \"{folder}\"\n{run} list\n{run} remove SHARE COMPUTER");
            format!("{}\n{how}", LIST_CLOSED[l])
        }
        pair::STILL_OPEN => OLD_SESSION[l].into(),
        attach::MISSING => NO_USBIP[l].into(),
        attach::OPEN => LINK_OPEN[l].into(),
        attach::PIN_STOPPED => PIN_STOPPED[l].into(),
        take::IN_USE => USED[l].into(),
        take::NOT_ALLOWED => NO_SWITCH[l].replace("{}", SWITCHING[l]),
        take::OLD => NEWER[l].into(),
        shares::PAUSED => SHARE_PAUSED[l].into(),
        shares::NO_PRINTER => PRINTER_OFF[l].into(),
        shares::PAUSED_KEY => KEY_PAUSED[l].replace("{}", RESUME[l]),
        shares::REMOVED | shares::GONE => SHARE_GONE[l].into(),
        storage::EXISTS => EXISTS[l].into(),
        storage::CHANGED => CHANGED[l].into(),
        usbip::UNAVAILABLE => UNBOUND[l].into(),
        shares::UNPLUGGED_KEY | shares::UNPLUGGED_INPUT => UNPLUGGED[l].into(),
        _ => crate::printable(text),
    }
}
/// How a connection is now. A lost one says for how long.
pub fn state(state: &State, language: Lang) -> String {
    let l = language.0;
    match state {
        State::Opening => CONNECTING[l].into(),
        State::Up => CONNECTED[l].into(),
        State::Away(_) => AWAY[l].into(),
        State::Lost(since, _) => {
            let time = clock(since.elapsed().as_secs());
            format!("{} {time}", RECONNECTING[l].trim_end_matches('…'))
        }
    }
}
/// A length of time that every language writes the same way.
fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match h {
        0 => format!("{m}:{s:02}"),
        _ => format!("{h}:{m:02}:{s:02}"),
    }
}
fn locale() -> String {
    #[cfg(feature = "desktop")]
    return sys_locale::get_locale().unwrap_or_default();
    #[cfg(not(feature = "desktop"))]
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default()
}
#[test]
fn locales() {
    for (s, i) in [
        ("zh_CN", 0),
        ("zh-HK", 1),
        ("zh_TW.UTF-8", 1),
        ("de_DE@euro", 7),
        ("C.UTF-8", 2),
        ("zh-Hant-TW", 1),
        ("en-US", 2),
        ("ja-JP", 3),
        ("ko_KR", 4),
        ("fr", 6),
        ("de_AT", 7),
        ("pt-PT", 8),
        ("in_ID", 11),
        ("hi-IN", 15),
        ("ar", 2),
        ("", 2),
    ] {
        assert_eq!(Lang::detect(s).0, i)
    }
    for (i, c) in CODES.iter().enumerate() {
        assert_eq!(Lang::detect(c).0, i)
    }
}

#[test]
fn saves_choice() {
    let p = std::env::temp_dir().join(format!("ys-lang-{}", std::process::id()));
    std::fs::create_dir(&p).unwrap();
    for i in 0..CODES.len() {
        Lang(i).save(&p).unwrap();
        assert_eq!(Lang::load(&p).0, i);
    }
    std::fs::remove_file(p.join("language")).unwrap();
    std::fs::remove_dir(p).unwrap();
}
#[test]
fn a_paused_key_tells_what_to_do() {
    let paused = Reason::said(crate::shares::PAUSED_KEY);
    for (l, resume) in RESUME.iter().enumerate() {
        let text = reason(&paused, Lang(l));
        assert!(text.contains(resume), "{text}");
    }
}
