//! Gives augur-app.exe its file icon and version info when building for Windows, with the resource
//! script the launcher's build.rs writes too (crates/shared/windows_resources.rs). If zig can't be
//! run, the build carries on without the icon and prints a warning.
//!
//! `assets/augur.ico` holds `assets/icon-256.png` at 16, 24, 32, 48, 64 and 256 px. It was made with
//! Pillow: `Image.open(png).convert("RGBA").save(ico, sizes=[(s, s) for s in (16, 24, 32, 48, 64, 256)])`.

use std::env;

#[path = "../shared/windows_resources.rs"]
mod windows_resources;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../shared/windows_resources.rs");
    println!("cargo:rerun-if-changed=assets/augur.ico");
    println!("cargo:rerun-if-env-changed=ZIG");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match windows_resources::compile(&["assets", "augur.ico"], "augur", "augur-app.exe") {
        Ok(res) => println!("cargo:rustc-link-arg-bins={}", res.display()),
        Err(reason) => println!("cargo:warning=augur-app.exe gets no icon or version info: {reason}"),
    }
}
