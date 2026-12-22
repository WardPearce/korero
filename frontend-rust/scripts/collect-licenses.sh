#!/usr/bin/env bash
# Copies the third-party notices for the bundled native libraries into the given directory.
# The sherpa-onnx and ONNX Runtime versions match the runtime bundled by sherpa-onnx-sys 1.13.8.
set -euo pipefail

out="${1:?usage: collect-licenses.sh <directory>}"
root="$(cd "$(dirname "$0")/.." && pwd)"
media="${KORERO_MEDIA_DEPS:-$root/third_party/media}"
mkdir -p "$out"

cp "$media/libwebrtc/NOTICE" "$out/WebRTC-NOTICE.txt"
cp "$media/libmediasoupclient/LICENSE" "$out/libmediasoupclient-LICENSE.txt"
cp "$media/libsdptransform/LICENSE" "$out/libsdptransform-LICENSE.txt"

sherpa=https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/v1.13.8
onnx=https://raw.githubusercontent.com/microsoft/onnxruntime/v1.28.2
curl -fsSL --retry 3 -o "$out/sherpa-onnx-LICENSE.txt" "$sherpa/LICENSE"
curl -fsSL --retry 3 -o "$out/onnxruntime-LICENSE.txt" "$onnx/LICENSE"
curl -fsSL --retry 3 -o "$out/onnxruntime-ThirdPartyNotices.txt" "$onnx/ThirdPartyNotices.txt"
