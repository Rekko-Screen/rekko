#!/usr/bin/env bash
# Puts newer PipeWire headers, and pkg-config files for them, in a folder, so
# Rekko can be built on an older Linux (Ubuntu 22.04, PipeWire 0.3.48) and run
# there and on everything newer. Rekko's PipeWire bindings need the newer
# headers to compile; the program still links to the system's own
# libpipewire-0.3.so.0, so a function the older library lacks fails the build
# instead of the user's start-up.
#
#   tools/pipewire-headers.sh <folder>
#   export PKG_CONFIG_PATH=<folder>/pkgconfig:$PKG_CONFIG_PATH
#
# Needs the system's libpipewire-0.3-dev for the library itself. REKKO_SOURCES
# may hold pipewire.tar.bz2 already.
set -euo pipefail

# An absolute path, also for one that doesn't exist yet (macOS's realpath has no -m).
abspath() { case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s\n' "$PWD/$1" ;; esac; }

OUT="$(abspath "$1")"
VERSION=1.0.5
IFS=. read -r major minor micro <<< "$VERSION"

work="$(mktemp -d)"
if [ -n "${REKKO_SOURCES:-}" ] && [ -f "$REKKO_SOURCES/pipewire.tar.bz2" ]; then
  cp "$REKKO_SOURCES/pipewire.tar.bz2" "$work/pipewire.tar.bz2"
else
  curl -fsSL --retry 5 --retry-delay 5 \
    "https://gitlab.freedesktop.org/pipewire/pipewire/-/archive/$VERSION/pipewire-$VERSION.tar.bz2" \
    -o "$work/pipewire.tar.bz2"
fi
mkdir -p "$work/src"
tar xjf "$work/pipewire.tar.bz2" -C "$work/src" --strip-components=1
src="$work/src"

rm -rf "$OUT"
mkdir -p "$OUT/include/spa-0.2" "$OUT/include/pipewire-0.3/pipewire/extensions" "$OUT/pkgconfig"
cp -r "$src/spa/include/spa" "$OUT/include/spa-0.2/"
cp "$src"/src/pipewire/*.h "$OUT/include/pipewire-0.3/pipewire/"
cp "$src"/src/pipewire/extensions/*.h "$OUT/include/pipewire-0.3/pipewire/extensions/"
cp -r "$src/src/pipewire/extensions/session-manager" "$OUT/include/pipewire-0.3/pipewire/extensions/"
sed -e "s/@PIPEWIRE_VERSION_MAJOR@/$major/g" -e "s/@PIPEWIRE_VERSION_MINOR@/$minor/g" \
  -e "s/@PIPEWIRE_VERSION_MICRO@/$micro/g" -e "s/@PIPEWIRE_API_VERSION@/\"0.3\"/g" \
  "$src/src/pipewire/version.h.in" > "$OUT/include/pipewire-0.3/pipewire/version.h"
# Headers meson doesn't install.
rm -f "$OUT/include/pipewire-0.3/pipewire/private.h" "$OUT/include/pipewire-0.3/pipewire/cleanup.h"
find "$OUT/include" -name meson.build -delete

cat > "$OUT/pkgconfig/libspa-0.2.pc" <<PC
Name: libspa
Description: Simple Plugin API (headers $VERSION)
Version: $VERSION
Cflags: -I$OUT/include/spa-0.2 -D_REENTRANT
PC
cat > "$OUT/pkgconfig/libpipewire-0.3.pc" <<PC
Name: libpipewire
Description: PipeWire Interface (headers $VERSION, the system's library)
Version: $VERSION
Requires: libspa-0.2
Libs: -lpipewire-0.3
Cflags: -I$OUT/include/pipewire-0.3 -D_REENTRANT
PC
rm -rf "$work"
echo "PipeWire $VERSION headers in $OUT"
