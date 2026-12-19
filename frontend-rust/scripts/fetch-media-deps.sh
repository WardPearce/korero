#!/usr/bin/env bash
# Downloads the native media dependencies into third_party/media (gitignored):
#
# - libwebrtc m140 prebuilt by crow-misia/libwebrtc-bin. It is built with Chromium's libc++
#   (namespace std::__Cr) and bundles it, so every C++ file in the client is compiled against
#   those headers with clang (see crates/korero-media/build.rs and tools/clang++).
# - The libc++ and libc++abi headers at the revisions WebRTC M140 pins. The prebuilt package
#   ships only their `.h` files, not `<string>`, `__config` and the other extensionless headers.
# - libmediasoupclient 3.5.0, which targets m140, and libsdptransform 1.2.10, which it uses.
#
# Every download is pinned to a hash or commit. Run again to repair a partial download.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="${KORERO_MEDIA_DEPS:-$root/third_party/media}"
mkdir -p "$dest"

webrtc_release="140.7339.2.0"
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)  asset="libwebrtc-linux-x64.tar.xz";   sha="eab1f0958ebab6be7c1178d303cda707ef450eb3f2ac1c04a71a3e85cc57ebd8" ;;
  Darwin-arm64)  asset="libwebrtc-macos-arm64.tar.xz"; sha="3654707b3a2fb24261fec1996276753984db50ffdfdc75b97fb0b167116a6ae5" ;;
  Darwin-x86_64) asset="libwebrtc-macos-x64.tar.xz";   sha="f218885efef4a706decc0802cb2890fa0949fcb953b1208f8341108ef59869eb" ;;
  *) echo "No pinned libwebrtc build for $(uname -s)-$(uname -m) yet." >&2; exit 1 ;;
esac

if [ "$(cat "$dest/libwebrtc/.release" 2>/dev/null)" != "$webrtc_release-$asset" ]; then
  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  echo "Downloading $asset ($webrtc_release)…"
  curl -fL --retry 3 -o "$tmp/$asset" "https://github.com/crow-misia/libwebrtc-bin/releases/download/$webrtc_release/$asset"
  echo "$sha  $tmp/$asset" | sha256sum -c - >/dev/null || { echo "Checksum mismatch for $asset" >&2; exit 1; }
  rm -rf "$dest/libwebrtc"
  mkdir -p "$dest/libwebrtc"
  tar -xJf "$tmp/$asset" -C "$dest/libwebrtc"
  echo "$webrtc_release-$asset" > "$dest/libwebrtc/.release"
fi

checkout() { # name url commit
  local dir="$dest/$1"
  if [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null)" != "$3" ]; then
    rm -rf "$dir"
    git init -q "$dir"
    git -C "$dir" fetch -q --depth 1 "$2" "$3"
    git -C "$dir" -c advice.detachedHead=false checkout -q FETCH_HEAD
  fi
}
checkout libmediasoupclient https://github.com/versatica/libmediasoupclient.git e345bc4720b8d7cf679e95bde93913969c9cd01d # 3.5.0
checkout libsdptransform https://github.com/ibc/libsdptransform.git e33aba7005c563286b19a8c90b9520a4384cc259    # 1.2.10

# Gitiles archives aren't byte-stable, so these are pinned by commit rather than by hash.
headers() { # name url commit
  local dir="$dest/$1"
  if [ "$(cat "$dir/.commit" 2>/dev/null)" != "$3" ]; then
    rm -rf "$dir"
    mkdir -p "$dir"
    curl -fsSL --retry 3 "$2/+archive/$3/include.tar.gz" | tar -xz -C "$dir"
    echo "$3" > "$dir/.commit"
  fi
}
headers libcxx https://chromium.googlesource.com/external/github.com/llvm/llvm-project/libcxx adbb4a5210ae2a8a4e27fa6199221156c02a9b1a
headers libcxxabi https://chromium.googlesource.com/external/github.com/llvm/llvm-project/libcxxabi a6c815c69d55ec59d020abde636754d120b402ad

echo "Media dependencies are in $dest"
