//! Puts the installer of the backup disc (crates/wm-setup) into the exe. A release build needs it; a development build
//! goes on without and cannot make discs.
use std::path::PathBuf;

fn main() {
    // (the helper runs with administrator rights: a library lying beside the program must not come in with it)
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    let at = std::env::var_os("WINMINT_SETUP_EXE").map_or_else(|| PathBuf::from("../target/release/WinMintKur.exe"), PathBuf::from);
    println!("cargo:rerun-if-env-changed=WINMINT_SETUP_EXE");
    println!("cargo:rerun-if-changed={}", at.display());
    let exe = std::fs::read(&at).unwrap_or_default();
    let release = std::env::var("PROFILE").is_ok_and(|p| p == "release");
    assert!(!(release && exe.is_empty()), "build the installer first: cargo build --release -p wm-setup");
    let to = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("WinMintKur.bin");
    std::fs::write(to, exe).expect("the installer is copied");
    tauri_build::build()
}
