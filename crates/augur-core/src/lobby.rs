//! Summoner spells in champion select: for the champion you hold, the spell pairs that do best on
//! it in Mayhem, best first, each with its win rate. The game loop builds a `LobbySpells` and the
//! lobby panel draws it.

use crate::pack::DataPack;
use crate::styles::StylePack;

/// Flash's spell id. A pair with Flash names it first, the way players say it.
const FLASH: i64 = 4;

/// One pair of summoner spells and how it does on your champion.
#[derive(Clone, Debug, PartialEq)]
pub struct SpellPair {
    /// Summoner spell ids, as in Data Dragon's `summoner.json` keys (4 is Flash).
    pub spells: [i64; 2],
    /// The two spells' names, in the same order.
    pub names: [String; 2],
    /// The pair's win rate on your champion, in percent (52.1).
    pub win_rate: f32,
}

/// What the lobby panel shows.
#[derive(Clone, Debug, PartialEq)]
pub struct LobbySpells {
    /// Your champion's display name.
    pub champion: String,
    /// At most three pairs, best first; never empty.
    pub pairs: Vec<SpellPair>,
}

impl LobbySpells {
    /// The spells for `champion_id`: the data pack's best pairs for it, named from the play-style
    /// list, Flash first in a pair. A pair whose spell the list doesn't name is left out. `None`
    /// without spell data for the champion, or when no pair is left.
    pub fn new(pack: &DataPack, styles: &StylePack, champion_id: i64) -> Option<LobbySpells> {
        let champion = pack.champions.binary_search_by_key(&champion_id, |c| c.id).ok()?;
        let name = |id: i64| styles.spells.get(&id).cloned();
        let pairs: Vec<SpellPair> = pack
            .spells
            .get(&champion_id)?
            .iter()
            .filter_map(|p| {
                let [a, b] = p.spells;
                let spells = if b == FLASH { [b, a] } else { [a, b] };
                let names = [name(spells[0])?, name(spells[1])?];
                Some(SpellPair { spells, names, win_rate: f32::from(p.rate) / 100.0 })
            })
            .collect();
        (!pairs.is_empty()).then(|| LobbySpells { champion: pack.champions[champion].name.clone(), pairs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{PairRate, sample_pack};
    use crate::styles::sample_styles;

    fn rows(spells: &LobbySpells) -> Vec<(String, f32)> {
        spells.pairs.iter().map(|p| (p.names.join(" + "), p.win_rate)).collect()
    }

    #[test]
    fn annie_gets_her_pairs_named_best_first_with_their_win_rates() {
        let spells = LobbySpells::new(&sample_pack(), &sample_styles(1), 1).unwrap();
        assert_eq!(spells.champion, "Annie");
        assert_eq!(
            rows(&spells),
            vec![
                ("Flash + Ghost".into(), 50.88),
                ("Flash + Clarity".into(), 51.26),
                ("Flash + Mark".into(), 49.95)
            ]
        );
        assert_eq!(spells.pairs[2].spells, [4, 32]);
    }

    #[test]
    fn flash_comes_first_in_its_pair() {
        let mut pack = sample_pack();
        pack.spells.insert(
            62,
            vec![PairRate { spells: [1, 4], rate: 5010 }, PairRate { spells: [6, 32], rate: 4990 }],
        );
        let mut styles = sample_styles(1);
        styles.spells.insert(1, "Cleanse".into());
        let spells = LobbySpells::new(&pack, &styles, 62).unwrap();
        assert_eq!(spells.champion, "Wukong");
        assert_eq!(rows(&spells), vec![("Flash + Cleanse".into(), 50.1), ("Ghost + Mark".into(), 49.9)]);
        assert_eq!(spells.pairs[0].spells, [4, 1], "the ids follow the names");
    }

    #[test]
    fn a_pair_the_list_cannot_name_is_left_out() {
        let mut styles = sample_styles(1);
        styles.spells.remove(&13);
        let spells = LobbySpells::new(&sample_pack(), &styles, 1).unwrap();
        assert_eq!(rows(&spells), vec![("Flash + Ghost".into(), 50.88), ("Flash + Mark".into(), 49.95)]);
        styles.spells.clear();
        assert_eq!(LobbySpells::new(&sample_pack(), &styles, 1), None, "a list from before spell names");
    }

    #[test]
    fn without_spell_data_there_is_nothing_to_show() {
        assert_eq!(LobbySpells::new(&sample_pack(), &sample_styles(1), 62), None, "no pairs for Wukong");
        assert_eq!(LobbySpells::new(&sample_pack(), &sample_styles(1), 999), None, "not a champion");
        let mut old = sample_pack();
        old.spells.clear();
        assert_eq!(LobbySpells::new(&old, &sample_styles(1), 1), None, "a pack from before spell pairs");
    }
}
