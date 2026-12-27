#!/bin/bash
# Makes all release files on x86_64 Linux. Run from the repository root, with
# nothing uncommitted:
#   APPIMAGE_RUNTIME=FILE [SIGNING_KEY=FILE] bash deploy/release/pack.sh IN OUT
# IN holds what other computers build from the same commit:
#   win/portripple.exe               cargo build --release --locked, on Windows
#   mac/PortRipple-macOS-arm64.*     sh deploy/macos/package.sh OUT, on a Mac
# OUT/Release.*.md, if present, is listed in SHA256SUMS. Without SIGNING_KEY no
# update.bin is made. Needs cargo, docker, dpkg-deb, mksquashfs, strings and zip.
# APPIMAGE_RUNTIME is the file whose hash deploy/linux/appimage.sh names.
set -euo pipefail
in=$(cd "$1" && pwd)
mkdir -p "$2"
out=$(cd "$2" && pwd)
runtime=${APPIMAGE_RUNTIME:?}
# Signing happens in OUT, so a relative path is resolved now.
key=
if [ -n "${SIGNING_KEY:-}" ]; then
  key=$(realpath -e -- "$SIGNING_KEY")
fi
repo=$PWD
export LC_ALL=C
umask 022
[ -z "$(git status --porcelain)" ]
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
chmod 755 "$work"

cargo build --release --locked
program=$repo/target/release/portripple
[ "$("$program" --version)" = "PortRipple $version" ]
sh deploy/release/check-libraries.sh "$program" deploy/linux/control

# The documents that each package carries.
documents="LICENSE SECURITY.md README.md README.ja.md README.ko.md README.zh-CN.md README.zh-TW.md"
mkdir "$work/doc"
git archive HEAD $documents docs | tar x -C "$work/doc"
cp src/desktop/fonts/OFL.txt "$work/doc/"

# Debian package
deb=$work/deb
install -Dm755 "$program" "$deb/usr/bin/portripple"
ln -s portripple "$deb/usr/bin/yubiswitch"
install -Dm644 deploy/linux/portripple.desktop "$deb/usr/share/applications/portripple.desktop"
install -Dm644 assets/PortRipple.png "$deb/usr/share/icons/hicolor/512x512/apps/portripple.png"
mkdir -p "$deb/usr/share/doc/portripple" "$deb/DEBIAN"
cp -r "$work/doc/." "$deb/usr/share/doc/portripple/"
cat LICENSE src/desktop/fonts/OFL.txt > "$deb/usr/share/doc/portripple/copyright"
sed "s/@VERSION@/$version/" deploy/linux/control > "$deb/DEBIAN/control"
dpkg-deb --root-owner-group -Zxz -z9 -Sextreme -b "$deb" "$out/PortRipple-Ubuntu-amd64.deb"

# archive and AppImage
mkdir "$work/tar"
cp -r "$work/doc/." "$program" "$work/tar/"
tar --owner=0 --group=0 -C "$work/tar" -I "gzip -9" -cf "$out/PortRipple-Ubuntu-x64.tar.gz" \
  portripple OFL.txt $documents docs
sh deploy/linux/appimage.sh "$program" "$runtime" "$out/PortRipple-x86_64.AppImage"

# Windows
win=$work/win
mkdir "$win"
cp "$in/win/portripple.exe" deploy/windows/PortRipple.ico deploy/windows/setup.nsi "$win/"
cp -r "$work/doc/." "$win/"
rm -f "$out/PortRipple-Windows-x64.zip"
(cd "$win" && zip -9qr "$out/PortRipple-Windows-x64.zip" portripple.exe PortRipple.ico OFL.txt $documents docs)
docker run --rm -v "$win:/w" debian:stable-slim sh -ec \
  "apt-get update -qq >/dev/null; apt-get install -y -qq nsis >/dev/null 2>&1; cd /w; makensis -V2 -DVERSION=$version setup.nsi; chown $(id -u):$(id -g) *-Setup.exe"
cp "$win/PortRipple-Windows-x64-Setup.exe" "$out/"
cp "$in"/mac/PortRipple-macOS-arm64.{pkg,zip} "$out/"

# the static program for servers
registry=${CARGO_HOME:-$HOME/.cargo}/registry
mkdir -p "$repo/target/musl" "$work/musl"
docker run --rm -v "$repo:/src:ro" -v "$repo/target/musl:/t" -v "$registry:/usr/local/cargo/registry" \
  -e CARGO_TARGET_DIR=/t rust:latest sh -ec \
  "trap 'chown -R $(id -u):$(id -g) /t' EXIT; rustup target add x86_64-unknown-linux-musl >/dev/null 2>&1; cd /src; cargo build --release --locked --no-default-features --target x86_64-unknown-linux-musl"
cp "$repo/target/musl/x86_64-unknown-linux-musl/release/portripple" "$work/musl/"
cp -r "$work/doc/." "$work/musl/"
tar --owner=0 --group=0 -C "$work/musl" -I "gzip -9" -cf "$out/PortRipple-Linux-musl-x64.tar.gz" \
  portripple $documents docs

cd "$out"
packages=(PortRipple-Linux-musl-x64.tar.gz PortRipple-macOS-arm64.pkg PortRipple-macOS-arm64.zip
  PortRipple-Ubuntu-amd64.deb PortRipple-Ubuntu-x64.tar.gz PortRipple-x86_64.AppImage
  PortRipple-Windows-x64-Setup.exe PortRipple-Windows-x64.zip)
listed=("${packages[@]}")
if [ -n "$key" ]; then
  # update.bin: a 64-byte Ed25519 signature, then the text
  {
    echo "v$version"
    sha256sum "${packages[@]}"
  } > "$work/manifest"
  openssl pkeyutl -sign -rawin -inkey "$key" -in "$work/manifest" -out "$work/signature"
  { printf '\x30\x2a\x30\x05\x06\x03\x2b\x65\x70\x03\x21\x00'; cat "$repo/src/desktop/release.pub"; } > "$work/public.der"
  openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey "$work/public.der" \
    -sigfile "$work/signature" -in "$work/manifest"
  cat "$work/signature" "$work/manifest" > update.bin
  listed+=(update.bin)
fi
for note in Release.*.md; do
  [ -e "$note" ] && listed+=("$note")
done
sha256sum "${listed[@]}" > SHA256SUMS
sha256sum --quiet -c SHA256SUMS
