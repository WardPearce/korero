//! Compiles libmediasoupclient, libsdptransform and the engine against the prebuilt libwebrtc.
//!
//! The dependency fetch scripts use Chromium's libc++ on Unix and the MSVC STL on Windows.
//! `.cargo/config.toml` selects matching compilers for this bridge and the cxx runtime.

use std::path::{Path, PathBuf};

fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    let (fetch, archive) = match os.as_str() {
        "linux" | "macos" => ("scripts/fetch-media-deps.sh", "libwebrtc.a"),
        "windows" if std::env::var("TARGET").as_deref() == Ok("x86_64-pc-windows-msvc") => {
            ("pwsh -File scripts/fetch-media-deps.ps1", "webrtc.lib")
        }
        _ => panic!("korero-media doesn't support target {}", std::env::var("TARGET").unwrap()),
    };
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace = manifest.parent().unwrap().parent().unwrap();
    println!("cargo:rerun-if-env-changed=KORERO_MEDIA_DEPS");
    let deps = std::env::var_os("KORERO_MEDIA_DEPS").map(PathBuf::from).unwrap_or_else(|| workspace.join("third_party/media"));
    let webrtc = deps.join("libwebrtc");
    let mediasoup = deps.join("libmediasoupclient");
    let sdp = deps.join("libsdptransform");
    let archive = webrtc.join("lib").join(archive);
    let mut required = vec![archive.clone(), webrtc.join("include"), mediasoup.join("src"), sdp.join("src")];
    if os != "windows" {
        required.push(deps.join("libcxx/__config"));
        let compiler = std::env::var("CXX").unwrap_or_default();
        if !compiler.ends_with("tools/clang++") {
            println!("cargo:warning=CXX is {compiler:?}, not tools/clang++; linking against libwebrtc will likely fail");
        }
    }
    for required in required {
        if !required.exists() {
            panic!(
                "\n\nkorero-media: {} is missing.\nRun `{fetch}` in frontend-rust, or build without voice: \
                 `cargo build --no-default-features`.\n\n",
                required.display()
            );
        }
    }
    println!("cargo:rerun-if-changed={}", archive.display());

    let sources = |dir: &Path| -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == "cpp")).collect();
        files.sort();
        files
    };

    let mut build = cxx_build::bridge("src/ffi.rs");
    build
        .std("c++20")
        .files(sources(&mediasoup.join("src")))
        .files(sources(&mediasoup.join("src/sdp")))
        .files(sources(&sdp.join("src")))
        .file("cxx/engine.cpp")
        .file("cxx/webrtc_missing.cc")
        .include(workspace.join("crates"))
        .include(mediasoup.join("include"))
        .include(sdp.join("include"))
        .include(webrtc.join("include"))
        .include(webrtc.join("include/third_party/abseil-cpp"))
        // Third-party sources; their warnings aren't ours to fix.
        .warnings(false);
    match os.as_str() {
        "linux" => {
            build.define("WEBRTC_POSIX", None).define("WEBRTC_LINUX", None);
        }
        "macos" => {
            build.define("WEBRTC_POSIX", None).define("WEBRTC_MAC", None);
        }
        "windows" => {
            build.flag("/EHsc").define("WEBRTC_WIN", None).define("NOMINMAX", None).define("WIN32_LEAN_AND_MEAN", None);
        }
        _ => unreachable!(),
    }
    build.compile("korero-media");

    println!("cargo:rustc-link-search=native={}", webrtc.join("lib").display());
    // Linked into the final binary rather than copied into this crate's rlib (80 MB).
    println!("cargo:rustc-link-lib=static:-bundle=webrtc");
    let libraries: &[&str] = match os.as_str() {
        "linux" => &["dl", "pthread", "m"],
        // WASAPI and WebRTC's Windows socket and timing code. The archive also names several
        // SDK libraries in its COFF linker directives, including ole32 and ws2_32.
        "windows" => &["amstrmid", "dmoguids", "iphlpapi", "msdmo", "winmm", "wmcodecdspuuid"],
        _ => &[],
    };
    for lib in libraries {
        println!("cargo:rustc-link-lib={lib}");
    }
    for path in ["src/ffi.rs", "cxx/engine.hpp", "cxx/engine.cpp", "cxx/webrtc_missing.cc"] {
        println!("cargo:rerun-if-changed={path}");
    }
}
