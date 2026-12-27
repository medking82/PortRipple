#!/bin/sh
# The window loads some libraries while it runs, so ldd does not show them.
# Fails if the program names a library that the Debian package does not require.
set -eu
program=$1
control=$2
depends=" $(sed -n 's/^Depends: //p' "$control" | sed 's/ *([^)]*)//g; s/,/ /g') "
failed=0
for library in $(strings "$program" | grep -oE 'lib[A-Za-z0-9_+-]+\.so(\.[0-9]+)?' | sed 's/\.so.*//' | sort -u); do
  case $library in
    libc | libm) package=libc6 ;;
    libgcc_s) package=libgcc-s1 ;;
    libEGL) package=libegl1 ;;
    libGL) package=libgl1 ;;
    libwayland-client) package=libwayland-client0 ;;
    libwayland-egl) package=libwayland-egl1 ;;
    libX11) package=libx11-6 ;;
    libX11-xcb) package=libx11-xcb1 ;;
    libxcb) package=libxcb1 ;;
    libXcursor) package=libxcursor1 ;;
    libXi) package=libxi6 ;;
    libXrender) package=libxrender1 ;;
    libxkbcommon) package=libxkbcommon0 ;;
    libxkbcommon-x11) package=libxkbcommon-x11-0 ;;
    *)
      echo "$library: name its package here and in $control" >&2
      failed=1
      continue
      ;;
  esac
  case $depends in
    *" $package "*) ;;
    *)
      echo "$library: $control does not require $package" >&2
      failed=1
      ;;
  esac
done
exit $failed
