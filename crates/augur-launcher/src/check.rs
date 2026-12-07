//! Is there a newer signed app? One small request when there isn't (the common case); the
//! signature is fetched and checked only when the manifest says newer.

use crate::net::Net;
use augur_sign::manifest::CONTEXT;
use augur_sign::{Manifest, Version, hex, key};

/// The latest release's manifest. GitHub redirects this to the latest release's file, so no API
/// (and no rate limit) is involved.
pub const MANIFEST_URL: &str =
    "https://github.com/Thred505/Mayhem-Buddy/releases/latest/download/augur-app.json";
const MAX_MANIFEST: u64 = 4 * 1024;
const MAX_SIG: u64 = 1024;

/// The manifest's signature of one release. It is fetched for the manifest's own version, so a
/// release published between the two requests can't pair a manifest with the wrong signature.
pub fn sig_url(version: Version) -> String {
    format!("https://github.com/Thred505/Mayhem-Buddy/releases/download/v{version}/augur-app.json.sig")
}

/// The app of one release, pinned to the version its signed manifest names.
pub fn app_url(version: Version) -> String {
    format!("https://github.com/Thred505/Mayhem-Buddy/releases/download/v{version}/augur-app.exe")
}

/// What the check found.
#[derive(Debug, PartialEq)]
pub enum Check {
    /// Nothing newer than the installed app; the latest release's version.
    UpToDate(Version),
    /// The latest release failed to start here before, so it isn't installed again.
    Skipped(Version),
    /// A newer release with a good signature; `bytes` is its manifest file as signed.
    Newer {
        /// The parsed manifest.
        manifest: Manifest,
        /// The manifest file's bytes, exactly as signed.
        bytes: Vec<u8>,
    },
    /// No answer, or one that was refused (a bad signature, an unknown format).
    Failed(String),
}

/// `installed` is None when there is no app yet; then any good release is newer.
pub fn check(net: &dyn Net, installed: Option<Version>, skip: Option<Version>, keys: &[[u8; 32]]) -> Check {
    let bytes = match net.get(MANIFEST_URL, MAX_MANIFEST) {
        Ok(bytes) => bytes,
        Err(e) => return Check::Failed(e),
    };
    let manifest = match Manifest::parse(&bytes) {
        Ok(manifest) => manifest,
        Err(e) => return Check::Failed(e),
    };
    // Unverified so far, which is fine: "not newer" makes us do nothing.
    if let Some(installed) = installed
        && manifest.version <= installed
    {
        return Check::UpToDate(manifest.version);
    }
    if skip == Some(manifest.version) {
        return Check::Skipped(manifest.version);
    }
    let signature = net
        .get(&sig_url(manifest.version), MAX_SIG)
        .and_then(|sig| String::from_utf8(sig).map_err(|_| "the signature isn't text".to_string()))
        .and_then(|text| hex::decode(&text));
    let verified = signature.and_then(|sig| key::verify(keys, CONTEXT, &bytes, &sig));
    match verified {
        Ok(()) => Check::Newer { manifest, bytes },
        Err(e) => Check::Failed(format!("augur-app.json.sig: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::{FakeNet, signed, v};
    use augur_sign::key::generate;

    #[test]
    fn a_newer_signed_release_is_found_without_downloading_the_app() {
        let pair = generate().unwrap();
        let net = FakeNet::release(&pair, "0.5.0", b"MZ new app");
        match check(&net, Some(v("0.4.1")), None, &[pair.public]) {
            Check::Newer { manifest, bytes } => {
                assert_eq!(manifest.version, v("0.5.0"));
                assert_eq!(Manifest::parse(&bytes).unwrap(), manifest);
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(net.asked(), [MANIFEST_URL.to_string(), sig_url(v("0.5.0"))]);
    }

    #[test]
    fn the_signature_is_fetched_for_the_manifests_own_version() {
        let pair = generate().unwrap();
        let (manifest, sig) = signed(&pair, "0.5.0", b"MZ app");
        // Only the versioned signature exists, as when a newer release lands between two requests.
        let net = FakeNet::new().with(MANIFEST_URL, manifest).with(
            "https://github.com/Thred505/Mayhem-Buddy/releases/download/v0.5.0/augur-app.json.sig",
            sig,
        );
        assert!(matches!(check(&net, Some(v("0.4.1")), None, &[pair.public]), Check::Newer { .. }));
        assert_eq!(net.asked(), [MANIFEST_URL.to_string(), sig_url(v("0.5.0"))]);
    }

    #[test]
    fn up_to_date_costs_one_small_request() {
        let pair = generate().unwrap();
        let net = FakeNet::release(&pair, "0.5.0", b"MZ app");
        assert_eq!(check(&net, Some(v("0.5.0")), None, &[pair.public]), Check::UpToDate(v("0.5.0")));
        assert_eq!(net.asked(), [MANIFEST_URL]);
    }

    #[test]
    fn an_older_release_is_never_newer() {
        let pair = generate().unwrap();
        let net = FakeNet::release(&pair, "0.5.0", b"MZ app");
        assert_eq!(check(&net, Some(v("0.6.0")), None, &[pair.public]), Check::UpToDate(v("0.5.0")));
    }

    #[test]
    fn with_no_app_any_good_release_is_newer() {
        let pair = generate().unwrap();
        let net = FakeNet::release(&pair, "0.0.1", b"MZ app");
        assert!(matches!(check(&net, None, None, &[pair.public]), Check::Newer { .. }));
        // An app without its manifest counts as the oldest version.
        assert!(matches!(check(&net, Some(Version::ZERO), None, &[pair.public]), Check::Newer { .. }));
    }

    #[test]
    fn the_skipped_version_isn_t_offered_but_a_newer_one_is() {
        let pair = generate().unwrap();
        let net = FakeNet::release(&pair, "0.5.0", b"MZ app");
        assert_eq!(
            check(&net, Some(v("0.4.1")), Some(v("0.5.0")), &[pair.public]),
            Check::Skipped(v("0.5.0"))
        );
        assert_eq!(net.asked(), [MANIFEST_URL]);
        let newer = FakeNet::release(&pair, "0.5.1", b"MZ app");
        assert!(matches!(
            check(&newer, Some(v("0.4.1")), Some(v("0.5.0")), &[pair.public]),
            Check::Newer { .. }
        ));
    }

    #[test]
    fn a_signature_from_another_key_or_none_is_refused() {
        let pair = generate().unwrap();
        let stranger = generate().unwrap();
        let net = FakeNet::release(&stranger, "0.5.0", b"MZ evil app");
        match check(&net, Some(v("0.4.1")), None, &[pair.public]) {
            Check::Failed(e) => assert!(e.contains("trusted key"), "{e}"),
            other => panic!("{other:?}"),
        }
        let (manifest, _) = signed(&pair, "0.5.0", b"MZ app");
        let unsigned = FakeNet::new().with(MANIFEST_URL, manifest);
        assert!(matches!(check(&unsigned, Some(v("0.4.1")), None, &[pair.public]), Check::Failed(_)));
        // No built-in keys: nothing is ever installed.
        assert!(matches!(check(&FakeNet::release(&pair, "0.5.0", b"MZ"), None, None, &[]), Check::Failed(_)));
    }

    #[test]
    fn offline_a_bad_manifest_or_a_huge_one_fails() {
        assert!(matches!(check(&FakeNet::new(), None, None, &[]), Check::Failed(e) if e.contains("404")));
        let garbage = FakeNet::new().with(MANIFEST_URL, "<html>");
        assert!(matches!(check(&garbage, None, None, &[]), Check::Failed(_)));
        let future = FakeNet::new().with(MANIFEST_URL, r#"{"format":2}"#);
        assert!(matches!(check(&future, None, None, &[]), Check::Failed(e) if e.contains("format 2")));
        let huge = FakeNet::new().with(MANIFEST_URL, vec![b' '; 5000]);
        assert!(matches!(check(&huge, None, None, &[]), Check::Failed(e) if e.contains("over")));
    }

    #[test]
    fn the_app_url_is_pinned_to_the_signed_version() {
        assert_eq!(
            app_url(v("0.5.0")),
            "https://github.com/Thred505/Mayhem-Buddy/releases/download/v0.5.0/augur-app.exe"
        );
    }
}
