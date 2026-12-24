//! Items from Riot's Data Dragon, AramHex core builds, and item icons for the play-style list.

use augur_core::styles::Damage;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const VERSIONS_URL: &str = "https://ddragon.leagueoflegends.com/api/versions.json";
/// Download caps. `versions.json` is about 100 KiB, `item.json` about 700 KiB, an icon a few KiB.
pub const VERSIONS_MAX_BYTES: u64 = 1024 * 1024;
pub const ITEM_MAX_BYTES: u64 = 8 * 1024 * 1024;
pub const ICON_MAX_BYTES: u64 = 1024 * 1024;
/// Icons are scaled to this many pixels square before they are bundled.
pub const ICON_SIZE: u32 = 48;
/// An item that costs this much or more in all, boots aside, is a finished item.
pub const FINISHED_GOLD: u32 = 2000;
/// A component that costs this much or more already says which build it's for.
pub const PART_GOLD: u32 = 800;
/// Fewer Howling Abyss items than this giving ability power, or attack damage, means a stat key
/// moved in item.json: every build would read as tank. 16.24 has 54 and 65.
pub const MIN_DAMAGE_ITEMS: usize = 15;
/// Howling Abyss copies of items have ids from here up to `ABYSS_COPIES + 9999`.
const ABYSS_COPIES: i64 = 120_000;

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

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    /// Gives ability power / attack damage.
    pub ap: bool,
    pub ad: bool,
    /// What it costs in all, its components included.
    pub gold: u32,
    pub boots: bool,
    /// The items it's made from, by base id.
    pub from: Vec<i64>,
}

/// Items you can buy on Howling Abyss (map 12), by id. Only base ids (under 10000) are kept: Riot
/// also lists mode copies of most items (771004 for 1004, 223084 for 3084) under the same names.
/// A few items are on the Abyss only as their Abyss copy (126697 for Hubris, whose 6697 isn't):
/// those are kept under the base id.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Items {
    pub by_id: BTreeMap<i64, Item>,
    /// Items that turn into another on the Abyss (Data Dragon's `specialRecipe`), by base id: what it
    /// turns into -> (what you buy, its own name). Read before the buyable filter: the transformed
    /// item can't be bought.
    pub transforms: BTreeMap<i64, (i64, String)>,
}

/// The id the list keeps an item by (`augur_core::builds::list_id`, the one rule): a mode copy (id
/// 10000 and up) is its base item, 126697 is 6697; an item that turned into another is the one you
/// buy, Seraph's Embrace 3040 is Archangel's Staff 3003.
pub fn base_id(id: i64) -> i64 {
    augur_core::builds::list_id(id)
}

impl Items {
    pub fn parse(item_json: &str) -> Result<Items, String> {
        let root: Value = serde_json::from_str(item_json).map_err(|e| format!("item.json: {e}"))?;
        let data = root.get("data").and_then(Value::as_object).ok_or("item.json has no data")?;
        let mut by_id = BTreeMap::new();
        let mut copies = BTreeMap::new();
        let mut transforms = BTreeMap::new();
        for (id, v) in data {
            let Ok(id) = id.parse::<i64>() else { continue };
            let on_abyss = v.pointer("/maps/12").and_then(Value::as_bool) == Some(true);
            let buyable = v.pointer("/gold/purchasable").and_then(Value::as_bool) == Some(true)
                && v.get("inStore").and_then(Value::as_bool) != Some(false);
            let name = v.get("name").and_then(Value::as_str).unwrap_or("").trim();
            let abyss_copy = (ABYSS_COPIES..ABYSS_COPIES + 10000).contains(&id);
            if let Some(from) = v.get("specialRecipe").and_then(Value::as_i64).filter(|_| on_abyss) {
                let base = augur_core::builds::base_item;
                transforms.insert(base(id), (base(from), name.to_string()));
            }
            if (id >= 10000 && !abyss_copy) || !on_abyss || !buyable || name.is_empty() {
                continue;
            }
            let stat =
                |key: &str| v.pointer(&format!("/stats/{key}")).and_then(Value::as_f64).unwrap_or(0.0) > 0.0;
            let from = v.get("from").and_then(Value::as_array).into_iter().flatten();
            let item = Item {
                name: name.to_string(),
                ap: stat("FlatMagicDamageMod"),
                ad: stat("FlatPhysicalDamageMod"),
                gold: v.pointer("/gold/total").and_then(Value::as_u64).unwrap_or(0) as u32,
                boots: v
                    .get("tags")
                    .and_then(Value::as_array)
                    .is_some_and(|t| t.iter().any(|x| x == "Boots")),
                from: from.filter_map(|x| x.as_str()?.parse().ok()).map(base_id).collect(),
            };
            if abyss_copy {
                // Keyed by the copy's own base id, not `base_id`: `by_id` holds real items, and `get`
                // applies `base_id` when it looks one up.
                copies.insert(augur_core::builds::base_item(id), item);
            } else {
                by_id.insert(id, item);
            }
        }
        for (id, item) in copies {
            by_id.entry(id).or_insert(item);
        }
        if by_id.is_empty() {
            return Err("item.json has no Howling Abyss items".into());
        }
        Ok(Items { by_id, transforms })
    }

    /// Refuses items where under `MIN_DAMAGE_ITEMS` give ability power or under that many give
    /// attack damage. Not part of `parse`: small item lists are fine there.
    pub fn check_damage_stats(&self) -> Result<(), String> {
        let ap = self.by_id.values().filter(|i| i.ap).count();
        let ad = self.by_id.values().filter(|i| i.ad).count();
        if ap < MIN_DAMAGE_ITEMS || ad < MIN_DAMAGE_ITEMS {
            return Err(format!(
                "Data Dragon's item.json: {ap} Howling Abyss items give ability power and {ad} give attack \
                 damage, under {MIN_DAMAGE_ITEMS} for one of them; a stat may have been renamed"
            ));
        }
        Ok(())
    }

    /// How much an item counts toward AP and AD: half each when it gives both, otherwise a whole
    /// point to the one it gives, none for neither. Mode copies (id 10000 and up) weigh like their
    /// base item, and a transformed item like the one you buy; an item not on the Abyss weighs nothing.
    pub fn damage_weight(&self, id: i64) -> (f64, f64) {
        match self.get(id) {
            Some(Item { ap: true, ad: true, .. }) => (0.5, 0.5),
            Some(Item { ap: true, .. }) => (1.0, 0.0),
            Some(Item { ad: true, .. }) => (0.0, 1.0),
            _ => (0.0, 0.0),
        }
    }

    /// An item by its id, a mode copy's id or a transformed item's id (`base_id`).
    pub fn get(&self, id: i64) -> Option<&Item> {
        self.by_id.get(&base_id(id))
    }

    /// `FINISHED_GOLD` or more in all, and not boots.
    pub fn finished(&self, id: i64) -> bool {
        self.get(id).is_some_and(|i| !i.boots && i.gold >= FINISHED_GOLD)
    }

    /// The components in an item's recipe, and in theirs, that cost from `PART_GOLD` up to below
    /// `FINISHED_GOLD` and aren't boots.
    pub fn parts(&self, id: i64) -> BTreeSet<i64> {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<i64> = self.get(id).map(|i| i.from.clone()).unwrap_or_default();
        while let Some(part) = todo.pop() {
            match self.by_id.get(&part) {
                Some(item) if seen.insert(part) => todo.extend(&item.from),
                _ => {}
            }
        }
        seen.retain(|p| self.by_id[p].gold >= PART_GOLD && !self.by_id[p].boots && !self.finished(*p));
        seen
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

/// Champion id -> the items of its most-played AramHex core build (by games), Abyss copies under
/// their base id.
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
            .map(|a| a.iter().filter_map(|i| i.as_str()?.parse().ok()).map(base_id).collect())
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

/// The review lines for `items.transforms` against the app's table (`augur_core::builds::TRANSFORMS`):
/// one Data Dragon has that the table lacks, from an item the list can name (new); one the table has
/// that Data Dragon no longer does, or whose turned-into id is an item you can buy now (gone: either
/// way `list_id` would fold a real item into another); and one whose bought item is itself a
/// transform (chain: `list_id` takes one step). The data is right either way; a line says an app
/// change is due.
pub fn new_transforms(items: &Items) -> Vec<String> {
    let table = augur_core::builds::TRANSFORMS;
    let mut lines = Vec::new();
    for (to, (from, turned)) in &items.transforms {
        if !table.contains(&(*to, *from)) && items.by_id.contains_key(from) {
            let bought = &items.by_id[from].name;
            lines.push(format!(
                "item transform: {bought} ({from}) turns into {turned} ({to}) on the Abyss, and the \
                 app's table (augur_core::builds::TRANSFORMS) doesn't have it: owning {turned} asks for \
                 {bought} again until an app release adds it"
            ));
        }
    }
    for (to, from) in table {
        let listed = items.transforms.get(&to).is_some_and(|(f, _)| *f == from);
        if !listed || items.by_id.contains_key(&to) {
            let name = items.by_id.get(&to).map_or("an item".to_string(), |i| i.name.clone());
            let bought = items.by_id.get(&from).map_or("an item".to_string(), |i| i.name.clone());
            lines.push(format!(
                "item transform gone: {name} ({to}) from {bought} ({from}) is in the app's table \
                 (augur_core::builds::TRANSFORMS) but Data Dragon no longer turns {from} into it on the \
                 Abyss, or sells it: the app counts {to} as {from} until an app release drops the pair"
            ));
        }
    }
    for (to, (from, turned)) in &items.transforms {
        if items.transforms.contains_key(from) {
            lines.push(format!(
                "item transform chain: {turned} ({to}) comes from {from}, which is itself a transform: \
                 augur_core::builds::list_id takes one step, so it needs an app change"
            ));
        }
    }
    lines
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
    fn under_fifteen_items_giving_ap_or_ad_is_refused() {
        // 30 items: the first `ap` give AP, the last `ad` give AD.
        let items = |ap: i64, ad: i64| Items {
            by_id: (0..30)
                .map(|i| (1000 + i, Item { ap: i < ap, ad: i >= 30 - ad, ..Item::default() }))
                .collect(),
            ..Items::default()
        };
        assert_eq!(MIN_DAMAGE_ITEMS, 15);
        assert!(items(15, 15).check_damage_stats().is_ok());
        assert_eq!(
            items(14, 30).check_damage_stats().unwrap_err(),
            "Data Dragon's item.json: 14 Howling Abyss items give ability power and 30 give attack damage, under 15 \
             for one of them; a stat may have been renamed"
        );
        assert!(items(30, 14).check_damage_stats().is_err());
        assert!(items(0, 0).check_damage_stats().is_err());
    }

    /// Infinity Edge (3031) from B. F. Sword (1038), Pickaxe (1037) and Cloak of Agility (1018); B. F.
    /// Sword from two Long Swords (1036); Berserker's Greaves (3006); Hubris only as its Abyss copy
    /// (126697, from 3134), and an Abyss copy (123031) of an item the Abyss has anyway.
    const RECIPES: &str = r#"{"data": {
      "3031": {"name": "Infinity Edge", "maps": {"12": true}, "gold": {"purchasable": true, "total": 3500},
               "tags": ["CriticalStrike", "Damage"], "from": ["1038", "1037", "1018"],
               "stats": {"FlatPhysicalDamageMod": 75}},
      "123031": {"name": "Infinity Edge", "maps": {"12": true}, "gold": {"purchasable": true, "total": 3400}},
      "1038": {"name": "B. F. Sword", "maps": {"12": true}, "gold": {"purchasable": true, "total": 1300},
               "from": ["1036", "1036"], "into": ["3031"]},
      "1037": {"name": "Pickaxe", "maps": {"12": true}, "gold": {"purchasable": true, "total": 875}},
      "1018": {"name": "Cloak of Agility", "maps": {"12": true}, "gold": {"purchasable": true, "total": 600}},
      "1036": {"name": "Long Sword", "maps": {"12": true}, "gold": {"purchasable": true, "total": 350}},
      "3006": {"name": "Berserker's Greaves", "maps": {"12": true}, "gold": {"purchasable": true, "total": 1100},
               "tags": ["AttackSpeed", "Boots"]},
      "6697": {"name": "Hubris", "maps": {"12": false}, "gold": {"purchasable": true, "total": 2800}},
      "126697": {"name": "Hubris", "maps": {"12": true}, "gold": {"purchasable": true, "total": 2950},
                 "from": ["3134"], "stats": {"FlatPhysicalDamageMod": 60}},
      "3134": {"name": "Serrated Dirk", "maps": {"12": true}, "gold": {"purchasable": true, "total": 1000}}
    }}"#;

    #[test]
    fn items_know_their_gold_boots_and_recipe() {
        let items = Items::parse(RECIPES).unwrap();
        let edge = &items.by_id[&3031];
        assert_eq!((edge.gold, edge.boots, edge.from.clone()), (3500, false, vec![1038, 1037, 1018]));
        assert!(items.by_id[&3006].boots);
        assert_eq!(items.by_id[&1038].from, vec![1036, 1036]);
    }

    #[test]
    fn finished_items_and_the_parts_they_are_made_of() {
        let items = Items::parse(RECIPES).unwrap();
        assert!(items.finished(3031) && items.finished(126697));
        assert!(
            !items.finished(3006) && !items.finished(1038) && !items.finished(9999),
            "boots, a part, unknown"
        );
        assert_eq!(items.parts(3031), BTreeSet::from([1037, 1038]), "800 gold and up, below finished");
        assert_eq!(items.parts(6697), BTreeSet::from([3134]));
        assert!(items.parts(1036).is_empty() && items.parts(9999).is_empty());
    }

    #[test]
    fn parts_reach_down_the_recipe_tree_and_leave_boots_out() {
        // Zeal Blade (3999) is made of a Cinder (500 gold, too cheap) and Boots (3006); the Cinder
        // is made of a Furnace (900 gold) two levels down from the blade.
        let items = Items::parse(
            r#"{"data": {
              "3999": {"name": "Zeal Blade", "maps": {"12": true}, "gold": {"purchasable": true, "total": 3000},
                       "from": ["1500", "3006"], "stats": {"FlatPhysicalDamageMod": 50}},
              "1500": {"name": "Cinder", "maps": {"12": true}, "gold": {"purchasable": true, "total": 500},
                       "from": ["1900"]},
              "1900": {"name": "Furnace", "maps": {"12": true}, "gold": {"purchasable": true, "total": 900}},
              "3006": {"name": "Berserker's Greaves", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 1100}, "tags": ["Boots"]}
            }}"#,
        )
        .unwrap();
        assert_eq!(items.parts(3999), BTreeSet::from([1900]), "two levels down, no boots, none too cheap");
    }

    #[test]
    fn an_abyss_copy_stands_in_for_an_item_only_it_has() {
        let items = Items::parse(RECIPES).unwrap();
        let hubris = &items.by_id[&6697];
        assert_eq!(
            (hubris.name.as_str(), hubris.gold, hubris.ad),
            ("Hubris", 2950, true),
            "the copy's numbers"
        );
        assert_eq!(items.get(126697), Some(hubris));
        assert_eq!(hubris.from, vec![3134]);
        assert_eq!(items.by_id[&3031].gold, 3500, "the base item wins over its copy");
        assert_eq!(items.damage_weight(126697), (0.0, 1.0));
        assert!(!items.by_id.contains_key(&123031) && !items.by_id.contains_key(&126697));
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

    // AramHex names an Abyss-only item by its Abyss copy (126697 for Hubris); the style list counts
    // it under the base id, as `Items` does.
    #[test]
    fn core_builds_count_abyss_copies_under_their_base_id() {
        let json = r#"{"1": [{"games": 5, "items": ["126697", "3071", "123430", "124011"]}]}"#;
        assert_eq!(core_builds(json).unwrap()[&1], vec![6697, 3071, 3430, 4011]);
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

    #[test]
    fn a_source_s_transformed_item_is_the_item_you_buy() {
        assert_eq!(
            (base_id(3040), base_id(773040), base_id(223121), base_id(2530)),
            (3003, 3003, 3119, 2526)
        );
        assert_eq!((base_id(126697), base_id(3089)), (6697, 3089), "copies and the rest as before");
    }

    #[test]
    fn a_transform_on_the_abyss_the_app_doesnt_know_is_a_review_line() {
        let items = Items::parse(
            r#"{"data": {
              "3003": {"name": "Archangel's Staff", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 2900}},
              "3040": {"name": "Seraph's Embrace", "maps": {"12": true},
                       "gold": {"purchasable": false}, "specialRecipe": 3003},
              "773040": {"name": "Seraph's Embrace", "maps": {"12": true},
                         "gold": {"purchasable": false}, "specialRecipe": 773003},
              "3070": {"name": "Tear of the Goddess", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 400}},
              "9001": {"name": "Teardrop Crown", "maps": {"12": true},
                       "gold": {"purchasable": false}, "specialRecipe": 3070},
              "9002": {"name": "Rift Only", "maps": {"11": true},
                       "gold": {"purchasable": false}, "specialRecipe": 3070},
              "9003": {"name": "Unlisted", "maps": {"12": true},
                       "gold": {"purchasable": false}, "specialRecipe": 8888}}}"#,
        )
        .unwrap();
        let pair = |from: i64, name: &str| (from, name.to_string());
        assert_eq!(
            items.transforms,
            BTreeMap::from([
                (3040, pair(3003, "Seraph's Embrace")),
                (9001, pair(3070, "Teardrop Crown")),
                (9003, pair(8888, "Unlisted")),
            ]),
            "the Abyss's only, by base id; the copy is its base pair"
        );
        let lines = new_transforms(&items);
        assert_eq!(
            lines[0],
            "item transform: Tear of the Goddess (3070) turns into Teardrop Crown (9001) on the Abyss, and \
             the app's table (augur_core::builds::TRANSFORMS) doesn't have it: owning Teardrop Crown asks \
             for Tear of the Goddess again until an app release adds it",
            "Seraph's is known; one from an item the list can't name isn't a line"
        );
        // This sample has only Seraph's of the table's four: the other three read as gone.
        assert_eq!(lines.len(), 1 + 3, "{lines:#?}");
        assert!(lines[1..].iter().all(|l| l.starts_with("item transform gone: ")), "{lines:#?}");
    }

    #[test]
    fn a_stale_or_chained_transform_is_a_review_line() {
        // The table's four as Data Dragon has them; then Seraph's Embrace buyable again (stale) and a chain.
        let items = Items::parse(
            r#"{"data": {
              "3003": {"name": "Archangel's Staff", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 2900}},
              "3004": {"name": "Manamune", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 2900}},
              "3119": {"name": "Winter's Approach", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 2400}},
              "2526": {"name": "Whispering Circlet", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 2250}},
              "3040": {"name": "Seraph's Embrace", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 2900}, "specialRecipe": 3003},
              "3042": {"name": "Muramana", "maps": {"12": true},
                       "gold": {"purchasable": false}, "specialRecipe": 3004},
              "3121": {"name": "Fimbulwinter", "maps": {"12": true},
                       "gold": {"purchasable": false}, "specialRecipe": 3119},
              "2530": {"name": "Diadem of Songs", "maps": {"12": true},
                       "gold": {"purchasable": false}, "specialRecipe": 2526},
              "9004": {"name": "Muramana Ascended", "maps": {"12": true},
                       "gold": {"purchasable": false}, "specialRecipe": 3042}}}"#,
        )
        .unwrap();
        let lines = new_transforms(&items);
        assert_eq!(lines.len(), 2, "{lines:#?}");
        assert!(
            lines.iter().any(|l| l.starts_with("item transform gone: Seraph's Embrace (3040)")),
            "{lines:#?}"
        );
        assert!(
            lines.iter().any(|l| l.starts_with("item transform chain: Muramana Ascended (9004)")),
            "{lines:#?}"
        );
    }

    #[test]
    fn a_buyable_abyss_copy_of_a_turned_into_item_stays_itself_and_is_a_gone_line() {
        // Were Riot to sell Seraph's Embrace on the Abyss as its copy (as Hubris is), the table's pair
        // would fold a real item into Archangel's Staff: it keeps its own id and the build says so.
        let items = Items::parse(
            r#"{"data": {
              "3003": {"name": "Archangel's Staff", "maps": {"12": true},
                       "gold": {"purchasable": true, "total": 2900}},
              "123040": {"name": "Seraph's Embrace", "maps": {"12": true},
                         "gold": {"purchasable": true, "total": 2900}}}}"#,
        )
        .unwrap();
        assert_eq!(
            (items.by_id[&3003].name.as_str(), items.by_id[&3040].name.as_str()),
            ("Archangel's Staff", "Seraph's Embrace")
        );
        let lines = new_transforms(&items);
        let gone = "item transform gone: Seraph's Embrace (3040) from Archangel's Staff (3003)";
        assert!(lines.iter().any(|l| l.starts_with(gone)), "{lines:#?}");
    }
}
