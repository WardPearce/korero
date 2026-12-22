//! Lets the crate link on Linux systems that have the xkbcommon-x11 runtime library but not its
//! `-devel` package (which provides the unversioned `libxkbcommon-x11.so` the linker looks for).
//! When that's the case, this links a private `libxkbcommon-x11.so` to the runtime library.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(unix)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        link_xkbcommon();
    }
}

#[cfg(unix)]
fn link_xkbcommon() {
    use std::path::{Path, PathBuf};

    let lib_dirs = ["/usr/lib64", "/usr/lib", "/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu"];
    if lib_dirs.iter().any(|dir| Path::new(dir).join("libxkbcommon-x11.so").exists()) {
        return; // The -devel package is installed; nothing to do.
    }
    let Some(runtime) = lib_dirs.iter().map(|dir| Path::new(dir).join("libxkbcommon-x11.so.0")).find(|path| path.exists()) else {
        return; // Let the linker report the missing library.
    };

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("xkbcommon-link");
    std::fs::create_dir_all(&out).unwrap();
    let link = out.join("libxkbcommon-x11.so");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&runtime, &link).unwrap();
    println!("cargo:rustc-link-search=native={}", out.display());
    println!(
        "cargo:warning=libxkbcommon-x11-devel isn't installed; linking against {}",
        runtime.display()
    );
}
