use std::path::{Path, PathBuf};

pub fn resolve(home: &Path) -> PathBuf {
    let current = home.join(".portripple");
    let old = home.join(".yubiswitch");
    if matches!(current.try_exists(), Ok(false)) && !current.is_symlink() && old.is_dir() {
        old
    } else {
        current
    }
}
pub fn default_dir() -> std::io::Result<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .filter(|v| v.is_absolute())
        .ok_or_else(|| std::io::Error::other("Missing home directory"))?;
    Ok(resolve(&home))
}
