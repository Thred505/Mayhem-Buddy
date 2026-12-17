//! Does an older Augur take the rebuilt list, reasons and hand styles in NEW_DATA?
//!
//! Not part of any crate here: the data refresh copies this file to `crates/augur-core/tests/old_loader.rs`
//! in a checkout of an older release and runs
//!
//!   NEW_DATA=<dir> [OLD_LOADER_LEG=tag|base] cargo test --locked -p augur-core --test old_loader -- --nocapture
//!
//! `tag` checks that release's own built-in pack (cards it lacks are noted, not failed); `base`, or no
//! leg, checks the built-in pack the next release compiles in, which is `$NEW_DATA/starter.json`.

use augur_core::icons::Icons;
use augur_core::pack::DataPack;
use augur_core::reasons::Reasons;
use augur_core::styles::{MAX_STYLES_BYTES, StylePack};
use std::collections::{BTreeMap, BTreeSet};

#[test]
fn this_augur_takes_the_rebuilt_list() {
    let dir = std::env::var("NEW_DATA").expect("NEW_DATA names the rebuilt data/ folder");
    let json = std::fs::read_to_string(format!("{dir}/styles.json")).unwrap();
    assert!(json.len() <= MAX_STYLES_BYTES, "{} bytes, over this Augur's {MAX_STYLES_BYTES}", json.len());
    let (pack, warnings) = StylePack::from_json(&json).expect("the list loads");
    assert!(warnings.is_empty(), "warnings: {warnings:?}");
    let shipped_json = include_str!("../../../data/styles.json");
    let (shipped, _) = StylePack::from_json(shipped_json).unwrap();
    assert!(
        pack.version > shipped.version || (pack.version == shipped.version && json == shipped_json),
        "{} is not above {}, and is not the same list",
        pack.version,
        shipped.version
    );
    let order = if pack.version > shipped.version { ">" } else { "= " };
    let icons = Icons::decode(&std::fs::read(format!("{dir}/icons.bin")).unwrap()).expect("icons load");
    assert_eq!(icons.version, pack.version, "the icons are the list's");
    let missing: Vec<_> = pack.items.keys().filter(|id| !icons.png.contains_key(id)).collect();
    assert!(missing.is_empty(), "items without an icon: {missing:?}");
    let raw: serde_json::Value = serde_json::from_str(&json).unwrap();
    let mut ids = BTreeSet::new();
    for c in raw["champions"].as_object().unwrap().values() {
        for p in c["paths"].as_array().into_iter().flatten() {
            ids.extend(p.as_array().unwrap()[..3].iter().map(|v| v.as_i64().unwrap()));
        }
        for f in c["fourth"].as_array().into_iter().flatten() {
            ids.insert(f[0].as_i64().unwrap());
        }
    }
    let unnamed: Vec<_> = ids.iter().filter(|id| !pack.items.contains_key(id)).collect();
    assert!(unnamed.is_empty(), "path or 4th ids without a name: {unnamed:?}");
    println!(
        "OLD-LOADER OK (augur-core {}): {} bytes <= {MAX_STYLES_BYTES}, version {} {} {}{}, 0 warnings, {} styles, {} items with icons, \
         {} path/4th ids named",
        env!("CARGO_PKG_VERSION"),
        json.len(),
        pack.version,
        order.trim(),
        shipped.version,
        if order == ">" { "" } else { " (same list)" },
        pack.styles.len(),
        pack.items.len(),
        ids.len()
    );
}

#[test]
fn this_augur_takes_the_rebuilt_reasons() {
    let dir = std::env::var("NEW_DATA").expect("NEW_DATA names the rebuilt data/ folder");
    let r = std::fs::read_to_string(format!("{dir}/reasons.json")).unwrap();
    Reasons::from_json(&r).expect("reasons load (strict)");
    println!(
        "OLD-LOADER OK reasons (augur-core {}): reasons.json {} bytes, 0 warnings (strict)",
        env!("CARGO_PKG_VERSION"),
        r.len()
    );
}

#[test]
fn this_augur_takes_every_hand_style() {
    let dir = std::env::var("NEW_DATA").expect("NEW_DATA names the rebuilt data/ folder");
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(format!("{dir}/styles.edits.json")).unwrap()).unwrap();
    let (list, _) =
        StylePack::from_json(&std::fs::read_to_string(format!("{dir}/styles.json")).unwrap()).unwrap();
    let ids: Vec<&str> =
        raw["styles"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
    let missing: Vec<_> = ids.iter().filter(|id| list.style(id).is_none()).collect();
    assert!(missing.is_empty(), "hand styles this Augur drops: {missing:?}");
    let blank: Vec<_> = ids.iter().filter(|id| list.style(id).unwrap().play.trim().is_empty()).collect();
    assert!(blank.is_empty(), "hand styles with no play line: {blank:?}");
    println!(
        "OLD-LOADER OK hand styles (augur-core {}): all {} load with a play line",
        env!("CARGO_PKG_VERSION"),
        ids.len()
    );
}

#[test]
fn this_augur_keeps_every_card_of_the_rebuilt_list_with_its_own_built_in_pack() {
    // The app runs retain_known with its compiled-in starter (augur main.rs): a card the exe doesn't
    // know is dropped from a style there, with a warning.
    let dir = std::env::var("NEW_DATA").expect("NEW_DATA names the rebuilt data/ folder");
    let json = std::fs::read_to_string(format!("{dir}/styles.json")).unwrap();
    let (mut list, _) = StylePack::from_json(&json).unwrap();
    let new_starter = std::fs::read_to_string(format!("{dir}/starter.json")).unwrap();
    if std::env::var("OLD_LOADER_LEG").as_deref() == Ok("tag") {
        // This release's own pack. It lacks the cards added since, by definition, so they are noted, not failed.
        // Their names come from the new starter read as plain JSON: this release's parser may refuse it.
        let built_in = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let starter: serde_json::Value = serde_json::from_str(&new_starter).unwrap();
        let names: BTreeMap<i64, String> = starter["augments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| (a["id"].as_i64().unwrap(), a["name"].as_str().unwrap().to_string()))
            .collect();
        let raw: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut lacking = BTreeSet::new();
        for s in raw["styles"].as_array().unwrap() {
            for part in ["core", "support"] {
                for id in s[part].as_array().into_iter().flatten().map(|v| v.as_i64().unwrap()) {
                    if built_in.augment(id).is_none() {
                        lacking.insert(id);
                    }
                }
            }
        }
        let version = env!("CARGO_PKG_VERSION");
        if !lacking.is_empty() {
            let shown: Vec<String> =
                lacking.iter().map(|id| names.get(id).cloned().unwrap_or_else(|| id.to_string())).collect();
            println!(
                "OLD-LOADER NOTE (augur-core {version}): the built-in pack drops {} cards: {}",
                lacking.len(),
                shown.join(", ")
            );
        }
        list.retain_known(&built_in);
        println!(
            "OLD-LOADER OK built-in pack (augur-core {version}): {} cards noted, {} styles kept",
            lacking.len(),
            list.styles.len()
        );
    } else {
        // The pack the next release compiles in: every card of the list must be in it.
        let built_in = DataPack::from_json(&new_starter).unwrap();
        let dropped = list.retain_known(&built_in);
        assert!(dropped.is_empty(), "cards the built-in pack doesn't know: {dropped:?}");
        println!(
            "OLD-LOADER OK built-in pack (augur-core {}): 0 cards noted, {} styles kept",
            env!("CARGO_PKG_VERSION"),
            list.styles.len()
        );
    }
}
