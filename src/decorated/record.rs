//! Convert one final neighborhood into independently decodable records.

use super::{DecorationChunk, Error, Terrain, complete, flat, light, poi};
use crate::save::{creatures, proto};
use crate::{palette::State, save::terrain};
use crabgen_java_26_4::{decoration::HeightSource, deposits::Fluid};
use crabgen_java_26_4::{neighborhood::TemplateMob, population_rules::Resident};
use crabgen_nbt::{Compound, Document, Limits, Tag};

/// Uncompressed named NBT in each of the three Anvil stores.
#[derive(Debug, PartialEq, Eq)]
pub struct Record {
    /// Chunk X and Z, independent of the region filename.
    pub position: [i32; 2],
    /// Vanilla terrain-store NBT at tick zero.
    pub terrain: Vec<u8>,
    /// POI-store NBT, absent when no points were found.
    pub points: Option<Vec<u8>>,
    /// Structure entity NBT, absent when no mobs or carts were placed.
    pub entities: Option<Vec<u8>>,
    /// Number of loot carts.
    pub carts: usize,
    /// Number of elder guardians.
    pub guardians: usize,
    /// Template residents from igloos, settlements and marine ruins.
    pub residents: usize,
    /// Successful members of initial creature groups.
    pub creatures: usize,
}

fn bytes(doc: &Document) -> Result<Vec<u8>, Error> {
    Ok(crabgen_nbt::encode(doc, Limits::default())?)
}

fn tick(id: &str, at: [i32; 3], delay: u32) -> Result<complete::Tick<'_>, Error> {
    let delay = i32::try_from(delay).map_err(|_| Error::Incomplete("tick delay"))?;
    Ok(complete::Tick {
        id,
        at,
        delay,
        priority: 0,
    })
}

fn inhabitants(
    seed: i64,
    chunk: &DecorationChunk,
    population: &[Resident],
) -> Result<Option<Document>, Error> {
    use crate::{
        profile::Dimension,
        save::entities::{self, Entity},
    };
    let mut ordinals = std::collections::BTreeMap::new();
    let mut uuid = |at, id: &'static str| -> Result<_, Error> {
        let n = ordinals.entry((at, id)).or_insert(0_u32);
        let result = entities::stable_uuid(seed, Dimension::Overworld, at, id, *n);
        *n = n.checked_add(1).ok_or(Error::Incomplete("entity count"))?;
        Ok(result)
    };
    let mut residents = Vec::new();
    for &cart in chunk.chest_minecarts() {
        residents.push(Entity::minecart(cart, uuid(cart.at, entities::MINECART)?));
    }
    for mob in chunk.elder_guardians() {
        residents.push(Entity::elder_guardian(
            mob.at,
            uuid(mob.at, entities::ELDER_GUARDIAN)?,
            mob.traits,
        )?);
    }
    for mob in chunk.template_mobs() {
        let resident = match mob {
            TemplateMob::Igloo { anchor, nbt } => {
                let id = match nbt.get("id").and_then(Tag::as_str) {
                    Some("minecraft:villager") => "minecraft:villager",
                    Some("minecraft:zombie_villager") => "minecraft:zombie_villager",
                    _ => return Err(Error::Incomplete("igloo resident")),
                };
                Entity::igloo(nbt.clone(), uuid(*anchor, id)?)?
            }
            TemplateMob::Village(resident) => {
                Entity::village(resident, uuid(resident.at(), resident.id())?)?
            }
            TemplateMob::Cushion { anchor, nbt } => {
                Entity::cushion(nbt.clone(), uuid(*anchor, entities::CUSHION)?)?
            }
            TemplateMob::Mansion { at, profile } => {
                Entity::mansion(*at, *profile, uuid(*at, profile.id())?)?
            }
            TemplateMob::Hut { at, profile } => {
                Entity::hut(*at, uuid(*at, profile.id())?, *profile)?
            }
            TemplateMob::Drowned { at, profile } => {
                Entity::drowned(*at, uuid(*at, entities::DROWNED)?, *profile)?
            }
            _ => return Err(Error::Incomplete("template resident")),
        };
        residents.push(resident);
    }
    residents.extend(creatures::entities(seed, population)?);
    Ok(entities::encode(chunk.terrain().position, residents)?)
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Stage<'a> {
    Full(&'a [light::Section; light::SECTIONS], &'a [Resident]),
    InitializeLight,
    Terrain(Option<flat::Flat>),
}

fn partial(
    doc: &mut Document,
    source: &Terrain,
    chunk: &DecorationChunk,
    entities: Option<Document>,
    stage: Stage<'_>,
) -> Result<(), Error> {
    use crabgen_nbt::TagType;
    let root = &mut doc.root;
    let residents = if let Some(mut store) = entities {
        store
            .root
            .remove("Entities")
            .ok_or(Error::Incomplete("protochunk residents"))?
    } else {
        Tag::List(TagType::End, Vec::new())
    };
    root.insert("entities".into(), residents);
    let Some(Tag::List(_, blocks)) = root.get_mut("block_entities") else {
        return Err(Error::Incomplete("block entities"));
    };
    for entry in blocks {
        let Tag::Compound(fields) = entry else {
            return Err(Error::Incomplete("block entity"));
        };
        // The packing byte is specific to a promoted level chunk.
        fields.remove("keepPacked");
    }
    let Some(Tag::Compound(maps)) = root.get_mut("Heightmaps") else {
        return Err(Error::Incomplete("heightmaps"));
    };
    for (key, kind) in [
        ("WORLD_SURFACE_WG", HeightSource::WorldSurfaceWg),
        ("OCEAN_FLOOR_WG", HeightSource::OceanFloorWg),
    ] {
        maps.insert(
            key.into(),
            Tag::LongArray(chunk.heightmap(kind).packed().to_vec()),
        );
    }
    let status = if let Stage::Terrain(flat) = stage {
        let Some(Tag::List(_, sections)) = root.get_mut("sections") else {
            return Err(Error::Incomplete("sections"));
        };
        let [x, z] = chunk.terrain().position;
        let mut biomes = source.biomes().sampler();
        for section in sections {
            let Tag::Compound(fields) = section else {
                return Err(Error::Incomplete("section"));
            };
            let Some(&Tag::Byte(y)) = fields.get("Y") else {
                return Err(Error::Incomplete("section Y"));
            };
            let quarts = if let Some(flat) = flat {
                [flat.biome(); 64]
            } else {
                biomes.noise_section([x, i32::from(y), z])?
            };
            let palette = proto::noise_palette(y, &quarts, &mut |id| source.biomes().name(id))?;
            fields.insert("noise_biomes".into(), palette);
        }
        "minecraft:terrain"
    } else {
        "minecraft:initialize_light"
    };
    root.insert("status".into(), Tag::String(status.into()));
    Ok(())
}

pub(super) fn encode(
    source: &Terrain,
    chunk: &DecorationChunk,
    stage: Stage<'_>,
    rules: &poi::Rules,
    structures: Compound,
) -> Result<Record, Error> {
    let terrain = chunk.terrain();
    let position = terrain.position;
    let points = rules
        .record(position, &terrain.blocks)?
        .as_ref()
        .map(bytes)
        .transpose()?;
    let mut doc = fields(source, chunk, structures)?;
    let population = match stage {
        Stage::Full(_, population) => population,
        _ => &[],
    };
    let residents = inhabitants(source.seed(), chunk, population)?;
    let entities = match stage {
        Stage::Full(light, _) => {
            complete::finish(crate::profile::Dimension::Overworld, &mut doc, light)?;
            residents.as_ref().map(bytes).transpose()?
        }
        Stage::InitializeLight | Stage::Terrain(_) => {
            partial(&mut doc, source, chunk, residents, stage)?;
            None
        }
    };
    Ok(Record {
        position,
        terrain: bytes(&doc)?,
        points,
        entities,
        carts: chunk.chest_minecarts().len(),
        guardians: chunk.elder_guardians().len(),
        residents: chunk.template_mobs().len(),
        creatures: population.len(),
    })
}

fn fields(
    source: &Terrain,
    chunk: &DecorationChunk,
    structures: Compound,
) -> Result<Document, Error> {
    let terrain = chunk.terrain();
    let position = terrain.position;
    let block_ticks = chunk
        .block_ticks()
        .iter()
        .map(|t| {
            let state = source
                .blocks()
                .state(t.block)
                .ok_or(Error::Incomplete("block tick"))?;
            tick(state.name(), t.at, t.delay)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let fluid_ticks = chunk
        .fluid_ticks()
        .iter()
        .map(|t| {
            let id = match t.fluid {
                Fluid::Water => "minecraft:water",
                Fluid::Lava => "minecraft:lava",
            };
            tick(id, t.at, t.delay)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let block_entities = chunk
        .block_entities()
        .values()
        .cloned()
        .map(|fields| complete::BlockEntity {
            fields,
            packing: complete::Packing::Loaded,
        })
        .collect();
    // Stock executes these marks on admission to its ticking area. Preserve
    // the ordered pending lists on this never-activated chunk.
    let updates = complete::updates(position, chunk.postprocessing())?;
    let maps = complete::packed_heightmaps(chunk.live());
    let input = complete::Input {
        terrain: terrain::Input {
            position,
            blocks: &terrain.blocks,
            biomes: &terrain.biomes,
            updates: &updates,
            heightmaps: &maps,
        },
        light: (),
        structures,
        block_ticks: &block_ticks,
        fluid_ticks: &fluid_ticks,
        block_entities,
        last_update: 0,
        inhabited_time: 0,
    };
    let doc = complete::body(
        crate::profile::Dimension::Overworld,
        input,
        |id| {
            let state = source.blocks().state(id)?;
            Some(State {
                id: state.name().to_owned(),
                properties: state
                    .palette_properties()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            })
        },
        |id| source.biomes().name(id),
    )?;
    Ok(doc)
}
