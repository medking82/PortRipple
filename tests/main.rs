//! All integration tests are one program, so that they run at the same time and link once.
mod agent;
#[cfg(unix)]
mod common;
mod computers;
mod connect;
mod discovery;
mod failover;
mod folders;
mod font_coverage;
mod menu;
mod messages;
mod mount;
mod mount_macos;
mod robustness;
mod take;
mod transfers;
mod versions;

#[test]
fn every_test_file_is_listed() {
    let list = include_str!("main.rs");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    for file in std::fs::read_dir(dir).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        if let Some(name) = name.strip_suffix(".rs").filter(|n| *n != "main") {
            assert!(list.contains(&format!("\nmod {name};")), "{name}");
        }
    }
}
