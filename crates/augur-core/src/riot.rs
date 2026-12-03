//! What Augur reads from Riot's local APIs on this PC: the League Client API (its port and password
//! come from the client's `lockfile`) and the game's Live Client Data API. Parsing only; the
//! requests are in `localapi`. Field names follow Riot's docs and Hexsight's code (adapted from
//! Hexsight (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md)).

use crate::pack::DataPack;
use serde_json::Value;

/// ARAM: Mayhem. The client names the queue, the game names the mode.
pub const MAYHEM_QUEUE: i64 = 2400;
pub const MAYHEM_MODE: &str = "KIWI";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lockfile {
    pub port: u16,
    pub password: String,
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

/// What the client's gameflow session says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub phase: Phase,
    /// `None` without a queue (the client sends -1 or 0).
    pub queue: Option<i64>,
    /// `None` until the game exists (the client sends 0).
    pub game_id: Option<i64>,
}

/// `/lol-gameflow/v1/session`.
pub fn parse_session(json: &str) -> Option<Session> {
    let v: Value = serde_json::from_str(json).ok()?;
    Some(Session {
        phase: phase_of(v["phase"].as_str().unwrap_or("")),
        queue: v.pointer("/gameData/queue/id").and_then(Value::as_i64).filter(|&q| q > 0),
        game_id: v.pointer("/gameData/gameId").and_then(Value::as_i64).filter(|&id| id > 0),
    })
}

/// What the game says about you.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    /// "KIWI" in Mayhem.
    pub mode: Option<String>,
    pub level: i64,
    /// Your champion: `rawChampionName` ("game_character_displayname_MonkeyKing") and
    /// `championName` ("Wukong"). Empty when you weren't found in the player list.
    pub champion_raw: String,
    pub champion_name: String,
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
    Some(Live {
        mode: v.pointer("/gameData/gameMode").and_then(Value::as_str).map(str::to_string),
        level,
        champion_raw: text("rawChampionName"),
        champion_name: text("championName"),
    })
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

/// Your augments in pick order from `/lol-match-history/v1/games/<gameId>`: `playerAugment1` to
/// `playerAugment6`, zeros left out. `None` when the game or you aren't in the answer.
pub fn history_picks(json: &str, puuid: &str) -> Option<Vec<i64>> {
    let v: Value = serde_json::from_str(json).ok()?;
    let pid = v["participantIdentities"]
        .as_array()?
        .iter()
        .find(|p| p.pointer("/player/puuid").and_then(Value::as_str) == Some(puuid))?["participantId"]
        .as_i64()?;
    let me = v["participants"].as_array()?.iter().find(|p| p["participantId"].as_i64() == Some(pid))?;
    Some(
        (1..=6)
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
    fn reads_the_lockfile() {
        let lock = parse_lockfile("LeagueClient:21652:52314:Xy-9_zQ:https\n").unwrap();
        assert_eq!(lock, Lockfile { port: 52314, password: "Xy-9_zQ".into() });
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
        assert_eq!(s, Session { phase: Phase::InGame, queue: Some(2400), game_id: Some(7000100) });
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
        "activePlayer": {"level": 7, "riotId": "Me#EUW", "summonerName": "Me#EUW"},
        "allPlayers": [
            {"championName": "Annie", "rawChampionName": "game_character_displayname_Annie", "riotId": "Bob#NA1", "level": 6},
            {"championName": "Wukong", "rawChampionName": "game_character_displayname_MonkeyKing", "riotId": "Me#EUW", "level": 7}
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
}
