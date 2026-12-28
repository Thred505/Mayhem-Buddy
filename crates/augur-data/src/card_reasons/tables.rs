//! The card-reason tables: hand-made lists keyed by id with the name beside it, so the build can
//! say when the game renamed or dropped one (a warning; the unit tests against the shipped data
//! are what fail).

use super::facts::Champion;
use super::kit::Slot;
use super::rules::{cc_line, dash_line, fit, named, poss};
use augur_core::pack::DataPack;
use augur_core::styles::Damage;
use std::collections::BTreeMap;

/// An item id and the name it had when the row was written (Data Dragon 16.23.1).
pub type ItemRow = (i64, &'static str);

/// Spellblade items.
pub const SHEEN: &[ItemRow] = &[
    (3057, "Sheen"),
    (3078, "Trinity Force"),
    (3100, "Lich Bane"),
    (6662, "Iceborn Gauntlet"),
    (3508, "Essence Reaver"),
];
/// Two of these in a core build make a crit build.
pub const CRIT_ITEMS: &[ItemRow] = &[
    (3031, "Infinity Edge"),
    (6675, "Navori Flickerblade"),
    (3032, "Yun Tal Wildarrows"),
    (3046, "Phantom Dancer"),
    (3085, "Runaan's Hurricane"),
    (3036, "Lord Dominik's Regards"),
    (3033, "Mortal Reminder"),
    (3508, "Essence Reaver"),
    (6676, "The Collector"),
    (2512, "Fiendhunter Bolts"),
];
/// One of these makes an on-hit build.
pub const ONHIT_ITEMS: &[ItemRow] = &[
    (3115, "Nashor's Tooth"),
    (3153, "Blade of The Ruined King"),
    (3124, "Guinsoo's Rageblade"),
    (6672, "Kraken Slayer"),
    (3091, "Wit's End"),
    (3302, "Terminus"),
    (3087, "Statikk Shiv"),
    (3748, "Titanic Hydra"),
    (4633, "Riftmaker"),
];
/// The items found by "Hydra" in the name.
pub const HYDRAS: &[ItemRow] = &[(3074, "Ravenous Hydra"), (3748, "Titanic Hydra"), (6698, "Profane Hydra")];
pub const HEARTSTEEL: ItemRow = (3084, "Heartsteel");
pub const RABADONS: ItemRow = (3089, "Rabadon's Deathcap");
/// Champions whose ultimate is usually cast from long range, away from the fight.
pub const LONG_ULT: &[(i64, &str)] = &[
    (22, "Ashe"),
    (222, "Jinx"),
    (81, "Ezreal"),
    (119, "Draven"),
    (235, "Senna"),
    (30, "Karthus"),
    (202, "Jhin"),
    (101, "Xerath"),
    (115, "Ziggs"),
    (99, "Lux"),
    (51, "Caitlyn"),
    (41, "Gangplank"),
    (166, "Akshan"),
    (96, "Kog'Maw"),
    (16, "Soraka"),
    (800, "Mel"),
];

/// Basic spells Data Dragon gives no plain cooldown (every rank 0) whose real cooldown is short in
/// play; they count as short spells. Veigar's W drops with his Phenomenal Evil stacks.
pub const STACKED_COOLDOWNS: &[(i64, &str, Slot)] = &[(45, "Veigar", Slot::W)];

pub fn stacked_cooldown(id: i64, slot: Slot) -> bool {
    STACKED_COOLDOWNS.iter().any(|(i, _, s)| *i == id && *s == slot)
}

/// One plain description per card, true to its text: the line when no rule about the
/// champion applies. Sorted by id.
pub const WHAT: &[(i64, &str, &str)] = &[
    (1001, "Titan's Resolve", "Fights stack force and resists"),
    (1002, "Apex Inventor", "Item haste for your item actives"),
    (1004, "Back To Basics", "Stronger spells, but no ultimate"),
    (1005, "Wee Woo Wee Woo", "Bigger heals on low-health allies"),
    (1006, "Blade Waltz", "Summoner: untargetable blink strikes"),
    (1007, "Blunt Force", "Bigger attack damage"),
    (1011, "Can't Touch This", "Brief invulnerability when you ult"),
    (1013, "Celestial Body", "Lots of health, a bit less damage"),
    (1015, "Circle of Death", "Your healing also damages a foe"),
    (1018, "Courage of the Colossus", "Shield when you lock down a foe"),
    (1019, "Dashing", "Haste on your dash spells"),
    (1020, "Dawnbringer's Resolve", "Big heal when you drop low"),
    (1022, "Deft", "Flat attack speed"),
    (1025, "Dive Bomber", "Explode for true damage on death"),
    (1026, "Don't Blink", "Speed over your target is damage"),
    (1027, "Earthwake", "Your dashes leave exploding trails"),
    (1028, "Erosion", "Hits shred armor and magic resist"),
    (1029, "Ethereal Weapon", "Your spells apply on-hit effects"),
    (1030, "Eureka", "Your AP also gives ability haste"),
    (1034, "Veil of Warding", "A spell shield every few seconds"),
    (1036, "Firebrand", "Autos stack an endless burn"),
    (1037, "First-Aid Kit", "More heal and shield power"),
    (1038, "From Beginning To End", "First Strike and Dark Harvest runes"),
    (1041, "Goliath", "Become large: health and damage"),
    (1044, "Ice Cold", "Your slows slow even more"),
    (1045, "Infernal Conduit", "Spell burns cut your cooldowns"),
    (1046, "Infernal Soul", "Infernal soul: bonus damage on hits"),
    (1047, "It's Critical", "Flat crit chance"),
    (1048, "Jeweled Gauntlet", "Your spells can critically strike"),
    (1051, "Light 'Em Up!", "Every 4th auto fires 4 missiles"),
    (1053, "Mad Scientist", "Big or tiny stats on every respawn"),
    (1054, "Master of Duality", "Autos give AP, spells give AD"),
    (1056, "Mind to Matter", "Half your mana becomes max health"),
    (1057, "Mountain Soul", "Mountain soul: shield out of combat"),
    (1058, "Mystic Punch", "On-hits cut your spell cooldowns"),
    (1060, "Ocean Soul", "Ocean soul: regen after you hit"),
    (1061, "Ok Boomerang", "A free auto-cast boomerang"),
    (1062, "Omni Soul", "Three random dragon souls"),
    (1063, "Outlaw's Grit", "Each dash stacks armor and MR"),
    (1067, "Rejuvenation", "One spell restores health"),
    (1068, "Recursion", "Flat ability haste"),
    (1071, "Scopier Weapons", "More attack range"),
    (1072, "Searing Dawn", "Spells mark foes for ally damage"),
    (1073, "Shadow Runner", "Speed after each dash or stealth"),
    (1074, "Shrink Ray", "Autos shrink foes and their damage"),
    (1076, "Sonic Boom", "Helping allies blasts and slows"),
    (1077, "Soul Siphon", "Crits heal you, plus crit chance"),
    (1079, "Symphony of War", "Lethal Tempo and Conqueror runes"),
    (1080, "Tank It Or Leave It", "Crit chance also blocks damage"),
    (1081, "Tap Dancer", "Autos give speed; speed gives AS"),
    (1084, "Thread the Needle", "Armor and magic penetration"),
    (1087, "Typhoon", "Autos also hit a second target"),
    (1088, "Ultimate Revolution", "Your ult can be cast twice"),
    (1092, "Vulnerability", "Burns and item effects can crit"),
    (1095, "Windspeaker's Blessing", "Your heals and shields add resists"),
    (1097, "Witchful Thinking", "Flat ability power"),
    (1098, "With Haste", "Ability haste becomes move speed"),
    (1104, "Minionmancer", "Bigger, stronger summons"),
    (1105, "Homeguard", "Big speed until you take damage"),
    (1112, "Ultimate Unstoppable", "CC immunity after your ult"),
    (1113, "Skilled Sniper", "Long-range spell hits refund cooldown"),
    (1115, "Scopiest Weapons", "A lot more attack range"),
    (1116, "Flashy", "Extra Flash charges"),
    (1118, "Critical Healing", "Your heals and shields can crit"),
    (1129, "Marksmage", "Autos deal bonus damage from AP"),
    (1133, "Magic Missile", "Spell hits fire true-damage missiles"),
    (1134, "Draw Your Sword", "Melee, with stats for range lost"),
    (1136, "Slap Around", "Lockdowns stack adaptive force"),
    (1138, "Goredrink", "Omnivamp on all your damage"),
    (1141, "All For You", "Stronger heals and shields on allies"),
    (1149, "Impassable", "Aftershock and Glacial runes"),
    (1152, "Steel Your Heart", "Multiplies your Heartsteel stacks"),
    (1154, "Urf's Champion", "Takedown quest for a Golden Spatula"),
    (1156, "Wooglet's Witchcap", "Free rod; quest for Wooglet's"),
    (1170, "Scoped Weapons", "A little more attack range"),
    (1180, "Big Brain", "A shield that scales with AP"),
    (1181, "Heavy Hitter", "Autos deal damage from your health"),
    (1187, "Flashbang", "Flash explodes and slows"),
    (1194, "Fey Magic", "Your ult also polymorphs foes"),
    (1195, "Giant Slayer", "Tiny, fast, bonus damage on big foes"),
    (1204, "Stackosaurus Rex", "More from your permanent stacks"),
    (1205, "ADAPt", "Converts your bonus AD into AP"),
    (1206, "escAPADe", "Converts AP into AD, plus more AD"),
    (1211, "It's Killing Time", "Ult marks foes; stored damage bursts"),
    (1214, "Spin To Win", "Haste and damage on spin spells"),
    (1225, "Dual Wield", "Autos fire an on-hit bolt; more AS"),
    (1237, "Transmute: Gold", "A random gold augment"),
    (1238, "Transmute: Prismatic", "A random prismatic augment"),
    (1243, "Transmute: Chaos", "Two random augments in one pick"),
    (1301, "Divine Intervention", "Auto-cast team invulnerability star"),
    (1305, "Leg Day", "Move speed and slow resist"),
    (1308, "FireFox", "Auto-cast speed and homing flames"),
    (1310, "Clown College", "Deceive, Backstab, a fear on death"),
    (1311, "Overflow", "Double mana costs, stronger spells"),
    (1314, "Mighty Shield", "Shields grant adaptive force"),
    (1315, "Swift and Safe", "A shield after each dash"),
    (1318, "Upgrade Zhonya's", "Shorter, mobile Zhonya's stasis"),
    (1319, "Upgrade Immolate", "Gold now and from Immolate burns"),
    (1320, "Upgrade Collector", "Bigger Collector executes, gold"),
    (1322, "Get Excited!", "Speed and attack speed on takedown"),
    (1323, "Cruelty", "Lockdowns call down a comet"),
    (1324, "Protein Shake", "Resists become heal and shield power"),
    (1325, "Glass Cannon", "Less max health for true damage"),
    (1326, "Nightstalking", "Takedowns make you invisible"),
    (1328, "Critical Rhythm", "Crits stack attack speed"),
    (1329, "Biggest Snowball Ever", "A huge knock-up snowball"),
    (1331, "Empyrean Promise", "Teleport to allies and shield them"),
    (1332, "Ominous Pact", "AP and speed from missing health"),
    (1333, "Escape Plan", "Big shield and speed when low"),
    (1335, "Goldrend", "Hits give bonus damage, gold, speed"),
    (1336, "Upgrade Infinity Edge", "500 gold; Infinity Edge crits harder"),
    (1344, "Final Form", "Shield, omnivamp, speed after ult"),
    (1347, "Poltergeist", "Summoner: Barrier and Ghost in one"),
    (1348, "Flash 2", "A second Flash"),
    (1349, "Ultimate Awakening", "Ult haste; ult resets basic spells"),
    (1353, "Tank Engine", "Takedowns stack size and health"),
    (1358, "Pinball", "A bouncing, harder-hitting snowball"),
    (1361, "Icathia's Fall", "Free Bami's; becomes Void Immolation"),
    (1373, "Shrink Engine", "Takedowns give haste and speed"),
    (1375, "Soul Eater", "Lockdowns stack max health"),
    (1379, "Upgrade Sword of Blossoming Dawn", "Stronger Blossoming Dawn heals"),
    (1384, "Donation", "Free gold, no strings"),
    (1386, "Spin Me Right Round", "Swaps a summoner for a grapple"),
    (1388, "Infinite Recursion", "Haste now, more per takedown"),
    (1389, "Hand of Baron", "Damage boost and stronger minions"),
    (1390, "Phenomenal Evil", "Spell hits stack permanent AP"),
    (1392, "Holy Snowball", "Invulnerable snowball dash"),
    (1401, "Growth Spurt", "Summoner: grow, knock up, gain health"),
    (1402, "Stats on Stats on Stats!", "Stat anvils plus extra rerolls"),
    (1403, "Stats on Stats!", "A bundle of better stat anvils"),
    (1404, "Stats!", "A few free stat anvils"),
    (1413, "Stuck In Here With Me", "Your ult taunts foes around you"),
    (1415, "Twin Fire", "Spell damage fires extra missiles"),
    (1416, "Hextech Soul", "Hextech soul: chain lightning procs"),
    (1420, "Sonata", "Auto-cast team heals and speed"),
    (1421, "Prom Queen", "Periodic Rakan ult: charm on touch"),
    (1996, "Upgrade Sheen", "Spellblade hits harder and heals"),
    (2004, "Empowered By The Faithful", "Ally heals charge an execute wave"),
    (2005, "Triggered Inferno", "Varied hits build to Inferno Trigger"),
    (2009, "Zealot", "Crit chance and attack speed"),
    (2010, "Double Tap", "Crits apply on-hit effects twice"),
    (2016, "Juiced", "On-hits deal extra magic damage"),
    (2018, "Purist - Caster", "All your attack speed becomes haste"),
    (2026, "Kill Secured", "Speed toward low-health foes"),
    (2032, "Shark Bait", "A shark bites foes after you die"),
    (2043, "Nature is Healing", "Brush heals you a lot"),
    (2054, "Tripleshot", "One targeted spell hits 2 more foes"),
    (2055, "Multishot", "Hit quest: more missiles on a spell"),
    (2062, "Echo Cast", "A clone recasts one of your spells"),
    (2064, "Quickstep", "One spell adds a dash"),
    (2065, "Terror", "Your ult also fears foes around you"),
    (2072, "Spell Split", "One missile spell splits in two"),
    (2073, "Siphon", "One spell heals you on champion hits"),
    (2076, "Stay Resolute", "One spell's hits give armor and MR"),
    (2077, "Ravenous Bind", "Lockdowns with one spell heal you"),
    (2078, "Chain Reaction", "Knock-backs chain into knock-ups"),
    (2083, "Tooth Fairy", "Burst foes for permanent pen"),
    (2087, "Archmage", "Each cast refunds another spell"),
    (2088, "Snowday", "A faster, harder snowball"),
    (2091, "Endless Decimation", "An auto-cast axe that heals you"),
    (2096, "Lil' Extra Help", "Range and AS during one spell"),
    (2098, "En Passant", "Vitals: true damage, heals, speed"),
    (2099, "Rite of Ascension", "Takedowns leave resets to grab"),
    (2100, "Pursuit of Haste", "Hit quest: haste on one spell"),
    (2102, "Pressure Cooker", "A health-based burn around you"),
    (2103, "From Downtown", "Long-range hit quest: meteors"),
    (2104, "Spirit Bomb", "Ally heals charge a team heal bomb"),
    (2107, "Hellbent", "Stack up to revive empowered"),
    (2111, "BONK!", "Empowered hits splash nearby foes"),
    (2115, "Squishy Slappy Grab", "Tether foes, then pull them in"),
    (2116, "Pursuit of Power", "Hit quest: damage on one spell"),
    (2119, "Overextender", "Your recall cannon hits much harder"),
    (2123, "Overloaded", "Other casts reset one spell"),
    (2125, "It's Go Time", "Speed while one spell lasts"),
    (2127, "Forged By The Master", "More item and augment damage"),
    (2129, "Terrain'd", "Your terrain spell also deals damage"),
    (2131, "Don't Change the Channel", "Shield while you channel"),
    (2132, "Warlock Juicebox", "Omnivamp on all your damage"),
    (2133, "Mercy's Strike", "Healing allies empowers your auto"),
    (2135, "Pin Cushion", "Autos in one spell stack nails"),
    (2136, "Trusty Weapon", "One spell grows with repeat hits"),
    (2138, "Adaptive Ward", "One spell's hits give armor or MR"),
    (2139, "Porcupine", "Taking damage fires slowing needles"),
    (2140, "Upgrade Ravenous Hydra", "Spells cleave; more Hydra lifesteal"),
    (2141, "Ultra Hydra", "Free Tiamats toward Ultra Hydra"),
    (2143, "Upgrade Sundered Sky", "Faster, healing Sundered Sky crits"),
    (2144, "Bolstered", "One spell's shields get stronger"),
    (2157, "Upgrade Death's Dance", "Stronger Death's Dance, plus gold"),
    (3004, "Get Jinxed", "Swaps a summoner for a rocket ride"),
    (3016, "Third Times the Harm", "Every third auto deals true damage"),
    (3018, "Big Shot", "Attack speed becomes crit damage"),
    (3025, "Sound Barrier", "Shielding allies gives speed, Ghost"),
    (3036, "Double Time", "Two quick spell hits: damage, mana"),
    (3039, "Salvation", "Heals your team when you drop low"),
    (3048, "Bouncing Bees", "Casts make your next auto bounce"),
    (3049, "Armored Impact", "Casts make your next auto splash"),
    (3051, "Blue Barrier", "Mana you spend becomes a shield"),
    (3052, "Hands off the Talent", "Max-range autos deal bonus damage"),
    (3053, "Mosh Monster", "Your ult gives health and slows"),
    (3055, "Ultimate Recursion", "Ultimate ability haste"),
    (3058, "Tickle Monster", "AD becomes AS; autos deal magic"),
    (3059, "No Mana, No Problem", "Item mana becomes ability power"),
    (3060, "One Hit Wonder", "Haste turns into damage on a spell"),
    (3063, "Gift of the Drowned", "Bonus health becomes lethality"),
    (3071, "Brass Blast", "Swaps a summoner for a trumpet blast"),
    (3075, "Recoil", "A spell hits harder, knocks you back"),
    (3078, "The Boom and the Bass", "Casts make your next auto hit hard"),
    (3079, "Totentanz", "Swaps a summoner: unkillable blink"),
    (3081, "Weapon of Destiny", "Your first item grows per takedown"),
    (3085, "Flow of Spirit", "Casting one spell gives attack speed"),
    (3086, "BEES!!!", "Spell hits release on-hit bees"),
    (3088, "CRIMSON COBALT", "Spell marks; autos on marks refund"),
    (3094, "Lich Brain", "Flat ability power"),
    (3116, "Take'em Down Down Down", "Stacks pop for damage and healing"),
    (3118, "Arcane Axiom", "Kills on foes you hit refund your ult"),
    (3121, "Fruitify", "Takedowns drop healing fruit"),
    (3123, "Jeweled Bracelet", "One spell can crit, plus crit"),
    (3129, "Sap Magic", "Healing autos; casts speed them up"),
    (3131, "Still Here", "Attack speed, lifesteal when low"),
    (3132, "Heavy Is The Crown", "AD, AP, attack speed; less speed"),
    (3134, "Lonely Warrior", "AS and resists per nearby foe"),
    (3149, "Group Hug", "One heal or shield copies to allies"),
    (3150, "Upgrade Stormsurge", "Stormsurge always blasts an area"),
    (3159, "RISE", "Ult recasts after it kills"),
    (3163, "Enchanting Butterflies", "Ally heals charge a butterfly volley"),
    (3263, "Steadfaster Presence", "Bonus resists and tenacity"),
    (3264, "Mystic Guard", "Bonus magic resist"),
    (3265, "Fortified", "Bonus armor"),
    (12317, "Pandora's Box", "Rerolls all your augments"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    /// Pentakill augments: haste and damage on one slot.
    Empowers,
    /// Bread augments: haste on one slot.
    Hastes,
}

/// Augments that power one spell slot: kiwi `GoH_PentakillAug_Q..R`, `QAbilityHaste`,
/// `EAbilityHaste`; Bread And Jam's W is inferred.
pub const SLOT_AUGMENTS: &[(i64, &str, Slot, SlotKind)] = &[
    (3170, "HEAVY", Slot::Q, SlotKind::Empowers),
    (3171, "POWER", Slot::W, SlotKind::Empowers),
    (3172, "THRASH", Slot::E, SlotKind::Empowers),
    (3173, "DOOM", Slot::R, SlotKind::Empowers),
    (1103, "Bread And Butter", Slot::Q, SlotKind::Hastes),
    (1150, "Bread And Jam", Slot::W, SlotKind::Hastes),
    (1151, "Bread and Cheese", Slot::E, SlotKind::Hastes),
];

/// Item-upgrade augments and the item each upgrades: augment id and name, item id and
/// name. Their rows go before the per-augment rows.
pub const UPGRADES: &[(i64, &str, i64, &str)] = &[
    (2143, "Upgrade Sundered Sky", 6610, "Sundered Sky"),
    (1336, "Upgrade Infinity Edge", 3031, "Infinity Edge"),
    (1320, "Upgrade Collector", 6676, "The Collector"),
    (1318, "Upgrade Zhonya's", 3157, "Zhonya's Hourglass"),
    (2157, "Upgrade Death's Dance", 6333, "Death's Dance"),
    (3150, "Upgrade Stormsurge", 4646, "Stormsurge"),
    (2140, "Upgrade Ravenous Hydra", 3074, "Ravenous Hydra"),
    (1379, "Upgrade Sword of Blossoming Dawn", 4011, "Sword of Blossoming Dawn"),
];

const EMPOWER: &str = "PositiveEffect_EmpowerAttack";
const BUFF: &str = "Trait_AttackBuff_Duration";

/// A case's line: fixed, or made from the champion (`None` hands over to the next rule).
#[derive(Clone, Copy)]
pub enum Say {
    Text(&'static str),
    With(fn(&Champion) -> Option<String>),
}

impl Say {
    pub fn text(&self, c: &Champion) -> Option<String> {
        match self {
            Say::Text(t) => Some((*t).to_string()),
            Say::With(f) => f(c),
        }
    }
}

/// One case of a per-augment rule: when it applies, what it says.
#[derive(Clone, Copy)]
pub struct Case {
    pub when: fn(&Champion) -> bool,
    pub say: Say,
}

/// An augment's cases, in order.
pub struct Row {
    pub id: i64,
    pub name: &'static str,
    pub cases: Vec<Case>,
}

fn row(id: i64, name: &'static str, cases: Vec<Case>) -> Row {
    Row { id, name, cases }
}

fn case(when: fn(&Champion) -> bool, say: Say) -> Case {
    Case { when, say }
}

fn always(_: &Champion) -> bool {
    true
}

fn has_cc(c: &Champion) -> bool {
    !c.kit.cc.is_empty()
}

fn has_ally_hs(c: &Champion) -> bool {
    !c.kit.ally_hs.is_empty()
}

fn has_long_range(c: &Champion) -> bool {
    !c.kit.long_range.is_empty()
}

fn is_ap(c: &Champion) -> bool {
    c.damage == Damage::Ap
}

fn is_ad(c: &Champion) -> bool {
    c.damage == Damage::Ad
}

/// The per-augment strong rules (`STRONG_BY_AUG`), in order.
pub fn strong_rows() -> Vec<Row> {
    use Say::{Text, With};
    vec![
        row(1019, "Dashing", vec![case(|c| c.moves >= 1, With(|c| Some(dash_line(c, "Haste on"))))]),
        row(1027, "Earthwake", vec![case(|c| c.moves >= 1, With(|c| Some(dash_line(c, "Trails behind"))))]),
        row(
            1073,
            "Shadow Runner",
            vec![
                case(|c| c.moves >= 1, With(|c| Some(dash_line(c, "Speed after")))),
                case(|c| c.kit.stealth, Text("Speed out of your stealth")),
            ],
        ),
        row(
            1315,
            "Swift and Safe",
            vec![case(|c| c.moves >= 1, With(|c| Some(dash_line(c, "A shield after"))))],
        ),
        row(
            1063,
            "Outlaw's Grit",
            vec![case(|c| c.moves >= 1, With(|c| Some(dash_line(c, "Resists after"))))],
        ),
        row(
            1136,
            "Slap Around",
            vec![case(has_cc, With(|c| cc_line(c, "stack", "stacks", "adaptive force", "force")))],
        ),
        row(
            1375,
            "Soul Eater",
            vec![case(has_cc, With(|c| cc_line(c, "stack", "stacks", "max health", "health")))],
        ),
        row(
            1323,
            "Cruelty",
            vec![case(has_cc, With(|c| cc_line(c, "call", "calls", "down comets", "comets")))],
        ),
        row(
            1018,
            "Courage of the Colossus",
            vec![case(has_cc, With(|c| cc_line(c, "give", "gives", "you shields", "shields")))],
        ),
        row(
            2077,
            "Ravenous Bind",
            vec![
                case(
                    |c| c.kit.cc.without_r().only().is_some(),
                    With(|c| {
                        let s = c.kit.cc.without_r().only()?;
                        named(
                            format!("{} ({s}) heals you too", c.spell(s)),
                            format!("Your {s} lockdown heals you"),
                        )
                    }),
                ),
                case(|c| !c.kit.cc.without_r().is_empty(), Text("Your lockdown spell heals you")),
            ],
        ),
        row(
            2078,
            "Chain Reaction",
            vec![case(
                |c| c.kit.knockback.only().is_some(),
                With(|c| {
                    let s = c.kit.knockback.only()?;
                    named(
                        format!("{} ({s}) chains knock-ups", c.spell(s)),
                        format!("Your {s} knock-back chains"),
                    )
                }),
            )],
        ),
        row(
            2129,
            "Terrain'd",
            vec![case(
                |c| c.kit.terrain.only().is_some(),
                With(|c| {
                    let s = c.kit.terrain.only()?;
                    named(
                        format!("{} ({s}) also deals damage", c.spell(s)),
                        format!("Your {s} terrain deals damage"),
                    )
                }),
            )],
        ),
        row(
            2131,
            "Don't Change the Channel",
            vec![
                case(
                    |c| c.kit.channel.only().is_some(),
                    With(|c| {
                        let s = c.kit.channel.only()?;
                        named(
                            format!("Shield while you channel {}", c.spell(s)),
                            format!("Shield while you channel {s}"),
                        )
                    }),
                ),
                case(|c| !c.kit.channel.is_empty(), Text("Shield while you channel spells")),
            ],
        ),
        row(
            2144,
            "Bolstered",
            vec![case(
                |c| c.kit.shields.without_r().only().is_some(),
                With(|c| {
                    let s = c.kit.shields.without_r().only()?;
                    named(format!("Stronger shields on {}", c.spell(s)), format!("Stronger {s} shields"))
                }),
            )],
        ),
        row(
            2111,
            "BONK!",
            vec![case(
                |c| c.kit.only_tag(EMPOWER).is_some(),
                With(|c| {
                    let s = c.kit.only_tag(EMPOWER)?;
                    named(
                        format!("{} ({s}) splashes too", c.spell(s)),
                        format!("Your {s} empowered hit splashes"),
                    )
                }),
            )],
        ),
        row(
            2096,
            "Lil' Extra Help",
            vec![case(
                |c| c.kit.steroid.only().is_some(),
                With(|c| {
                    let s = c.kit.steroid.only()?;
                    named(
                        format!("Range and AS during {}", c.spell(s)),
                        format!("Range and AS during your {s}"),
                    )
                }),
            )],
        ),
        row(
            2125,
            "It's Go Time",
            vec![case(
                |c| c.kit.steroid.only().is_some(),
                With(|c| {
                    let s = c.kit.steroid.only()?;
                    named(format!("Speed during {}", c.spell(s)), format!("Speed during your {s}"))
                }),
            )],
        ),
        row(
            2135,
            "Pin Cushion",
            vec![case(
                |c| c.ranged() && c.kit.steroid.only().is_some(),
                With(|c| {
                    let s = c.kit.steroid.only()?;
                    named(
                        format!("Nails from autos in {}", c.spell(s)),
                        format!("Nails from autos in your {s}"),
                    )
                }),
            )],
        ),
        row(
            2065,
            "Terror",
            vec![case(
                always,
                With(|c| {
                    fit(&[
                        format!("{} also fears nearby", c.spell(Slot::R)),
                        "Your ult also fears nearby foes".into(),
                    ])
                }),
            )],
        ),
        row(3053, "Mosh Monster", vec![case(|c| c.frontline, Text("Ult health and slows for a brawler"))]),
        row(1104, "Minionmancer", vec![case(|c| c.kit.pets, Text("Your summons get bigger and stronger"))]),
        row(1204, "Stackosaurus Rex", vec![case(|c| c.kit.stacks, Text("More from your permanent stacks"))]),
        row(1214, "Spin To Win", vec![case(always, Text("Haste and damage on your spin"))]),
        row(
            3149,
            "Group Hug",
            vec![
                case(
                    |c| c.kit.ally_hs.without_r().only().is_some(),
                    With(|c| {
                        let s = c.kit.ally_hs.without_r().only()?;
                        named(
                            format!("{} copies to more allies", c.spell(s)),
                            format!("Your {s} copies to allies"),
                        )
                    }),
                ),
                case(has_ally_hs, Text("Your ally heal copies to more allies")),
            ],
        ),
        row(
            1015,
            "Circle of Death",
            vec![case(
                |c| c.kit.heals,
                With(|c| {
                    fit(&[
                        format!("{} heals also hit a foe", poss(&c.name)),
                        "Your heals also damage a foe".into(),
                    ])
                }),
            )],
        ),
        row(
            1095,
            "Windspeaker's Blessing",
            vec![case(|c| has_ally_hs(c) || c.kit.heals, Text("Your heals and shields add resists"))],
        ),
        row(
            1324,
            "Protein Shake",
            vec![case(|c| has_ally_hs(c) && c.frontline, Text("Your resists power your heals"))],
        ),
        row(
            3025,
            "Sound Barrier",
            vec![case(
                |c| c.kit.ally_hs.intersects(c.kit.shields),
                Text("Your ally shields add speed, Ghost"),
            )],
        ),
        row(1076, "Sonic Boom", vec![case(has_ally_hs, Text("Your heals and shields blast foes"))]),
        row(2104, "Spirit Bomb", vec![case(has_ally_hs, Text("Your ally heals charge a team bomb"))]),
        row(
            3163,
            "Enchanting Butterflies",
            vec![case(has_ally_hs, Text("Your ally heals charge butterflies"))],
        ),
        row(2133, "Mercy's Strike", vec![case(has_ally_hs, Text("Ally heals empower your next auto"))]),
        row(1141, "All For You", vec![case(has_ally_hs, Text("Stronger heals and shields on allies"))]),
        row(
            2004,
            "Empowered By The Faithful",
            vec![case(has_ally_hs, Text("Your ally heals charge an execute"))],
        ),
        row(1005, "Wee Woo Wee Woo", vec![case(has_ally_hs, Text("Bigger heals on low-health allies"))]),
        row(1118, "Critical Healing", vec![case(has_ally_hs, Text("Your heals and shields can crit"))]),
        row(1037, "First-Aid Kit", vec![case(has_ally_hs, Text("More power on your heals, shields"))]),
        row(1420, "Sonata", vec![case(|c| c.has_role("support"), Text("Free team heals and speed"))]),
        row(1331, "Empyrean Promise", vec![case(has_ally_hs, Text("Teleport in and shield an ally"))]),
        row(
            1056,
            "Mind to Matter",
            vec![
                case(|c| c.kit.mana && c.frontline, Text("Your mana pool becomes health")),
                case(|c| c.kit.mana, Text("Half your mana becomes health")),
            ],
        ),
        row(3051, "Blue Barrier", vec![case(|c| c.kit.mana, Text("Your mana spend becomes shields"))]),
        row(1311, "Overflow", vec![case(|c| c.kit.mana, Text("Your mana pool powers your spells"))]),
        row(
            3036,
            "Double Time",
            vec![case(|c| c.kit.mana && c.caster, Text("Two-spell combos add damage, mana"))],
        ),
        row(3059, "No Mana, No Problem", vec![case(|c| c.caster, Text("Item mana turns into AP"))]),
        row(
            1113,
            "Skilled Sniper",
            vec![
                case(
                    |c| c.kit.long_range.only().is_some(),
                    With(|c| {
                        let s = c.kit.long_range.only()?;
                        named(
                            format!("Long {} hits refund it", c.spell(s)),
                            format!("Long-range {s} hits refund it"),
                        )
                    }),
                ),
                case(has_long_range, Text("Refunds your long-range spells")),
            ],
        ),
        row(2103, "From Downtown", vec![case(has_long_range, Text("Your long-range spells call meteors"))]),
        row(
            3075,
            "Recoil",
            vec![case(
                |c| c.caster && c.ranged() && has_long_range(c),
                Text("Safe poke: it knocks you back"),
            )],
        ),
        row(
            1045,
            "Infernal Conduit",
            vec![
                case(|c| c.kit.dot, Text("Your burns cut your cooldowns")),
                case(|c| c.caster, Text("Spell burns cut your cooldowns")),
            ],
        ),
        row(1092, "Vulnerability", vec![case(|c| c.kit.dot, Text("Your damage over time can crit"))]),
        row(1044, "Ice Cold", vec![case(|c| c.kit.slows >= 2, Text("Your slows slow even harder"))]),
        row(
            1194,
            "Fey Magic",
            vec![case(
                |c| c.kit.r_damage,
                With(|c| {
                    fit(&[format!("{} also polymorphs", c.spell(Slot::R)), "Your ult also polymorphs".into()])
                }),
            )],
        ),
        row(
            1088,
            "Ultimate Revolution",
            vec![case(|c| c.ult_cd >= 100.0, Text("Two casts of your big ult"))],
        ),
        row(1344, "Final Form", vec![case(|c| c.frontline, Text("Shield, omnivamp, speed after ult"))]),
        row(1011, "Can't Touch This", vec![case(|c| c.melee(), Text("Invulnerable as you ult in"))]),
        row(1112, "Ultimate Unstoppable", vec![case(|c| c.melee(), Text("CC immunity as you ult in"))]),
        row(
            1413,
            "Stuck In Here With Me",
            vec![case(|c| c.frontline, Text("Your ult taunts foes onto you"))],
        ),
        row(1029, "Ethereal Weapon", vec![case(always, Text("Your spells apply on-hit"))]),
        row(3086, "BEES!!!", vec![case(always, Text("Your spell hits release on-hit bees"))]),
        row(
            1058,
            "Mystic Punch",
            vec![
                case(|c| c.onhit > 0 || c.attacker, Text("Your autos cut your cooldowns")),
                case(|c| c.melee(), Text("Your autos cut your cooldowns")),
            ],
        ),
        row(1390, "Phenomenal Evil", vec![case(|c| c.caster, Text("Every spell hit stacks AP"))]),
        row(1180, "Big Brain", vec![case(is_ap, Text("A shield that grows with your AP"))]),
        row(1030, "Eureka", vec![case(is_ap, Text("Your AP also gives haste"))]),
        row(1388, "Infinite Recursion", vec![case(is_ap, Text("Haste for spells, more per takedown"))]),
        row(1373, "Shrink Engine", vec![case(is_ap, Text("Takedowns give spell haste, speed"))]),
        row(1068, "Recursion", vec![case(|c| is_ap(c) || c.short_cds, Text("More casts of every spell"))]),
        row(3094, "Lich Brain", vec![case(|c| c.caster, Text("Raw AP for your spells"))]),
        row(1097, "Witchful Thinking", vec![case(|c| c.caster, Text("Raw AP for your spells"))]),
        row(1129, "Marksmage", vec![case(|c| c.attacker && is_ap(c), Text("Your AP powers your autos"))]),
        row(1181, "Heavy Hitter", vec![case(|c| c.frontline, Text("Your health powers your autos"))]),
        row(
            1013,
            "Celestial Body",
            vec![case(|c| c.has_role("tank"), Text("Health for a tank; damage matters less"))],
        ),
        row(1041, "Goliath", vec![case(|c| c.frontline, Text("Size and health for the frontline"))]),
        row(1353, "Tank Engine", vec![case(|c| c.frontline, Text("Takedowns stack size and health"))]),
        row(1001, "Titan's Resolve", vec![case(|c| c.frontline, Text("Brawls stack force and resists"))]),
        row(2102, "Pressure Cooker", vec![case(|c| c.frontline, Text("A health burn while you brawl"))]),
        row(
            1152,
            "Steel Your Heart",
            vec![case(|c| c.has_core(HEARTSTEEL.0), Text("Multiplies your Heartsteel stacks"))],
        ),
        row(
            1156,
            "Wooglet's Witchcap",
            vec![case(|c| c.has_core(RABADONS.0), Text("Free rod; Rabadon's is in your build"))],
        ),
        row(
            1996,
            "Upgrade Sheen",
            vec![case(
                |c| c.first_core_in(SHEEN).is_some(),
                With(|c| {
                    fit(&[
                        format!("Upgrades your {}", c.first_core_in(SHEEN)?),
                        "Upgrades your Sheen item".into(),
                    ])
                }),
            )],
        ),
        row(
            1134,
            "Draw Your Sword",
            vec![
                case(|c| c.range > 300.0 && c.range <= 500.0, Text("You fight close; melee costs little")),
                case(|c| c.range > 500.0, Text("Your long range turns into big stats")),
            ],
        ),
        row(
            1071,
            "Scopier Weapons",
            vec![case(|c| c.melee() && c.attacker, Text("More reach for your melee autos"))],
        ),
        row(
            1115,
            "Scopiest Weapons",
            vec![case(|c| c.melee() && c.attacker, Text("More reach for your melee autos"))],
        ),
        row(2091, "Endless Decimation", vec![case(|c| c.melee(), Text("An axe spins as you brawl"))]),
        row(
            1105,
            "Homeguard",
            vec![case(|c| c.ranged() && has_long_range(c), Text("You poke from afar; the speed stays"))],
        ),
        row(3018, "Big Shot", vec![case(|c| c.crit_build(), Text("Crit damage for your crit build"))]),
        row(2072, "Spell Split", vec![case(always, Text("Your missile spell splits in two"))]),
        row(3265, "Fortified", vec![case(|c| c.armor_scaling, Text("Your damage scales with armor"))]),
        row(
            3263,
            "Steadfaster Presence",
            vec![case(|c| c.armor_scaling || c.mr_scaling, Text("Your damage scales with resists"))],
        ),
        row(3264, "Mystic Guard", vec![case(|c| c.mr_scaling, Text("Your damage scales with magic resist"))]),
        row(
            1048,
            "Jeweled Gauntlet",
            vec![case(|c| c.crit_build(), Text("Your crit build makes spells crit"))],
        ),
        row(
            3123,
            "Jeweled Bracelet",
            vec![case(|c| c.crit_build(), Text("Your crit build crits a spell too"))],
        ),
        row(
            2087,
            "Archmage",
            vec![
                case(|c| c.archmage.is_some_and(|t| t <= 150.0), Text("Your casts loop into each other")),
                case(always, Text("Each cast refunds another spell")),
            ],
        ),
        // Purist - Caster appears once, as the caster-only list.
        row(2018, "Purist - Caster", vec![case(|c| c.caster, Text("Haste and cooldowns for a caster"))]),
        row(3078, "The Boom and the Bass", vec![case(always, Text("Casts make your next auto hit hard"))]),
        row(3129, "Sap Magic", vec![case(always, Text("Healing autos; casts speed them up"))]),
        row(3048, "Bouncing Bees", vec![case(always, Text("Casts make your next auto bounce"))]),
        row(3049, "Armored Impact", vec![case(always, Text("Casts make your next auto splash"))]),
        row(2107, "Hellbent", vec![case(always, Text("Stack up to revive empowered"))]),
        row(1332, "Ominous Pact", vec![case(always, Text("AP and speed from missing health"))]),
        row(3063, "Gift of the Drowned", vec![case(always, Text("Bonus health becomes lethality"))]),
        row(
            2083,
            "Tooth Fairy",
            vec![
                case(|c| c.has_role("assassin"), Text("Your bursts drop permanent pen")),
                case(always, Text("Burst foes for permanent pen")),
            ],
        ),
        row(1305, "Leg Day", vec![case(|c| c.melee(), Text("Speed and slow resist to stick"))]),
        row(1098, "With Haste", vec![case(|c| c.caster, Text("Your haste also gives speed"))]),
        row(2132, "Warlock Juicebox", vec![case(|c| c.caster, Text("Your spell damage heals you"))]),
        row(1138, "Goredrink", vec![case(|c| c.caster, Text("Your spell damage heals you"))]),
        row(1401, "Growth Spurt", vec![case(|c| c.has_role("tank"), Text("A summoner knock-up for engage"))]),
        row(2054, "Tripleshot", vec![case(always, Text("Your targeted spell hits 3 foes"))]),
        row(2062, "Echo Cast", vec![case(always, Text("A clone recasts one of your spells"))]),
        row(2055, "Multishot", vec![case(always, Text("Quest: more missiles on your spell"))]),
    ]
}

/// The per-augment weak rules (`WEAK_BY_AUG`), in order.
pub fn weak_rows() -> Vec<Row> {
    use Say::{Text, With};
    vec![
        row(12317, "Pandora's Box", vec![case(always, Text("Rerolls all your picks at random"))]),
        row(
            1056,
            "Mind to Matter",
            vec![case(
                |c| !c.kit.mana,
                With(|c| {
                    let p = &c.kit.partype;
                    Some(if !p.is_empty() && p.chars().count() < 14 {
                        format!("No mana: {p} instead")
                    } else {
                        "You have no mana to convert".to_string()
                    })
                }),
            )],
        ),
        row(3051, "Blue Barrier", vec![case(|c| !c.kit.mana, Text("You have no mana to spend"))]),
        row(
            1311,
            "Overflow",
            vec![
                case(|c| !c.kit.mana, Text("You have no mana to spend")),
                case(|c| c.kit.pets, Text("Your damage comes from summons")),
            ],
        ),
        row(3036, "Double Time", vec![case(|c| c.frontline, Text("Wants spell combos; you brawl"))]),
        row(
            1015,
            "Circle of Death",
            vec![case(|c| !c.kit.heals && !has_ally_hs(c), Text("Few heals in your kit to convert"))],
        ),
        row(
            3025,
            "Sound Barrier",
            vec![case(
                |c| has_ally_hs(c) && !c.kit.ally_hs.intersects(c.kit.shields),
                Text("Needs ally shields; yours are heals"),
            )],
        ),
        row(
            1011,
            "Can't Touch This",
            vec![
                case(|c| c.ult_cd >= 100.0, Text("Your slow ult rarely triggers it")),
                case(|c| c.long_ult, Text("You ult from afar; nothing to dodge")),
            ],
        ),
        row(
            1112,
            "Ultimate Unstoppable",
            vec![
                case(|c| c.long_ult, Text("You ult from afar; no CC to dodge")),
                case(|c| c.ult_cd >= 100.0, Text("Your slow ult rarely triggers it")),
            ],
        ),
        row(1344, "Final Form", vec![case(|c| c.long_ult, Text("You ult from afar; little to survive"))]),
        row(
            1413,
            "Stuck In Here With Me",
            vec![case(|c| c.ranged(), Text("Taunts around you; you fight at range"))],
        ),
        row(
            1211,
            "It's Killing Time",
            vec![
                case(|c| c.has_role("tank"), Text("Stores your damage; tanks deal little")),
                case(|c| !c.kit.r_damage, Text("Your ult deals no damage to mark")),
            ],
        ),
        row(
            1194,
            "Fey Magic",
            vec![case(|c| !c.kit.r_damage, Text("Your ult deals no damage to trigger it"))],
        ),
        row(3159, "RISE", vec![case(always, Text("Only recasts if your ult kills"))]),
        row(
            3055,
            "Ultimate Recursion",
            vec![
                case(|c| c.ult_cd <= 60.0, Text("Your ult is already up often")),
                case(|c| c.has_role("marksman"), Text("Haste for spells; your damage is autos")),
            ],
        ),
        row(3118, "Arcane Axiom", vec![case(|c| c.ult_cd <= 60.0, Text("Your ult is already up often"))]),
        row(
            1349,
            "Ultimate Awakening",
            vec![
                case(|c| c.ult_cd >= 100.0, Text("Your slow ult rarely triggers it")),
                case(|c| c.has_role("marksman"), Text("Haste for spells; your damage is autos")),
            ],
        ),
        row(
            1088,
            "Ultimate Revolution",
            vec![case(|c| c.kit.r_has(BUFF), Text("A second buff ult adds little"))],
        ),
        row(
            1388,
            "Infinite Recursion",
            vec![case(|c| c.has_role("marksman"), Text("Haste for spells; your damage is autos"))],
        ),
        row(
            1373,
            "Shrink Engine",
            vec![case(|c| c.has_role("marksman"), Text("Haste for spells; your damage is autos"))],
        ),
        row(
            1068,
            "Recursion",
            vec![case(|c| c.has_role("marksman"), Text("Haste for spells; your damage is autos"))],
        ),
        row(1030, "Eureka", vec![case(is_ad, Text("Haste from AP; you build little AP"))]),
        row(
            2141,
            "Ultra Hydra",
            vec![case(|c| !c.has_any_core(HYDRAS), Text("No Hydra item in your core build"))],
        ),
        row(
            1029,
            "Ethereal Weapon",
            vec![case(|c| !c.onhit_build() && c.onhit == 0, Text("No on-hit items in your core build"))],
        ),
        row(2010, "Double Tap", vec![case(|c| !c.onhit_build(), Text("No on-hit items in your core build"))]),
        row(
            1027,
            "Earthwake",
            vec![
                case(
                    |c| c.moves == 0,
                    With(|c| {
                        fit(&[
                            format!("Needs dashes; {} has none", c.name),
                            "Needs dashes; you have none".into(),
                        ])
                    }),
                ),
                case(|c| c.moves == 1, Text("Only your one dash triggers it")),
                case(|c| c.has_role("tank"), Text("Trails scale with AD or AP; you tank")),
            ],
        ),
        row(
            3132,
            "Heavy Is The Crown",
            vec![case(|c| c.melee() && c.frontline, Text("Slows you; you need to reach foes"))],
        ),
        row(
            2102,
            "Pressure Cooker",
            vec![
                case(|c| c.ranged(), Text("Burns close; you fight at range")),
                case(
                    |c| (c.melee() && !c.frontline) || (c.has_role("assassin") && !c.has_role("tank")),
                    Text("Scales with health; you build damage"),
                ),
            ],
        ),
        row(
            3063,
            "Gift of the Drowned",
            vec![case(|c| c.frontline, Text("Turns your health into lethality"))],
        ),
        row(
            1325,
            "Glass Cannon",
            vec![
                case(|c| c.kit.heals || c.kit.self_shield, Text("Caps your health; heals can't pass")),
                case(|c| c.melee(), Text("You fight up close; less health hurts")),
            ],
        ),
        row(3058, "Tickle Monster", vec![case(is_ad, Text("Trades your AD for attack speed"))]),
        row(
            3018,
            "Big Shot",
            vec![
                case(|c| c.kit.crit_no_bonus, Text("Your crits deal no bonus damage")),
                case(|c| !c.kit.steroid.is_empty() && c.attacker, Text("Eats your attack speed steroid")),
                case(is_ap, Text("Crit damage does little for AP")),
            ],
        ),
        row(
            2018,
            "Purist - Caster",
            vec![case(|c| c.attacker || (is_ad(c) && c.melee()), Text("Trades your attack speed away"))],
        ),
        row(1205, "ADAPt", vec![case(is_ad, Text("Turns your AD into AP; you're AD"))]),
        row(1206, "escAPADe", vec![case(is_ap, Text("Turns your AP into AD; you're AP"))]),
        row(
            2123,
            "Overloaded",
            vec![case(|c| c.has_role("marksman"), Text("Resets a spell; you rely on autos"))],
        ),
        row(
            2091,
            "Endless Decimation",
            vec![case(|c| c.ranged(), Text("Its axe hits close; you fight at range"))],
        ),
        row(2135, "Pin Cushion", vec![case(|c| c.melee(), Text("Weak nails, worse on a melee kit"))]),
        row(
            1152,
            "Steel Your Heart",
            vec![case(|c| !c.has_core(HEARTSTEEL.0), Text("No Heartsteel in your core build"))],
        ),
        row(
            1996,
            "Upgrade Sheen",
            vec![case(|c| c.first_core_in(SHEEN).is_none(), Text("No Sheen item in your core build"))],
        ),
        row(1156, "Wooglet's Witchcap", vec![case(is_ad, Text("An AP item quest; you're AD"))]),
        row(
            1113,
            "Skilled Sniper",
            vec![case(|c| c.has_role("marksman"), Text("Snipe refunds; your power is autos"))],
        ),
        row(3075, "Recoil", vec![case(|c| c.melee(), Text("Knocks you back; you fight close"))]),
        row(
            1019,
            "Dashing",
            vec![
                case(
                    |c| c.moves == 0,
                    With(|c| {
                        fit(&[
                            format!("Needs dashes; {} has none", c.name),
                            "Needs dashes; you have none".into(),
                        ])
                    }),
                ),
                case(|c| c.moves == 1, Text("Only speeds up your one dash")),
            ],
        ),
        row(1315, "Swift and Safe", vec![case(|c| c.moves == 1, Text("Only your one dash triggers it"))]),
        row(
            1073,
            "Shadow Runner",
            vec![case(|c| c.moves == 1 && !c.kit.stealth, Text("Only your one dash triggers it"))],
        ),
        row(1063, "Outlaw's Grit", vec![case(|c| c.moves == 1, Text("Only your one dash triggers it"))]),
        row(
            1044,
            "Ice Cold",
            vec![
                case(|c| c.kit.slows == 0, Text("You have no slows to boost")),
                case(|c| c.kit.slows == 1, Text("You have just one slow to boost")),
            ],
        ),
        row(
            1118,
            "Critical Healing",
            vec![case(|c| !c.crit_build(), Text("Heal crits need crit; you build none"))],
        ),
        row(
            1048,
            "Jeweled Gauntlet",
            vec![
                case(|c| c.has_role("tank"), Text("Spell crits; tanks build no crit")),
                case(|c| is_ad(c) && !c.crit_build(), Text("Spell crits; you build no crit")),
            ],
        ),
        row(1054, "Master of Duality", vec![case(|c| c.caster, Text("Wants autos too; you cast spells"))]),
        row(
            2087,
            "Archmage",
            vec![
                case(|c| c.archmage.is_some_and(|t| t >= 300.0), Text("Your spells are too slow to loop")),
                case(|c| c.has_role("marksman"), Text("Spell refunds; your damage is autos")),
                case(is_ad, Text("Suits AP casters; you're AD")),
            ],
        ),
        row(
            1058,
            "Mystic Punch",
            vec![
                case(|c| c.caster && c.ranged(), Text("Wants autos; you cast spells")),
                case(|c| c.has_role("marksman"), Text("Cuts cooldowns; your damage is autos")),
            ],
        ),
        row(1087, "Typhoon", vec![case(|c| c.caster, Text("Wants autos; you cast spells"))]),
    ]
}

/// A warning for each row whose id now names something else, or is gone. Items are checked
/// against `items` (the style list's item names), where an id that isn't listed is fine: no core
/// build uses it.
pub fn check(pack: &DataPack, items: &BTreeMap<i64, String>) -> Vec<String> {
    let mut out = Vec::new();
    let (strong, weak) = (strong_rows(), weak_rows());
    let augments = WHAT
        .iter()
        .map(|(id, name, _)| ("descriptions", *id, *name))
        .chain(SLOT_AUGMENTS.iter().map(|(id, name, _, _)| ("spell slots", *id, *name)))
        .chain(UPGRADES.iter().map(|(id, name, _, _)| ("item upgrades", *id, *name)))
        .chain(strong.iter().map(|r| ("strong rules", r.id, r.name)))
        .chain(weak.iter().map(|r| ("weak rules", r.id, r.name)));
    for (table, id, name) in augments {
        match pack.augment(id) {
            None => {
                out.push(format!("card reasons, {table}: augment {id} ({name}) isn't in Mayhem any more"))
            }
            Some(a) if a.name != name => {
                out.push(format!("card reasons, {table}: augment {id} is now called {}, not {name}", a.name))
            }
            Some(_) => {}
        }
    }
    let item_rows = SHEEN
        .iter()
        .chain(CRIT_ITEMS)
        .chain(ONHIT_ITEMS)
        .chain(HYDRAS)
        .chain([&HEARTSTEEL, &RABADONS])
        .copied()
        .chain(UPGRADES.iter().map(|(_, _, id, name)| (*id, *name)));
    for (id, name) in item_rows {
        if let Some(now) = items.get(&id).filter(|now| now.as_str() != name) {
            out.push(format!("card reasons: item {id} is now called {now}, not {name}"));
        }
    }
    let champions =
        LONG_ULT.iter().copied().chain(STACKED_COOLDOWNS.iter().map(|(id, name, _)| (*id, *name)));
    for (id, name) in champions {
        match pack.champions.iter().find(|c| c.id == id) {
            None => out.push(format!("card reasons: champion {id} ({name}) isn't in the champion list")),
            Some(c) if c.name != name => {
                out.push(format!("card reasons: champion {id} is now called {}, not {name}", c.name))
            }
            Some(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_names_a_renamed_item_or_champion() {
        let pack = DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 1, "augments": [], "tiers": {},
                "champions": [{"id": 22, "name": "Ashe", "alias": "Ashe"},
                              {"id": 222, "name": "Jinx Prime", "alias": "Jinx"}]}"#,
        )
        .unwrap();
        let items = BTreeMap::from([(3084, "Heartsteel".to_string()), (3057, "Sheen Mk II".to_string())]);
        let warnings = check(&pack, &items);
        let has = |want: &str| warnings.iter().any(|w| w.contains(want));
        assert!(has("item 3057 is now called Sheen Mk II, not Sheen"), "{warnings:?}");
        assert!(has("champion 222 is now called Jinx Prime, not Jinx"), "{warnings:?}");
        assert!(has("champion 81 (Ezreal) isn't in the champion list"), "{warnings:?}");
        assert!(has("champion 45 (Veigar) isn't in the champion list"), "{warnings:?}");
        assert!(!warnings.iter().any(|w| w.contains("3084") || w.contains("champion 22 ")), "{warnings:?}");
    }

    #[test]
    fn a_stacked_cooldown_is_one_champions_one_spell() {
        assert!(stacked_cooldown(45, Slot::W));
        assert!(!stacked_cooldown(45, Slot::Q) && !stacked_cooldown(22, Slot::Q));
    }

    use crate::card_reasons::rules::check_line;
    use augur_core::styles::StylePack;

    #[test]
    fn the_tables_have_their_expected_rows() {
        let (strong, weak) = (strong_rows(), weak_rows());
        let cases = |rows: &[Row]| rows.iter().map(|r| r.cases.len()).sum::<usize>();
        assert_eq!((strong.len(), cases(&strong)), (107, 118), "STRONG_BY_AUG less its dead entries");
        assert_eq!((weak.len(), cases(&weak)), (54, 72), "WEAK_BY_AUG less its dead entries");
        assert_eq!((WHAT.len(), SLOT_AUGMENTS.len(), UPGRADES.len()), (229, 7, 8));
        let ids = [
            ("strong", strong.iter().map(|r| r.id).collect::<Vec<_>>()),
            ("weak", weak.iter().map(|r| r.id).collect()),
            ("what", WHAT.iter().map(|r| r.0).collect()),
        ];
        for (table, ids) in ids {
            let unique: std::collections::BTreeSet<i64> = ids.iter().copied().collect();
            assert_eq!(unique.len(), ids.len(), "{table}: an augment is listed twice");
        }
    }

    #[test]
    fn every_row_names_a_live_augment_item_and_champion() {
        let pack = DataPack::from_json(include_str!("../../../../data/starter.json")).unwrap();
        let (styles, _) = StylePack::from_json(include_str!("../../../../data/styles.json")).unwrap();
        assert_eq!(check(&pack, &styles.items), Vec::<String>::new());
    }

    #[test]
    fn every_fixed_line_passes_the_line_rules() {
        for (_, name, text) in WHAT {
            check_line(text).unwrap_or_else(|e| panic!("WHAT {name}: {e}"));
        }
        let rows: Vec<Row> = strong_rows().into_iter().chain(weak_rows()).collect();
        for row in &rows {
            for case in &row.cases {
                if let Say::Text(text) = case.say {
                    check_line(text).unwrap_or_else(|e| panic!("{}: {e}", row.name));
                }
            }
        }
    }
}
