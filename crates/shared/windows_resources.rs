//! The Windows resource script of both exes, augur-app.exe and augur.exe (the launcher): Augur's icon and
//! version info, compiled with the resource compiler built into zig (`zig rc`) into a .res file that
//! is linked into the exe. Each exe's build.rs includes this file with `#[path]`: build scripts can't
//! share a crate cheaply.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

/// Writes `<name>.rc` into OUT_DIR for `exe`, with the icon at `ico` (parts of a path relative to the
/// crate's folder, CARGO_MANIFEST_DIR), compiles it to `<name>.res` and gives that file's path.
pub fn compile(ico: &[&str], name: &str, exe: &str) -> Result<PathBuf, String> {
    let out_dir = PathBuf::from(env::var("OUT_DIR").map_err(|e| e.to_string())?);
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
    let version = env::var("CARGO_PKG_VERSION").map_err(|e| e.to_string())?;
    let ico = ico.iter().fold(manifest_dir, |path, part| path.join(part));

    let rc = out_dir.join(format!("{name}.rc"));
    let res = out_dir.join(format!("{name}.res"));
    fs::write(&rc, resource_script(&ico, &version, exe))
        .map_err(|e| format!("writing {}: {e}", rc.display()))?;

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

fn resource_script(ico: &Path, version: &str, exe: &str) -> String {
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
            VALUE "OriginalFilename", "{exe}"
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
