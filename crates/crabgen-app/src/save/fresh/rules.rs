//! Type and range checks for the unmodified 26.4 game rule registry.
use super::Error;
use crabgen_nbt::{Compound, Tag};
use std::{collections::BTreeMap, fmt};

/// Relative path holding the single save-wide rule set.
pub const GAME_RULES: &str = "data/minecraft/game_rules.dat";

/// The stock rule registry accepts only booleans and signed integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleValue {
    /// A flag, stored as a byte.
    Bool(bool),
    /// A bounded count, stored as an int.
    Int(i32),
}

impl fmt::Display for RuleValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool(value) => value.fmt(f),
            Self::Int(value) => value.fmt(f),
        }
    }
}

#[derive(Clone, Copy)]
enum Definition {
    Flag(bool),
    Number(i32, i32, i32),
}

impl Definition {
    const fn initial(self) -> RuleValue {
        match self {
            Self::Flag(value) => RuleValue::Bool(value),
            Self::Number(value, _, _) => RuleValue::Int(value),
        }
    }

    fn check(self, name: &'static str, value: RuleValue) -> Result<(), Error> {
        match (self, value) {
            (Self::Flag(_), RuleValue::Bool(_)) => Ok(()),
            (Self::Number(_, min, max), RuleValue::Int(n)) if (min..=max).contains(&n) => Ok(()),
            _ => Err(self.invalid(name)),
        }
    }

    const fn invalid(self, name: &'static str) -> Error {
        match self {
            Self::Flag(_) => Error::Flag(name),
            Self::Number(_, min, max) => Error::Number { name, min, max },
        }
    }
}

use Definition::{Flag, Number};

// The names are ordered for binary search and stable presentation. Number
// fields are the initial value, minimum and maximum, all inclusive.
const DEFINITIONS: &[(&str, Definition)] = &[
    ("advance_time", Flag(true)),
    ("advance_weather", Flag(true)),
    ("allow_entering_nether_using_portals", Flag(true)),
    ("block_drops", Flag(true)),
    ("block_explosion_drop_decay", Flag(true)),
    ("command_block_output", Flag(true)),
    ("command_blocks_work", Flag(true)),
    ("drowning_damage", Flag(true)),
    ("elytra_movement_check", Flag(true)),
    ("ender_pearls_vanish_on_death", Flag(true)),
    ("entity_drops", Flag(true)),
    ("fall_damage", Flag(true)),
    ("fire_damage", Flag(true)),
    (
        "fire_spread_radius_around_player",
        Number(128, -1, i32::MAX),
    ),
    ("forgive_dead_players", Flag(true)),
    ("freeze_damage", Flag(true)),
    ("global_sound_events", Flag(true)),
    ("immediate_respawn", Flag(false)),
    ("keep_inventory", Flag(false)),
    ("lava_source_conversion", Flag(false)),
    ("limited_crafting", Flag(false)),
    ("locator_bar", Flag(true)),
    ("log_admin_commands", Flag(true)),
    ("max_block_modifications", Number(32_768, 1, i32::MAX)),
    ("max_command_forks", Number(65_536, 0, i32::MAX)),
    ("max_command_sequence_length", Number(65_536, 0, i32::MAX)),
    ("max_entity_cramming", Number(24, 0, i32::MAX)),
    ("max_snow_accumulation_height", Number(1, 0, 8)),
    ("mob_drops", Flag(true)),
    ("mob_explosion_drop_decay", Flag(true)),
    ("mob_griefing", Flag(true)),
    ("natural_health_regeneration", Flag(true)),
    ("player_movement_check", Flag(true)),
    (
        "players_nether_portal_creative_delay",
        Number(0, 0, i32::MAX),
    ),
    (
        "players_nether_portal_default_delay",
        Number(80, 0, i32::MAX),
    ),
    ("players_sleeping_percentage", Number(100, 0, i32::MAX)),
    ("projectiles_can_break_blocks", Flag(true)),
    ("pvp", Flag(true)),
    ("raids", Flag(true)),
    ("random_tick_speed", Number(3, 0, i32::MAX)),
    ("reduced_debug_info", Flag(false)),
    ("respawn_radius", Number(10, 0, i32::MAX)),
    ("send_command_feedback", Flag(true)),
    ("show_advancement_messages", Flag(true)),
    ("show_death_messages", Flag(true)),
    ("spawn_mobs", Flag(true)),
    ("spawn_monsters", Flag(true)),
    ("spawn_patrols", Flag(true)),
    ("spawn_phantoms", Flag(true)),
    ("spawn_wandering_traders", Flag(true)),
    ("spawn_wardens", Flag(true)),
    ("spawner_blocks_work", Flag(true)),
    ("spectators_generate_chunks", Flag(true)),
    ("spread_vines", Flag(true)),
    ("tnt_explodes", Flag(true)),
    ("tnt_explosion_drop_decay", Flag(false)),
    ("universal_anger", Flag(false)),
    ("water_source_conversion", Flag(true)),
];

fn lookup(name: &str) -> Option<(&'static str, Definition)> {
    let key = name.strip_prefix("minecraft:").unwrap_or(name);
    let index = DEFINITIONS.binary_search_by(|(id, _)| id.cmp(&key)).ok()?;
    Some(DEFINITIONS[index])
}

/// Ordered non-default values. Methods accept a bare rule name or a
/// `minecraft:` identifier. Unknown and experimental rules are rejected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameRules(BTreeMap<&'static str, RuleValue>);

impl GameRules {
    /// Resolve a rule including its stock default.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<RuleValue> {
        lookup(name).map(|(key, definition)| self.value(key, definition))
    }

    fn value(&self, key: &str, definition: Definition) -> RuleValue {
        self.0
            .get(key)
            .copied()
            .unwrap_or_else(|| definition.initial())
    }

    /// Parse and replace a setting. Booleans must be `true` or `false`.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown rule or invalid value without changing any rule.
    pub fn set(&mut self, name: &str, value: &str) -> Result<(), Error> {
        let (key, definition) = lookup(name).ok_or(Error::UnknownRule)?;
        let parsed = match definition {
            Flag(_) => value.parse().ok().map(RuleValue::Bool),
            Number(..) => value.parse().ok().map(RuleValue::Int),
        };
        self.set_value(key, parsed.ok_or_else(|| definition.invalid(key))?)
    }

    /// Replace a setting with a typed value. Assigning the stock default
    /// removes an override.
    ///
    /// # Errors
    ///
    /// Rejects unknown rules, type mismatches and out-of-range values.
    pub fn set_value(&mut self, name: &str, value: RuleValue) -> Result<(), Error> {
        let (key, definition) = lookup(name).ok_or(Error::UnknownRule)?;
        definition.check(key, value)?;
        if definition.initial() == value {
            self.0.remove(key);
        } else {
            self.0.insert(key, value);
        }
        Ok(())
    }

    /// Effective rules in ascending name order, without the namespace.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&'static str, RuleValue)> + '_ {
        DEFINITIONS
            .iter()
            .map(|&(key, definition)| (key, self.value(key, definition)))
    }

    /// Only settings that differ from the vanilla defaults.
    pub fn overrides(&self) -> impl ExactSizeIterator<Item = (&'static str, RuleValue)> + '_ {
        self.0.iter().map(|(&key, &value)| (key, value))
    }

    /// Whether all settings currently have their stock values.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn data(&self) -> Compound {
        self.iter()
            .map(|(name, value)| {
                let tag = match value {
                    RuleValue::Bool(b) => Tag::Byte(i8::from(b)),
                    RuleValue::Int(i) => Tag::Int(i),
                };
                (format!("minecraft:{name}"), tag)
            })
            .collect()
    }
}
