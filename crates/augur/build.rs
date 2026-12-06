//! Gives augur-app.exe its file icon and version info when building for Windows.
//!
//! The resource script is compiled with the resource compiler built into zig
//! (`zig rc`), and the resulting .res file is linked into the exe. If zig can't
//! be run, the build carries on without the icon and prints a warning.
//!
//! `assets/augur.ico` holds `assets/icon-256.png` at 16, 24, 32, 48, 64 and 256 px. It was made with
//! Pillow: `Image.open(png).convert("RGBA").save(ico, sizes=[(s, s) for s in (16, 24, 32, 48, 64, 256)])`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/augur.ico");
    println!("cargo:rerun-if-env-changed=ZIG");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    match compile_resources() {
        Ok(res) => println!("cargo:rustc-link-arg-bins={}", res.display()),
        Err(reason) => println!("cargo:warning=augur-app.exe gets no icon or version info: {reason}"),
    }
}

fn compile_resources() -> Result<PathBuf, String> {
    let out_dir = PathBuf::from(env::var("OUT_DIR").map_err(|e| e.to_string())?);
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let version = env::var("CARGO_PKG_VERSION").map_err(|e| e.to_string())?;
    let ico = manifest_dir.join("assets").join("augur.ico");

    let rc = out_dir.join("augur.rc");
    let res = out_dir.join("augur.res");
    fs::write(&rc, resource_script(&ico, &version)).map_err(|e| format!("writing {}: {e}", rc.display()))?;

    let zig = env::var("ZIG").unwrap_or_else(|_| "zig".to_string());
    let output = Command::new(&zig)
        .arg("rc")
        .arg("/fo")
        .arg(&res)
        .arg(&rc)
        .output()
        .map_err(|e| format!("could not run `{zig} rc`: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "`{zig} rc` failed ({}): {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(res)
}

/// A path as an rc string: forward slashes, so no backslash escaping is needed.
fn rc_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").replace('"', "\"\"")
}

fn resource_script(ico: &Path, version: &str) -> String {
    let mut parts = version.split(['.', '-', '+']).map(|p| p.parse::<u16>().unwrap_or(0));
    let (major, minor, patch) =
        (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let numeric = format!("{major},{minor},{patch},0");
    let ico = rc_path(ico);
    format!(
        r#"1 ICON "{ico}"

1 VERSIONINFO
FILEVERSION {numeric}
PRODUCTVERSION {numeric}
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "Augur"
            VALUE "FileDescription", "Augur"
            VALUE "FileVersion", "{version}"
            VALUE "LegalCopyright", "Augur contributors"
            VALUE "OriginalFilename", "augur-app.exe"
            VALUE "ProductName", "Augur"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    )
}
