#!/usr/bin/env bash
# Packages a release build as deb, rpm and AppImage in dist/. Run from anywhere after
# `cargo build --locked --release -p korero-gpui`:
#
#   scripts/package-linux.sh 1.2.3
#
# Needs patchelf, curl, nfpm (or NFPM pointing at it) and the GStreamer plug-ins the AppImage
# should bundle. Set CARGO_TARGET_DIR if the build used one. Set LINUXDEPLOY_DIR to reuse
# downloaded linuxdeploy tools.
set -euo pipefail

version="${1:?usage: package-linux.sh <version>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
release="${CARGO_TARGET_DIR:-$root/target}/release"
dist="$root/dist"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cd "$root"

# The app folder: the binary finds assets/ next to itself and loads sherpa-onnx from $ORIGIN.
stage="$work/korero-gpui"
mkdir -p "$stage/licenses"
install -m 755 "$release/korero-gpui" "$stage/"
strip --strip-debug "$stage/korero-gpui"
# sherpa-onnx also adds an rpath to the build directory; keep only $ORIGIN.
patchelf --set-rpath '$ORIGIN' "$stage/korero-gpui"
for lib in libsherpa-onnx-c-api.so libonnxruntime.so; do
  install -m 644 "$release/$lib" "$stage/"
done
cp -r assets "$stage/"
cp ../LICENSE "$stage/"
scripts/collect-licenses.sh "$stage/licenses"

mkdir -p "$dist"
rm -f "$dist"/*.deb "$dist"/*.rpm "$dist"/*.AppImage
cp packaging/linux/* "$work/"
export KORERO_VERSION="$version"
for packager in deb rpm; do
  (cd "$work" && "${NFPM:-nfpm}" package --config nfpm.yaml --packager "$packager" --target "$dist/")
done

# The AppImage bundles GStreamer and its plug-ins, because it can't declare dependencies.
tools="${LINUXDEPLOY_DIR:-$work/tools}"
mkdir -p "$tools"
fetch() { # file url
  [ -x "$tools/$1" ] || { curl -fsSL --retry 3 -o "$tools/$1" "$2" && chmod +x "$tools/$1"; }
}
fetch linuxdeploy-x86_64.AppImage \
  https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage
fetch linuxdeploy-plugin-gstreamer.sh \
  https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gstreamer/master/linuxdeploy-plugin-gstreamer.sh

appdir="$work/AppDir"
mkdir -p "$appdir/usr/bin"
cp -r "$stage/assets" "$stage/LICENSE" "$stage/licenses" "$appdir/usr/bin/"
export APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 LINUXDEPLOY_OUTPUT_VERSION="$version"
export PATH="$tools:$PATH" LD_LIBRARY_PATH="$stage${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
(
  cd "$work"
  linuxdeploy-x86_64.AppImage --appdir "$appdir" \
    --executable "$stage/korero-gpui" \
    --library "$stage/libonnxruntime.so" \
    --desktop-file "$root"/packaging/linux/chat.korero.gpui.desktop \
    --icon-file "$root"/packaging/linux/chat.korero.gpui.png \
    --plugin gstreamer --output appimage
)
mv "$work"/*.AppImage "$dist/korero-gpui-$version-x86_64.AppImage"

ls -l "$dist"
