//! CLI values for an initialized save. Validate combinations before reserving a directory.
use clap::Args;
use crabgen_app::{
    create::Spawn,
    save::fresh::{Difficulty, GameMode, GameRules, Options, WorldBorder},
};
use std::{collections::BTreeSet, error::Error};

#[derive(Debug, Args)]
pub(super) struct Settings {
    /// Default player mode (survival, creative, adventure or spectator).
    #[arg(long,default_value_t=GameMode::default())]
    game_mode: GameMode,
    /// Peaceful, easy (default), normal or hard. Hardcore defaults to hard.
    #[arg(long)]
    difficulty: Option<Difficulty>,
    /// Require survival, hard difficulty, no cheats and no bonus chest.
    #[arg(long, conflicts_with_all = ["cheats", "bonus_chest"])]
    hardcore: bool,
    /// Allow commands in single-player.
    #[arg(long)]
    cheats: bool,
    /// Place a seeded bonus chest in the Overworld spawn chunk.
    #[arg(long)]
    bonus_chest: bool,
    /// Set a vanilla 26.4 rule. Repeat for different rules.
    #[arg(long, value_name = "NAME=VALUE")]
    rule: Vec<String>,
    /// Fixed border diameter and center in each dimension's blocks.
    #[arg(long, value_names = ["SIZE", "X", "Z"], num_args = 3, allow_negative_numbers = true, action = clap::ArgAction::Set)]
    border: Option<Vec<f64>>,
    /// Damage per block and safe distance outside the border.
    #[arg(long, value_names = ["DAMAGE", "SAFE_BLOCKS"], num_args = 2, requires = "border", action = clap::ArgAction::Set)]
    border_damage: Option<Vec<f64>>,
    /// Border warning distance in blocks and time in ticks.
    #[arg(long, value_names = ["BLOCKS", "TICKS"], num_args = 2, requires = "border", action = clap::ArgAction::Set)]
    border_warning: Option<Vec<i32>>,
    /// Set an exact Overworld spawn inside the selection. No ground or safety adjustment.
    #[arg(long, value_names = ["X", "Y", "Z"], num_args = 3, allow_negative_numbers = true, conflicts_with = "spawn_at_center", action = clap::ArgAction::Set)]
    spawn: Option<Vec<i32>>,
}

impl Settings {
    pub(super) fn spawn(&self, at_center: bool) -> Result<Spawn, &'static str> {
        match self.spawn.as_deref() {
            Some(&[x, y, z]) => Ok(Spawn::Exact([x, y, z])),
            None if at_center => Ok(Spawn::Center),
            None => Ok(Spawn::Default),
            _ => Err("Expected three spawn coordinates"),
        }
    }

    fn border(&self) -> Result<Option<WorldBorder>, Box<dyn Error>> {
        let Some(&[size, x, z]) = self.border.as_deref() else {
            return Ok(None);
        };
        let mut border = WorldBorder::new([x, z], size)?;
        if let Some(&[damage, distance]) = self.border_damage.as_deref() {
            border = border.with_damage(damage, distance)?;
        }
        if let Some(&[blocks, ticks]) = self.border_warning.as_deref() {
            border = border.with_warning(blocks, ticks)?;
        }
        Ok(Some(border))
    }

    pub(super) fn options(&self) -> Result<Box<Options>, Box<dyn Error>> {
        let mut seen = BTreeSet::new();
        let mut rules = GameRules::default();
        for pair in &self.rule {
            let (name, value) = pair.split_once('=').ok_or("Use --rule NAME=VALUE")?;
            if !seen.insert(name.strip_prefix("minecraft:").unwrap_or(name)) {
                return Err(format!("Duplicate game rule {name}").into());
            }
            rules
                .set(name, value)
                .map_err(|error| format!("{name}: {error}"))?;
        }
        let options = Options {
            mode: self.game_mode,
            difficulty: self.difficulty.unwrap_or(if self.hardcore {
                Difficulty::Hard
            } else {
                Difficulty::default()
            }),
            hardcore: self.hardcore,
            cheats: self.cheats,
            bonus_chest: self.bonus_chest,
            rules,
            border: self.border()?,
        };
        options.validate()?;
        Ok(Box::new(options))
    }
}
