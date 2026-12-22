#!/bin/sh
# Run from the repository root with a built x86_64 Linux executable.
set -eu
bin=$1
runtime=$2
out=$3
echo "617aa77314d57c8b8e4fae9c3f0b35af7b30d5529cb69e98f64f92510ed98a46  $runtime" | sha256sum -c -
app=$(mktemp -d)
trap 'rm -rf "$app"' EXIT
install -Dm755 "$bin" "$app/usr/bin/portripple"
ln -s usr/bin/portripple "$app/AppRun"
cp LICENSE deploy/linux/runtime-LICENSE src/desktop/fonts/OFL.txt "$app/"
cp assets/PortRipple.png "$app/portripple.png"
ln -s portripple.png "$app/.DirIcon"
cat > "$app/portripple.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=PortRipple
Exec=portripple
Icon=portripple
Categories=Network;Utility;
Terminal=false
DESKTOP
mksquashfs "$app" "$out.squashfs" -noappend -all-root -comp zstd -Xcompression-level 22 -b 1M -no-progress
cat "$runtime" "$out.squashfs" >"$out"
rm "$out.squashfs"
chmod 755 "$out"
"$out" --version
