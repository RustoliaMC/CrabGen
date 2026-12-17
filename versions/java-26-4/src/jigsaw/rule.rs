//! Bind stock jigsaw descriptors to the 26.4 biome and structure-set selection.

use super::{BiomeId, Biomes, Choices, DataPack, Error, number, placement, shared, text};
use std::collections::BTreeSet;

#[derive(Debug)]
pub(super) struct Rule {
    pub(super) layout: shared::Rule,
    pub(super) biomes: BTreeSet<BiomeId>,
}

impl Rule {
    pub(super) fn load(
        data: &DataPack,
        biomes: &Biomes,
        set: &str,
    ) -> Result<Choices<Self>, Error> {
        let descriptor = data.worldgen("structure_set", set)?;
        let entries = descriptor["structures"]
            .as_array()
            .ok_or(Error::Field("structures"))?;
        let mut rules = Vec::new();
        for entry in entries {
            let name = text(entry, "structure")?;
            let weight = number(entry, "weight")?;
            let layout = shared::Rule::load(data, name)?;
            let names = placement::biomes(data, layout.biomes())?;
            let allowed = names
                .into_iter()
                .map(|name| biomes.id(&name).ok_or(Error::Field("biomes")))
                .collect::<Result<_, _>>()?;
            rules.push((
                weight,
                Self {
                    layout,
                    biomes: allowed,
                },
            ));
        }
        Ok(Choices::new(rules)?)
    }
}
