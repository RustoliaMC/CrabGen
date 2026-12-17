//! Capped loot substitutions shared by trail and ocean ruins.

use super::{
    Compound, Error, Info, LegacyRandom, RandomSource, Settings, StateId, Tag, coordinate_seed,
};
use crabgen_worldgen::random::PositionalRandom;

/// Each cap shuffles the complete processed list from a fresh positional
/// stream. Only accepted replacements count, including outside the clip.
pub(crate) fn capped(
    settings: &Settings,
    current: &mut [Info],
    world_seed: i64,
    mut remaining: usize,
    replacement: StateId,
    table: &str,
    eligible: impl Fn(StateId) -> Result<bool, Error>,
) -> Result<(), Error> {
    if remaining == 0 {
        return Ok(());
    }
    let [x, y, z] = settings.transform.origin;
    let mut random = LegacyRandom::new(world_seed).fork_positional().at(x, y, z);
    let mut order: Vec<_> = (0..current.len()).collect();
    for i in (1..order.len()).rev() {
        let bound = i32::try_from(i + 1).map_err(|_| Error::Field("archaeology list size"))?;
        let j =
            usize::try_from(random.next_int_bound(bound)?).map_err(|_| Error::Field("shuffle"))?;
        order.swap(i, j);
    }
    for index in order {
        let block = &mut current[index];
        if !eligible(block.state)? {
            continue;
        }
        let [x, y, z] = block.at;
        let seed = LegacyRandom::new(coordinate_seed(x, y, z)).next_long();
        block.state = replacement;
        block.nbt = Some(Compound::from([
            ("LootTable".into(), Tag::String(table.into())),
            ("LootTableSeed".into(), Tag::Long(seed)),
        ]));
        remaining -= 1;
        if remaining == 0 {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        template_blocks::PaletteSource,
        templates::{Bounds, Transform},
    };

    #[test]
    fn consecutive_caps_count_only_new_matches_across_the_whole_piece() {
        let settings = Settings {
            transform: Transform {
                origin: [-1, 2, 3],
                ..Transform::default()
            },
            clip: Some(Bounds {
                min: [0, 0, 0],
                max: [0, 3, 3],
            }),
            palette: PaletteSource::Origin,
            waterlogging: true,
            ignore_entities: false,
            known_shape: true,
        };
        let gravel = StateId::new(1);
        let suspicious = StateId::new(2);
        let mut blocks: Vec<_> = (-4..=4)
            .map(|x| Info {
                at: [x, 2, 3],
                state: gravel,
                nbt: None,
            })
            .collect();
        blocks[4].state = StateId::new(0);
        let mark = |blocks: &mut [Info], limit, table| {
            capped(&settings, blocks, -11, limit, suspicious, table, |s| {
                Ok(s == gravel)
            })
            .unwrap();
        };
        mark(&mut blocks, 0, "unused");
        assert!(blocks.iter().all(|block| block.nbt.is_none()));
        mark(&mut blocks, 6, "common");
        mark(&mut blocks, 3, "rare");
        let count = |table: &str| {
            blocks
                .iter()
                .filter(|b| b.nbt.as_ref().and_then(|tag| tag["LootTable"].as_str()) == Some(table))
                .count()
        };
        assert_eq!(count("common"), 6);
        assert_eq!(count("rare"), 2);
        assert!(blocks[4].nbt.is_none());
        for block in &blocks {
            if let Some(nbt) = &block.nbt {
                let [x, y, z] = block.at;
                let draw = LegacyRandom::new(coordinate_seed(x, y, z)).next_long();
                assert_eq!(nbt["LootTableSeed"], Tag::Long(draw));
            }
        }
    }
}
