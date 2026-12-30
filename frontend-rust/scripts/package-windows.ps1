# Packages a Windows release build as a portable zip and an NSIS installer in dist/. Run after
#   cargo build --locked --release --target x86_64-pc-windows-msvc -p korero-gpui --no-default-features --features voice
# with makensis on PATH:
#   ./scripts/package-windows.ps1 -Version 1.2.3
param([Parameter(Mandatory)][string]$Version)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

$root = Split-Path -Parent $PSScriptRoot
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
$release = Join-Path $targetDir 'x86_64-pc-windows-msvc/release'
$dist = Join-Path $root 'dist'
$name = "korero-gpui-$Version-windows-x64"
$stage = Join-Path ([IO.Path]::GetTempPath()) $name

Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path $stage, $dist -Force | Out-Null
Copy-Item -LiteralPath "$release/korero-gpui.exe", "$release/sherpa-onnx-c-api.dll", `
  "$release/onnxruntime.dll", "$release/onnxruntime_providers_shared.dll" -Destination $stage
Copy-Item -LiteralPath (Join-Path $root 'assets') -Destination $stage -Recurse
Copy-Item -LiteralPath (Join-Path $root '../LICENSE') -Destination $stage

# Mirrors scripts/collect-licenses.sh.
$media = if ($env:KORERO_MEDIA_DEPS) { $env:KORERO_MEDIA_DEPS } else { Join-Path $root 'third_party/media' }
$licenses = Join-Path $stage 'licenses'
New-Item -ItemType Directory -Path $licenses | Out-Null
Copy-Item -LiteralPath "$media/libwebrtc/NOTICE" -Destination "$licenses/WebRTC-NOTICE.txt"
Copy-Item -LiteralPath "$media/libmediasoupclient/LICENSE" -Destination "$licenses/libmediasoupclient-LICENSE.txt"
Copy-Item -LiteralPath "$media/libsdptransform/LICENSE" -Destination "$licenses/libsdptransform-LICENSE.txt"
$sherpa = 'https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/v1.13.8'
$onnx = 'https://raw.githubusercontent.com/microsoft/onnxruntime/v1.28.2'
Invoke-WebRequest -Uri "$sherpa/LICENSE" -OutFile "$licenses/sherpa-onnx-LICENSE.txt" -MaximumRetryCount 3
Invoke-WebRequest -Uri "$onnx/LICENSE" -OutFile "$licenses/onnxruntime-LICENSE.txt" -MaximumRetryCount 3
Invoke-WebRequest -Uri "$onnx/ThirdPartyNotices.txt" -OutFile "$licenses/onnxruntime-ThirdPartyNotices.txt" -MaximumRetryCount 3

$zip = Join-Path $dist "$name.zip"
Remove-Item -LiteralPath $zip -Force -ErrorAction SilentlyContinue
Compress-Archive -Path $stage -DestinationPath $zip

# VIProductVersion needs four numbers, so drop any pre-release suffix.
$numeric = ($Version -split '[-+]')[0]
$setup = Join-Path $dist "$name.exe"
makensis /V2 "/DVERSION=$Version" "/DFILE_VERSION=$numeric.0" "/DSOURCE=$stage" "/DOUTFILE=$setup" `
  (Join-Path $root 'packaging/windows/installer.nsi')

Get-ChildItem $dist
