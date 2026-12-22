//! Fonts for text the bundled subset does not cover: names of files, folders
//! and devices in any script. A font loads only when the screen needs it.
use eframe::egui::{
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
    *,
};
use std::collections::{BTreeSet, HashSet};

pub struct Glyphs {
    lang: usize,
    han: bool,
    known: HashSet<char>,
    loaded: HashSet<(String, u32)>,
}
/// The language whose forms the Chinese characters take.
fn region(lang: usize) -> &'static str {
    match super::lang::CODES[lang] {
        "zh-Hant" => "zh-tw",
        "ja" => "ja",
        "ko" => "ko",
        _ => "zh-cn",
    }
}

#[cfg(feature = "visual-tests")]
pub const NAMES: &[(&str, u64)] = &[
    ("旅行照片 简体", 0),
    ("報價單 龜鬱 繁體.pdf", 81_233),
    ("議事録 ひらがな カタカナ.txt", 812),
    ("한국어 문서.docx", 23_400),
    ("🎵 😀 ★ ①.mp3", 4_812_330),
    // macOS programs often store the marks as separate characters.
    (
        "NFD e\u{301} か\u{3099}き\u{3099} \u{1112}\u{1161}\u{11ab}.txt",
        5,
    ),
    ("Отчёт Ελληνικά naïve Łódź.txt", 90),
    ("ภาษาไทย हिन्दी.txt", 70),
];

impl Glyphs {
    pub fn new(ctx: &Context, lang: usize) -> Self {
        super::fonts(ctx, lang);
        Self {
            lang,
            han: false,
            known: HashSet::new(),
            loaded: HashSet::new(),
        }
    }
    /// Looks at everything drawn in this pass, typed text included.
    pub fn cover(&mut self, ctx: &Context, lang: usize) {
        if self.lang != lang {
            *self = Self::new(ctx, lang);
            ctx.request_repaint();
            return;
        }
        let mut fresh = BTreeSet::new();
        let layers: Vec<_> = ctx.memory(|m| m.layer_ids().collect());
        ctx.graphics(|g| {
            for list in layers.iter().filter_map(|l| g.get(*l)) {
                for s in list.all_entries() {
                    self.scan(&s.shape, &mut fresh);
                }
            }
        });
        if fresh.is_empty() {
            return;
        }
        let font = FontId::proportional(14.);
        for c in fresh {
            if ctx.fonts_mut(|f| f.has_glyph(&font, c)) {
                self.known.insert(c);
                continue;
            }
            // One search in each pass keeps the window responsive. The next
            // pass checks again, until a font has it or none is left.
            if !self.load(ctx, c) {
                self.known.insert(c);
            }
            ctx.request_repaint();
            return;
        }
    }
    fn scan(&self, shape: &Shape, fresh: &mut BTreeSet<char>) {
        match shape {
            Shape::Vec(list) => list.iter().for_each(|s| self.scan(s, fresh)),
            Shape::Text(t) => fresh.extend(
                t.galley
                    .job
                    .text
                    .chars()
                    .filter(|c| !c.is_ascii() && !c.is_control() && !self.known.contains(c)),
            ),
            _ => {}
        }
    }
    fn load(&mut self, ctx: &Context, c: char) -> bool {
        for (path, index) in candidates(c, region(self.lang)) {
            if self.loaded.contains(&(path.clone(), index)) {
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else {
                continue;
            };
            if !has(&bytes, index, c) {
                continue;
            }
            // Fonts for kana, hangul or symbols often hold Chinese characters
            // too. The one that suits the language has to come first.
            if !self.han && has(&bytes, index, '中') {
                self.han = true;
                self.load(ctx, '中');
                if self.loaded.contains(&(path.clone(), index)) {
                    return true;
                }
            }
            let mut data = FontData::from_owned(bytes);
            data.index = index;
            add(ctx, &format!("{path}#{index}"), data);
            self.loaded.insert((path, index));
            return true;
        }
        #[cfg(not(windows))]
        for &(name, packed) in BUNDLED {
            if self.loaded.contains(&(name.into(), 0)) {
                continue;
            }
            let font = miniz_oxide::inflate::decompress_to_vec(packed).unwrap_or_default();
            if has(&font, 0, c) {
                self.loaded.insert((name.into(), 0));
                add(ctx, name, FontData::from_owned(font));
                return true;
            }
        }
        false
    }
}
fn add(ctx: &Context, name: &str, data: FontData) {
    let families = [FontFamily::Proportional, FontFamily::Name("display".into())];
    let families = families.map(|family| InsertFontFamily {
        family,
        priority: FontPriority::Lowest,
    });
    ctx.add_font(FontInsert::new(name, data, families.into()));
}
/// Packed fonts for a system that lacks one. Windows has all of these, and
/// macOS lacks only an emoji font without colour bitmaps.
#[cfg(not(windows))]
const BUNDLED: &[(&str, &[u8])] = &[
    #[cfg(target_os = "linux")]
    ("thai", include_bytes!(concat!(env!("OUT_DIR"), "/Thai"))),
    #[cfg(target_os = "linux")]
    (
        "vietnamese",
        include_bytes!(concat!(env!("OUT_DIR"), "/Vietnamese")),
    ),
    #[cfg(target_os = "linux")]
    (
        "devanagari",
        include_bytes!(concat!(env!("OUT_DIR"), "/Devanagari")),
    ),
    ("emoji", include_bytes!(concat!(env!("OUT_DIR"), "/emoji"))),
];
#[cfg(windows)]
fn candidates(c: char, lang: &str) -> Vec<(String, u32)> {
    let han: &[&str] = match lang {
        "zh-tw" => &["msjh.ttc", "msyh.ttc", "YuGothM.ttc", "malgun.ttf"],
        "ja" => &["YuGothM.ttc", "msyh.ttc", "msjh.ttc", "malgun.ttf"],
        "ko" => &["malgun.ttf", "msyh.ttc", "msjh.ttc", "YuGothM.ttc"],
        _ => &["msyh.ttc", "msjh.ttc", "YuGothM.ttc", "malgun.ttf"],
    };
    let first: &[&str] = match c as u32 {
        0x0900..=0x0DFF => &["Nirmala.ttc", "Nirmala.ttf"],
        0x0E00..=0x0EFF | 0x1780..=0x17FF => &["LeelawUI.ttf"],
        0x1000..=0x109F => &["mmrtext.ttf"],
        0x1200..=0x139F => &["ebrima.ttf"],
        0x13A0..=0x167F => &["gadugi.ttf"],
        0x1800..=0x18AF => &["monbaiti.ttf"],
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7FF => &["malgun.ttf"],
        0x3040..=0x30FF => &["YuGothM.ttc", "msyh.ttc"],
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF => han,
        0x20000..=0x3FFFF => &["simsunb.ttf", "SimsunExtG.ttf"],
        0x2000..=0x2BFF | 0x1F000..=0x1FFFF => &["seguisym.ttf", "seguiemj.ttf"],
        _ => &["segoeui.ttf"],
    };
    let dir = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into());
    first
        .iter()
        .chain(&["segoeui.ttf", "seguisym.ttf"])
        .map(|f| (format!("{dir}\\Fonts\\{f}"), 0))
        .collect()
}
#[cfg(target_os = "macos")]
fn candidates(c: char, lang: &str) -> Vec<(String, u32)> {
    let han: &[(&str, u32)] = match lang {
        "zh-tw" => &[("STHeiti Light.ttc", 0), ("Hiragino Sans GB.ttc", 0)],
        "ja" => &[
            ("ヒラギノ角ゴシック W3.ttc", 0),
            ("Hiragino Sans GB.ttc", 0),
        ],
        _ => &[("Hiragino Sans GB.ttc", 0), ("STHeiti Light.ttc", 1)],
    };
    let first: &[(&str, u32)] = match c as u32 {
        0x0900..=0x097F => &[("Kohinoor.ttc", 0)],
        0x0E00..=0x0E7F => &[("ThonburiUI.ttc", 0), ("Supplemental/Thonburi.ttc", 0)],
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7FF => &[("AppleSDGothicNeo.ttc", 0)],
        0x3040..=0x30FF => &[("ヒラギノ角ゴシック W3.ttc", 0)],
        0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF => han,
        _ => &[("Apple Symbols.ttf", 0)],
    };
    first
        .iter()
        .chain(&[("Supplemental/Arial Unicode.ttf", 0)])
        .map(|(f, i)| (format!("/System/Library/Fonts/{f}"), *i))
        .collect()
}
#[cfg(target_os = "linux")]
fn candidates(c: char, lang: &str) -> Vec<(String, u32)> {
    // Fontconfig knows what is installed and which face suits the language.
    let region = match lang {
        "zh-tw" => "TC",
        "ja" => "JP",
        "ko" => "KR",
        _ => "SC",
    };
    let pattern = format!(
        "Noto Sans CJK {region},Source Han Sans {region},Noto Sans,DejaVu Sans,sans-serif:lang={lang}:charset={:x}:color=false",
        c as u32
    );
    let found = std::process::Command::new("fc-match")
        .args(["-s", "-f", "%{index} %{file}\n", &pattern])
        .output();
    let text = found.map(|o| o.stdout).unwrap_or_default();
    String::from_utf8_lossy(&text)
        .lines()
        .take(4)
        .filter_map(|l| l.split_once(' '))
        // Colour bitmaps have no outlines to draw.
        .filter(|l| !l.1.contains("Color"))
        // The upper half of the index names an instance of a variable font.
        .filter_map(|(i, f)| Some((f.to_owned(), i.parse::<u32>().ok()? & 0xffff)))
        .collect()
}
/// Whether the character map of a TrueType or OpenType face has a character.
fn has(font: &[u8], index: u32, c: char) -> bool {
    let u16_at = |at: usize| Some(u16::from_be_bytes(font.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_be_bytes(font.get(at..at + 4)?.try_into().ok()?));
    let find = || {
        let face = match font.get(..4)? {
            b"ttcf" if index < u32_at(8)? => u32_at(12 + 4 * index as usize)? as usize,
            b"ttcf" => return None,
            _ => 0,
        };
        let tables = u16_at(face + 4)? as usize;
        let cmap = (0..tables)
            .map(|i| face + 12 + i * 16)
            .find(|t| font.get(*t..t + 4) == Some(b"cmap"))?;
        let cmap = u32_at(cmap + 8)? as usize;
        let c = c as u32;
        let mut hit = false;
        for i in 0..u16_at(cmap + 2)? as usize {
            let t = cmap + u32_at(cmap + 8 + i * 8)? as usize;
            match u16_at(t)? {
                12 => {
                    for g in 0..u32_at(t + 12)? as usize {
                        let g = t + 16 + g * 12;
                        hit |= (u32_at(g)?..=u32_at(g + 4)?).contains(&c);
                    }
                }
                4 if c < 0xffff => {
                    let segs = u16_at(t + 6)? as usize;
                    for s in (0..segs).step_by(2) {
                        let end = u16_at(t + 14 + s)? as u32;
                        let start = u16_at(t + 16 + segs + s)? as u32;
                        hit |= (start..=end).contains(&c);
                    }
                }
                _ => {}
            }
        }
        Some(hit)
    };
    find().unwrap_or(false)
}
#[test]
fn character_maps_are_read() {
    let font = include_bytes!("fonts/Regular.otf");
    assert!(has(font, 0, '共'));
    assert!(!has(font, 0, 'ก'));
    assert!(!has(font, 0, '😀'));
    // A damaged font file must not stop the program.
    for n in (0..font.len()).step_by(997) {
        has(&font[..n], 0, '共');
    }
    assert!(!has(b"ttcf\0\0\0\0\0\0\0\x01", 3, 'a'));
}
#[test]
fn regional_fonts_hold_their_own_forms() {
    for font in [
        &include_bytes!("fonts/TC-Regular.otf")[..],
        include_bytes!("fonts/TC-Bold.otf"),
        include_bytes!("fonts/JP-Regular.otf"),
        include_bytes!("fonts/JP-Bold.otf"),
    ] {
        assert!(has(font, 0, '令') && has(font, 0, '角'));
        assert!(!has(font, 0, 'a'));
    }
}
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
#[test]
fn chinese_text_never_takes_a_japanese_font() {
    let find = |lang, c| {
        candidates(c, region(lang))
            .into_iter()
            .find(|(path, index)| std::fs::read(path).is_ok_and(|b| has(&b, *index, c)))
    };
    // Rare characters stay out of the bundled fonts. A computer without any
    // font for them has nothing to compare.
    let (Some(cn), Some(tw), Some(ja)) = (find(0, '曜'), find(1, '曜'), find(3, '曜')) else {
        return;
    };
    assert!(cn != ja && tw != ja, "{cn:?} {tw:?} {ja:?}");
    for lang in 0..super::lang::CODES.len() {
        let han = find(lang, '曜');
        assert_eq!(han == Some(ja.clone()), lang == 3, "{lang}");
    }
}
