//! Local final-state bindings for jigsaw pool elements.

use super::{
    BTreeMap, BlockRegistry, Error, Info, OreWorld, Pos, Prepared, Processor, Settings, StateId,
    Tag,
};
use crate::feature_values;

/// Pre-bound replacements for one template's jigsaw connectors.
#[derive(Debug)]
pub struct JigsawReplacement {
    replacements: BTreeMap<(Pos, StateId), Option<StateId>>,
}

impl JigsawReplacement {
    /// Compile connector final states, inheriting unspecified block properties
    /// from the registry default. Reuse only with this template.
    ///
    /// # Errors
    /// Rejects invalid stock state expressions or missing connector metadata.
    pub fn bind(template: &mut Prepared, registry: &BlockRegistry) -> Result<Self, Error> {
        let mut replacements = BTreeMap::new();
        let jigsaw = registry
            .default_state("jigsaw")
            .ok_or(Error::Field("jigsaw"))?;
        for block in template.template.blocks() {
            for palette in template.template.palettes() {
                let state = palette[block.palette_index];
                if template.state_info(state)?.default != jigsaw {
                    continue;
                }
                let nbt = block.nbt.as_ref().ok_or(Error::Field("jigsaw NBT"))?;
                let text = nbt
                    .get("final_state")
                    .and_then(Tag::as_str)
                    .unwrap_or("minecraft:air");
                replacements.insert((block.position, state), parse(registry, text)?);
            }
        }
        for &id in replacements.values().flatten() {
            template.bind(registry, id)?;
        }
        Ok(Self { replacements })
    }
}

impl<W: OreWorld> Processor<W> for &JigsawReplacement {
    fn process(
        &mut self,
        _: &W,
        _: &Settings,
        original: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        if original.nbt.is_some()
            && let Some(state) = self.replacements.get(&(original.at, current.state))
        {
            let Some(id) = state else { return Ok(false) };
            current.state = *id;
            current.nbt = None;
        }
        Ok(true)
    }
}

fn parse(registry: &BlockRegistry, raw: &str) -> Result<Option<StateId>, Error> {
    let (name, props) = match raw.split_once('[') {
        None => (raw, ""),
        Some((name, tail)) => (
            name,
            tail.strip_suffix(']').ok_or(Error::Field("final_state"))?,
        ),
    };
    let mut id = registry
        .default_state(name)
        .ok_or(Error::Field("final_state block"))?;
    if !props.is_empty() {
        let mut seen = std::collections::BTreeSet::new();
        for pair in props.split(',') {
            let (key, value) = pair
                .split_once('=')
                .ok_or(Error::Field("final_state property"))?;
            if !seen.insert(key) {
                return Err(Error::Field("duplicate final_state property"));
            }
            id = feature_values::replace(registry, id, key, value)?;
        }
    }
    Ok((Some(id) != registry.default_state("structure_void")).then_some(id))
}
