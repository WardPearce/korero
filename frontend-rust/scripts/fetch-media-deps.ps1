#Requires -Version 7.4

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true

if (!$IsWindows) {
    throw 'Use scripts/fetch-media-deps.sh on Linux or macOS.'
}

$root = Split-Path -Parent $PSScriptRoot
$destination = if ($env:KORERO_MEDIA_DEPS) {
    [IO.Path]::GetFullPath($env:KORERO_MEDIA_DEPS)
} else {
    Join-Path $root 'third_party/media'
}

$release = '140.7339.2.0'
$asset = 'libwebrtc-win-x64.7z'
$sha256 = '10b95069dc22cf6a60e9818cbcbb6a1d5698473e9ac4ce679e1258b97be58910'
$releaseStamp = "$release-$asset-$sha256"
$webrtc = Join-Path $destination 'libwebrtc'
$staging = Join-Path $destination ('.fetch-' + [Guid]::NewGuid())

function Install-MediaDirectory($source, $target) {
    if (Test-Path -LiteralPath $target) {
        Remove-Item -LiteralPath $target -Recurse -Force
    }
    [IO.Directory]::Move($source, $target)
}

function Install-MediaSource($name, $url, $commit) {
    $target = Join-Path $destination $name
    if (Test-Path -LiteralPath (Join-Path $target '.git')) {
        $head = & {
            $PSNativeCommandUseErrorActionPreference = $false
            git -C $target rev-parse --verify --quiet HEAD
        }
        if ($head -eq $commit -and (Test-Path -LiteralPath (Join-Path $target 'src'))) {
            return
        }
    }

    $source = Join-Path $staging $name
    $null = New-Item -ItemType Directory -Path $source
    git -C $source init -q
    git -C $source fetch -q --depth 1 $url $commit
    git -C $source -c advice.detachedHead=false checkout -q FETCH_HEAD
    Install-MediaDirectory $source $target
}

$null = New-Item -ItemType Directory -Path $staging -Force
try {
    $stampPath = Join-Path $webrtc '.release'
    if (!(Test-Path -LiteralPath (Join-Path $webrtc 'lib/webrtc.lib')) -or
        !(Test-Path -LiteralPath (Join-Path $webrtc 'include')) -or
        !(Test-Path -LiteralPath $stampPath) -or
        (Get-Content -LiteralPath $stampPath -Raw).Trim() -ne $releaseStamp) {
        $sevenZip = (Get-Command 7z.exe -ErrorAction SilentlyContinue).Source
        if (!$sevenZip) {
            $sevenZip = Join-Path $env:ProgramFiles '7-Zip/7z.exe'
        }
        if (!(Test-Path -LiteralPath $sevenZip)) {
            throw 'Install 7-Zip or add 7z.exe to PATH.'
        }

        $archive = Join-Path $staging $asset
        $extracted = Join-Path $staging 'libwebrtc'
        Write-Host "Downloading $asset ($release)..."
        Invoke-WebRequest -Uri "https://github.com/crow-misia/libwebrtc-bin/releases/download/$release/$asset" `
            -OutFile $archive -MaximumRetryCount 3
        if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $sha256) {
            throw "Checksum mismatch for $asset."
        }
        & $sevenZip x -y -bso0 -bsp0 "-o$extracted" $archive 'include/*' 'release/webrtc.lib' 'NOTICE' 'VERSION'
        Rename-Item -LiteralPath (Join-Path $extracted 'release') -NewName 'lib'
        Set-Content -LiteralPath (Join-Path $extracted '.release') -Value $releaseStamp
        Install-MediaDirectory $extracted $webrtc
    }

    # Keep these commits in sync with fetch-media-deps.sh.
    Install-MediaSource libmediasoupclient https://github.com/versatica/libmediasoupclient.git e345bc4720b8d7cf679e95bde93913969c9cd01d
    Install-MediaSource libsdptransform https://github.com/ibc/libsdptransform.git e33aba7005c563286b19a8c90b9520a4384cc259
} finally {
    Remove-Item -LiteralPath $staging -Recurse -Force
}

Write-Host "Media dependencies are in $destination"
