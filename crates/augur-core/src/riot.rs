//! What Augur reads from Riot's local APIs on this PC: the League Client API (its port and password
//! come from the client's `lockfile`) and the game's Live Client Data API. Parsing only; the
//! requests are in `localapi`. Field names follow Riot's docs and Hexsight's code (adapted from
//! Hexsight (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md)).

use crate::pack::DataPack;
use serde_json::Value;
use std::collections::BTreeMap;
use std::time::Duration;

/// ARAM: Mayhem. The client names the queue, the game names the mode.
pub const MAYHEM_QUEUE: i64 = 2400;
pub const MAYHEM_MODE: &str = "KIWI";

#[derive(Clone, PartialEq, Eq)]
pub struct Lockfile {
    pub port: u16,
    pub password: String,
}

/// The password stays out of every `{:?}`: a log line that printed a lockfile would hold it.
impl std::fmt::Debug for Lockfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lockfile").field("port", &self.port).field("password", &"…").finish()
    }
}

/// `LeagueClient:<pid>:<port>:<password>:https`.
pub fn parse_lockfile(text: &str) -> Option<Lockfile> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() < 5 || parts[3].is_empty() {
        return None;
    }
    Some(Lockfile { port: parts[2].parse().ok()?, password: parts[3].to_string() })
}

/// The client's gameflow phase, in the groups Augur cares about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    None,
    Lobby,
    ChampSelect,
    InGame,
    PostGame,
}

pub fn phase_of(name: &str) -> Phase {
    match name {
        "Lobby" | "Matchmaking" | "ReadyCheck" => Phase::Lobby,
        "ChampSelect" => Phase::ChampSelect,
        "GameStart" | "InProgress" | "Reconnect" => Phase::InGame,
        "WaitingForStats" | "PreEndOfGame" | "EndOfGame" => Phase::PostGame,
        _ => Phase::None,
    }
}

/// The client's champion-select session.
pub const CHAMP_SELECT: &str = "/lol-champ-select/v1/session";

/// One champion-select answer, parsed once: your champion, your spells and the bench all read the
/// same parse. Empty inside when the answer isn't JSON.
#[derive(Clone, PartialEq)]
pub struct ChampSelect(Option<Value>);

/// The session stays out of every `{:?}`: it holds the players' ids and names.
impl std::fmt::Debug for ChampSelect {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() { "ChampSelect(read)" } else { "ChampSelect(not JSON)" })
    }
}

impl ChampSelect {
    pub fn parse(json: &str) -> ChampSelect {
        ChampSelect(serde_json::from_str(json).ok())
    }

    /// Your own cell: the `myTeam` entry whose `cellId` is `localPlayerCellId`.
    fn my_cell(&self) -> Option<&Value> {
        let v = self.0.as_ref()?;
        let cell = v["localPlayerCellId"].as_i64()?;
        v["myTeam"].as_array()?.iter().find(|p| p["cellId"].as_i64() == Some(cell))
    }

    /// Your champion: the one in your own cell. `None` before you have one (the client sends 0) or
    /// when the answer doesn't read.
    pub fn champion(&self) -> Option<i64> {
        self.my_cell()?["championId"].as_i64().filter(|&id| id > 0)
    }

    /// Your summoner spells, D then F: the ones in your own cell. `None` without your cell, or when
    /// an id isn't a number.
    pub fn spells(&self) -> Option<[i64; 2]> {
        let me = self.my_cell()?;
        Some([me["spell1Id"].as_i64()?, me["spell2Id"].as_i64()?])
    }
}

/// Where your summoner spells are set in champion select (PATCH, `{"spell1Id": D, "spell2Id": F}`).
pub const MY_SELECTION: &str = "/lol-champ-select/v1/session/my-selection";

/// The most champions a bench holds.
pub const BENCH_SLOTS: usize = 10;

/// The bench in champion select: the champions anyone on your team can swap for (ARAM modes).
/// Riot doesn't document it, so the shape is inferred: `benchEnabled` (a bool) and `benchChampions`,
/// a list of `{"championId": 22, "isPriority": false}`. The list's order is kept, to be checked
/// against the screen through augur.log's "Bench:" line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bench {
    /// `benchEnabled` is false: this champion select has no bench.
    Off,
    /// The champions' ids in the list's order, at most `BENCH_SLOTS`; an id of 0 stays 0. Empty
    /// while the bench is.
    Champions(Vec<i64>),
    /// The bench in another shape, for augur.log: what kind of value was found and the field
    /// names, never a value (an unknown shape could hold a player's id).
    Unread(String),
}

/// The most characters of an unread bench that augur.log gets.
const UNREAD_CHARS: usize = 120;

/// `text` without control characters (one line of augur.log), cut to `UNREAD_CHARS` with "…"
/// when it was longer.
fn cut(text: &str) -> String {
    let mut chars = text.chars().filter(|c| !c.is_control());
    let mut out: String = chars.by_ref().take(UNREAD_CHARS).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

/// What kind of JSON value `v` is, for a bench that doesn't read: its value is never said.
fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "a bool",
        Value::Number(_) => "a number",
        Value::String(_) => "text",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    }
}

impl ChampSelect {
    /// The bench in this answer.
    pub fn bench(&self) -> Bench {
        let Some(v) = &self.0 else {
            return Bench::Unread("the session isn't JSON".into());
        };
        if v["benchEnabled"].as_bool() == Some(false) {
            return Bench::Off;
        }
        let Some(list) = v.get("benchChampions") else {
            // Only the names of fields that say "bench", so the log shows what it's called now.
            let named: Vec<&str> = v
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, _)| k.as_str())
                .filter(|k| k.to_ascii_lowercase().contains("bench"))
                .collect();
            let named = if named.is_empty() { "none".to_string() } else { named.join(", ") };
            return Bench::Unread(cut(&format!("no benchChampions; bench fields: {named}")));
        };
        let Some(entries) = list.as_array() else {
            return Bench::Unread(format!("benchChampions is {}, not a list", kind(list)));
        };
        if entries.len() > BENCH_SLOTS {
            return Bench::Unread(format!("{} entries, more than the {BENCH_SLOTS} slots", entries.len()));
        }
        let mut ids = Vec::with_capacity(entries.len());
        for (i, entry) in entries.iter().enumerate() {
            let n = i + 1;
            let Some(fields) = entry.as_object() else {
                return Bench::Unread(format!("bench entry {n} is {}, not an object", kind(entry)));
            };
            let id = &entry["championId"];
            match id.as_i64() {
                Some(id) if id >= 0 => ids.push(id),
                _ => {
                    // A number here is a champion id, not a player's: the one value said.
                    let id = if id.is_number() { id.to_string() } else { kind(id).to_string() };
                    let names: Vec<&str> = fields.keys().map(String::as_str).collect();
                    let names = names.join(", ");
                    let why =
                        format!("bench entry {n} has no champion id: championId is {id}; fields: {names}");
                    return Bench::Unread(cut(&why));
                }
            }
        }
        Bench::Champions(ids)
    }
}

/// The spells to send as [D, F] for the pair `want`, with `held` on the keys now: a spell you
/// hold keeps its key, and the other spell takes the other key. `None` when you hold the pair
/// already, in either order: nothing to send.
pub fn keys_kept(held: [i64; 2], want: [i64; 2]) -> Option<[i64; 2]> {
    let [a, b] = want;
    if held == want || held == [b, a] {
        return None;
    }
    let other = |spell: i64| if spell == a { b } else { a };
    Some(match held {
        [d, _] if want.contains(&d) => [d, other(d)],
        [_, f] if want.contains(&f) => [other(f), f],
        _ => want,
    })
}

/// The `MY_SELECTION` body that sets `keys`, D then F.
pub fn selection_body(keys: [i64; 2]) -> String {
    format!(r#"{{"spell1Id":{},"spell2Id":{}}}"#, keys[0], keys[1])
}

/// What the client's gameflow session says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub phase: Phase,
    /// `None` without a queue (the client sends -1 or 0).
    pub queue: Option<i64>,
    /// `None` until the game exists (the client sends 0).
    pub game_id: Option<i64>,
    /// The phase's name, fit for a line, when Augur doesn't know it: a renamed phase would stop it
    /// following games.
    pub unknown_phase: Option<String>,
}

/// Phases the client sends that Augur reads as no session: not a game to follow, and not unknown.
const KNOWN_IDLE: [&str; 5] =
    ["None", "CheckedIntoTournament", "FailedToLaunch", "TerminatedInError", "WatchInProgress"];

/// `/lol-gameflow/v1/session`.
pub fn parse_session(json: &str) -> Option<Session> {
    let v: Value = serde_json::from_str(json).ok()?;
    let name = v["phase"].as_str();
    let phase = phase_of(name.unwrap_or(""));
    let unknown_phase = match name {
        None => Some("(no phase in the answer)".to_string()),
        Some(n) if phase == Phase::None && !KNOWN_IDLE.contains(&n) => {
            Some(shown_name(n).unwrap_or_else(|| "(an empty name)".to_string()))
        }
        Some(_) => None,
    };
    Some(Session {
        phase,
        queue: v.pointer("/gameData/queue/id").and_then(Value::as_i64).filter(|&q| q > 0),
        game_id: v.pointer("/gameData/gameId").and_then(Value::as_i64).filter(|&id| id > 0),
        unknown_phase,
    })
}

/// What the game says about you.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    /// "KIWI" in Mayhem.
    pub mode: Option<String>,
    pub level: i64,
    /// Your champion: `rawChampionName` ("game_character_displayname_MonkeyKing") and
    /// `championName` ("Wukong"). Empty when you weren't found in the player list.
    pub champion_raw: String,
    pub champion_name: String,
    pub build: Build,
    /// `gameData.gameTime`: how far into the game this answer is, on the game's own clock (the
    /// loading screen doesn't count). `None` when it's absent or not a time.
    pub game_time: Option<Duration>,
    /// What the game says of each item you hold, by `itemID`.
    pub item_facts: BTreeMap<i64, ItemFacts>,
    /// Whether the answer's events list the game's start, and when.
    pub game_start: GameStart,
}

/// The game's `GameStart` event, from `events.Events` in the same answer: the sign that the game
/// has started, beside a running clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GameStart {
    /// Its `EventTime`, on the game's clock.
    Listed(Duration),
    /// The answer lists events, but not this one (or not with a time).
    NotListed,
    /// The answer has no events list.
    #[default]
    NoEvents,
}

/// What the game says of one item: `displayName`, as `shown_name` keeps it, and `price`, its gold
/// cost.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemFacts {
    pub name: Option<String>,
    pub price: Option<i64>,
}

/// The most characters kept of a name the game sends.
const NAME_CHARS: usize = 48;

/// A name the game sends, fit for one log line: control characters dropped, at most `NAME_CHARS`
/// characters, trimmed. `None` when nothing is left.
pub fn shown_name(text: &str) -> Option<String> {
    let name: String = text.chars().filter(|c| !c.is_control()).take(NAME_CHARS).collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Your stats, spell ranks and items right now, for play-style goals and item suggestions.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Build {
    /// `activePlayer.championStats` by the game's names ("abilityHaste", "critChance", …).
    /// Only finite numbers are kept; a stat the game doesn't send is simply absent.
    pub stats: BTreeMap<String, f64>,
    /// Q, W, E and R ranks from `activePlayer.abilities`; 0 for a spell not learned yet.
    pub ranks: [u32; 4],
    /// `isDead` from your `allPlayers` entry.
    pub dead: bool,
    /// The `itemID` of every item you hold, once per copy: a stack of two potions is the id twice.
    pub items: Vec<i64>,
}

/// The copies read from one item slot at most: a slot's `count` past this is an odd answer.
const MAX_STACK: u64 = 10;

/// What a Live Client answer `parse_live` refused lacks: augur.log's words, never the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveProblem {
    NotJson,
    /// `{"errorCode": …}`: what a loading game answers.
    ErrorObject,
    NoActivePlayer,
    NoLevel,
}

/// Why `json` isn't a game's answer. Only for an answer `parse_live` refused.
pub fn live_problem(json: &str) -> LiveProblem {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return LiveProblem::NotJson };
    if v.get("errorCode").is_some() {
        LiveProblem::ErrorObject
    } else if v.get("activePlayer").is_none() {
        LiveProblem::NoActivePlayer
    } else {
        LiveProblem::NoLevel
    }
}

/// `/liveclientdata/allgamedata`. `None` when it isn't a game's answer (the game is still loading).
pub fn parse_live(json: &str) -> Option<Live> {
    let v: Value = serde_json::from_str(json).ok()?;
    let me = v.get("activePlayer")?;
    let level = me["level"].as_i64()?;
    let id = me["riotId"].as_str().or(me["summonerName"].as_str()).unwrap_or("");
    let player = v["allPlayers"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| !id.is_empty() && p["riotId"].as_str().or(p["summonerName"].as_str()) == Some(id));
    let text = |key: &str| player.and_then(|p| p[key].as_str()).unwrap_or("").to_string();
    let stats = me["championStats"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_f64().filter(|x| x.is_finite())?)))
        .collect();
    let rank = |slot: &str| me.pointer(&format!("/abilities/{slot}/abilityLevel")).and_then(Value::as_u64);
    let ranks = ["Q", "W", "E", "R"].map(|s| rank(s).map_or(0, |r| r.min(u32::MAX as u64) as u32));
    let items = player
        .and_then(|p| p["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|i| {
            // A stack is one slot with a count; the slot holds its item whatever the count says.
            let copies = i["count"].as_u64().map_or(1, |n| n.clamp(1, MAX_STACK));
            Some(std::iter::repeat_n(i["itemID"].as_i64()?, copies as usize))
        })
        .flatten()
        .collect();
    let dead = player.and_then(|p| p["isDead"].as_bool()).unwrap_or(false);
    let item_facts = player
        .and_then(|p| p["items"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let facts = ItemFacts {
                name: i["displayName"].as_str().and_then(shown_name),
                price: i["price"].as_i64(),
            };
            Some((i["itemID"].as_i64()?, facts))
        })
        .collect();
    Some(Live {
        mode: v.pointer("/gameData/gameMode").and_then(Value::as_str).map(str::to_string),
        level,
        champion_raw: text("rawChampionName"),
        champion_name: text("championName"),
        build: Build { stats, ranks, dead, items },
        game_time: v
            .pointer("/gameData/gameTime")
            .and_then(Value::as_f64)
            .and_then(|t| Duration::try_from_secs_f64(t).ok()),
        item_facts,
        game_start: game_start(&v),
    })
}

/// The first `GameStart` in `events.Events` with a time, in an `allgamedata` answer.
fn game_start(v: &Value) -> GameStart {
    let Some(events) = v.pointer("/events/Events").and_then(Value::as_array) else {
        return GameStart::NoEvents;
    };
    events
        .iter()
        .filter(|e| e["EventName"].as_str() == Some("GameStart"))
        .find_map(|e| e["EventTime"].as_f64().and_then(|t| Duration::try_from_secs_f64(t).ok()))
        .map_or(GameStart::NotListed, GameStart::Listed)
}

/// Your champion's id: by the alias at the end of `rawChampionName`, else by display name.
pub fn champion_of(pack: &DataPack, live: &Live) -> Option<i64> {
    let alias = live.champion_raw.rsplit('_').next().unwrap_or("");
    [alias, live.champion_name.as_str()]
        .into_iter()
        .filter(|n| !n.is_empty())
        .find_map(|n| pack.champion_by_name(n))
        .map(|c| c.id)
}

/// `/lol-summoner/v1/current-summoner`: the signed-in player's id.
pub fn parse_puuid(json: &str) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    v["puuid"].as_str().filter(|p| !p.is_empty()).map(str::to_string)
}

/// The picks a game's match history keeps at most: `playerAugment1` to `playerAugment6`.
pub const HISTORY_SLOTS: usize = 6;

/// Your augments in pick order from `/lol-match-history/v1/games/<gameId>`: `playerAugment1` to
/// `playerAugment6` (`HISTORY_SLOTS`), zeros left out. `None` when the game or you aren't in the answer.
pub fn history_picks(json: &str, puuid: &str) -> Option<Vec<i64>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let pid = v["participantIdentities"]
        .as_array()?
        .iter()
        .find(|p| p.pointer("/player/puuid").and_then(Value::as_str) == Some(puuid))?["participantId"]
        .as_i64()?;
    let me = v["participants"].as_array()?.iter().find(|p| p["participantId"].as_i64() == Some(pid))?;
    Some(
        (1..=HISTORY_SLOTS)
            .filter_map(|n| me["stats"][format!("playerAugment{n}")].as_i64())
            .filter(|&id| id > 0)
            .collect(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Fullscreen,
    Windowed,
    Borderless,
}

/// `General.WindowMode` from `/lol-game-settings/v1/game-settings` (the same value as `game.cfg`).
pub fn parse_window_mode(json: &str) -> Option<WindowMode> {
    let v: Value = serde_json::from_str(json).ok()?;
    Some(match v.pointer("/General/WindowMode")?.as_i64()? {
        0 => WindowMode::Fullscreen,
        1 => WindowMode::Windowed,
        2 => WindowMode::Borderless,
        _ => return None,
    })
}

/// Is the game's patch newer than the data's? `game_version_json` is `/lol-patch/v1/game-version`
/// (a JSON string such as "16.23.734.6363"); `data_patch` is the pack's "16.22". Only a newer game
/// counts: AramHex's servers can patch a day before or after the player's.
/// The version in a `GAME_VERSION` answer, fit for one log line; `None` when it isn't a JSON string.
pub fn game_version(json: &str) -> Option<String> {
    serde_json::from_str::<String>(json).ok().and_then(|v| shown_name(&v))
}

pub fn data_is_behind(game_version_json: &str, data_patch: &str) -> bool {
    let major_minor = |s: &str| {
        let mut parts = s.trim().split('.').map(|p| p.parse::<u32>().ok());
        Some((parts.next()??, parts.next()??))
    };
    let game: Option<String> = serde_json::from_str(game_version_json).ok();
    match (game.as_deref().and_then(major_minor), major_minor(data_patch)) {
        (Some(g), Some(d)) => g > d,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::sample_pack;

    #[test]
    fn a_session_phase_augur_doesn_t_know_is_kept_by_name() {
        let s = parse_session(r#"{"phase":"InQueue2","gameData":{"gameId":0,"queue":{"id":-1}}}"#).unwrap();
        assert_eq!((s.phase, s.unknown_phase.as_deref()), (Phase::None, Some("InQueue2")));
        for known in [
            "None",
            "Lobby",
            "Matchmaking",
            "ReadyCheck",
            "ChampSelect",
            "GameStart",
            "InProgress",
            "Reconnect",
            "WaitingForStats",
            "PreEndOfGame",
            "EndOfGame",
            "CheckedIntoTournament",
            "FailedToLaunch",
            "TerminatedInError",
            "WatchInProgress",
        ] {
            assert_eq!(
                parse_session(&format!(r#"{{"phase":"{known}"}}"#)).unwrap().unknown_phase,
                None,
                "{known}"
            );
        }
        assert_eq!(parse_session("{}").unwrap().unknown_phase.as_deref(), Some("(no phase in the answer)"));
        assert_eq!(
            parse_session(r#"{"phase":"Bad\nName"}"#).unwrap().unknown_phase.as_deref(),
            Some("BadName")
        );
    }

    #[test]
    fn reads_the_game_s_version_from_its_answer() {
        assert_eq!(game_version(r#""16.23.734.6363""#).as_deref(), Some("16.23.734.6363"));
        assert_eq!(game_version("garbage"), None);
        assert_eq!(game_version("{}"), None);
        assert_eq!(game_version(r#""16.23\nx""#).as_deref(), Some("16.23x"), "fit for one line");
    }

    #[test]
    fn says_what_a_live_answer_parse_live_refused_lacks() {
        assert_eq!(live_problem("<html>"), LiveProblem::NotJson);
        assert_eq!(
            live_problem(r#"{"errorCode":"RESOURCE_NOT_FOUND","httpStatus":404}"#),
            LiveProblem::ErrorObject
        );
        assert_eq!(live_problem("{}"), LiveProblem::NoActivePlayer);
        assert_eq!(live_problem(r#"{"activePlayer":{"level":"7"}}"#), LiveProblem::NoLevel);
    }

    // One part of a session per call: the tests below read each on its own.
    fn champ_select_champion(json: &str) -> Option<i64> {
        ChampSelect::parse(json).champion()
    }
    fn champ_select_spells(json: &str) -> Option<[i64; 2]> {
        ChampSelect::parse(json).spells()
    }
    fn champ_select_bench(json: &str) -> Bench {
        ChampSelect::parse(json).bench()
    }

    #[test]
    fn reads_the_lockfile() {
        let lock = parse_lockfile("LeagueClient:21652:52314:Xy-9_zQ:https\n").unwrap();
        // Field by field, and the password without its value: a failing test's output is public.
        assert_eq!(lock.port, 52314);
        assert!(lock.password == "Xy-9_zQ", "the password wasn't read as written");
        assert_eq!(parse_lockfile("LeagueClient:1:notaport:pw:https"), None);
        assert_eq!(parse_lockfile("LeagueClient:1:2:"), None);
        assert_eq!(parse_lockfile("LeagueClient:1:2::https"), None);
    }

    #[test]
    fn reads_the_gameflow_session() {
        let s = parse_session(
            r#"{"phase":"InProgress","gameData":{"gameId":7000100,"queue":{"id":2400,"gameMode":"KIWI"}}}"#,
        )
        .unwrap();
        assert_eq!(
            s,
            Session { phase: Phase::InGame, queue: Some(2400), game_id: Some(7000100), unknown_phase: None }
        );
        let idle = parse_session(r#"{"phase":"None","gameData":{"gameId":0,"queue":{"id":-1}}}"#).unwrap();
        assert_eq!(idle, Session::default());
        assert_eq!(parse_session(r#"{"phase":"ChampSelect"}"#).unwrap().phase, Phase::ChampSelect);
        assert_eq!(parse_session("not json"), None);
    }

    #[test]
    fn groups_the_phases() {
        for (name, phase) in [
            ("Matchmaking", Phase::Lobby),
            ("ReadyCheck", Phase::Lobby),
            ("GameStart", Phase::InGame),
            ("Reconnect", Phase::InGame),
            ("WaitingForStats", Phase::PostGame),
            ("EndOfGame", Phase::PostGame),
            ("TerminatedInError", Phase::None),
        ] {
            assert_eq!(phase_of(name), phase, "{name}");
        }
    }

    const LIVE: &str = r#"{
        "activePlayer": {"level": 7, "riotId": "Me#EUW", "summonerName": "Me#EUW",
            "championStats": {"abilityHaste": 85.0, "critChance": 0.25, "attackSpeed": 1.1, "resourceType": "MANA"},
            "abilities": {"Passive": {"id": "MonkeyKingPassive"}, "Q": {"abilityLevel": 3},
                          "W": {"abilityLevel": 1}, "E": {"abilityLevel": 2}, "R": {"abilityLevel": 1}}},
        "allPlayers": [
            {"championName": "Annie", "rawChampionName": "game_character_displayname_Annie", "riotId": "Bob#NA1", "level": 6,
             "isDead": true, "items": [{"itemID": 3089}]},
            {"championName": "Wukong", "rawChampionName": "game_character_displayname_MonkeyKing", "riotId": "Me#EUW", "level": 7,
             "isDead": false, "items": [{"itemID": 3078, "count": 1, "slot": 0},
                {"itemID": 2003, "count": 2, "consumable": true, "slot": 1}, {"itemID": 220013, "consumable": true}]}
        ],
        "gameData": {"gameMode": "KIWI", "gameTime": 312.5, "mapName": "Map12"}
    }"#;

    #[test]
    fn reads_your_level_and_champion_from_the_game() {
        let live = parse_live(LIVE).unwrap();
        assert_eq!(live.mode.as_deref(), Some("KIWI"));
        assert_eq!(live.level, 7);
        assert_eq!(live.champion_raw, "game_character_displayname_MonkeyKing");
        assert_eq!(champion_of(&sample_pack(), &live), Some(62));
        // A loading game answers with an error object.
        assert_eq!(parse_live(r#"{"errorCode":"RESOURCE_NOT_FOUND","httpStatus":404}"#), None);
    }

    #[test]
    fn reads_your_stats_ranks_items_and_whether_you_are_dead() {
        let b = parse_live(LIVE).unwrap().build;
        assert_eq!(b.stats["abilityHaste"], 85.0);
        assert_eq!(b.stats["critChance"], 0.25);
        assert!(!b.stats.contains_key("resourceType")); // text, not a number
        assert_eq!(b.ranks, [3, 1, 2, 1]);
        assert_eq!(b.items, vec![3078, 2003, 2003, 220013]); // yours, not Bob's; two potions in one slot
        assert!(!b.dead);
        let dead = LIVE.replace(r#""isDead": false"#, r#""isDead": true"#);
        assert!(parse_live(&dead).unwrap().build.dead);
    }

    #[test]
    fn a_stack_holds_its_item_once_per_copy() {
        let items = |slots: &str| {
            let json = format!(
                r#"{{"activePlayer": {{"level": 3, "riotId": "Me#1"}},
                    "allPlayers": [{{"riotId": "Me#1", "items": [{slots}]}}]}}"#
            );
            parse_live(&json).unwrap().build.items
        };
        assert_eq!(items(r#"{"itemID": 2003, "count": 2}"#), vec![2003, 2003]);
        assert_eq!(items(r#"{"itemID": 2003}, {"itemID": 2003}"#), vec![2003, 2003], "two slots of one item");
        assert_eq!(items(r#"{"itemID": 2003, "count": 30}"#), vec![2003; 10], "at most ten");
        // A slot holds its item, whatever its count says.
        for odd in ["", r#", "count": 0"#, r#", "count": -1"#, r#", "count": "2""#, r#", "count": 1.5"#] {
            assert_eq!(items(&format!(r#"{{"itemID": 2003{odd}}}"#)), vec![2003], "{odd:?}");
        }
    }

    #[test]
    fn reads_when_the_game_started_from_its_events() {
        let start = |events: &str| {
            let json = format!(r#"{{"activePlayer": {{"level": 1, "riotId": "Me#1"}}{events}}}"#);
            parse_live(&json).unwrap().game_start
        };
        // Riot's sample: the game's first event.
        let sample = r#", "events": {"Events": [{"EventID": 0, "EventName": "GameStart", "EventTime": 0.0325561985373497}]}"#;
        assert_eq!(start(sample), GameStart::Listed(Duration::from_secs_f64(0.0325561985373497)));
        let second = r#", "events": {"Events": [{"EventID": 0, "EventName": "MinionsSpawning", "EventTime": 65.0},
            {"EventID": 1, "EventName": "GameStart", "EventTime": 0.05}]}"#;
        assert_eq!(start(second), GameStart::Listed(Duration::from_secs_f64(0.05)));
        assert_eq!(start(r#", "events": {"Events": []}"#), GameStart::NotListed);
        for odd in ["-1.0", r#""12""#, "1e300", "null"] {
            let events =
                format!(r#", "events": {{"Events": [{{"EventName": "GameStart", "EventTime": {odd}}}]}}"#);
            assert_eq!(start(&events), GameStart::NotListed, "{odd}");
        }
        for none in
            ["", r#", "events": {}"#, r#", "events": {"Events": null}"#, r#", "events": {"Events": "x"}"#]
        {
            assert_eq!(start(none), GameStart::NoEvents, "{none:?}");
        }
        assert_eq!(GameStart::default(), GameStart::NoEvents);
    }

    #[test]
    fn reads_the_game_s_clock_and_the_names_and_prices_of_your_items() {
        let ms = Duration::from_millis;
        assert_eq!(parse_live(LIVE).unwrap().game_time, Some(ms(312_500)));
        let clock = |data: &str| {
            let json = format!(r#"{{"activePlayer": {{"level": 3, "riotId": "Me#1"}}, "gameData": {data}}}"#);
            parse_live(&json).unwrap().game_time
        };
        assert_eq!(clock(r#"{"gameTime": 0}"#), Some(Duration::ZERO));
        for odd in [r#"{}"#, r#"{"gameTime": -1.0}"#, r#"{"gameTime": "12"}"#, r#"{"gameTime": 1e300}"#] {
            assert_eq!(clock(odd), None, "{odd}");
        }
        let facts = |slots: &str| {
            let json = format!(
                r#"{{"activePlayer": {{"level": 3, "riotId": "Me#1"}},
                    "allPlayers": [{{"riotId": "Me#1", "items": [{slots}]}}]}}"#
            );
            parse_live(&json).unwrap().item_facts
        };
        let held = facts(
            r#"{"itemID": 1029, "displayName": "Cloth Armor", "price": 300},
               {"itemID": 13, "displayName": "  A gift\n\u0007 ", "price": 0}, {"itemID": 2003}"#,
        );
        let fact = |name: Option<&str>, price| ItemFacts { name: name.map(str::to_string), price };
        assert_eq!(held.get(&1029), Some(&fact(Some("Cloth Armor"), Some(300))));
        assert_eq!(held.get(&13), Some(&fact(Some("A gift"), Some(0))), "control characters out, trimmed");
        assert_eq!(held.get(&2003), Some(&fact(None, None)));
        let long = "x".repeat(200);
        let held = facts(&format!(
            r#"{{"itemID": 1, "displayName": "{long}"}}, {{"itemID": 2, "displayName": " "}}"#
        ));
        assert_eq!(held[&1].name.as_deref().map(str::len), Some(NAME_CHARS));
        assert_eq!(held[&2].name, None);
    }

    #[test]
    fn a_game_without_stats_gives_an_empty_build() {
        let bare = r#"{"activePlayer": {"level": 1, "riotId": "Me#1"}, "allPlayers": []}"#;
        assert_eq!(parse_live(bare).unwrap().build, Build::default());
    }

    #[test]
    fn finds_the_champion_by_display_name_when_the_raw_name_is_odd() {
        let live = Live { champion_raw: "".into(), champion_name: "Annie".into(), ..Live::default() };
        assert_eq!(champion_of(&sample_pack(), &live), Some(1));
        let nobody =
            Live { champion_raw: "x_Nobody".into(), champion_name: "Nobody".into(), ..Live::default() };
        assert_eq!(champion_of(&sample_pack(), &nobody), None);
    }

    #[test]
    fn reads_your_picks_from_the_match_history() {
        let game = r#"{"gameId": 77, "queueId": 2400,
            "participantIdentities": [
                {"participantId": 1, "player": {"puuid": "p-bob"}},
                {"participantId": 2, "player": {"puuid": "p-me"}}],
            "participants": [
                {"participantId": 1, "stats": {"playerAugment1": 1001}},
                {"participantId": 2, "stats": {"playerAugment1": 1003, "playerAugment2": 1001,
                    "playerAugment3": 0, "playerAugment4": 1004, "playerAugment5": 0, "playerAugment6": 0}}]}"#;
        assert_eq!(history_picks(game, "p-me"), Some(vec![1003, 1001, 1004]));
        assert_eq!(history_picks(game, "p-nobody"), None);
        assert_eq!(parse_puuid(r#"{"puuid":"p-me","gameName":"Me"}"#).as_deref(), Some("p-me"));
        assert_eq!(parse_puuid(r#"{"puuid":""}"#), None);
    }

    #[test]
    fn a_held_spell_keeps_its_key() {
        const FLASH: i64 = 4;
        const MARK: i64 = 32;
        const IGNITE: i64 = 14;
        assert_eq!(keys_kept([FLASH, IGNITE], [FLASH, MARK]), Some([FLASH, MARK]), "Flash on D stays on D");
        assert_eq!(keys_kept([IGNITE, FLASH], [FLASH, MARK]), Some([MARK, FLASH]), "Flash on F stays on F");
        assert_eq!(keys_kept([MARK, IGNITE], [FLASH, MARK]), Some([MARK, FLASH]), "Mark on D stays on D");
        assert_eq!(keys_kept([1, 3], [FLASH, MARK]), Some([FLASH, MARK]), "neither held: as the pair reads");
        assert_eq!(keys_kept([FLASH, MARK], [FLASH, MARK]), None, "held already: nothing to send");
        assert_eq!(keys_kept([MARK, FLASH], [FLASH, MARK]), None, "swapped keys are kept");
        assert_eq!(selection_body([FLASH, MARK]), r#"{"spell1Id":4,"spell2Id":32}"#);
    }

    #[test]
    fn reads_your_summoner_spells_in_champion_select() {
        let session = |cells: &str| format!(r#"{{"localPlayerCellId": 2, "myTeam": [{cells}]}}"#);
        let two =
            r#"{"cellId": 1, "spell1Id": 4, "spell2Id": 7}, {"cellId": 2, "spell1Id": 14, "spell2Id": 4}"#;
        assert_eq!(champ_select_spells(&session(two)), Some([14, 4]), "your cell's, D then F");
        assert_eq!(champ_select_spells(&session(r#"{"cellId": 1, "spell1Id": 4, "spell2Id": 7}"#)), None);
        assert_eq!(champ_select_spells(&session(r#"{"cellId": 2, "spell1Id": "4", "spell2Id": 7}"#)), None);
        assert_eq!(champ_select_spells(&session(r#"{"cellId": 2, "spell1Id": 4}"#)), None);
        assert_eq!(champ_select_spells("{}"), None);
        assert_eq!(champ_select_spells("not json"), None);
        assert_eq!(MY_SELECTION, "/lol-champ-select/v1/session/my-selection");
    }

    #[test]
    fn reads_your_champion_in_champion_select() {
        let session = |picks: &str| format!(r#"{{"localPlayerCellId": 2, "myTeam": [{picks}]}}"#);
        let two = r#"{"cellId": 1, "championId": 99}, {"cellId": 2, "championId": 157}"#;
        assert_eq!(champ_select_champion(&session(two)), Some(157), "your cell, not a teammate's");
        let swapped = r#"{"cellId": 1, "championId": 157}, {"cellId": 2, "championId": 22}"#;
        assert_eq!(champ_select_champion(&session(swapped)), Some(22), "after a bench swap");
        let empty = r#"{"cellId": 2, "championId": 0}"#;
        assert_eq!(champ_select_champion(&session(empty)), None, "no champion yet");
        assert_eq!(champ_select_champion(&session(r#"{"cellId": 1, "championId": 99}"#)), None);
        assert_eq!(champ_select_champion("{}"), None);
        assert_eq!(champ_select_champion("not json"), None);
    }

    #[test]
    fn one_parse_of_an_answer_gives_your_champion_your_spells_and_the_bench() {
        let session = ChampSelect::parse(
            r#"{"localPlayerCellId": 2, "benchEnabled": true, "benchChampions": [{"championId": 22}],
                "myTeam": [{"cellId": 1, "championId": 99, "spell1Id": 4, "spell2Id": 7},
                           {"cellId": 2, "championId": 157, "spell1Id": 14, "spell2Id": 4}]}"#,
        );
        assert_eq!((session.champion(), session.spells()), (Some(157), Some([14, 4])));
        assert_eq!(session.bench(), Bench::Champions(vec![22]));
        let broken = ChampSelect::parse("not json");
        assert_eq!((broken.champion(), broken.spells()), (None, None));
        assert_eq!(broken.bench(), Bench::Unread("the session isn't JSON".into()));
    }

    #[test]
    fn a_session_s_debug_text_holds_none_of_its_players() {
        let session =
            ChampSelect::parse(r#"{"myTeam": [{"cellId": 1, "puuid": "p-123", "gameName": "Someone"}]}"#);
        let text = format!("{session:?}");
        assert!(!text.contains("p-123") && !text.contains("Someone"), "{text}");
        assert_eq!(text, "ChampSelect(read)");
        assert_eq!(format!("{:?}", ChampSelect::parse("not json")), "ChampSelect(not JSON)");
    }

    #[test]
    fn reads_the_bench_in_the_order_the_client_lists_it() {
        let session = |bench: &str| {
            format!(r#"{{"localPlayerCellId": 2, "benchEnabled": true, {bench}, "myTeam": []}}"#)
        };
        let three = r#""benchChampions": [{"championId": 22, "isPriority": false},
                       {"championId": 157, "isPriority": true}, {"championId": 1, "isPriority": false}]"#;
        assert_eq!(champ_select_bench(&session(three)), Bench::Champions(vec![22, 157, 1]));
        assert_eq!(champ_select_bench(&session(r#""benchChampions": []"#)), Bench::Champions(vec![]));
        let empty_slot = r#""benchChampions": [{"championId": 0}, {"championId": 99}]"#;
        assert_eq!(
            champ_select_bench(&session(empty_slot)),
            Bench::Champions(vec![0, 99]),
            "an id of 0 stays"
        );
        assert_eq!(champ_select_bench(r#"{"benchEnabled": false, "benchChampions": []}"#), Bench::Off);
        let no_flag = r#"{"benchChampions": [{"championId": 22}]}"#;
        assert_eq!(
            champ_select_bench(no_flag),
            Bench::Champions(vec![22]),
            "the list reads without the flag"
        );
        let ten: Vec<String> = (1..=10).map(|id| format!(r#"{{"championId": {id}}}"#)).collect();
        let full = format!(r#"{{"benchChampions": [{}]}}"#, ten.join(","));
        assert_eq!(champ_select_bench(&full), Bench::Champions((1..=10).collect()), "a full bench");
        assert_eq!(BENCH_SLOTS, 10);
    }

    #[test]
    fn a_bench_that_doesnt_read_says_what_kind_it_found_and_never_a_value() {
        let unread = |json: &str| match champ_select_bench(json) {
            Bench::Unread(why) => why,
            other => panic!("{json}: {other:?}"),
        };
        assert_eq!(unread("not json"), "the session isn't JSON");
        assert_eq!(unread("[]"), "no benchChampions; bench fields: none");
        // Only field names that say "bench": never a value, and never myTeam's player ids.
        let named = r#"{"benchEnabled": true, "myTeam": [{"puuid": "secret-id"}], "benchSlots": 3}"#;
        assert_eq!(unread(named), "no benchChampions; bench fields: benchEnabled, benchSlots");
        assert_eq!(unread(r#"{"myTeam": []}"#), "no benchChampions; bench fields: none");
        assert_eq!(unread(r#"{"benchChampions": {"22": true}}"#), "benchChampions is an object, not a list");
        let long = format!(r#"{{"benchChampions": "{}"}}"#, "x".repeat(300));
        assert_eq!(unread(&long), "benchChampions is text, not a list");
        assert_eq!(unread(r#"{"benchChampions": [22, 157]}"#), "bench entry 1 is a number, not an object");
        assert_eq!(
            unread(r#"{"benchChampions": [{"championId": 22}, {"championId": "157"}]}"#),
            "bench entry 2 has no champion id: championId is text; fields: championId"
        );
        assert_eq!(
            unread(r#"{"benchChampions": [{"championId": -1}]}"#),
            "bench entry 1 has no champion id: championId is -1; fields: championId"
        );
        assert_eq!(
            unread(r#"{"benchChampions": [{"isPriority": false}]}"#),
            "bench entry 1 has no champion id: championId is null; fields: isPriority"
        );
        // A player's id in an entry of an unknown shape: its name may show, its value never.
        let why = unread(r#"{"benchChampions": [{"championId": "x", "puuid": "secret-id"}]}"#);
        assert_eq!(why, "bench entry 1 has no champion id: championId is text; fields: championId, puuid");
        // An entry's field names are cut too, and can't split the line either.
        let keys: Vec<String> = (0..60).map(|i| format!(r#""field{i}": 0"#)).collect();
        let why = unread(&format!(r#"{{"benchChampions": [{{{}}}]}}"#, keys.join(",")));
        assert!(why.ends_with('…') && why.chars().count() == UNREAD_CHARS + 1, "{why}");
        let why = unread(r#"{"benchChampions": [{"a\nb": 0}]}"#);
        assert_eq!(why, "bench entry 1 has no champion id: championId is null; fields: ab");
        let eleven: Vec<String> = (1..=11).map(|id| format!(r#"{{"championId": {id}}}"#)).collect();
        let over = format!(r#"{{"benchChampions": [{}]}}"#, eleven.join(","));
        assert_eq!(unread(&over), "11 entries, more than the 10 slots");
        let many: Vec<String> = (0..60).map(|i| format!(r#""bench{i}": 0"#)).collect();
        let why = unread(&format!("{{{}}}", many.join(",")));
        assert!(why.ends_with('…') && why.chars().count() == UNREAD_CHARS + 1, "{why}");
        // A key name can't split augur.log's line.
        assert_eq!(unread(r#"{"bench\nx": 0}"#), "no benchChampions; bench fields: benchx");
    }

    #[test]
    fn reads_the_window_mode() {
        let mode = |n: i64| parse_window_mode(&format!(r#"{{"General":{{"WindowMode":{n},"Width":1920}}}}"#));
        assert_eq!(mode(0), Some(WindowMode::Fullscreen));
        assert_eq!(mode(1), Some(WindowMode::Windowed));
        assert_eq!(mode(2), Some(WindowMode::Borderless));
        assert_eq!(mode(7), None);
        assert_eq!(parse_window_mode("{}"), None);
    }

    #[test]
    fn data_is_behind_only_when_the_game_is_on_a_newer_patch() {
        assert!(data_is_behind(r#""16.23.734.6363""#, "16.22"));
        assert!(data_is_behind(r#""17.1.0.1""#, "16.24"));
        assert!(!data_is_behind(r#""16.22.1.2""#, "16.22"));
        assert!(!data_is_behind(r#""16.21.9.9""#, "16.22"));
        assert!(!data_is_behind("garbage", "16.22"));
        assert!(!data_is_behind(r#""16.23.1""#, "patch"));
    }

    #[test]
    fn a_lockfile_s_debug_hides_its_password() {
        let lock = Lockfile { port: 51234, password: "s3cret-pw".into() };
        assert_eq!(format!("{lock:?}"), r#"Lockfile { port: 51234, password: "…" }"#);
    }
}
