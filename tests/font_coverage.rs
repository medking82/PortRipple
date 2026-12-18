#[test]
fn bundled_ui_glyphs() {
    for data in [
        include_bytes!("../src/desktop/fonts/Regular.otf").as_slice(),
        include_bytes!("../src/desktop/fonts/Bold.otf").as_slice(),
    ] {
        let font = ttf_parser::Face::parse(data, 0).unwrap();
        for text in [
            include_str!("../src/desktop/files.rs"),
            include_str!("../src/desktop/lang.rs"),
        ] {
            let missing = text
                .chars()
                .filter(|c| !c.is_ascii() && font.glyph_index(*c).is_none())
                .collect::<std::collections::BTreeSet<_>>();
            assert!(missing.is_empty(), "Missing UI glyphs {missing:?}");
        }
    }
}
