//! Exact-width NBT decoding for the standard 26.4 profile.

use super::{Dimension, Error, Metadata, Spawn};
use crate::{
    profile::JAVA_26_4,
    save::{
        GENERATION, LEVEL,
        fresh::{BORDERS, Difficulty, GameMode, GameRules, Options, RuleValue, WorldBorder},
    },
};
use crabgen_nbt::{Compound, Document, Tag};

#[derive(Clone, Copy)]
pub(super) struct Fields<'a> {
    file: &'static str,
    pub(super) fields: &'a Compound,
}

impl<'a> Fields<'a> {
    pub(super) fn data(file: &'static str, doc: &'a Document) -> Result<Self, Error> {
        let root = Self {
            file,
            fields: &doc.root,
        };
        if root.int("DataVersion")? != JAVA_26_4.data_version() {
            return Err(root.invalid("DataVersion", "Expected the Java 26.4 data version"));
        }
        root.child("data")
    }

    pub(super) fn invalid(self, key: &str, reason: &str) -> Error {
        Error::Invalid {
            file: self.file,
            field: key.into(),
            reason: reason.into(),
        }
    }

    fn value_error(self, key: &str, source: crate::save::fresh::Error) -> Error {
        Error::Value {
            file: self.file,
            field: key.into(),
            source,
        }
    }

    pub(super) fn only(self, keys: &[&str]) -> Result<(), Error> {
        if let Some(field) = self
            .fields
            .keys()
            .find(|field| !keys.contains(&field.as_str()))
        {
            return Err(self.invalid(field, "Unsupported 26.4 setting"));
        }
        Ok(())
    }

    pub(super) fn child(self, key: &str) -> Result<Self, Error> {
        let fields = self
            .fields
            .get(key)
            .and_then(Tag::as_compound)
            .ok_or_else(|| self.invalid(key, "Expected a compound"))?;
        Ok(Self { fields, ..self })
    }

    pub(super) fn flag(self, key: &str) -> Result<bool, Error> {
        match self.fields.get(key) {
            Some(Tag::Byte(value @ (0 | 1))) => Ok(*value == 1),
            _ => Err(self.invalid(key, "Expected a byte of 0 or 1")),
        }
    }

    pub(super) fn long(self, key: &str) -> Result<i64, Error> {
        self.fields
            .get(key)
            .and_then(Tag::as_long)
            .ok_or_else(|| self.invalid(key, "Expected a long"))
    }

    fn int(self, key: &str) -> Result<i32, Error> {
        self.fields
            .get(key)
            .and_then(Tag::as_int)
            .ok_or_else(|| self.invalid(key, "Expected an integer"))
    }

    fn double(self, key: &str) -> Result<f64, Error> {
        match self.fields.get(key) {
            Some(Tag::Double(value)) if value.is_finite() => Ok(*value),
            _ => Err(self.invalid(key, "Expected a finite double")),
        }
    }

    fn text(self, key: &str) -> Result<&'a str, Error> {
        self.fields
            .get(key)
            .and_then(Tag::as_str)
            .ok_or_else(|| self.invalid(key, "Expected a string"))
    }

    fn spawn(self) -> Result<Spawn, Error> {
        let dimension = match self.text("dimension")? {
            "minecraft:overworld" => Dimension::Overworld,
            "minecraft:the_nether" => Dimension::Nether,
            "minecraft:the_end" => Dimension::End,
            _ => return Err(self.invalid("spawn.dimension", "Unknown spawn dimension")),
        };
        let position = match self.fields.get("pos") {
            Some(Tag::IntArray(values)) => values.as_slice().try_into().ok(),
            _ => None,
        }
        .ok_or_else(|| self.invalid("spawn.pos", "Expected a three-element integer array"))?;
        Ok(Spawn {
            dimension,
            position,
        })
    }
}

#[derive(Clone, Debug)]
pub(super) struct Level {
    pub(super) options: Options,
    pub(super) spawn: Spawn,
    pub(super) game_time: i64,
    pub(super) bonus_chest: bool,
    pub(super) locked: bool,
}

pub(super) fn level(metadata: &Metadata) -> Result<Level, Error> {
    let data = Fields {
        file: LEVEL,
        fields: &metadata.level.root,
    }
    .child("Data")?;
    for key in [
        "GameRules",
        "Difficulty",
        "DifficultyLocked",
        "hardcore",
        "DayTime",
        "SpawnX",
        "SpawnY",
        "SpawnZ",
        "BorderCenterX",
        "BorderCenterZ",
        "BorderSize",
    ] {
        if data.fields.contains_key(key) {
            return Err(data.invalid(key, "Conflicting legacy setting in level.dat"));
        }
    }
    if !data.flag("initialized")? {
        return Err(data.invalid(
            "initialized",
            "Finish world initialization in vanilla before expanding",
        ));
    }
    let game_time = data.long("Time")?;
    if game_time < 0 {
        return Err(data.invalid("Time", "Expected nonnegative game ticks"));
    }
    let mode = usize::try_from(data.int("GameType")?)
        .ok()
        .and_then(|index| GameMode::ALL.get(index).copied())
        .ok_or_else(|| data.invalid("GameType", "Expected a mode from 0 to 3"))?;
    let settings = data.child("difficulty_settings")?;
    settings.only(&["difficulty", "hardcore", "locked"])?;
    let difficulty = settings
        .text("difficulty")?
        .parse()
        .map_err(|e| settings.value_error("difficulty", e))?;
    let hardcore = settings.flag("hardcore")?;
    if hardcore && difficulty != Difficulty::Hard {
        return Err(settings.invalid("difficulty", "Hardcore requires hard difficulty"));
    }
    let generation = Fields::data(GENERATION, &metadata.generation)?;
    Ok(Level {
        spawn: data.child("spawn")?.spawn()?,
        game_time,
        bonus_chest: generation.flag("bonus_chest")?,
        locked: settings.flag("locked")?,
        options: Options {
            mode,
            difficulty,
            hardcore,
            cheats: data.flag("allowCommands")?,
            // A saved request belongs to the initial load only.
            bonus_chest: false,
            ..Options::default()
        },
    })
}

pub(super) fn rules(data: Fields<'_>) -> Result<GameRules, Error> {
    let mut rules = GameRules::default();
    for (key, tag) in data.fields {
        if !key.starts_with("minecraft:") {
            return Err(data.invalid(key, "Expected a vanilla minecraft: rule identifier"));
        }
        let value = match tag {
            Tag::Byte(value @ (0 | 1)) => RuleValue::Bool(*value == 1),
            Tag::Int(value) => RuleValue::Int(*value),
            _ => return Err(data.invalid(key, "Expected a boolean byte or integer game rule")),
        };
        rules
            .set_value(key, value)
            .map_err(|e| data.value_error(key, e))?;
    }
    Ok(rules)
}

pub(super) fn border_path(dimension: Dimension) -> &'static str {
    match dimension {
        Dimension::Overworld => BORDERS[0],
        Dimension::Nether => BORDERS[1],
        Dimension::End => BORDERS[2],
    }
}

pub(super) fn border(data: Fields<'_>) -> Result<WorldBorder, Error> {
    data.only(&[
        "center_x",
        "center_z",
        "size",
        "lerp_target",
        "lerp_time",
        "damage_per_block",
        "safe_zone",
        "warning_blocks",
        "warning_time",
    ])?;
    if data.long("lerp_time")? != 0 {
        return Err(data.invalid(
            "lerp_time",
            "Let the border finish moving in vanilla before expanding",
        ));
    }
    let center = [data.double("center_x")?, data.double("center_z")?];
    let size = data.double("size")?;
    // With no active transition, vanilla keeps the saved size.
    data.double("lerp_target")?;
    WorldBorder::new(center, size)
        .map_err(|e| data.value_error("center_x/center_z/size", e))?
        .with_damage(data.double("damage_per_block")?, data.double("safe_zone")?)
        .map_err(|e| data.value_error("damage_per_block/safe_zone", e))?
        .with_warning(data.int("warning_blocks")?, data.int("warning_time")?)
        .map_err(|e| data.value_error("warning_blocks/warning_time", e))
}
