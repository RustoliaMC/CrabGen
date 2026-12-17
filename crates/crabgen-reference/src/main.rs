//! In-memory Java 26.3 host. Set `CRABGEN_DATA_263` to a verified cache with reports.

use crabgen_engine::{
    CONTRACT_VERSION, ChunkPos, ErrorClass, Kind, Operation, QuartChunk, References, Stage,
    StructureMode, Support, Terrain, World, WorldId,
    activation::{Column, Kind as TickKind},
    feature_263::FeaturePlan,
    open_data,
};
use std::{
    env,
    error::Error,
    io::{self, Write},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const RELEASE: &str = "26.3";
const SEED: i64 = 12345;
const TARGET: ChunkPos = ChunkPos(1022, 1029);

fn main() -> Result<()> {
    check_contract(CONTRACT_VERSION)?;
    let path =
        env::var_os("CRABGEN_DATA_263").ok_or("Set CRABGEN_DATA_263 to a 26.3 data cache")?;
    let data = open_data(path, RELEASE)?;
    let plain = World::normal_overworld(WorldId(1), RELEASE, SEED, &data)?;
    sample(&plain)?;
    // Validate the complete source boundary without placing any features.
    plain.capabilities().require(Operation::FeaturePlan)?;
    let placements = FeaturePlan::new(&TARGET.biome_window()?)?;
    placements.check_target(TARGET)?;

    let structured = World::normal_overworld_with_structures(WorldId(2), RELEASE, SEED, &data)?;
    sample(&structured)?;
    plan_gravel(&plain)
}

fn check_contract(version: (u16, u16)) -> Result<()> {
    if version != (0, 2) {
        return Err(format!("Review engine migration before using contract {version:?}").into());
    }
    Ok(())
}

fn references(world: &World) -> Result<Option<References>> {
    let caps = world.capabilities();
    if caps.structures() == StructureMode::Disabled {
        return Ok(None);
    }
    caps.require(Operation::Stage(Stage::StructureStarts))?;
    caps.require(Operation::Stage(Stage::StructureReferences))?;
    // Keep every owner in window order, even if it generated no starts.
    let owners = TARGET
        .start_window()?
        .into_iter()
        .map(|pos| world.structure_starts(pos))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let borrowed: Vec<_> = owners.iter().collect();
    Ok(Some(world.structure_references(TARGET, &borrowed)?))
}

// One host-owned slot. Its revision covers the request and all input snapshots.
#[derive(Default)]
struct Holder {
    revision: u64,
    installed: Option<Terrain>,
}

impl Holder {
    fn publish(&mut self, revision: u64, terrain: Terrain) -> Option<&Terrain> {
        if revision != self.revision || self.installed.is_some() {
            return None;
        }
        Some(self.installed.insert(terrain))
    }
}

fn sample(world: &World) -> Result<()> {
    let caps = world.capabilities();
    caps.require(Operation::Stage(Stage::Terrain))?;
    let step = caps
        .profile()
        .step(Stage::Terrain)
        .ok_or("Missing terrain step")?;
    if step.required([1, 0]) != Some(caps.quart_stage()) {
        return Err("Unexpected neighboring biome requirement".into());
    }
    let links = references(world)?;
    let mut worker = world.worker();
    let mut volumes = Vec::new();
    for pos in TARGET.biome_window()? {
        volumes.push(worker.biomes(pos)?);
    }
    let inputs: [QuartChunk; 9] = volumes.try_into().map_err(|_| "Incomplete biome window")?;
    let mut generate = |neighbors| match &links {
        Some(links) => worker.terrain_with_references(TARGET, neighbors, links),
        None => worker.terrain(TARGET, neighbors),
    };

    let mut misplaced = inputs.each_ref();
    misplaced.swap(0, 1);
    match generate(misplaced) {
        Err(error) if error.class() == ErrorClass::InvalidInput => {}
        Err(error) => return Err(error.into()),
        Ok(_) => return Err("Misplaced neighbors were accepted".into()),
    }

    let mut holder = Holder::default();
    let ticket = holder.revision;
    let obsolete = generate(inputs.each_ref())?;
    // Simulate cancellation and a new request with the same immutable inputs.
    holder.revision += 1;
    if holder.publish(ticket, obsolete).is_some() {
        return Err("Obsolete terrain reached the holder".into());
    }
    let current = holder.revision;
    let terrain = generate(inputs.each_ref())?;
    let summary = inspect(world, &terrain)?;
    holder
        .publish(current, terrain)
        .ok_or("Terrain request superseded")?;
    writeln!(io::stdout().lock(), "{summary}")?;
    Ok(())
}

fn inspect(world: &World, terrain: &Terrain) -> Result<String> {
    // The trial chamber changes density at local X/Z 8, absolute Y -9.
    // Blocks and zoomed biomes share X-fast storage starting at Y -64.
    let index = (64 - 9) * 256 + 8 * 16 + 8;
    let block = terrain
        .chunk
        .blocks
        .get(index)
        .and_then(|&id| world.blocks().state(id))
        .ok_or("Unknown block state")?;
    let biome = terrain
        .chunk
        .biomes
        .get(index)
        .and_then(|&id| world.biomes().name(id))
        .ok_or("Unknown biome")?;
    let surface = terrain
        .heights
        .get(Kind::WorldSurface)
        .first_available(8, 8)
        .ok_or("Missing surface height")?;
    // Preserve section order and duplicate offsets when forwarding marks.
    let marks = terrain.updates.iter().flatten().count();
    let first = (-4..20)
        .zip(&terrain.updates)
        .find_map(|(section, row)| row.first().map(|&offset| (section, offset)));
    Ok(format!(
        "structures={:?} block={} biome={biome} surface={surface} marks={marks} first={first:?}",
        world.capabilities().structures(),
        block.name()
    ))
}

fn plan_gravel(world: &World) -> Result<()> {
    if world.capabilities().support(Operation::Activation) != Support::Partial {
        return Err("Expected partial activation support on Java 26.3".into());
    }
    // Independent synthetic snapshot after decoration. No ticks are executed.
    let gravel = world
        .blocks()
        .default_state("gravel")
        .ok_or("Missing gravel")?;
    let air = world.blocks().default_state("air").ok_or("Missing air")?;
    let mut marks = std::array::from_fn(|_| Vec::new());
    marks[4].push(0x888); // Section 0, local X, Y and Z all 8.
    let planner = world.activation_planner()?;
    let plan = planner.transition_window(
        &[Column {
            chunk: [0, 0],
            marks: &marks,
        }],
        |pos| {
            if pos == [8; 3] {
                Some(gravel)
            } else {
                pos.iter().all(|v| (7..=9).contains(v)).then_some(air)
            }
        },
        |_, _| false, // Empty pending queues.
        |_| None,     // This transition needs no light.
    )?;
    let [tick] = plan.queues.ticks.as_slice() else {
        return Err("Expected a single deduplicated tick".into());
    };
    if !plan.changes.is_empty() || tick.position != [8; 3] || tick.kind != TickKind::Gravel {
        return Err("Unexpected gravel transition".into());
    }
    writeln!(
        io::stdout().lock(),
        "planned={} delay={}",
        tick.kind.id(),
        tick.kind.delay()
    )?;
    Ok(())
}
