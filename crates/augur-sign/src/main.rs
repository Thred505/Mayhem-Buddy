//! The release key's tool.
//!
//!   augur-sign keygen <file>               make a key pair: the private key goes to <file>, a new
//!                                          file only its owner can read; the public key is printed
//!   augur-sign manifest <exe> <tag>        print the manifest of the app <exe>; <tag> must be
//!                                          v + the version in Cargo.toml
//!   augur-sign sign <manifest>             sign it with the private key in AUGUR_SIGNING_KEY, into
//!                                          <manifest>.sig
//!   augur-sign verify <manifest> [--key K] check <manifest>.sig against the public keys built into
//!                                          Augur, or against the hex public key K

use augur_sign::{KEYS, Manifest, Version, hex, key, manifest};
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Where `sign` finds the private key: an environment variable, so the key never appears in a
/// command line or a log.
const KEY_VAR: &str = "AUGUR_SIGNING_KEY";

const USAGE: &str = "usage: augur-sign keygen <file> | manifest <exe> <tag> | sign <manifest> | verify <manifest> [--key <public key>]";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["keygen", file] => keygen(Path::new(file)),
        ["manifest", exe, tag] => print_manifest(Path::new(exe), tag),
        ["sign", file] => sign(Path::new(file)),
        ["verify", file] => verify(Path::new(file), KEYS),
        ["verify", file, "--key", public] => public_key(public).and_then(|k| verify(Path::new(file), &[k])),
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("augur-sign: {e}");
            ExitCode::FAILURE
        }
    }
}

fn keygen(file: &Path) -> Result<(), String> {
    let pair = key::generate()?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options
        .open(file)
        .map_err(|e| format!("can't make {} ({e}); it must not exist yet", file.display()))?;
    out.write_all(format!("{}\n", hex::encode(&pair.private)).as_bytes())
        .map_err(|e| format!("can't write {}: {e}", file.display()))?;
    println!("The private key is in {}, which only you can read.", file.display());
    println!("Paste that file's contents into the GitHub secret, keep a copy somewhere safe and offline,");
    println!("then delete the file. Never put it in the repo.");
    println!();
    println!("The public key (safe to share; it goes into Augur's launcher):");
    println!("{}", hex::encode(&pair.public));
    Ok(())
}

fn print_manifest(exe: &Path, tag: &str) -> Result<(), String> {
    let version = Version::from_tag(tag)?;
    let ours = Version::parse(env!("CARGO_PKG_VERSION")).expect("the workspace version is a version");
    if version != ours {
        return Err(format!("the tag {tag} isn't v{ours}, the version in Cargo.toml"));
    }
    let bytes = read(exe)?;
    if !bytes.starts_with(b"MZ") {
        return Err(format!("{} isn't a Windows exe", exe.display()));
    }
    if bytes.len() as u64 > manifest::MAX_SIZE {
        return Err(format!("{} is over {} bytes", exe.display(), manifest::MAX_SIZE));
    }
    println!("{}", Manifest::for_app(&bytes, version).to_json());
    Ok(())
}

fn sign(file: &Path) -> Result<(), String> {
    // The key's text is never part of a message.
    let text = std::env::var(KEY_VAR).map_err(|_| format!("{KEY_VAR} isn't set"))?;
    let private = hex::decode(&text).map_err(|_| format!("{KEY_VAR} isn't a hex key"))?;
    let message = read(file)?;
    Manifest::parse(&message).map_err(|e| format!("{}: {e}", file.display()))?;
    let signature = key::sign(&private, manifest::CONTEXT, &message)
        .map_err(|_| format!("{KEY_VAR} isn't an Ed25519 private key"))?;
    let out = sig_path(file);
    std::fs::write(&out, format!("{}\n", hex::encode(&signature)))
        .map_err(|e| format!("can't write {}: {e}", out.display()))?;
    println!("Signed {} into {}", file.display(), out.display());
    Ok(())
}

fn verify(file: &Path, keys: &[[u8; 32]]) -> Result<(), String> {
    let message = read(file)?;
    let sig_file = sig_path(file);
    let text =
        String::from_utf8(read(&sig_file)?).map_err(|_| format!("{} isn't text", sig_file.display()))?;
    let signature = hex::decode(&text).map_err(|e| format!("{}: {e}", sig_file.display()))?;
    key::verify(keys, manifest::CONTEXT, &message, &signature)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    Manifest::parse(&message).map_err(|e| format!("{}: {e}", file.display()))?;
    println!("OK: {} is signed by a trusted key", file.display());
    Ok(())
}

fn public_key(text: &str) -> Result<[u8; 32], String> {
    hex::decode(text)?.try_into().map_err(|_| "a public key is 32 bytes".to_string())
}

/// `<file>.sig`, beside it.
fn sig_path(file: &Path) -> PathBuf {
    let mut name = OsString::from(file.as_os_str());
    name.push(".sig");
    PathBuf::from(name)
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(file).map_err(|e| format!("can't read {}: {e}", file.display()))
}
