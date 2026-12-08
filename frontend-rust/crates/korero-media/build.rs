//! Compiles libmediasoupclient, libsdptransform and the engine against the prebuilt libwebrtc.
//!
//! The dependencies come from `scripts/fetch-media-deps.sh` (or `KORERO_MEDIA_DEPS`). All C++ must
//! be compiled by `tools/clang++`, which `.cargo/config.toml` sets as `CXX`: libwebrtc bundles
//! Chromium's libc++, and every C++ object in the binary has to use that same library.

use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let workspace = manifest.join("../..").canonicalize().unwrap();
    println!("cargo:rerun-if-env-changed=KORERO_MEDIA_DEPS");
    let deps = std::env::var_os("KORERO_MEDIA_DEPS").map(PathBuf::from).unwrap_or_else(|| workspace.join("third_party/media"));
    let webrtc = deps.join("libwebrtc");
    let mediasoup = deps.join("libmediasoupclient");
    let sdp = deps.join("libsdptransform");
    for required in [webrtc.join("lib"), mediasoup.join("src"), sdp.join("src"), deps.join("libcxx/__config")] {
        if !required.exists() {
            panic!(
                "\n\nkorero-media: {} is missing.\nRun `scripts/fetch-media-deps.sh` in frontend-rust, or build without voice: \
                 `cargo build --no-default-features`.\n\n",
                required.display()
            );
        }
    }
    let compiler = std::env::var("CXX").unwrap_or_default();
    if !compiler.ends_with("tools/clang++") {
        println!("cargo:warning=CXX is {compiler:?}, not tools/clang++; linking against libwebrtc will likely fail");
    }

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
        .include(&workspace.join("crates"))
        .include(mediasoup.join("include"))
        .include(sdp.join("include"))
        .include(webrtc.join("include"))
        .include(webrtc.join("include/third_party/abseil-cpp"))
        // Third-party sources; their warnings aren't ours to fix.
        .warnings(false);
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => {
            build.define("WEBRTC_POSIX", None).define("WEBRTC_LINUX", None);
        }
        Ok("macos") => {
            build.define("WEBRTC_POSIX", None).define("WEBRTC_MAC", None);
        }
        Ok(other) => panic!("korero-media doesn't support {other} yet"),
        Err(_) => {}
    }
    build.compile("korero-media");

    println!("cargo:rustc-link-search=native={}", webrtc.join("lib").display());
    // Linked into the final binary rather than copied into this crate's rlib (80 MB).
    println!("cargo:rustc-link-lib=static:-bundle=webrtc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        for lib in ["dl", "pthread", "m"] {
            println!("cargo:rustc-link-lib={lib}");
        }
    }
    for path in ["src/ffi.rs", "cxx/engine.hpp", "cxx/engine.cpp", "cxx/webrtc_missing.cc"] {
        println!("cargo:rerun-if-changed={path}");
    }
}
