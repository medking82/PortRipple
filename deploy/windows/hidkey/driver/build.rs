fn main() -> Result<(), wdk_build::ConfigError> {
    wdk_build::configure_wdk_binary_build()?;
    // wdk-build marks every driver for forced integrity checking, which makes
    // Windows ask for a signature from a root that Microsoft trusts, also in a
    // user-mode driver host. A certificate of the test computer is none. The
    // linker takes the later of the two switches.
    println!("cargo::rustc-cdylib-link-arg=/INTEGRITYCHECK:NO");
    Ok(())
}
