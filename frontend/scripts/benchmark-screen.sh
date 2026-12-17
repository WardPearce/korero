#!/usr/bin/env bash
# Compare the local pipeline with the GPUI reference under the same synthetic GL load.
set -euo pipefail

root="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
reference="${1:-feature/rust-gpui-client}"
fixture="$(mktemp -d)"
trap 'rm -rf -- "$fixture"' EXIT
relative="frontend/src-tauri/crates/korero-screen"
current="$root/$relative"
baseline="$fixture/$relative"
mkdir -p "$(dirname "$baseline")"
git -C "$root" archive "$reference" frontend-rust/crates/korero-screen |
  tar -x --strip-components=2 -C "$(dirname "$baseline")"
ln -s "$root/backend" "$root/sdk" "$fixture/"
rm -- "$baseline/tests/backend.rs"
cp -r "$current/tests/support" "$current/tests/benchmark.rs" "$baseline/tests/"
# Give both pipelines the same SDK and backend fixture. Preserve the reference media code.
cp "$current/src/signaling.rs" "$baseline/src/signaling.rs"
sed -i '/^korero-client = /d' "$baseline/Cargo.toml"
sed -i 's/pub use signaling::Room;/pub use signaling::{Room, RoomKey, Signaling};/' "$baseline/src/lib.rs"
sed -i 's/, FrameFormat//; /format: FrameFormat::Bgra,/d' "$baseline/tests/benchmark.rs"
sed -i 's/codec: Some(Codec::H264)/codec: Codec::H264/' "$baseline/tests/benchmark.rs"

run() {
  env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 KORERO_PRIVATE_BENCHMARK_DISPLAY=1 \
    xvfb-run -a -s '-screen 0 1920x1080x24' cargo test --release --manifest-path "$1" \
    -p korero-screen --test benchmark -- --ignored --nocapture
}

printf 'Reference %s\n' "$reference"
run "$baseline/Cargo.toml"
printf 'Working tree\n'
run "$root/frontend/src-tauri/Cargo.toml"
