//! Summoner spells from Riot's Data Dragon: the names and icons of the spells the lobby panel shows.

use crate::items;
use augur_core::fetch::Fetch;
use augur_core::icons::Icons;
use augur_core::riot::MAYHEM_MODE;
use serde_json::Value;
use std::collections::BTreeMap;

/// `summoner.json` is under 100 KiB.
pub const SUMMONER_MAX_BYTES: u64 = 1024 * 1024;

pub fn summoner_url(version: &str) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/{version}/data/en_US/summoner.json")
}

pub fn icon_url(version: &str, image: &str) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/{version}/img/spell/{image}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spell {
    pub name: String,
    /// The icon's file name, e.g. "SummonerFlash.png".
    pub image: String,
    /// Mayhem (game mode KIWI) is one of the spell's modes.
    pub mayhem: bool,
}

/// Every summoner spell Data Dragon lists, by its numeric key (4 is Flash).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spells {
    pub by_id: BTreeMap<i64, Spell>,
}

impl Spells {
    /// A spell without a numeric key, a name or a plain PNG file name is skipped. A list without a
    /// single Mayhem spell is an error.
    pub fn parse(summoner_json: &str) -> Result<Spells, String> {
        let root: Value = serde_json::from_str(summoner_json).map_err(|e| format!("summoner.json: {e}"))?;
        let data = root.get("data").and_then(Value::as_object).ok_or("summoner.json has no data")?;
        let mut by_id = BTreeMap::new();
        for v in data.values() {
            let Some(id) = v.get("key").and_then(Value::as_str).and_then(|k| k.parse::<i64>().ok()) else {
                continue;
            };
            let name = v.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let image = v.pointer("/image/full").and_then(Value::as_str).unwrap_or("");
            let plain = image.ends_with(".png")
                && image.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
            if id <= 0 || name.is_empty() || !plain {
                continue;
            }
            let modes = v.get("modes").and_then(Value::as_array);
            let mayhem = modes.is_some_and(|m| m.iter().any(|x| x.as_str() == Some(MAYHEM_MODE)));
            by_id.insert(id, Spell { name: name.to_string(), image: image.to_string(), mayhem });
        }
        if !by_id.values().any(|s| s.mayhem) {
            return Err(format!("summoner.json has no spell for mode {MAYHEM_MODE}"));
        }
        Ok(Spells { by_id })
    }

    /// The names the play-style list carries: every Mayhem spell, and every spell in `used` (the
    /// pack's spell pairs) whatever its modes. A used spell Data Dragon doesn't list is an error.
    pub fn names(&self, used: impl IntoIterator<Item = i64>) -> Result<BTreeMap<i64, String>, String> {
        let mut names: BTreeMap<i64, String> =
            self.by_id.iter().filter(|(_, s)| s.mayhem).map(|(id, s)| (*id, s.name.clone())).collect();
        for id in used {
            let spell = self.by_id.get(&id).ok_or_else(|| {
                format!("the spell pairs name summoner spell {id}, which Data Dragon doesn't list")
            })?;
            names.insert(id, spell.name.clone());
        }
        Ok(names)
    }
}

/// Add each named spell's icon to `icons`, scaled like the item icons. Spell and item icons share
/// one set of ids, so a spell id that already has an icon is an error.
pub fn add_icons(
    icons: &mut Icons,
    spells: &Spells,
    names: &BTreeMap<i64, String>,
    fetch: &dyn Fetch,
    version: &str,
) -> Result<(), String> {
    for id in names.keys() {
        if icons.png.contains_key(id) {
            return Err(format!("summoner spell {id} has the same id as an item icon"));
        }
        let spell =
            spells.by_id.get(id).ok_or_else(|| format!("summoner spell {id} isn't in summoner.json"))?;
        let png = fetch.get_capped(&icon_url(version, &spell.image), items::ICON_MAX_BYTES)?;
        let small = items::small_icon(&png).map_err(|e| format!("summoner spell {id}'s icon: {e}"))?;
        icons.png.insert(*id, small);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const SUMMONER_SAMPLE: &str = r#"{"data": {
      "SummonerFlash": {"key": "4", "name": "Flash", "image": {"full": "SummonerFlash.png"},
                        "modes": ["ARAM", "KIWI", "CLASSIC"]},
      "SummonerSnowball": {"key": "32", "name": "Mark", "image": {"full": "SummonerSnowball.png"},
                           "modes": ["KIWI", "ARAM"]},
      "SummonerExhaust": {"key": "3", "name": "Exhaust", "image": {"full": "SummonerExhaust.png"},
                          "modes": ["ARAM", "CLASSIC"]},
      "SummonerOdd": {"key": "x", "name": "Odd", "image": {"full": "SummonerOdd.png"}, "modes": ["KIWI"]},
      "SummonerPath": {"key": "90", "name": "Path", "image": {"full": "../x.png"}, "modes": ["KIWI"]},
      "SummonerBlank": {"key": "91", "name": " ", "image": {"full": "SummonerBlank.png"}, "modes": ["KIWI"]}
    }}"#;

    struct Served(HashMap<String, Vec<u8>>, std::cell::RefCell<Vec<u64>>);

    impl Fetch for Served {
        fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            self.1.borrow_mut().push(max);
            self.get(url)
        }

        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.0.get(url).cloned().ok_or_else(|| format!("{url}: 404"))
        }
    }

    /// A 64 × 64 PNG, the size Data Dragon serves.
    fn png() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(64, 64, image::Rgb([200, 160, 40]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn keeps_spells_with_a_key_a_name_and_a_plain_icon_file() {
        let spells = Spells::parse(SUMMONER_SAMPLE).unwrap();
        let ids: Vec<i64> = spells.by_id.keys().copied().collect();
        assert_eq!(ids, vec![3, 4, 32]);
        assert_eq!(spells.by_id[&32].name, "Mark");
        assert_eq!(spells.by_id[&4].image, "SummonerFlash.png");
        assert!(spells.by_id[&4].mayhem && spells.by_id[&32].mayhem && !spells.by_id[&3].mayhem);
    }

    #[test]
    fn a_list_without_mayhem_spells_is_refused() {
        let json = SUMMONER_SAMPLE.replace("\"KIWI\"", "\"KIWI_OLD\"");
        assert!(Spells::parse(&json).unwrap_err().contains("no spell for mode KIWI"));
        assert!(Spells::parse("[]").unwrap_err().contains("no data"));
    }

    #[test]
    fn names_are_the_mayhem_spells_and_any_the_pairs_use() {
        let spells = Spells::parse(SUMMONER_SAMPLE).unwrap();
        let names = |used: &[i64]| spells.names(used.iter().copied());
        assert_eq!(names(&[]).unwrap(), BTreeMap::from([(4, "Flash".into()), (32, "Mark".into())]));
        assert_eq!(names(&[4, 3]).unwrap()[&3], "Exhaust", "a used spell outside Mayhem gets its name");
        assert!(names(&[99]).unwrap_err().contains("summoner spell 99"));
    }

    #[test]
    fn adds_a_small_icon_per_spell_beside_the_item_icons() {
        let spells = Spells::parse(SUMMONER_SAMPLE).unwrap();
        let names = spells.names([]).unwrap();
        let v = "16.23.1";
        let served = Served(
            HashMap::from([
                (icon_url(v, "SummonerFlash.png"), png()),
                (icon_url(v, "SummonerSnowball.png"), png()),
            ]),
            Default::default(),
        );
        let mut icons = Icons { version: 5, png: BTreeMap::from([(3118, png())]) };
        add_icons(&mut icons, &spells, &names, &served, v).unwrap();
        assert_eq!(icons.png.keys().copied().collect::<Vec<_>>(), vec![4, 32, 3118]);
        let flash = image::load_from_memory(&icons.png[&4]).unwrap();
        assert_eq!((flash.width(), flash.height()), (items::ICON_SIZE, items::ICON_SIZE));
        assert_eq!(Icons::decode(&icons.encode()).unwrap(), icons, "the file still loads");
        assert_eq!(*served.1.borrow(), vec![items::ICON_MAX_BYTES; 2], "each icon is asked with its cap");
        assert_eq!(items::ICON_MAX_BYTES, 1 << 20);
    }

    #[test]
    fn a_spell_id_an_item_icon_has_or_a_missing_icon_is_an_error() {
        let spells = Spells::parse(SUMMONER_SAMPLE).unwrap();
        let names = spells.names([]).unwrap();
        let v = "16.23.1";
        let served = Served(HashMap::from([(icon_url(v, "SummonerFlash.png"), png())]), Default::default());
        let mut clash = Icons { version: 5, png: BTreeMap::from([(32, png())]) };
        let err = add_icons(&mut clash, &spells, &names, &served, v).unwrap_err();
        assert!(err.contains("summoner spell 32 has the same id as an item icon"), "{err}");
        let mut icons = Icons::default();
        let err = add_icons(&mut icons, &spells, &names, &served, v).unwrap_err();
        assert!(err.contains("SummonerSnowball.png: 404"), "{err}");
    }

    #[test]
    fn urls() {
        assert!(summoner_url("16.23.1").ends_with("/cdn/16.23.1/data/en_US/summoner.json"));
        assert!(
            icon_url("16.23.1", "SummonerFlash.png").ends_with("/cdn/16.23.1/img/spell/SummonerFlash.png")
        );
    }
}
