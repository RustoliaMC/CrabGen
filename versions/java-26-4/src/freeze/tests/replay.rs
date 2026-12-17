//! Replay Java feature calls and independently validate the two input
//! layers from carved terrain in the non-synthetic cases.

use super::*;
use crate::terrain::Terrain;
use crabgen_data::{DataPack, blocks::BlockRegistry};
use std::{fs, path::Path, str::Lines};

struct World<'a> {
    origin: [i32; 2],
    columns: Vec<Column<'a>>,
    writes: Vec<(Pos, StateId)>,
}

impl World<'_> {
    fn index(&self, [x, z]: [i32; 2]) -> usize {
        let [x0, z0] = self.origin;
        assert!((x0..x0 + 16).contains(&x) && (z0..z0 + 16).contains(&z));
        usize::try_from((x - x0) * 16 + z - z0).unwrap()
    }

    fn at(&self, [x, _, z]: Pos) -> &Column<'_> {
        &self.columns[self.index([x, z])]
    }

    fn check_terrain(&self, terrain: &Terrain, heights: &heightmaps::Rules) {
        let pos = self.origin.map(|v| v.div_euclid(16));
        let chunk = terrain.worker().generate_terrain(pos).unwrap();
        let maps = heights.compute(&chunk.blocks).unwrap();
        let motion = maps.get(Kind::MotionBlocking);
        for (i, column) in self.columns.iter().enumerate() {
            let x = u8::try_from(i / 16).unwrap();
            let z = u8::try_from(i % 16).unwrap();
            let y = motion.first_available(x, z).unwrap();
            assert_eq!(y, column.y, "{pos:?} column {i}");
            let top = usize::from(x) + usize::from(z) * 16 + usize::try_from(y + 64).unwrap() * 256;
            let biome = terrain.biomes().name(chunk.biomes[top]).unwrap();
            assert_eq!(biome, column.biome, "{pos:?} column {i}");
            let states = [chunk.blocks[top - 256], chunk.blocks[top]];
            assert_eq!(states, column.states, "{pos:?} column {i}");
        }
    }
}

impl PlacementContext for World<'_> {
    fn biome(&self, at: Pos) -> Option<&str> {
        self.at(at).biome(at)
    }

    fn height(&self, source: HeightSource, column: [i32; 2]) -> Option<i32> {
        self.columns[self.index(column)].height(source, column)
    }

    fn block(&self, at: Pos) -> Option<StateId> {
        self.at(at).block(at)
    }
}

impl OreWorld for World<'_> {
    fn set_block(&mut self, at: Pos, state: StateId) -> Result<(), ores::Error> {
        let i = self.index([at[0], at[2]]);
        self.columns[i].set_block(at, state)?;
        self.writes.push((at, state));
        Ok(())
    }
}

impl FreezeWorld for World<'_> {
    fn block_light(&self, at: Pos) -> Option<u8> {
        self.at(at).block_light(at)
    }
}

fn row<const N: usize>(line: &str) -> [&str; N] {
    line.split_whitespace()
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}

fn column<'a>(lines: &mut Lines<'a>) -> Column<'a> {
    let [y, biome, bottom, top, low, high] = row(lines.next().unwrap());
    Column {
        y: y.parse().unwrap(),
        biome,
        states: [bottom, top].map(|v| StateId::new(v.parse().unwrap())),
        lights: [low, high].map(|v| v.parse().unwrap()),
        writes: Vec::new(),
    }
}

fn expected(lines: &mut Lines<'_>) -> Vec<(Pos, StateId)> {
    let count: usize = lines.next().unwrap().parse().unwrap();
    (0..count)
        .map(|_| {
            let [x, y, z, id] = row(lines.next().unwrap());
            (
                [x, y, z].map(|v| v.parse().unwrap()),
                StateId::new(id.parse().unwrap()),
            )
        })
        .collect()
}

#[test]
#[ignore = "requires the verified cache and CRABGEN_FREEZE_VECTORS"]
fn stock_writes_and_terrain() {
    let data =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let registry = BlockRegistry::load(&data).unwrap();
    let freeze = Freeze::load(&data, &registry).unwrap();
    let heights = heightmaps::Rules::load(&data, &registry).unwrap();
    let text = fs::read_to_string(std::env::var("CRABGEN_FREEZE_VECTORS").unwrap()).unwrap();
    let mut lines = text.lines();
    let mut terrain = None::<Terrain>;
    let mut counts = [0; 4];
    let mut writes = [0; 4];
    while let Some(header) = lines.next() {
        let [name, x, z] = row(header);
        let [x, z] = [x, z].map(|v| v.parse().unwrap());
        let mut world = World {
            origin: [x, z],
            columns: (0..256).map(|_| column(&mut lines)).collect(),
            writes: Vec::new(),
        };
        let (group, key) = name.split_once('-').unwrap();
        let index = match group {
            "floor" => 0,
            "surface" => 1,
            "limits" => 2,
            "terrain" => {
                let seed = key.parse().unwrap();
                if terrain.as_ref().is_none_or(|t| t.seed() != seed) {
                    terrain = Some(Terrain::overworld(&data, seed).unwrap());
                }
                world.check_terrain(terrain.as_ref().unwrap(), &heights);
                3
            }
            _ => panic!("unexpected case {header}"),
        };
        assert!(freeze.place(&mut world, [x, -64, z]).unwrap());
        assert_eq!(world.writes, expected(&mut lines), "{header}");
        counts[index] += 1;
        writes[index] += world.writes.len();
    }
    assert_eq!(counts, [148, 148, 5, 21]);
    assert_eq!(writes, [8167, 118, 454, 910]);
}
