//! The game patch a build reads. Data Dragon and CommunityDragon reach a new patch on their own
//! days, and CommunityDragon's `latest` can move during the build's ten minutes. So the build reads
//! CommunityDragon's version once, takes every CommunityDragon file from that patch's folder, and
//! stops when Data Dragon is on another patch. AramHex may lag a patch behind: its stats are read as
//! they are (the pack keeps AramHex's own patch).

use serde_json::Value;

pub const METADATA_URL: &str = "https://raw.communitydragon.org/latest/content-metadata.json";
/// It's under 100 bytes.
pub const METADATA_MAX_BYTES: u64 = 64 * 1024;

/// "16.24" from `{"version": "16.24.8451217+branch…"}`.
pub fn cdragon_patch(json: &str) -> Result<String, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("content-metadata.json: {e}"))?;
    let version = v.get("version").and_then(Value::as_str).ok_or("content-metadata.json has no version")?;
    major_minor(version).ok_or_else(|| format!("content-metadata.json: odd version {version:?}"))
}

/// The first two numbers of a version: "16.24.1" -> "16.24".
pub fn major_minor(version: &str) -> Option<String> {
    let mut parts = version.split(['.', '+']);
    let (major, minor) = (parts.next()?, parts.next()?);
    let number = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    (number(major) && number(minor)).then(|| format!("{major}.{minor}"))
}

pub fn same_patch(ddragon_version: &str, cdragon_patch: &str) -> Result<(), String> {
    let dd = major_minor(ddragon_version)
        .ok_or_else(|| format!("Data Dragon: odd version {ddragon_version:?}"))?;
    if dd == cdragon_patch {
        return Ok(());
    }
    Err(format!(
        "Data Dragon is on {dd} and CommunityDragon on {cdragon_patch}: build once both are on one patch"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_patch_from_communitydragons_version() {
        let json = r#"{"version": "16.24.8451217+branch.releases-16-24.content.release"}"#;
        assert_eq!(cdragon_patch(json).unwrap(), "16.24");
        for bad in
            [r#"{"version": "latest"}"#, r#"{"version": "16"}"#, r#"{"version": "16.x.1"}"#, "{}", "[]"]
        {
            assert!(cdragon_patch(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn data_dragon_and_communitydragon_must_be_on_one_patch() {
        assert_eq!(major_minor("16.24.1").as_deref(), Some("16.24"));
        assert_eq!(major_minor("lolpatch_7.20"), None);
        assert_eq!(same_patch("16.24.1", "16.24"), Ok(()));
        let err = same_patch("16.23.1", "16.24").unwrap_err();
        assert!(err.contains("Data Dragon is on 16.23") && err.contains("CommunityDragon on 16.24"), "{err}");
        assert!(same_patch("odd", "16.24").is_err());
    }
}
