#[test]
fn desktop_and_helper_versions_match() {
    let version = env!("CARGO_PKG_VERSION");
    assert!(include_str!("../deploy/Info.plist").contains(&format!(
        "<key>CFBundleShortVersionString</key><string>{version}</string>"
    )));
    assert!(
        include_str!("../deploy/macos/Cargo.toml")
            .lines()
            .any(|line| line == format!("version = \"{version}\""))
    );
}
