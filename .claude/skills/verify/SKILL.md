---
name: verify
description: Check a PortRipple change in the running program before calling it done. Use after changing sharing, pairing, connections, mounts, the interface or packaging.
---

Run the rows that match the diff.

| Change | Check |
|---|---|
| Any code | `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked` |
| Code used without the desktop | `cargo test --locked --no-default-features` |
| Interface or text | `cargo build --locked --features visual-tests`, then `YS_PREVIEW=<temporary directory>/x.png YS_VIEW=<view> YS_SIZE=1100x760 target/debug/portripple gui <absolute private temporary directory>`. It saves a picture and exits. The views are in `src/desktop/mod.rs` |
| Security key | `PORTRIPPLE_TEST_VID=<id> PORTRIPPLE_TEST_PID=<id> cargo test --locked --test integration discovery -- --ignored`. It needs an idle key; ask first |
| Packages | macOS: the steps in `.github/workflows/ci.yml`. Linux: `deploy/linux/appimage.sh`. Windows: `deploy/windows/setup.nsi` |

1. Look at the pictures at 1100x760 and 620x700, in Chinese and one long language. The file `language` in `DIR` sets the language; the codes are in `src/desktop/lang/languages.txt`. Some views list the real USB devices of this computer, so do not commit or publish the pictures.
2. The tests replace ssh and the other computer with stand-ins. For pairing, connections, mounts and USB, also use two real computers, or say that this was not done.
3. Try to break it: drop the network during a copy, pair with a used code, pause the share while it is in use, connect twice.
4. Use a temporary directory for `DIR`, never `~/.portripple`. `DIR` does not isolate `~/.ssh`: a normal build opens the saved connections again, and pairing changes `authorized_keys`. Use a test account or another computer for that, or ask first. Do not take a device or a share that somebody is using.
5. `visual-tests` skips updates and saved connections, so those need a normal build and the care in step 4.
6. Report the commit, the commands, what you saw, and each system you did not check.
