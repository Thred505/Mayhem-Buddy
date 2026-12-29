//! Augur's build-time data tool. Runs on the dev machine, not on players' PCs.
//!
//!   augur-data build [--patch-mix] [--arammeta-commit <sha>]
//!                                         download every source, rewrite data/; stops when Data Dragon
//!                                         and CommunityDragon are on different patches, unless --patch-mix;
//!                                         --arammeta-commit reads AramMeta at that commit, and stops the
//!                                         build when it can't
//!   augur-data bump [<rev>]               for a rollback: versions above what <rev> (HEAD) published
//!   augur-data score <champion> <augment>... [--picked <augment>...]
//!   augur-data texts [--confirm] <style id>...  a hand style's cards beside its tip; --confirm
//!                                         records them as read (data/sources/card-text.json)
//!
//! A new printed line needs a row in scripts/data-action.py, which reads what the build prints.

mod aramkit;
mod arammeta;
mod bins;
mod builds;
mod bump;
mod card_reasons;
mod card_text;
mod chains;
mod champdata;
mod combos;
mod deeparam;
mod items;
mod kiwi;
mod layout;
mod leans;
mod patch;
mod paths;
mod retry;
mod starts;
mod style_build;
mod summoner;
mod tags;
#[cfg(test)]
mod testkit;
mod wod;

use augur_core::fetch::{Fetch, Http, text};
use augur_core::icons::Icons;
use augur_core::pack::{self, Champion, DataPack};
use augur_core::reasons::REASONS_FILE;
use augur_core::{aramhex, cdragon, champion_rates, score, spell_pairs, styles, tiers};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

/// The list's size limit, under what Augur takes (`MAX_STYLES_BYTES`, 2 MiB) to keep room. Augurs
/// before 0.6.0 take 512 KiB at most and keep their old list when it's bigger.
const MAX_LIST_BYTES: usize = 1536 * 1024;
const _: () = assert!(MAX_LIST_BYTES < styles::MAX_STYLES_BYTES, "the build stays under Augur's cap");
/// The share of a card note's line left free by a name the naming rule gives an auto chain whose
/// own name didn't fit: the spare is for names that didn't fit. The notes are measured in egui's
/// own sans; Windows draws them in Segoe UI Semibold, a little wider, so a name that fits only just
/// could still show "…" on a player's PC. No ratio between the two has been measured, so this is a
/// guess. A name that fits keeps it, and a collision's new name needs only to fit, as the names
/// that ship today were given: a guess shouldn't rename or drop chains that ship today.
const NOTE_SPARE: f32 = 0.08;

/// Refuses a list over `MAX_LIST_BYTES`.
fn check_list_size(len: usize) -> Result<(), String> {
    if len > MAX_LIST_BYTES {
        return Err(format!("styles.json would be {len} bytes, over the {MAX_LIST_BYTES}-byte limit"));
    }
    Ok(())
}

/// Refuses a pack whose champion win rates cover under nine in ten of the champions with tiers.
fn check_champion_rates(pack: &DataPack) -> Result<(), String> {
    let with = pack.tiers.keys().filter(|id| pack.champion_rates.contains_key(id)).count();
    if with * 10 < pack.tiers.len() * 9 {
        return Err(format!(
            "AramHex's champion stats give win rates for {with} of the {} champions with tiers, under nine in ten",
            pack.tiers.len()
        ));
    }
    Ok(())
}

/// data/starter.json as main published it, or none before the first build. One that doesn't load stops the
/// build: the shrink check needs it, and a format Augur can't read back would strand every saved copy.
fn published_pack(dir: &Path) -> Result<Option<DataPack>, String> {
    let path = dir.join("starter.json");
    if !path.exists() {
        return Ok(None);
    }
    let json = std::fs::read_to_string(&path).map_err(|e| format!("data/starter.json: {e}"))?;
    DataPack::from_json(&json)
        .map(Some)
        .map_err(|e| format!("data/starter.json (the published pack) doesn't load: {e}"))
}

/// 1 for the first pack, or after one from before versions; else the published one's, one up when anything
/// else in it changed. Augur takes a downloaded pack only at a higher version.
fn pack_version(new: &DataPack, old: Option<&DataPack>) -> u64 {
    match old {
        Some(o) if o.version > 0 => {
            let mut same = new.clone();
            same.version = o.version;
            if same == *o { o.version } else { o.version + 1 }
        }
        _ => 1,
    }
}

/// The app's shrink rules against the published pack: a source gone thin is held here, before any player.
fn check_against_published(new: &DataPack, old: Option<&DataPack>) -> Result<(), String> {
    match old {
        Some(o) => pack::shrink_check(new, o)
            .map_err(|s| format!("the new data/starter.json {s}; not taking it, so the published one stays")),
        None => Ok(()),
    }
}

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data")
}

/// Review files (generic candidates, where each auto entry came from). In `target/`, so they're
/// never committed.
fn review_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target").join(name)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("build") if args.len() <= 4 => build_args(&args[1..]).and_then(|a| build(&data_dir(), &a)),
        Some("bump") if args.len() <= 2 => bump_cmd(&data_dir(), args.get(1).map_or("HEAD", String::as_str)),
        Some("score") => score_cmd(&data_dir(), &args[1..]),
        Some("texts") => texts_cmd(&data_dir(), &args[1..]),
        _ => Err(
            "usage: augur-data build [--patch-mix] [--arammeta-commit <sha>] | augur-data bump [<rev>] | \
                  augur-data score <champion> <augment>... [--picked <augment>...] | \
                  augur-data texts [--confirm] <style id>..."
                .into(),
        ),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// What `augur-data build` was asked: `--patch-mix` builds across Data Dragon and CommunityDragon being on
/// different patches; `--arammeta-commit <sha>` reads AramMeta at that commit and stops if it can't.
#[derive(Debug, PartialEq)]
struct BuildArgs {
    patch_mix: bool,
    arammeta: Option<String>,
}

const BUILD_USAGE: &str = "usage: augur-data build [--patch-mix] [--arammeta-commit <sha>]";

fn build_args(args: &[String]) -> Result<BuildArgs, String> {
    let mut out = BuildArgs { patch_mix: false, arammeta: None };
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--patch-mix" if !out.patch_mix => out.patch_mix = true,
            "--arammeta-commit" if out.arammeta.is_none() => {
                let sha =
                    rest.next().ok_or_else(|| format!("--arammeta-commit needs a commit; {BUILD_USAGE}"))?;
                if !arammeta::is_commit(sha) {
                    return Err(format!(
                        "--arammeta-commit {sha}: not a full commit id (40 lowercase hex digits)"
                    ));
                }
                out.arammeta = Some(sha.clone());
            }
            _ => return Err(format!("{flag}: not accepted here; {BUILD_USAGE}")),
        }
    }
    Ok(out)
}

fn build(dir: &Path, args: &BuildArgs) -> Result<(), String> {
    // Read first, so a damaged copy stops the build before any download.
    let published = published_pack(dir)?;
    let patch_mix = args.patch_mix;
    let http = Http::with_timeouts(retry::timeouts());
    let net = retry::Retry::new(&http);
    let get = |url: &str, max: u64| -> Result<String, String> { text(net.get_capped(url, max)?) };

    println!("Data Dragon and CommunityDragon versions…");
    let version = items::latest_version(&get(items::VERSIONS_URL, items::VERSIONS_MAX_BYTES)?)?;
    let folder = patch::cdragon_patch(&get(patch::METADATA_URL, patch::METADATA_MAX_BYTES)?)?;
    match patch::same_patch(&version, &folder) {
        Ok(()) => println!("Patch {folder}: Data Dragon {version}, CommunityDragon's {folder} folder."),
        // Data Dragon can reach a patch days before CommunityDragon (v0.6.3 was built so).
        Err(e) if patch_mix => println!("PATCH MIX (--patch-mix): {e}. Building anyway."),
        Err(e) => return Err(format!("{e}, or pass --patch-mix to build across the two")),
    }
    println!("CommunityDragon augment and champion lists…");
    let cd_base = cdragon::base_for(&folder);
    let cd = |file| cdragon::url(&cd_base, file);
    let list = |file| get(&cd(file), cdragon::MAX_BYTES);
    let mut augments = cdragon::mayhem_augments(&list(cdragon::CHERRY)?, &list(cdragon::LISTS)?)?;
    let champions = cdragon::champions(&list(cdragon::CHAMPIONS)?)?;

    println!("Augment text (about 45 MB)…");
    let kiwi_bin = get(&kiwi::kiwi_bin_url(&folder), kiwi::KIWI_BIN_MAX_BYTES)?;
    let texts =
        kiwi::augment_texts(&kiwi_bin, &get(&kiwi::stringtable_url(&folder), kiwi::STRINGTABLE_MAX_BYTES)?)?;
    let auto = tags::draft_all(&augments, &texts);
    // Written with starter.json once every download has worked, so a failed build changes nothing but the
    // ARAMKit digest, which a stopped download keeps so the next one resumes.
    let auto_json = tags::auto_json(&augments, &auto);
    let edits_json = read_or_empty(&dir.join("tags.edits.json"))?;
    let warnings = tags::apply(&mut augments, &auto, &tags::load_edits(&edits_json)?);

    println!("AramHex stats…");
    let latest = aramhex::fetch_latest(&net, aramhex::BASE)?;
    let stats = |file| aramhex_bytes(&net, aramhex::BASE, &latest, file, aramhex::STATS_MAX_BYTES);
    let total = aramhex::parse_stats(stats(aramhex::TOTAL_FILE)?)?;
    let casual = aramhex::parse_stats(stats(aramhex::CASUAL_FILE)?)?;
    aramhex::check_rates(&total, aramhex::TOTAL_FILE)?;
    aramhex::check_rates(&casual, aramhex::CASUAL_FILE)?;
    let spell_stats = aramhex::parse_hero_spells(&text(aramhex_bytes(
        &net,
        aramhex::BASE,
        &latest,
        aramhex::SPELLS_FILE,
        aramhex::SPELLS_MAX_BYTES,
    )?)?)?;
    let hero_stats = aramhex::parse_heroes(&text(aramhex_bytes(
        &net,
        aramhex::BASE,
        &latest,
        aramhex::HEROES_FILE,
        aramhex::HEROES_MAX_BYTES,
    )?)?)?;
    let tiers::Table { tiers, rates } = tiers::compute(&augments, &total, &casual);
    let spells = spell_pairs::rank(&spell_stats);
    let champion_rates = champion_rates::rates(&hero_stats);

    let mut pack = DataPack {
        version: 0,
        patch: latest.patch.clone(),
        aramhex_seq: latest.seq,
        augments,
        champions,
        tiers,
        rates,
        spells,
        champion_rates,
    };
    let unlisted = pack.drop_unknown_tiers();
    if unlisted > 0 {
        println!("AramHex champions missing from CommunityDragon's list (tiers dropped): {unlisted}");
    }
    // The bench shows these numbers, and a fresh install has only this copy.
    check_champion_rates(&pack)?;
    check_against_published(&pack, published.as_ref())?;
    pack.version = pack_version(&pack, published.as_ref());
    let json = pack.to_json();
    DataPack::from_json(&json)?; // what Augur will load must load
    // The play-style stage downloads the most and fails the most; it goes first so all five files
    // are written together once every stage has worked.
    let styled = build_styles(
        dir,
        &net,
        &pack,
        &latest,
        &kiwi_bin,
        &texts,
        &version,
        &folder,
        args.arammeta.as_deref(),
        &total,
    )?;
    let starter = json + "\n";
    let mut files: Vec<(&str, &[u8])> =
        vec![("tags.auto.json", auto_json.as_bytes()), ("starter.json", starter.as_bytes())];
    files.extend(styled.files.iter().map(|(name, bytes)| (*name, bytes.as_slice())));
    write_all(dir, &files)?;
    for line in &styled.wrote {
        println!("{line}");
    }
    report(&pack, &texts, &total, &warnings);
    for line in &styled.card_lines {
        println!("{line}");
    }
    Ok(())
}

/// What `build_styles` hands back: the files to write and the "Wrote" lines to print once they are.
struct Styled {
    files: Vec<(&'static str, Vec<u8>)>,
    wrote: Vec<String>,
    /// The card-text guard's lines, printed last so they're seen.
    card_lines: Vec<String>,
}

/// `data/styles.json`, `data/icons.bin` and `data/reasons.json` from `data/styles.edits.json` and
/// game data.
#[allow(clippy::too_many_arguments)] // the build's inputs, the two versions, the pin, AramHex's games
fn build_styles(
    dir: &Path,
    http: &dyn Fetch,
    pack: &DataPack,
    latest: &aramhex::Latest,
    kiwi_bin: &str,
    texts: &HashMap<i64, String>,
    version: &str,
    folder: &str,
    pin: Option<&str>,
    total: &aramhex::HeroAugments,
) -> Result<Styled, String> {
    let get = |url: &str, max: u64| -> Result<String, String> { text(http.get_capped(url, max)?) };
    let edits = style_build::load_edits(&read_or_empty(&dir.join("styles.edits.json"))?)?;
    // Read before the play-style downloads, so a damaged record stops the build early.
    let record = read_record(dir)?;

    println!(
        "\nPlay styles: Data Dragon items and champions, AramHex core builds, averages and Weapon of Destiny \
         items…"
    );
    let items = items::Items::parse(&get(&items::item_url(version), items::ITEM_MAX_BYTES)?)?;
    items.check_damage_stats()?;
    let summoner =
        summoner::Spells::parse(&get(&summoner::summoner_url(version), summoner::SUMMONER_MAX_BYTES)?)?;
    let spell_names = summoner.names(pack.spells.values().flatten().flat_map(|p| p.spells))?;
    let core_bytes = aramhex_bytes(
        http,
        aramhex::BASE,
        latest,
        aramhex::CORE_BUILDS_FILE,
        aramhex::CORE_BUILDS_MAX_BYTES,
    )?;
    let core_text = text(core_bytes)?;
    let core_builds = items::core_builds(&core_text)?;
    let averages =
        aramhex_bytes(http, aramhex::BASE, latest, paths::AVERAGES_FILE, paths::AVERAGES_MAX_BYTES)?;
    let aramhex_rows = paths::aramhex_rows(&core_text)?;
    let fallback_paths =
        paths::aramhex_paths(&aramhex_rows, &paths::aramhex_averages(&text(averages)?)?, &items);
    let wod_bytes = aramhex_bytes(
        http,
        aramhex::BASE,
        latest,
        aramhex::HERO_AUGMENT_ITEMS_FILE,
        aramhex::HERO_AUGMENT_ITEMS_MAX_BYTES,
    )?;
    let wod = wod::read(&text(wod_bytes)?)?;
    // AramMeta: one read for every reader. Anything wrong leaves each reader without it, said once.
    // With a commit given (--arammeta-commit, to build a list again exactly), it stops the build.
    println!("\nAramMeta's Weapon of Destiny picks…");
    let (best, lines) = arammeta::arammeta_picks(http, pin, &latest.patch)?;
    for line in &lines {
        println!("review: {line}; Destiny shows AramHex's item alone");
    }
    println!(
        "AramMeta picks: {}, carried over {}, unread {}",
        best.by_champion.len(),
        best.carried.len(),
        best.unread
    );
    let values = kiwi::augment_values(kiwi_bin)?;
    let facts = champdata::champions(&get(&champdata::full_url(version), champdata::FULL_MAX_BYTES)?)?;
    let roles = facts.iter().map(|(id, f)| (*id, f.roles.clone())).collect();
    let cooldowns = facts.iter().map(|(id, f)| (*id, f.cooldowns.clone())).collect();
    let unread: Vec<&str> =
        pack.champions.iter().filter(|c| !facts.contains_key(&c.id)).map(|c| c.name.as_str()).collect();

    println!("arammayhem combos…");
    let combos = combos::parse(&http.get_capped(combos::URL, combos::MAX_BYTES as u64)?)?;
    println!("ARAMKit pairs (each champion file a second apart, only for a new ARAMKit data set)…");
    let digest_path = dir.join(aramkit::DIGEST_FILE);
    let previous_digest = match std::fs::read_to_string(&digest_path) {
        Ok(s) => Some(aramkit::Digest::from_json(&s)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", digest_path.display())),
    };
    // Compared before saving: a format change at ARAMKit must not become the saved digest.
    let compare_with =
        aramkit::baseline(previous_digest.as_ref(), || bump::git_show(dir, "HEAD", aramkit::DIGEST_FILE))?;
    // Saved once it passes `check_against`, and also when the download stops part way: it only reflects
    // ARAMKit's data, so a later failure needn't download it again, and a stopped one resumes.
    let save_digest = |d: &aramkit::Digest| -> Result<(), String> {
        std::fs::create_dir_all(dir.join("sources")).map_err(|e| format!("data/sources: {e}"))?;
        write_all(dir, &[(aramkit::DIGEST_FILE, d.to_json().as_bytes())])
    };
    let mut digest = match aramkit::fetch_digest(
        http,
        aramkit::BASE,
        previous_digest.as_ref(),
        Duration::from_secs(1),
        &items,
        version,
    ) {
        Ok(d) => d,
        Err(stopped) => {
            if let Some(partial) = &stopped.partial {
                save_digest(partial)?;
                return Err(format!(
                    "{} (what was read is saved in data/{}, so a build in this folder resumes from it; a Data \
                     workflow run reads the set again from the start)",
                    stopped.error,
                    aramkit::DIGEST_FILE
                ));
            }
            return Err(stopped.error);
        }
    };
    // What a missing champion kept from the last set names only augments this patch has.
    let mayhem: HashSet<i64> = pack.augments.iter().map(|a| a.id).collect();
    aramkit::trim_missing(&mut digest, &|a| mayhem.contains(&a));
    if let Some(before) = &compare_with {
        aramkit::check_against(before, &digest)?;
    }
    aramkit::check_starts(&digest)?;
    save_digest(&digest)?;
    for line in missing_lines(&pack.champions, &digest) {
        println!("{line}");
    }
    let aramkit_ref = |id| aramkit::champion_url(aramkit::BASE, &digest.data_path, id);
    // Autos that won't ship take no part in naming.
    let left_out: BTreeSet<String> = edits
        .skip_auto
        .iter()
        .cloned()
        .chain(edits.styles.iter().filter(|e| e.id.starts_with("auto-")).map(|e| e.id.clone()))
        .collect();
    // The overlay's own note check, so no auto chain ships a name its card would cut; a name given
    // because a chain's own didn't fit also leaves room to spare.
    let note_fit = augur_ui::note_fit::NoteFit::new();
    let fits = |name: &str, full: u32| note_fit.style_fits(name, full, false);
    let spare_fit = augur_ui::note_fit::NoteFit::new().with_spare(NOTE_SPARE);
    let fits_new = |name: &str, full: u32| spare_fit.style_fits(name, full, false);
    let auto = chains::build(&chains::Inputs {
        pack,
        roles: &roles,
        combos: &combos,
        aramkit: &digest.pairs,
        aramkit_ref: &aramkit_ref,
        left_out: &left_out,
        fits: &fits,
        fits_new: &fits_new,
        games: &|champion, augment| aramhex::games(total, champion, augment),
    })?;
    for line in &auto.log {
        println!("{line}");
    }
    // Review files first, so a failure here leaves data/ as it was.
    std::fs::create_dir_all(review_file("")).map_err(|e| format!("target/: {e}"))?;
    let candidates = serde_json::to_string_pretty(&auto.candidates).expect("candidates serialize") + "\n";
    write(&review_file("style-candidates.json"), &candidates)?;
    let sources = serde_json::to_string_pretty(&auto.review).expect("review serializes") + "\n";
    write(&review_file("style-auto-sources.json"), &sources)?;

    println!(
        "Card leans and reasons: DeepARAM's augment catalog and kit numbers (commit {})…",
        &deeparam::COMMIT[..7]
    );
    let catalog = deeparam::catalog(
        &http.get_capped(&deeparam::url(deeparam::CATALOG_FILE), deeparam::CATALOG_MAX_BYTES)?,
    )?;
    let kits =
        deeparam::kits(&http.get_capped(&deeparam::url(deeparam::KITS_FILE), deeparam::KITS_MAX_BYTES)?)?;
    let cards = leans::cards(&digest.builds, pack, &leans::augment_facts(pack, texts, &catalog));

    let patch: String = version.split('.').take(2).collect::<Vec<_>>().join(".");
    let previous = match std::fs::read_to_string(dir.join(styles::STYLES_FILE)) {
        Ok(s) => Some(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("data/styles.json: {e}")),
    };
    let game = style_build::GameData {
        pack,
        patch: &patch,
        roles: &roles,
        cooldowns: &cooldowns,
        values: &values,
        texts,
        card_text: &record,
        items: &items,
        spells: &spell_names,
        core_builds: &core_builds,
        wod: &wod,
        best: &best,
        main_build: &digest.main_build,
        builds: &digest.builds,
        cards: &cards,
        paths: &digest.paths,
        fourth: &digest.fourth,
        fallback_paths: &fallback_paths,
        starts: &digest.starts,
        auto: &auto,
    };
    let built = style_build::build(&edits, &game, previous.as_deref())?;
    write(&review_file("wod-items.md"), &wod::report(pack, &wod, &built.styles, &best))?;
    let item_paths = paths::report(pack, &built.styles, &digest.paths, &aramhex_rows, &built.fallback);
    write(&review_file("item-paths.md"), &item_paths.text)?;
    write(&review_file("card-text.md"), &card_text::review(&built.held))?;
    let mut card_lines: Vec<String> = built.held.iter().map(card_text::line).collect();
    if card_lines.is_empty() {
        card_lines.push(format!(
            "Card text: every hand style's cards read as confirmed ({} styles).",
            edits.styles.len()
        ));
    } else {
        card_lines.push("Re-read those cards: see target/card-text.md (not committed).".into());
    }
    let json = built.json.clone();
    check_list_size(json.len())?;

    let ranked: Vec<Champion> =
        pack.champions.iter().filter(|c| pack.tiers.contains_key(&c.id)).cloned().collect();
    println!("CommunityDragon champion files for {} champions (one a second)…", ranked.len());
    let (bins, bin_warnings) = bins::fetch_all(http, folder, &ranked, Duration::from_secs(1))?;
    let previous_reasons = read_optional(&dir.join(REASONS_FILE))?;
    let reasons = card_reasons::build(
        &card_reasons::Inputs {
            pack,
            styles: &built.styles,
            texts,
            ddragon: &facts,
            bins: &bins,
            catalog: &catalog,
            kits: &kits,
            strong_pairs: &digest.strong,
            hand: &edits.reasons,
            bin_warnings: &bin_warnings,
        },
        previous_reasons.as_deref(),
    )?;
    write(&review_file("reasons-review.md"), &reasons.review)?;

    println!(
        "Icons for {} items and {} summoner spells…",
        built.styles.items.len(),
        built.styles.spells.len()
    );
    let mut icons = Icons { version: built.styles.version, png: BTreeMap::new() };
    for id in built.styles.items.keys() {
        let png = http.get_capped(&items::icon_url(version, *id), items::ICON_MAX_BYTES)?;
        icons.png.insert(*id, items::small_icon(&png).map_err(|e| format!("item {id}'s icon: {e}"))?);
    }
    summoner::add_icons(&mut icons, &summoner, &built.styles.spells, http, version)?;
    let icon_bytes = loadable_icons(&icons)?;

    let all_targets = || built.styles.styles.iter().flat_map(|s| s.targets.values());
    let targets = all_targets().count();
    let held = all_targets().filter(|t| t.hold.is_some()).count();
    let shown = all_targets().filter(|t| t.shown_hold().is_some()).count();
    let mut wrote = Vec::new();
    wrote.push(format!(
        "\nWrote data/styles.json v{} (patch {patch}, {} KB): {} styles, {targets} champion targets \
         ({held} with held ranks, {shown} saving 50+ haste), {} items, {} summoner spells, {} grants.",
        built.styles.version,
        json.len() / 1024,
        built.styles.styles.len(),
        built.styles.items.len(),
        built.styles.spells.len(),
        built.styles.grants.len()
    ));
    let builds: Vec<&[styles::BuildOption]> =
        built.styles.champions.values().map(|c| c.builds.as_slice()).filter(|b| !b.is_empty()).collect();
    let has = |b: &[styles::BuildOption], f: styles::Family| b.iter().any(|o| o.family == f);
    wrote.push(format!(
        "Builds: {} champions, {} with two or more ({} AP and AD); gold for {} items, {} of them parts.",
        builds.len(),
        builds.iter().filter(|b| b.len() > 1).count(),
        builds.iter().filter(|b| has(b, styles::Family::Ap) && has(b, styles::Family::Ad)).count(),
        built.styles.item_gold.len(),
        built.styles.parts.len()
    ));
    let options = || builds.iter().flat_map(|b| b.iter());
    wrote.push(format!(
        "Starting items: {} of {} builds, and {} of {} main builds.",
        options().filter(|o| !o.starters.is_empty()).count(),
        options().count(),
        builds.iter().filter(|b| !b[0].starters.is_empty()).count(),
        builds.len()
    ));
    let before = previous.as_deref().and_then(|p| styles::StylePack::from_json(p).ok()).map(|(s, _)| s);
    wrote.push(starts::line(&built.styles, &digest.starts, before.as_ref()));
    let wod_champions = built.styles.champions.values().filter(|c| !c.wod.is_empty()).count();
    wrote.push(format!(
        "Weapon of Destiny: a first item for {wod_champions} of {} champions; their games are in \
         target/wod-items.md (not committed).",
        built.styles.champions.len()
    ));
    wrote.push(item_paths.line);
    wrote.push(format!("Wrote data/icons.bin ({} KB).", icon_bytes.len() / 1024));
    let lines: usize =
        reasons.reasons.strong.values().chain(reasons.reasons.weak.values()).map(BTreeMap::len).sum();
    wrote.push(format!(
        "Wrote data/reasons.json v{} ({} KB): {lines} card lines in {} wordings. Review: target/reasons-review.md (not committed).",
        reasons.reasons.version,
        reasons.json.len() / 1024,
        reasons.reasons.strings.len()
    ));
    for w in &reasons.log {
        // Some lines already carry the prefix.
        println!("{}{w}", if w.starts_with("reasons:") { "" } else { "reasons: " });
    }
    println!("{}", built.destiny_line);
    for line in &built.log {
        println!("{line}");
    }
    for line in &built.offered {
        println!("{line}");
    }
    println!(
        "Wrote target/style-candidates.json ({} generic candidates) and target/style-auto-sources.json \
         (not committed).",
        auto.candidates.len()
    );
    for line in &built.review {
        println!("review: {line}");
    }
    let champion = |id: i64| {
        (pack.champions.iter().find(|c| c.id == id)).map_or_else(|| id.to_string(), |c| c.name.clone())
    };
    for line in starts::off_type(&built.styles, &items, champion) {
        println!("review: {line}");
    }
    for line in items::new_transforms(&items) {
        println!("review: {line}");
    }
    if !unread.is_empty() {
        println!("Champions missing from Data Dragon: {unread:?}");
    }
    let files = vec![
        (styles::STYLES_FILE, json.into_bytes()),
        (styles::ICONS_FILE, icon_bytes),
        (REASONS_FILE, reasons.json.into_bytes()),
    ];
    Ok(Styled { files, wrote, card_lines })
}

/// Rewrite the list, its icons, the card reasons and the pack at versions above what `rev` published.
fn bump_cmd(dir: &Path, rev: &str) -> Result<(), String> {
    let read = |name: &str| std::fs::read(dir.join(name)).map_err(|e| format!("data/{name}: {e}"));
    let read_text = |name: &str| text(read(name)?).map_err(|e| format!("data/{name}: {e}"));
    let current = bump::Files {
        styles: read_text(styles::STYLES_FILE)?,
        icons: read(styles::ICONS_FILE)?,
        reasons: read_text(REASONS_FILE)?,
        starter: read_text("starter.json")?,
    };
    let published = bump::Published {
        styles: bump::git_show(dir, rev, styles::STYLES_FILE)?,
        reasons: bump::git_show(dir, rev, REASONS_FILE)?,
        starter: bump::git_show(dir, rev, "starter.json")?,
    };
    let out = bump::bump(&current, &published, rev)?;
    let mut files: Vec<(&str, &[u8])> = Vec::new();
    if out.files.styles != current.styles {
        files.push((styles::STYLES_FILE, out.files.styles.as_bytes()));
        files.push((styles::ICONS_FILE, &out.files.icons));
    }
    if out.files.reasons != current.reasons {
        files.push((REASONS_FILE, out.files.reasons.as_bytes()));
    }
    if out.files.starter != current.starter {
        files.push(("starter.json", out.files.starter.as_bytes()));
    }
    write_all(dir, &files)?;
    for line in &out.log {
        println!("{line}");
    }
    Ok(())
}

/// One line for each champion ARAMKit's set has no file for, naming it and saying whether its ARAMKit data is
/// kept from the last set. The Data workflow publishes with these as notices.
fn missing_lines(champions: &[Champion], digest: &aramkit::Digest) -> Vec<String> {
    (digest.missing.iter())
        .map(|id| {
            let name =
                champions.iter().find(|c| c.id == *id).map_or(format!("champion {id}"), |c| c.name.clone());
            let kept = [
                digest.pairs.contains_key(id),
                digest.strong.contains_key(id),
                digest.main_build.contains_key(id),
                digest.builds.contains_key(id),
                digest.paths.contains_key(id),
                digest.fourth.contains_key(id),
                digest.starts.contains_key(id),
            ];
            let what = if kept.contains(&true) {
                "its ARAMKit data is kept from the last set"
            } else {
                "it has no ARAMKit data"
            };
            format!("ARAMKit has no file for {name} ({id}) in {}; {what}", digest.data_path)
        })
        .collect()
}

/// One file of AramHex's `latest`, verified against its SHA-256. A body that fails it is fetched once
/// more (a CDN can hand out a copy cut short); a second failure names the URL, so the Data workflow
/// reads it as a download another day may fix. The app's refresh asks once, on purpose.
fn aramhex_bytes(
    fetch: &dyn Fetch,
    base: &str,
    latest: &aramhex::Latest,
    file: &str,
    max: u64,
) -> Result<Vec<u8>, String> {
    let sha = |e: &String| e.contains("SHA-256 mismatch");
    match aramhex::download_bytes(fetch, base, latest, file, max) {
        Err(e) if sha(&e) => aramhex::download_bytes(fetch, base, latest, file, max)
            .map_err(|e| if sha(&e) { format!("{}: {e}", aramhex::file_url(base, latest, file)) } else { e }),
        done => done,
    }
}

/// `data/sources/card-text.json`, or an empty record (every hand style held) when there is none.
fn read_record(dir: &Path) -> Result<card_text::Record, String> {
    match read_optional(&dir.join(card_text::FILE))? {
        Some(s) => card_text::Record::from_json(&s),
        None => Ok(card_text::Record::default()),
    }
}

/// `texts [--confirm] <style id>...`: whether to confirm, and the style ids.
fn texts_args(args: &[String]) -> Result<(bool, Vec<&str>), String> {
    let (confirm, ids) = match args.split_first() {
        Some((flag, rest)) if flag == "--confirm" => (true, rest),
        _ => (false, args),
    };
    if ids.is_empty() || ids.iter().any(|id| id.starts_with('-')) {
        return Err("usage: augur-data texts [--confirm] <style id>...".into());
    }
    Ok((confirm, ids.iter().map(String::as_str).collect()))
}

/// Print each named hand style's cards as kiwi has them now, beside its play and why. With
/// `--confirm`, record them as read for those styles in `data/sources/card-text.json`. That's all
/// or nothing: a style that isn't found, or a card without text, writes nothing.
fn texts_cmd(dir: &Path, args: &[String]) -> Result<(), String> {
    let (confirm, ids) = texts_args(args)?;
    let edits = style_build::load_edits(&read_or_empty(&dir.join("styles.edits.json"))?)?;
    let record = read_record(dir)?;
    let found = ids
        .iter()
        .map(|id| {
            edits
                .styles
                .iter()
                .find(|s| s.id == *id)
                .ok_or_else(|| format!("data/styles.edits.json has no style {id}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let http = Http::with_timeouts(retry::timeouts());
    let net = retry::Retry::new(&http);
    let get = |url: &str, max: u64| -> Result<String, String> { text(net.get_capped(url, max)?) };
    // The build's own augment list, so a card new this patch can be confirmed before any rebuild.
    println!("CommunityDragon version…");
    let folder = patch::cdragon_patch(&get(patch::METADATA_URL, patch::METADATA_MAX_BYTES)?)?;
    println!("CommunityDragon augment list…");
    let cd_base = cdragon::base_for(&folder);
    let list = |file| get(&cdragon::url(&cd_base, file), cdragon::MAX_BYTES);
    let pack = DataPack {
        version: 0,
        patch: String::new(),
        aramhex_seq: 0,
        augments: cdragon::mayhem_augments(&list(cdragon::CHERRY)?, &list(cdragon::LISTS)?)?,
        champions: Vec::new(),
        tiers: BTreeMap::new(),
        rates: BTreeMap::new(),
        spells: BTreeMap::new(),
        champion_rates: BTreeMap::new(),
    };
    let mut styles = Vec::new();
    for e in found {
        let (core, support) =
            style_build::member_ids(e, &pack).map_err(|err| format!("style {}: {err}", e.id))?;
        styles.push((e, core, support));
    }
    println!("Augment text (about 45 MB)…");
    let texts = kiwi::augment_texts(
        &get(&kiwi::kiwi_bin_url(&folder), kiwi::KIWI_BIN_MAX_BYTES)?,
        &get(&kiwi::stringtable_url(&folder), kiwi::STRINGTABLE_MAX_BYTES)?,
    )?;
    for (e, core, support) in &styles {
        println!("\n{}", card_text::show(e, core, support, &record, &texts, &pack));
    }
    if confirm {
        let named: Vec<(&str, Vec<i64>)> = styles
            .iter()
            .map(|(e, core, support)| (e.id.as_str(), core.iter().chain(support).copied().collect()))
            .collect();
        let next = card_text::confirm(&record, &named, &texts, &pack)?;
        std::fs::create_dir_all(dir.join("sources")).map_err(|e| format!("data/sources: {e}"))?;
        write_all(dir, &[(card_text::FILE, next.to_json().as_bytes())])?;
        println!("Confirmed {} in data/{}.", ids.join(", "), card_text::FILE);
    }
    Ok(())
}

/// A file's text, or "{}" when it doesn't exist.
fn read_or_empty(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok("{}".into()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// A file's text, or `None` when it doesn't exist.
fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Writes every file as `<name>.<pid>.tmp`, then renames them all, so a failure part way leaves each
/// target as it was. The process id keeps two builds in one checkout from renaming each other's
/// half-written file. A rename failing after the first one can still leave a mix of old and new files; the
/// window is tiny, because a rename needs no disk space.
fn write_all(dir: &Path, files: &[(&str, &[u8])]) -> Result<(), String> {
    let temp = |name: &str| dir.join(format!("{name}.{}.tmp", std::process::id()));
    let mut made: Vec<PathBuf> = Vec::new();
    let undo = |made: &[PathBuf]| made.iter().for_each(|p| drop(std::fs::remove_file(p)));
    for (name, bytes) in files {
        let path = temp(name);
        if let Err(e) = std::fs::write(&path, bytes) {
            // The failed write may have left a partial file, but only if the path was ours to create.
            if !path.is_dir() {
                drop(std::fs::remove_file(&path));
            }
            undo(&made);
            return Err(format!("{}: {e}", path.display()));
        }
        made.push(path);
    }
    for (i, (name, _)) in files.iter().enumerate() {
        if let Err(e) = std::fs::rename(temp(name), dir.join(name)) {
            undo(&made[i..]);
            return Err(format!("{name}: {e}"));
        }
    }
    Ok(())
}

fn write(path: &Path, contents: &str) -> Result<(), String> {
    std::fs::write(path, contents).map_err(|e| format!("{}: {e}", path.display()))
}

/// The share of each letter, the cells without one, and the letters without a number, as the
/// build's "Tier spread: …" line.
fn tier_spread(pack: &DataPack) -> String {
    let mut counts: BTreeMap<char, usize> = BTreeMap::new();
    for t in pack.tiers.values() {
        for c in t.chars() {
            *counts.entry(c).or_default() += 1;
        }
    }
    let count = |c: char| counts.get(&c).copied().unwrap_or(0);
    let lettered: usize = "SABCD".chars().map(count).sum();
    let share = |c: char| 100.0 * count(c) as f64 / lettered.max(1) as f64;
    // A letter from fewer games (`tiers::THIN_GAMES`) has no number.
    let thin = pack
        .tiers
        .iter()
        .flat_map(|(id, t)| t.bytes().zip(pack.rates.get(id).into_iter().flatten()))
        .filter(|(t, r)| b"SABCD".contains(t) && **r == 0)
        .count();
    format!(
        "Tier spread: S {:.1}%  A {:.1}%  B {:.1}%  C {:.1}%  D {:.1}%   (few games {}, no data {}, letters from fewer \
         games {thin})",
        share('S'),
        share('A'),
        share('B'),
        share('C'),
        share('D'),
        count('?'),
        count('-')
    )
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
    let with = |n: usize| pack.spells.values().filter(|row| row.len() == n).count();
    let without = pack.tiers.keys().filter(|id| !pack.spells.contains_key(id)).count();
    println!(
        "Spell pairs: {} champions with three, {} with two, {} with one; {without} with tiers have none.",
        with(3),
        with(2),
        with(1)
    );
    let unrated = pack.tiers.keys().filter(|id| !pack.champion_rates.contains_key(id)).count();
    println!("Champion win rates: {} champions; {unrated} with tiers have none.", pack.champion_rates.len());
    println!("{}", tier_spread(pack));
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
    let champion =
        pack.champion_by_name(champion).ok_or_else(|| format!("no champion called \"{champion}\""))?;
    let split = rest.iter().position(|a| a == "--picked").unwrap_or(rest.len());
    let find = |name: &String| {
        pack.augment_by_name(name).map(|a| a.id).ok_or_else(|| format!("no augment called \"{name}\""))
    };
    let offers = rest[..split].iter().map(find).collect::<Result<Vec<_>, _>>()?;
    let picks = rest.get(split + 1..).unwrap_or(&[]).iter().map(find).collect::<Result<Vec<_>, _>>()?;
    for view in score::score(&pack, Some(champion.id), &offers, &picks) {
        let name = &pack.augment(view.augment_id).expect("offers come from the pack").name;
        let tier = view.label();
        match view.fits {
            Some(f) => println!("{tier:<9}  {name}  (fits {f})"),
            None => println!("{tier:<9}  {name}"),
        }
    }
    Ok(())
}

/// `icons.bin` as Augur will load it: within the size Augur reads, and it decodes.
fn loadable_icons(icons: &Icons) -> Result<Vec<u8>, String> {
    let bytes = icons.encode();
    if bytes.len() > styles::MAX_ICONS_BYTES {
        return Err(format!(
            "icons.bin would be {} KB, over the {} KB Augur reads",
            bytes.len() / 1024,
            styles::MAX_ICONS_BYTES / 1024
        ));
    }
    Icons::decode(&bytes)?;
    Ok(bytes)
}

#[cfg(test)]
mod write_all_tests {
    use super::write_all;
    use crate::testkit::temp_dir;
    use std::path::Path;

    /// Every `*.tmp` under `dir`, files or folders, as paths below it.
    fn leftovers(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.ends_with(".tmp") {
                out.push(name);
            } else if e.path().is_dir() {
                out.extend(leftovers(&e.path()).into_iter().map(|n| format!("{name}/{n}")));
            }
        }
        out
    }

    #[test]
    fn writes_every_file_and_leaves_no_temporary_file() {
        let dir = temp_dir("all");
        std::fs::create_dir(dir.join("sources")).unwrap();
        write_all(&dir, &[("a.json", b"one"), ("sources/b.json", b"two")]).unwrap();
        assert_eq!(std::fs::read(dir.join("a.json")).unwrap(), b"one");
        assert_eq!(std::fs::read(dir.join("sources/b.json")).unwrap(), b"two");
        assert_eq!(leftovers(&dir), Vec::<String>::new());
    }

    #[test]
    fn a_failure_on_the_second_file_changes_nothing() {
        let dir = temp_dir("fail");
        std::fs::write(dir.join("a.json"), b"old").unwrap();
        // A folder where the second file's temporary file must go; the name carries the process id.
        std::fs::create_dir(dir.join(format!("b.bin.{}.tmp", std::process::id()))).unwrap();
        let result = write_all(&dir, &[("a.json", b"new"), ("b.bin", b"two")]);
        assert!(result.is_err());
        assert_eq!(std::fs::read(dir.join("a.json")).unwrap(), b"old");
        assert_eq!(leftovers(&dir), vec![format!("b.bin.{}.tmp", std::process::id())], "only the folder");
        assert!(!dir.join("b.bin").exists());
    }
}

#[cfg(test)]
mod texts_args_tests {
    use super::texts_args;

    #[test]
    fn build_takes_the_patch_mix_and_an_arammeta_commit_in_either_order() {
        let sha = "b534d04d0123456789abcdef0123456789abcdef";
        let args = |v: &[&str]| super::build_args(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        let none = super::BuildArgs { patch_mix: false, arammeta: None };
        assert_eq!(args(&[]).unwrap(), none);
        assert_eq!(args(&["--patch-mix"]).unwrap(), super::BuildArgs { patch_mix: true, arammeta: None });
        let both = super::BuildArgs { patch_mix: true, arammeta: Some(sha.into()) };
        assert_eq!(args(&["--arammeta-commit", sha, "--patch-mix"]).unwrap(), both);
        assert_eq!(args(&["--patch-mix", "--arammeta-commit", sha]).unwrap(), both);
        assert!(args(&["--arammeta-commit", "abc"]).unwrap_err().contains("abc"));
        assert!(args(&["--arammeta-commit"]).is_err());
        assert!(args(&["--other"]).is_err());
        assert!(args(&["--patch-mix", "--patch-mix"]).is_err());
        assert!(args(&["--arammeta-commit", sha, "--arammeta-commit", sha]).is_err());
    }

    #[test]
    fn texts_takes_one_or_more_style_ids_and_an_optional_confirm_first() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(texts_args(&args(&["a"])).unwrap(), (false, vec!["a"]));
        assert_eq!(texts_args(&args(&["--confirm", "a", "b"])).unwrap(), (true, vec!["a", "b"]));
        let bad: [&[&str]; 4] = [&[], &["--confirm"], &["a", "--confirm"], &["--force", "a"]];
        for bad in bad {
            assert!(texts_args(&args(bad)).is_err(), "{bad:?}");
        }
    }
}

#[cfg(test)]
mod list_size_tests {
    use super::*;

    #[test]
    fn a_list_up_to_one_and_a_half_mib_is_written_and_a_byte_more_is_refused() {
        assert_eq!(MAX_LIST_BYTES, 1536 * 1024);
        assert_eq!(check_list_size(MAX_LIST_BYTES), Ok(()));
        assert_eq!(
            check_list_size(MAX_LIST_BYTES + 1),
            Err("styles.json would be 1572865 bytes, over the 1572864-byte limit".to_string())
        );
    }
}

#[cfg(test)]
mod tier_spread_tests {
    use super::*;
    use augur_core::pack::{Augment, Rarity};

    #[test]
    fn the_tier_spread_counts_the_letters_that_came_from_fewer_games() {
        let aug = |id| Augment { id, name: format!("A{id}"), rarity: Rarity::Silver, tags: vec![] };
        let pack = DataPack {
            version: 0,
            patch: "16.24".into(),
            aramhex_seq: 27,
            augments: (1..=5).map(aug).collect(),
            champions: vec![Champion { id: 1, name: "Annie".into(), alias: "Annie".into() }],
            tiers: BTreeMap::from([(1, "SBD?-".to_string())]),
            // B has no number: a letter from fewer games.
            rates: BTreeMap::from([(1, vec![5420, 0, 4510, 0, 0])]),
            spells: BTreeMap::new(),
            champion_rates: BTreeMap::new(),
        };
        assert_eq!(
            tier_spread(&pack),
            "Tier spread: S 33.3%  A 0.0%  B 33.3%  C 0.0%  D 33.3%   (few games 1, no data 1, letters from fewer games 1)"
        );
    }
}

#[cfg(test)]
mod champion_rates_tests {
    use super::*;

    #[test]
    fn a_build_with_win_rates_for_under_nine_in_ten_champions_is_refused() {
        let champion = |id| Champion { id, name: format!("C{id}"), alias: format!("C{id}") };
        let mut pack = DataPack {
            version: 0,
            patch: "16.24".into(),
            aramhex_seq: 30,
            augments: vec![],
            champions: (1..=10).map(champion).collect(),
            tiers: (1..=10).map(|id| (id, String::new())).collect(),
            rates: BTreeMap::new(),
            spells: BTreeMap::new(),
            champion_rates: (1..=9).map(|id| (id, 5000)).collect(),
        };
        assert!(check_champion_rates(&pack).is_ok(), "nine in ten");
        pack.champion_rates.remove(&9);
        let e = check_champion_rates(&pack).unwrap_err();
        assert!(e.contains("8 of the 10 champions"), "{e}");
    }
}

#[cfg(test)]
mod icon_tests {
    use super::loadable_icons;
    use augur_core::icons::{Icons, MAX_ICON};
    use augur_core::styles::MAX_ICONS_BYTES;
    use std::collections::BTreeMap;

    fn icons(count: i64, size: usize) -> Icons {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(size, 0);
        Icons { version: 7, png: (0..count).map(|id| (id, png.clone())).collect::<BTreeMap<_, _>>() }
    }

    #[test]
    fn icons_over_the_apps_cap_are_refused() {
        let count = (MAX_ICONS_BYTES / MAX_ICON + 1) as i64;
        let err = loadable_icons(&icons(count, MAX_ICON)).unwrap_err();
        assert!(err.contains("icons.bin"), "{err}");
        let small = icons(3, 100);
        assert_eq!(Icons::decode(&loadable_icons(&small).unwrap()).unwrap(), small);
    }
}

#[cfg(test)]
mod aramhex_bytes_tests {
    use super::*;
    use std::sync::Mutex;

    /// Serves `bodies` in turn for any URL, then fails like a 404; counts the asks.
    struct InTurn(Mutex<Vec<Vec<u8>>>, Mutex<u32>);

    impl Fetch for InTurn {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            *self.1.lock().unwrap() += 1;
            let mut left = self.0.lock().unwrap();
            if left.is_empty() { Err(format!("{url}: http status: 404")) } else { Ok(left.remove(0)) }
        }
    }

    const JSON: &str = r#"{"1": {"games": 9000, "wins": 4600, "win_rate": 0.511111, "low_sample": false}}"#;
    const URL: &str = "B/data-v24/patches/16.23/normal/bands/casual/heroes.json";

    fn latest() -> aramhex::Latest {
        aramhex::parse_latest(&format!(
            r#"{{"patch": "16.23", "mode": "normal", "path": "patches/16.23/normal", "seq": 24,
                 "files": {{"bands/casual/heroes.json": {{"sha256": "{}"}}}}}}"#,
            aramhex::sha256_hex(JSON.as_bytes())
        ))
        .unwrap()
    }

    fn get(bodies: &[&str]) -> (Result<Vec<u8>, String>, u32) {
        let net = InTurn(Mutex::new(bodies.iter().map(|b| b.as_bytes().to_vec()).collect()), Mutex::new(0));
        let got = aramhex_bytes(&net, "B", &latest(), aramhex::HEROES_FILE, aramhex::HEROES_MAX_BYTES);
        (got, *net.1.lock().unwrap())
    }

    #[test]
    fn a_file_that_fails_its_sha_is_fetched_once_more_and_a_second_failure_names_its_url() {
        assert_eq!(get(&[JSON]), (Ok(JSON.as_bytes().to_vec()), 1));
        assert_eq!(get(&[r#"{"1": {"#, JSON]), (Ok(JSON.as_bytes().to_vec()), 2));
        let (err, asks) = get(&["{}", "{}", JSON]);
        let err = err.unwrap_err();
        assert!(err.starts_with(&format!("{URL}: AramHex ")) && err.contains("SHA-256 mismatch"), "{err}");
        assert_eq!(asks, 2, "once more, not until it matches");
    }

    #[test]
    fn a_download_that_fails_on_its_second_try_keeps_its_own_words() {
        assert_eq!(get(&["{}"]), (Err(format!("{URL}: http status: 404")), 2));
    }
}

#[cfg(test)]
mod missing_line_tests {
    use super::*;

    #[test]
    fn each_champion_aramkit_has_no_file_for_gets_one_line() {
        let champions = vec![Champion { id: 1, name: "Annie".into(), alias: "Annie".into() }];
        let digest = aramkit::Digest::from_json(
            r#"{"rule": 9, "ddragon": "16.24.1", "data_path": "data/16.24-20261215-9ef25a21d7a7", "complete": true,
                "missing": [1, 999], "pairs": {"1": [[1, 2]]}}"#,
        )
        .unwrap();
        let at = "in data/16.24-20261215-9ef25a21d7a7";
        assert_eq!(
            missing_lines(&champions, &digest),
            [
                format!("ARAMKit has no file for Annie (1) {at}; its ARAMKit data is kept from the last set"),
                format!("ARAMKit has no file for champion 999 (999) {at}; it has no ARAMKit data"),
            ]
        );
    }
}

#[cfg(test)]
mod published_pack_tests {
    use super::*;
    use crate::testkit::temp_dir;

    fn shipped() -> DataPack {
        DataPack::from_json(include_str!("../../../data/starter.json")).unwrap()
    }

    #[test]
    fn the_pack_starts_at_v1_and_goes_up_one_only_when_it_changes() {
        let mut new = shipped();
        new.version = 0;
        assert_eq!(pack_version(&new, None), 1, "no published pack");
        let mut old = shipped();
        old.version = 0;
        assert_eq!(pack_version(&new, Some(&old)), 1, "a published pack from before versions");
        old.version = 41;
        assert_eq!(pack_version(&new, Some(&old)), 41, "the same content keeps its version");
        new.aramhex_seq += 1;
        assert_eq!(pack_version(&new, Some(&old)), 42);
        new.aramhex_seq -= 1;
        new.augments[0].tags.push("new-tag".into());
        assert_eq!(pack_version(&new, Some(&old)), 42, "a tag fix is a change too");
    }

    #[test]
    fn a_pack_that_shrank_against_the_published_one_is_refused() {
        let old = shipped();
        let mut new = old.clone();
        assert_eq!(check_against_published(&new, Some(&old)), Ok(()));
        assert_eq!(check_against_published(&new, None), Ok(()), "nothing published to compare with");
        let keep: Vec<i64> = new.tiers.keys().copied().take(new.tiers.len() / 2).collect();
        new.tiers.retain(|id, _| keep.contains(id));
        let e = check_against_published(&new, Some(&old)).unwrap_err();
        assert!(e.starts_with("the new data/starter.json has tier rows for "), "{e}");
        assert!(e.ends_with("; not taking it, so the published one stays"), "{e}");
    }

    #[test]
    fn a_published_pack_that_doesn_t_load_stops_the_build() {
        let dir = temp_dir("published-pack");
        assert_eq!(published_pack(&dir).unwrap(), None);
        std::fs::write(dir.join("starter.json"), shipped().to_json()).unwrap();
        assert_eq!(published_pack(&dir).unwrap(), Some(shipped()));
        std::fs::write(dir.join("starter.json"), "{").unwrap();
        let e = published_pack(&dir).unwrap_err();
        assert!(e.starts_with("data/starter.json (the published pack) doesn't load: "), "{e}");
    }
}
