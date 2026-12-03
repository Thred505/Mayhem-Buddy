//! Augur's build-time data tool. Runs on the dev machine, not on players' PCs.
//!
//!   augur-data build                      download every source, rewrite data/
//!   augur-data score <champion> <augment>... [--picked <augment>...]

mod champdata;
mod items;
mod kiwi;
mod style_build;
mod tags;

use augur_core::fetch::{Fetch, Http, text};
use augur_core::pack::{DataPack, Tier};
use augur_core::{aramhex, cdragon, score, tiers};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("build") => build(&data_dir()),
        Some("score") => score_cmd(&data_dir(), &args[1..]),
        _ => {
            Err("usage: augur-data build | augur-data score <champion> <augment>... [--picked <augment>...]"
                .into())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn build(dir: &Path) -> Result<(), String> {
    let http = Http::new();
    let get = |url: &str| -> Result<String, String> { text(http.get(url)?) };

    println!("CommunityDragon augment and champion lists…");
    let cd = |file| cdragon::url(cdragon::BASE, file);
    let mut augments = cdragon::mayhem_augments(&get(&cd(cdragon::CHERRY))?, &get(&cd(cdragon::LISTS))?)?;
    let champions = cdragon::champions(&get(&cd(cdragon::CHAMPIONS))?)?;

    println!("Augment text (about 45 MB)…");
    let texts = kiwi::augment_texts(&get(kiwi::KIWI_BIN_URL)?, &get(kiwi::STRINGTABLE_URL)?)?;
    let auto = tags::draft_all(&augments, &texts);
    write(&dir.join("tags.auto.json"), &tags::auto_json(&augments, &auto))?;
    let edits_path = dir.join("tags.edits.json");
    let edits_json = match std::fs::read_to_string(&edits_path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}".into(),
        Err(e) => return Err(format!("{}: {e}", edits_path.display())),
    };
    let warnings = tags::apply(&mut augments, &auto, &tags::load_edits(&edits_json)?);

    println!("AramHex stats…");
    let latest = aramhex::fetch_latest(&http, aramhex::BASE)?;
    let total = aramhex::download(&http, aramhex::BASE, &latest, aramhex::TOTAL_FILE)?;
    let casual = aramhex::download(&http, aramhex::BASE, &latest, aramhex::CASUAL_FILE)?;
    let tiers = tiers::compute(&augments, &total, &casual);

    let pack = DataPack { patch: latest.patch.clone(), aramhex_seq: latest.seq, augments, champions, tiers };
    let json = pack.to_json();
    DataPack::from_json(&json)?; // what Augur will load must load
    write(&dir.join("starter.json"), &(json + "\n"))?;
    report(&pack, &texts, &total, &warnings);
    Ok(())
}

fn write(path: &Path, contents: &str) -> Result<(), String> {
    std::fs::write(path, contents).map_err(|e| format!("{}: {e}", path.display()))
}

fn report(pack: &DataPack, texts: &HashMap<i64, String>, total: &aramhex::HeroAugments, warnings: &[String]) {
    println!(
        "\nWrote data/starter.json: patch {}, AramHex seq {}, {} augments, {} champions, {} with tiers.",
        pack.patch,
        pack.aramhex_seq,
        pack.augments.len(),
        pack.champions.len(),
        pack.tiers.len()
    );
    let mut counts: BTreeMap<char, usize> = BTreeMap::new();
    for t in pack.tiers.values() {
        for c in t.chars() {
            *counts.entry(c).or_default() += 1;
        }
    }
    let count = |c: char| counts.get(&c).copied().unwrap_or(0);
    let lettered: usize = "SABCD".chars().map(count).sum();
    let share = |c: char| 100.0 * count(c) as f64 / lettered.max(1) as f64;
    println!(
        "Tier spread: S {:.1}%  A {:.1}%  B {:.1}%  C {:.1}%  D {:.1}%   (few games {}, no data {})",
        share('S'),
        share('A'),
        share('B'),
        share('C'),
        share('D'),
        count('?'),
        count('-')
    );
    let no_text: Vec<&str> =
        pack.augments.iter().filter(|a| !texts.contains_key(&a.id)).map(|a| a.name.as_str()).collect();
    let no_tags = pack.augments.iter().filter(|a| a.tags.is_empty()).count();
    println!("Augments without text: {} {:?}", no_text.len(), no_text);
    println!("Augments without tags: {no_tags} (add some in data/tags.edits.json)");
    let outside: HashSet<i64> =
        total.values().flat_map(|m| m.keys().copied()).filter(|id| pack.augment(*id).is_none()).collect();
    println!("AramHex augment ids outside the Mayhem list: {}", outside.len());
    for w in warnings {
        println!("warning: {w}");
    }
}

fn score_cmd(dir: &Path, args: &[String]) -> Result<(), String> {
    let json =
        std::fs::read_to_string(dir.join("starter.json")).map_err(|e| format!("data/starter.json: {e}"))?;
    let pack = DataPack::from_json(&json)?;
    let (champion, rest) = args.split_first().ok_or("score needs a champion name")?;
    let champion = pack.champion_by_name(champion).ok_or(format!("no champion called \"{champion}\""))?;
    let split = rest.iter().position(|a| a == "--picked").unwrap_or(rest.len());
    let find = |name: &String| {
        pack.augment_by_name(name).map(|a| a.id).ok_or(format!("no augment called \"{name}\""))
    };
    let offers = rest[..split].iter().map(find).collect::<Result<Vec<_>, _>>()?;
    let picks = rest.get(split + 1..).unwrap_or(&[]).iter().map(find).collect::<Result<Vec<_>, _>>()?;
    for view in score::score(&pack, Some(champion.id), &offers, &picks) {
        let name = &pack.augment(view.augment_id).expect("offers come from the pack").name;
        let tier = match view.tier {
            Tier::FewGames | Tier::NoData => "few games".to_string(),
            t => t.to_char().to_string(),
        };
        match view.fits {
            Some(f) => println!("{tier:<9}  {name}  (fits {f})"),
            None => println!("{tier:<9}  {name}"),
        }
    }
    Ok(())
}
