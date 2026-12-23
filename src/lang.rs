//! The texts are in `lang/*.txt`, one file for each language.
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
    let (l, text) = (language.0, e.to_string());
    match &text[..] {
        crate::pair::WRONG_CODE => P_WRONG[l].into(),
        crate::pair::NO_SSH => P_OFF[l].into(),
        crate::pair::NOT_ALLOWED => P_DENIED[l].into(),
        crate::pair::UNREACHABLE => P_FAR[l].into(),
        crate::attach::MISSING => NO_USBIP[l].into(),
        _ => crate::printable(&text),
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
