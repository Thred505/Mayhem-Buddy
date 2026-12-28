//! Gives augur.exe, the launcher, Augur's icon and version info when building for Windows: the
//! file people download and double-click. The resource script is shared with the app
//! (crates/shared/windows_resources.rs) and compiled with `zig rc`; without zig the build carries on
//! without them.

use std::env;

#[path = "../shared/windows_resources.rs"]
mod windows_resources;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../shared/windows_resources.rs");
    println!("cargo:rerun-if-changed=../augur/assets/augur.ico");
    println!("cargo:rerun-if-env-changed=ZIG");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // The app's icon: one Augur, one icon.
    match windows_resources::compile(&["..", "augur", "assets", "augur.ico"], "launcher", "augur.exe") {
        Ok(res) => println!("cargo:rustc-link-arg-bins={}", res.display()),
        Err(reason) => println!("cargo:warning=augur.exe gets no icon or version info: {reason}"),
    }
}
