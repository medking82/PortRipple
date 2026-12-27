#!/bin/sh
# Run from the repository root on a Mac with Apple silicon:
#   sh deploy/macos/package.sh OUT
# Builds PortRipple-macOS-arm64.zip and .pkg in OUT. The signature is ad hoc.
set -eu
repo=$PWD
mkdir -p "$1"
out=$(cd "$1" && pwd)
target=${CARGO_TARGET_DIR:-target}
# The menu is built from another folder, so both builds need the whole path.
case $target in
  /*) ;;
  *) target=$repo/$target ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
CARGO_TARGET_DIR=$target cargo build --release --locked
(cd deploy/macos && CARGO_TARGET_DIR=$target cargo build --release --locked)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app=$work/root/PortRipple.app
contents=$app/Contents
mkdir -p "$contents/MacOS" "$contents/Resources" "$contents/Helpers"
cp "$target/release/PortRippleMenu" "$contents/Helpers/"
cp assets/PortRipple.icns LICENSE src/desktop/fonts/OFL.txt "$contents/Resources/"
cp deploy/Info.plist "$contents/"
cp "$target/release/portripple" "$contents/MacOS/"
ln -s portripple "$contents/MacOS/yubiswitch"
codesign --force --sign - "$contents/Helpers/PortRippleMenu"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
(cd "$work/root" && ditto -ck --zlibCompressionLevel 9 --keepParent PortRipple.app "$out/PortRipple-macOS-arm64.zip")
pkgbuild --analyze --root "$work/root" "$work/components.plist" >/dev/null
plutil -replace 0.BundleIsRelocatable -bool NO "$work/components.plist"
pkgbuild --root "$work/root" --component-plist "$work/components.plist" --scripts deploy/macos/scripts \
  --identifier io.github.medking82.PortRipple --version "$version" --install-location /Applications \
  "$out/PortRipple-macOS-arm64.pkg"
