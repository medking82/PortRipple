//! Packs the fonts that load at run time and builds the language tables.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let out = std::env::var_os("OUT_DIR").unwrap();
    let pack = |name: &str, font: &[u8]| {
        let packed = miniz_oxide::deflate::compress_to_vec(font, 10);
        std::fs::write(std::path::Path::new(&out).join(name), packed).unwrap();
    };
    pack("ubuntu", epaint_default_fonts::UBUNTU_LIGHT);
    pack("emoji", epaint_default_fonts::NOTO_EMOJI_REGULAR);
    println!("cargo:rerun-if-changed=src/desktop/fonts");
    for script in ["Thai", "Vietnamese", "Devanagari"] {
        let file = format!("src/desktop/fonts/{script}.ttf");
        pack(script, &std::fs::read(file).unwrap());
    }
    languages(std::path::Path::new(&out));
    let var = |name: &str| std::env::var(name).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") == "windows" && var("CARGO_CFG_TARGET_ENV") == "msvc" {
        let dir = var("CARGO_MANIFEST_DIR");
        let manifest = format!("{dir}/deploy/windows/portripple.manifest");
        println!("cargo:rerun-if-changed={manifest}");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{manifest}");
    }
    // Rust links this target with LLD. Compact relocations need glibc 2.36.
    if var("PROFILE") == "release" && var("TARGET") == "x86_64-unknown-linux-gnu" {
        println!("cargo:rustc-link-arg-bins=-Wl,-z,pack-relative-relocs,--icf=all");
        let dir = var("CARGO_MANIFEST_DIR");
        println!("cargo:rerun-if-changed=deploy/linux/no-unwind.ld");
        println!(
            "cargo:rustc-link-arg-bins=-Wl,--no-eh-frame-hdr,-T,{dir}/deploy/linux/no-unwind.ld"
        );
    }
}

/// Turns `src/desktop/lang/*.txt` into one array for each text. A language that
/// lacks a text stops the build.
fn languages(out: &std::path::Path) {
    println!("cargo:rerun-if-changed=src/desktop/lang");
    let list = include_str!("src/desktop/lang/languages.txt");
    let languages: Vec<_> = list
        .lines()
        .map(|line| line.split_once(" = ").expect(line))
        .collect();
    let texts: Vec<Vec<(String, String)>> = languages
        .iter()
        .map(|(code, _)| {
            let file = format!("src/desktop/lang/{code}.txt");
            let text = std::fs::read_to_string(&file).expect(&file);
            text.lines()
                .map(|line| line.split_once(" = ").expect(line))
                .map(|(key, text)| (key.into(), text.into()))
                .collect()
        })
        .collect();
    let count = languages.len();
    let (codes, names): (Vec<_>, Vec<_>) = languages.iter().copied().unzip();
    let mut code = format!(
        "pub static CODES: [&str; {count}] = {codes:?};\npub static NAMES: [&str; {count}] = {names:?};\n"
    );
    for (i, (key, _)) in texts[0].iter().enumerate() {
        let row: Vec<_> = texts
            .iter()
            .zip(&codes)
            .map(|(text, language)| {
                assert!(
                    text.len() == texts[0].len() && text[i].0 == *key,
                    "{language}: {key}"
                );
                &text[i].1
            })
            .collect();
        code += &format!("#[allow(dead_code)]\npub static {key}: [&str; {count}] = {row:?};\n");
    }
    std::fs::write(out.join("lang.rs"), code).unwrap();
}
