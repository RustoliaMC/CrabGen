//! Ordered candidates observed with the stock mob equipment provider.
//! The maximum cost in uninhabited chunks is 37.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Helmet,
    Chestplate,
    Leggings,
    Boots,
    Sword,
    Spear,
    Tool,
    Crossbow,
    Trident,
    Rod,
}

#[derive(Clone, Copy)]
pub(super) struct Candidate {
    pub index: usize,
    pub level: u8,
    pub weight: i32,
    pub compatibility: u8,
}

pub(super) struct Rule {
    pub name: &'static str,
    weight: i32,
    first: i32,
    step: i32,
    levels: u8,
    last: i32,
    group: u8,
}

impl Rule {
    const fn through(mut self, last: i32) -> Self {
        self.last = last;
        self
    }
}

const fn rule(
    name: &'static str,
    weight: i32,
    first: i32,
    step: i32,
    levels: u8,
    group: u8,
) -> Rule {
    Rule {
        name,
        weight,
        first,
        step,
        levels,
        last: 37,
        group,
    }
}

// Group bits are per-item incompatibilities. Riptide excludes loyalty
// and channeling, which may otherwise coexist. The final levels of two
// armor enchantments expire within the range of attainable costs.
const PROTECTION: Rule = rule("protection", 10, 1, 11, 4, 1);
const FIRE: Rule = rule("fire_protection", 5, 10, 8, 4, 1);
const BLAST: Rule = rule("blast_protection", 2, 5, 8, 4, 1);
const PROJECTILE: Rule = rule("projectile_protection", 5, 3, 6, 4, 1).through(27);
const UNBREAKING: Rule = rule("unbreaking", 5, 5, 8, 3, 0);
const SHARP: Rule = rule("sharpness", 10, 1, 11, 5, 1);
const SMITE: Rule = rule("smite", 5, 5, 8, 5, 1);
const BANE: Rule = rule("bane_of_arthropods", 5, 5, 8, 5, 1);
const KNOCKBACK: Rule = rule("knockback", 5, 5, 20, 2, 0);
const FLAME: Rule = rule("fire_aspect", 2, 10, 20, 2, 0);
const LOOT: Rule = rule("looting", 2, 15, 9, 3, 0);

impl Kind {
    pub(super) const ARMOR: [Self; 4] =
        [Self::Helmet, Self::Chestplate, Self::Leggings, Self::Boots];

    pub(super) fn tool(id: &str) -> Option<(Self, i32)> {
        Some(match id {
            "minecraft:golden_sword" => (Self::Sword, 22),
            "minecraft:iron_sword" => (Self::Sword, 14),
            "minecraft:iron_spear" => (Self::Spear, 14),
            "minecraft:iron_axe" | "minecraft:iron_shovel" => (Self::Tool, 14),
            "minecraft:crossbow" => (Self::Crossbow, 1),
            "minecraft:trident" => (Self::Trident, 1),
            "minecraft:fishing_rod" => (Self::Rod, 1),
            _ => return None,
        })
    }

    const HELMET: &'static [Rule] = &[
        PROTECTION,
        FIRE,
        BLAST,
        PROJECTILE,
        rule("respiration", 2, 10, 10, 3, 0),
        rule("aqua_affinity", 2, 1, 1, 1, 0),
        UNBREAKING,
    ];
    const CHESTPLATE: &'static [Rule] = &[
        PROTECTION,
        FIRE,
        BLAST,
        PROJECTILE,
        rule("thorns", 1, 10, 20, 3, 0),
        UNBREAKING,
    ];
    const LEGGINGS: &'static [Rule] = &[PROTECTION, FIRE, BLAST, PROJECTILE, UNBREAKING];
    const BOOTS: &'static [Rule] = &[
        PROTECTION,
        FIRE,
        rule("feather_falling", 5, 5, 6, 4, 0).through(29),
        BLAST,
        PROJECTILE,
        rule("depth_strider", 2, 10, 10, 3, 0),
        UNBREAKING,
    ];
    const SWORD: &'static [Rule] = &[
        SHARP,
        SMITE,
        BANE,
        KNOCKBACK,
        FLAME,
        LOOT,
        rule("sweeping_edge", 2, 5, 9, 3, 0),
        UNBREAKING,
    ];
    const SPEAR: &'static [Rule] = &[
        SHARP,
        SMITE,
        BANE,
        KNOCKBACK,
        FLAME,
        LOOT,
        UNBREAKING,
        rule("lunge", 5, 5, 8, 3, 0),
    ];
    const TOOL: &'static [Rule] = &[
        rule("efficiency", 10, 1, 10, 5, 0),
        rule("silk_touch", 1, 15, 1, 1, 1),
        UNBREAKING,
        rule("fortune", 2, 15, 9, 3, 1),
    ];
    const CROSSBOW: &'static [Rule] = &[
        UNBREAKING,
        rule("multishot", 2, 20, 1, 1, 1),
        rule("quick_charge", 5, 12, 20, 3, 0),
        rule("piercing", 10, 1, 10, 4, 1),
    ];
    const TRIDENT: &'static [Rule] = &[
        UNBREAKING,
        rule("loyalty", 5, 12, 7, 3, 1),
        rule("impaling", 2, 1, 8, 5, 0),
        rule("riptide", 2, 17, 7, 3, 3),
        rule("channeling", 1, 25, 1, 1, 2),
    ];
    const ROD: &'static [Rule] = &[
        UNBREAKING,
        rule("luck_of_the_sea", 2, 15, 9, 3, 0),
        rule("lure", 2, 15, 9, 3, 0),
    ];

    pub(super) const fn rules(self) -> &'static [Rule] {
        match self {
            Self::Helmet => Self::HELMET,
            Self::Chestplate => Self::CHESTPLATE,
            Self::Leggings => Self::LEGGINGS,
            Self::Boots => Self::BOOTS,
            Self::Sword => Self::SWORD,
            Self::Spear => Self::SPEAR,
            Self::Tool => Self::TOOL,
            Self::Crossbow => Self::CROSSBOW,
            Self::Trident => Self::TRIDENT,
            Self::Rod => Self::ROD,
        }
    }

    pub(super) fn choices(self, cost: i32) -> Vec<Candidate> {
        self.rules()
            .iter()
            .enumerate()
            .filter(|(_, rule)| (rule.first..=rule.last).contains(&cost))
            .filter_map(|(index, rule)| {
                Some(Candidate {
                    index,
                    level: u8::try_from(1 + (cost - rule.first) / rule.step)
                        .ok()?
                        .min(rule.levels),
                    weight: rule.weight,
                    compatibility: rule.group,
                })
            })
            .collect()
    }
}
