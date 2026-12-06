//! Items from Riot's Data Dragon, AramHex core builds, and item icons for the play-style list.

use augur_core::styles::Damage;
use serde_json::Value;
use std::collections::BTreeMap;

pub const VERSIONS_URL: &str = "https://ddragon.leagueoflegends.com/api/versions.json";
/// Download caps. `versions.json` is about 100 KiB, `item.json` about 700 KiB, an icon a few KiB.
pub const VERSIONS_MAX_BYTES: u64 = 1024 * 1024;
pub const ITEM_MAX_BYTES: u64 = 8 * 1024 * 1024;
pub const ICON_MAX_BYTES: u64 = 1024 * 1024;
/// Icons are scaled to this many pixels square before they are bundled.
pub const ICON_SIZE: u32 = 48;

pub fn item_url(version: &str) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/{version}/data/en_US/item.json")
}

pub fn icon_url(version: &str, id: i64) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/{version}/img/item/{id}.png")
}

/// The newest Data Dragon version, e.g. "16.23.1".
pub fn latest_version(versions_json: &str) -> Result<String, String> {
    let all: Vec<String> = serde_json::from_str(versions_json).map_err(|e| format!("versions.json: {e}"))?;
    all.into_iter().next().ok_or("versions.json is empty".into())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    /// Gives ability power / attack damage.
    pub ap: bool,
    pub ad: bool,
}

/// Items you can buy on Howling Abyss (map 12), by id. Only base ids (under 10000) are kept: Riot
/// also lists mode copies of most items (771004 for 1004, 223084 for 3084) under the same names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Items {
    pub by_id: BTreeMap<i64, Item>,
}

impl Items {
    pub fn parse(item_json: &str) -> Result<Items, String> {
        let root: Value = serde_json::from_str(item_json).map_err(|e| format!("item.json: {e}"))?;
        let data = root.get("data").and_then(Value::as_object).ok_or("item.json has no data")?;
        let mut by_id = BTreeMap::new();
        for (id, v) in data {
            let Ok(id) = id.parse::<i64>() else { continue };
            let on_abyss = v.pointer("/maps/12").and_then(Value::as_bool) == Some(true);
            let buyable = v.pointer("/gold/purchasable").and_then(Value::as_bool) == Some(true)
                && v.get("inStore").and_then(Value::as_bool) != Some(false);
            let name = v.get("name").and_then(Value::as_str).unwrap_or("").trim();
            if id >= 10000 || !on_abyss || !buyable || name.is_empty() {
                continue;
            }
            let stat =
                |key: &str| v.pointer(&format!("/stats/{key}")).and_then(Value::as_f64).unwrap_or(0.0) > 0.0;
            by_id.insert(
                id,
                Item {
                    name: name.to_string(),
                    ap: stat("FlatMagicDamageMod"),
                    ad: stat("FlatPhysicalDamageMod"),
                },
            );
        }
        if by_id.is_empty() {
            return Err("item.json has no Howling Abyss items".into());
        }
        Ok(Items { by_id })
    }

    /// How much an item counts toward AP and AD: half each when it gives both, otherwise a whole
    /// point to the one it gives, none for neither. Mode copies (id 10000 and up) weigh like their
    /// base item; an item not on the Abyss weighs nothing.
    pub fn damage_weight(&self, id: i64) -> (f64, f64) {
        let base = if id >= 10000 { id % 10000 } else { id };
        match self.by_id.get(&base) {
            Some(Item { ap: true, ad: true, .. }) => (0.5, 0.5),
            Some(Item { ap: true, .. }) => (1.0, 0.0),
            Some(Item { ad: true, .. }) => (0.0, 1.0),
            _ => (0.0, 0.0),
        }
    }

    /// Exact name, ignoring case. Two items with one name is an error, so a list can't silently
    /// get the wrong one.
    pub fn resolve(&self, name: &str) -> Result<i64, String> {
        let hits: Vec<i64> = self
            .by_id
            .iter()
            .filter(|(_, it)| it.name.eq_ignore_ascii_case(name.trim()))
            .map(|(id, _)| *id)
            .collect();
        match hits.as_slice() {
            [id] => Ok(*id),
            [] => Err(format!("no Howling Abyss item called \"{name}\"")),
            _ => Err(format!("\"{name}\" names more than one item: {hits:?}")),
        }
    }
}

/// Champion id -> the items of its most-played AramHex core build (by games).
pub fn core_builds(json: &str) -> Result<BTreeMap<i64, Vec<i64>>, String> {
    let all: BTreeMap<i64, Vec<Value>> =
        serde_json::from_str(json).map_err(|e| format!("AramHex core_builds.json: {e}"))?;
    let mut out = BTreeMap::new();
    for (champ, builds) in all {
        let games = |b: &Value| b.get("games").and_then(Value::as_u64).unwrap_or(0);
        let Some(top) = builds.iter().max_by_key(|b| games(b)) else { continue };
        let items: Vec<i64> = top
            .get("items")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|i| i.as_str()?.parse().ok()).collect())
            .unwrap_or_default();
        out.insert(champ, items);
    }
    Ok(out)
}

/// AP or AD: whichever more of the core items give. A tie, or no core build, goes by role:
/// mages and supports are AP.
pub fn damage(core_items: &[i64], items: &Items, roles: &[String]) -> Damage {
    let count =
        |f: fn(&Item) -> bool| core_items.iter().filter(|id| items.by_id.get(id).is_some_and(f)).count();
    let (ap, ad) = (count(|i| i.ap), count(|i| i.ad));
    if ap != ad {
        return if ap > ad { Damage::Ap } else { Damage::Ad };
    }
    if roles.iter().any(|r| r == "mage" || r == "support") { Damage::Ap } else { Damage::Ad }
}

/// A Data Dragon icon (64 × 64 PNG) scaled to `ICON_SIZE` and re-encoded as a compact RGB PNG.
/// Item icons are opaque, so the alpha channel is dropped.
pub fn small_icon(png: &[u8]) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let img = image::load_from_memory_with_format(png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let small =
        image::imageops::resize(&img.to_rgb8(), ICON_SIZE, ICON_SIZE, image::imageops::FilterType::Lanczos3);
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Best, FilterType::Adaptive)
        .write_image(small.as_raw(), ICON_SIZE, ICON_SIZE, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
pub(crate) const ITEMS_SAMPLE: &str = r#"{"data": {
  "3118": {"name": "Malignance", "maps": {"11": true, "12": true}, "gold": {"purchasable": true},
           "stats": {"FlatMagicDamageMod": 90, "FlatMPPoolMod": 600}},
  "4629": {"name": "Cosmic Drive", "maps": {"12": true}, "gold": {"purchasable": true},
           "stats": {"FlatMagicDamageMod": 70}},
  "3161": {"name": "Spear of Shojin", "maps": {"12": true}, "gold": {"purchasable": true},
           "stats": {"FlatPhysicalDamageMod": 45}},
  "3158": {"name": "Ionian Boots of Lucidity", "maps": {"12": true}, "gold": {"purchasable": true}, "stats": {}},
  "773158": {"name": "Ionian Boots of Lucidity", "maps": {"12": true}, "gold": {"purchasable": true}},
  "3040": {"name": "Seraph's Embrace", "maps": {"12": true}, "gold": {"purchasable": false}},
  "3089": {"name": "Rabadon's Deathcap", "maps": {"11": true}, "gold": {"purchasable": true}},
  "1001": {"name": "Boots", "maps": {"12": true}, "gold": {"purchasable": true}, "inStore": false},
  "7050": {"name": "Twin", "maps": {"12": true}, "gold": {"purchasable": true}},
  "7051": {"name": "twin", "maps": {"12": true}, "gold": {"purchasable": true}}
}}"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_base_items_you_can_buy_on_the_abyss() {
        let items = Items::parse(ITEMS_SAMPLE).unwrap();
        let ids: Vec<i64> = items.by_id.keys().copied().collect();
        assert_eq!(ids, vec![3118, 3158, 3161, 4629, 7050, 7051]);
        assert!(items.by_id[&3118].ap && !items.by_id[&3118].ad);
        assert!(items.by_id[&3161].ad);
    }

    #[test]
    fn items_weigh_toward_ap_and_ad_by_base_id() {
        let items = Items::parse(
            r#"{"data": {
              "3089": {"name": "A", "maps": {"12": true}, "gold": {"purchasable": true}, "stats": {"FlatMagicDamageMod": 120}},
              "3031": {"name": "B", "maps": {"12": true}, "gold": {"purchasable": true}, "stats": {"FlatPhysicalDamageMod": 65}},
              "3124": {"name": "C", "maps": {"12": true}, "gold": {"purchasable": true},
                       "stats": {"FlatPhysicalDamageMod": 30, "FlatMagicDamageMod": 30}},
              "3047": {"name": "D", "maps": {"12": true}, "gold": {"purchasable": true}, "stats": {"FlatArmorMod": 20}}}}"#,
        )
        .unwrap();
        assert_eq!(items.damage_weight(3089), (1.0, 0.0));
        assert_eq!(items.damage_weight(3031), (0.0, 1.0));
        assert_eq!(items.damage_weight(3124), (0.5, 0.5));
        assert_eq!(items.damage_weight(3047), (0.0, 0.0));
        assert_eq!(items.damage_weight(223031), (0.0, 1.0), "a mode copy weighs like its base item");
        assert_eq!(items.damage_weight(777), (0.0, 0.0), "unknown items weigh nothing");
    }

    #[test]
    fn resolves_names_and_refuses_ambiguous_ones() {
        let items = Items::parse(ITEMS_SAMPLE).unwrap();
        assert_eq!(items.resolve("ionian boots of lucidity").unwrap(), 3158);
        assert!(items.resolve("Rabadon's Deathcap").unwrap_err().contains("no Howling Abyss item"));
        assert!(items.resolve("Twin").unwrap_err().contains("more than one item"));
    }

    #[test]
    fn takes_the_most_played_core_build() {
        let json = r#"{"1": [{"games": 10, "items": ["3118", "3116", "6653"]},
                             {"games": 99, "items": ["4629", "3118", "3089"]}],
                       "2": []}"#;
        let builds = core_builds(json).unwrap();
        assert_eq!(builds[&1], vec![4629, 3118, 3089]);
        assert!(!builds.contains_key(&2));
    }

    #[test]
    fn damage_follows_the_core_items_then_the_role() {
        let items = Items::parse(ITEMS_SAMPLE).unwrap();
        let roles = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(damage(&[3118, 4629, 3161], &items, &roles(&["fighter"])), Damage::Ap);
        assert_eq!(damage(&[3161], &items, &roles(&["mage"])), Damage::Ad);
        assert_eq!(damage(&[], &items, &roles(&["support"])), Damage::Ap);
        assert_eq!(damage(&[3118, 3161], &items, &roles(&["marksman"])), Damage::Ad);
    }

    #[test]
    fn scales_icons_down() {
        let big = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 30, 30, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        big.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let small = small_icon(&png.into_inner()).unwrap();
        let back = image::load_from_memory(&small).unwrap();
        assert_eq!((back.width(), back.height()), (ICON_SIZE, ICON_SIZE));
        assert!(small_icon(b"not a png").is_err());
    }

    #[test]
    fn urls() {
        assert_eq!(latest_version(r#"["16.23.1", "16.22.1"]"#).unwrap(), "16.23.1");
        assert!(item_url("16.23.1").ends_with("/cdn/16.23.1/data/en_US/item.json"));
        assert!(icon_url("16.23.1", 3118).ends_with("/cdn/16.23.1/img/item/3118.png"));
    }
}
