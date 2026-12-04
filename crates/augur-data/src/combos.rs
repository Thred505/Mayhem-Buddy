//! arammayhem.com combos (CC BY 4.0, credit "Data: arammayhem.com"): the champion + augment
//! chains the site curates. Only names, labels and the page url are read; no text is copied.

use serde::Deserialize;

pub const URL: &str = "https://arammayhem.com/data/v1/latest/combos.json";
pub const MAX_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Combo {
    pub id: i64,
    /// Riot key, e.g. "TahmKench".
    pub champion: String,
    /// English augment names, in the site's order. Some may have left Mayhem.
    pub augments: Vec<String>,
    /// Editorial labels: "god", "strong", "trap", … Empty for most chains.
    pub types: Vec<String>,
    pub url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    license: String,
    license_url: String,
    rows: Vec<Row>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    combo_id: i64,
    champion_id: String,
    augment_names: Vec<Names>,
    #[serde(default)]
    types: Vec<String>,
    url: String,
}

#[derive(Deserialize)]
struct Names {
    en: String,
}

/// The rows of `combos.json`. Refuses a file over `MAX_BYTES` or one whose license is no longer
/// CC BY 4.0, so a change of terms stops the build instead of slipping through.
pub fn parse(bytes: &[u8]) -> Result<Vec<Combo>, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!(
            "arammayhem combos.json is {} bytes, over the {MAX_BYTES}-byte cap",
            bytes.len()
        ));
    }
    let file: File = serde_json::from_slice(bytes).map_err(|e| format!("arammayhem combos.json: {e}"))?;
    if !file.license.starts_with("CC BY 4.0")
        || !file.license_url.contains("creativecommons.org/licenses/by/4.0")
    {
        return Err(format!(
            "arammayhem combos.json: the license is now {:?}; check its terms before using it",
            file.license
        ));
    }
    Ok(file
        .rows
        .into_iter()
        .map(|r| Combo {
            id: r.combo_id,
            champion: r.champion_id,
            augments: r.augment_names.into_iter().map(|n| n.en).collect(),
            types: r.types,
            url: r.url,
        })
        .collect())
}

#[cfg(test)]
pub(crate) const COMBOS_SAMPLE: &str = r#"{"schemaVersion": 1, "attribution": "Data: arammayhem.com",
  "license": "CC BY 4.0: free to use, copy and republish, including commercially, with attribution.",
  "licenseUrl": "https://creativecommons.org/licenses/by/4.0/",
  "rows": [
    {"comboId": 591, "slug": "pantheon-quest-steel-your-heart", "championId": "Pantheon",
     "augmentNames": [{"en": "Quest: Steel Your Heart", "zh-CN": "钢化你心"}, {"en": "Tank Engine"}, {"en": "Goliath"}],
     "types": [], "url": "https://arammayhem.com/combo/pantheon-quest-steel-your-heart-591/"},
    {"comboId": 1, "championId": "Brand", "augmentNames": [{"en": "Infernal Conduit"}], "types": ["god"],
     "url": "https://arammayhem.com/combo/brand-infernal-conduit/"}
  ]}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_champions_names_labels_and_urls() {
        let combos = parse(COMBOS_SAMPLE.as_bytes()).unwrap();
        assert_eq!(combos.len(), 2);
        assert_eq!(combos[0].champion, "Pantheon");
        assert_eq!(combos[0].augments, vec!["Quest: Steel Your Heart", "Tank Engine", "Goliath"]);
        assert!(combos[0].types.is_empty());
        assert_eq!((combos[1].id, combos[1].types.as_slice()), (1, ["god".to_string()].as_slice()));
    }

    #[test]
    fn refuses_a_changed_license_or_a_huge_file() {
        let other = COMBOS_SAMPLE.replace("CC BY 4.0:", "All rights reserved:");
        assert!(parse(other.as_bytes()).unwrap_err().contains("check its terms"));
        let non_commercial = COMBOS_SAMPLE.replace("licenses/by/4.0", "licenses/by-nc/4.0");
        assert!(parse(non_commercial.as_bytes()).unwrap_err().contains("check its terms"));
        assert!(parse(&vec![b' '; MAX_BYTES + 1]).unwrap_err().contains("cap"));
        assert!(parse(b"{}").unwrap_err().starts_with("arammayhem combos.json"));
    }
}
