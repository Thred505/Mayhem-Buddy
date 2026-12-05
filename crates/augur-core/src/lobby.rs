//! Summoner spells in champion select: for the champion you hold, the spell pairs that do best on
//! it in Mayhem, best first, each with its win rate. The game loop builds a `LobbySpells` and the
//! lobby panel draws it.

use crate::pack::DataPack;
use crate::styles::StylePack;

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
    /// The spells for `champion_id`, or `None` without spell data for it. The data pack doesn't
    /// carry the spell ranking yet, so this is `None` for every champion.
    pub fn new(_pack: &DataPack, _styles: &StylePack, _champion_id: i64) -> Option<LobbySpells> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::sample_pack;
    use crate::styles::sample_styles;

    #[test]
    fn without_spell_data_there_is_nothing_to_show() {
        assert_eq!(LobbySpells::new(&sample_pack(), &sample_styles(1), 1), None);
    }
}
