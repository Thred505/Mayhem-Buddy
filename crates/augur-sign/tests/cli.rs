//! `augur-sign` run as the release job and the user run it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// A test's own folder under the system temp dir, removed when this drops: when the test ends,
/// and when it fails too (the panic unwinds through the drop). It derefs to its path. A folder
/// that can't be removed (a file held open on Windows) stays, and the test isn't failed for it.
#[derive(Debug)]
#[must_use = "the folder goes when this drops"]
struct TempDir(PathBuf);

impl std::ops::Deref for TempDir {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An empty folder under the system temp dir, unique to this test name and process, gone when
/// the guard drops.
fn temp_dir(name: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("augur-sign-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    TempDir(dir)
}

/// Runs the tool with `key` (or nothing) in AUGUR_SIGNING_KEY.
fn run(args: &[&str], key: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_augur-sign"));
    cmd.args(args).env_remove("AUGUR_SIGNING_KEY");
    if let Some(key) = key {
        cmd.env("AUGUR_SIGNING_KEY", key);
    }
    cmd.output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Makes a key pair in `dir`: (the private key file's text, the printed public key).
fn keygen(dir: &Path) -> (String, String) {
    let file = dir.join("key.txt");
    let out = run(&["keygen", file.to_str().unwrap()], None);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let public = text(&out.stdout).lines().last().unwrap().to_string();
    (std::fs::read_to_string(file).unwrap(), public)
}

fn version_tag() -> String {
    format!("v{}", env!("CARGO_PKG_VERSION"))
}

/// A stand-in app: an exe starts with "MZ".
fn fake_exe(dir: &Path) -> PathBuf {
    let exe = dir.join("augur-app.exe");
    std::fs::write(&exe, b"MZ fake app").unwrap();
    exe
}

#[test]
fn keygen_writes_a_private_file_and_prints_only_the_public_key() {
    let dir = temp_dir("keygen");
    let (private, public) = keygen(&dir);
    assert_eq!(public.len(), 64, "{public}");
    assert_eq!(private.trim().len(), 166, "PKCS#8 Ed25519 is 83 bytes");
    assert!(
        private.trim().starts_with("3051020101300506032b657004220420"),
        "PKCS#8 v2, as the CI guard expects"
    );
    // The printed text never holds the private key.
    let out = run(&["keygen", dir.join("second.txt").to_str().unwrap()], None);
    let second = std::fs::read_to_string(dir.join("second.txt")).unwrap();
    assert!(!text(&out.stdout).contains(second.trim()));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("key.txt")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // An existing file is never overwritten.
    let again = run(&["keygen", dir.join("key.txt").to_str().unwrap()], None);
    assert!(!again.status.success());
    assert!(text(&again.stderr).contains("must not exist yet"));
    assert_eq!(std::fs::read_to_string(dir.join("key.txt")).unwrap(), private);
}

#[test]
fn a_manifest_signed_with_the_key_verifies_with_its_public_key_only() {
    let dir = temp_dir("roundtrip");
    let (private, public) = keygen(&dir);
    let exe = fake_exe(&dir);
    let out = run(&["manifest", exe.to_str().unwrap(), &version_tag()], None);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let json = dir.join("augur-app.json");
    std::fs::write(&json, &out.stdout).unwrap();
    assert!(text(&out.stdout).contains(r#""size":11"#));

    let signed = run(&["sign", json.to_str().unwrap()], Some(&private));
    assert!(signed.status.success(), "{}", text(&signed.stderr));
    assert_eq!(std::fs::read_to_string(dir.join("augur-app.json.sig")).unwrap().trim().len(), 128);

    let ok = run(&["verify", json.to_str().unwrap(), "--key", &public], None);
    assert!(ok.status.success(), "{}", text(&ok.stderr));
    // The built-in keys don't trust a key made just now.
    let built_in = run(&["verify", json.to_str().unwrap()], None);
    assert!(!built_in.status.success());
    // A changed manifest fails.
    let changed = text(&out.stdout).replace(r#""size":11"#, r#""size":12"#);
    std::fs::write(&json, changed).unwrap();
    let bad = run(&["verify", json.to_str().unwrap(), "--key", &public], None);
    assert!(!bad.status.success());
    assert!(text(&bad.stderr).contains("trusted key"), "{}", text(&bad.stderr));
}

#[test]
fn the_manifest_needs_this_version_s_tag_and_an_exe() {
    let dir = temp_dir("manifest");
    let exe = fake_exe(&dir);
    let wrong = run(&["manifest", exe.to_str().unwrap(), "v99.0.0"], None);
    assert!(!wrong.status.success());
    assert!(text(&wrong.stderr).contains("the version in Cargo.toml"), "{}", text(&wrong.stderr));
    let untagged = run(&["manifest", exe.to_str().unwrap(), env!("CARGO_PKG_VERSION")], None);
    assert!(!untagged.status.success());
    let notes = dir.join("notes.md");
    std::fs::write(&notes, "# not an exe").unwrap();
    let not_exe = run(&["manifest", notes.to_str().unwrap(), &version_tag()], None);
    assert!(text(&not_exe.stderr).contains("isn't a Windows exe"));
}

#[test]
fn signing_without_a_good_key_fails_without_showing_it() {
    let dir = temp_dir("sign");
    let exe = fake_exe(&dir);
    let out = run(&["manifest", exe.to_str().unwrap(), &version_tag()], None);
    let json = dir.join("augur-app.json");
    std::fs::write(&json, &out.stdout).unwrap();

    let unset = run(&["sign", json.to_str().unwrap()], None);
    assert!(!unset.status.success());
    assert!(text(&unset.stderr).contains("AUGUR_SIGNING_KEY isn't set"));
    let secret = "00112233445566778899aabbccddeeff";
    let bad = run(&["sign", json.to_str().unwrap()], Some(secret));
    assert!(!bad.status.success());
    assert!(!text(&bad.stderr).contains(secret) && !text(&bad.stdout).contains(secret));
    let not_hex = run(&["sign", json.to_str().unwrap()], Some("my secret words"));
    assert!(!text(&not_hex.stderr).contains("my secret words"));
    assert!(!dir.join("augur-app.json.sig").exists());

    // Only a manifest is signed.
    let (private, _) = keygen(&dir);
    let other = run(&["sign", exe.to_str().unwrap()], Some(&private));
    assert!(!other.status.success());
}

#[test]
fn anything_else_prints_the_usage() {
    let out = run(&["sign"], None);
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("usage: augur-sign"));
}

#[test]
fn a_temp_dir_goes_when_its_test_ends_and_when_it_fails() {
    let dir = temp_dir("testkit-ends");
    std::fs::write(dir.join("x"), "1").unwrap();
    let path = dir.to_path_buf();
    drop(dir);
    assert!(!path.exists(), "left behind: {path:?}");
    // A failing test unwinds through the guard: its folder goes too.
    let failed = std::panic::catch_unwind(|| {
        let dir = temp_dir("testkit-fails");
        std::fs::write(dir.join("key"), "x").unwrap();
        std::panic::resume_unwind(Box::new("the test fails here"));
    });
    assert!(failed.is_err());
    let path = std::env::temp_dir().join(format!("augur-sign-test-testkit-fails-{}", std::process::id()));
    assert!(!path.exists(), "left behind: {path:?}");
}
