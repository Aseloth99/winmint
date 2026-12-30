//! Libraries are looked for in Windows' own folder only, never beside the program.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}
