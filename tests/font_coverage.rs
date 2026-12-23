#![cfg(feature = "desktop")]
use std::collections::BTreeSet;

/// Every character of the interface has a glyph in the bundled fonts, so no
/// language depends on what a computer has installed.
#[test]
fn bundled_ui_glyphs() {
    let fonts = |files: &[&'static [u8]]| -> Vec<ttf_parser::Face<'static>> {
        let faces = files.iter().map(|f| ttf_parser::Face::parse(f, 0).unwrap());
        faces.collect()
    };
    let other = [
        include_bytes!("../src/desktop/fonts/Thai.ttf").as_slice(),
        include_bytes!("../src/desktop/fonts/Devanagari.ttf").as_slice(),
        include_bytes!("../src/desktop/fonts/Vietnamese.ttf").as_slice(),
        epaint_default_fonts::UBUNTU_LIGHT,
    ];
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/src/desktop/lang");
    let text: String = std::fs::read_dir(folder)
        .unwrap()
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    for cjk in [
        include_bytes!("../src/desktop/fonts/Regular.otf").as_slice(),
        include_bytes!("../src/desktop/fonts/Bold.otf").as_slice(),
    ] {
        let mut files = other.to_vec();
        files.push(cjk);
        let faces = fonts(&files);
        let missing: BTreeSet<char> = text
            .chars()
            .filter(|c| !c.is_ascii_control())
            .filter(|c| faces.iter().all(|face| face.glyph_index(*c).is_none()))
            .collect();
        assert!(missing.is_empty(), "Missing UI glyphs {missing:?}");
    }
}
