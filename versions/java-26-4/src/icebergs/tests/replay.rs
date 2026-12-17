//! Check live writes, random streams and all 34 × 34 final chunk volumes.

use super::*;
use crate::{
    decoration::Modifiers,
    heightmaps::VOLUME,
    terrain::{Chunk, Terrain, Worker},
};
use std::{
    fs::{self, File},
    io::{BufReader, Read},
    path::{Path, PathBuf},
    str::Lines,
};

const FIRST: i32 = 1008;
const LAST: i32 = 1039;

fn verify(
    events: &[(Pos, StateId)],
    ok: bool,
    rng: &mut Random,
    lines: &mut Lines<'_>,
    case: &str,
) {
    for &([x, y, z], id) in events {
        let row = format!("write {x} {y} {z} {}", id.get());
        assert_eq!(row, lines.next().unwrap(), "{case}");
    }
    let end = format!("end {ok} {} {}", rng.count(), rng.next_long());
    assert_eq!(end, lines.next().unwrap(), "{case}");
}

fn fixture(registry: &BlockRegistry, name: &str, [x, y, z]: Pos) -> StateId {
    let band = (x + 3 * z).rem_euclid(5);
    let block = match name {
        "sea" | "packed" if y >= 63 => "air",
        "packed" if band < 2 => "packed_ice",
        "sea" | "packed" => "water",
        "dry" if y < 63 => "stone",
        "dry" => "cave_air",
        "snow" => match y {
            64 => "snow",
            63 => "snow_block",
            65.. => "air",
            _ if band < 3 => "ice",
            _ => "blue_ice",
        },
        _ => panic!("unexpected fixture {name}"),
    };
    registry.default_state(block).unwrap()
}

fn direct(rules: &Icebergs, blocks: &BlockRegistry, lines: &mut Lines<'_>) {
    for _ in 0..192 {
        let header = lines.next().unwrap();
        let mut fields = header.split_whitespace();
        assert_eq!(fields.next(), Some("direct"));
        let id = fields.next().unwrap();
        let name = fields.next().unwrap();
        let seed = fields.next().unwrap().parse().unwrap();
        let at = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
        assert_eq!(fields.next(), None);
        let input = |p| fixture(blocks, name, p);
        let mut world = Patch::new(&input);
        let mut rng = Random::new(Xoroshiro::new(seed));
        let ok = rules.place(&mut world, id, at, &mut rng).unwrap();
        verify(&world.events, ok, &mut rng, lines, header);
    }
}

struct Window<'a> {
    terrain: &'a Terrain,
    chunks: BTreeMap<[i32; 2], Chunk>,
    names: BTreeMap<[i32; 2], Vec<&'a str>>,
    events: Vec<(Pos, StateId)>,
}

impl Window<'_> {
    fn prepare(&mut self, worker: &mut Worker<'_>, z: i32) {
        for x in FIRST - 1..=LAST + 1 {
            let at = [x, z];
            let chunk = worker.generate_terrain(at).unwrap();
            let mut ids = Vec::new();
            for &biome in &chunk.biomes {
                if !ids.contains(&biome) {
                    ids.push(biome);
                }
            }
            let names = ids
                .into_iter()
                .map(|id| self.terrain.biomes().name(id).unwrap())
                .collect();
            self.names.insert(at, names);
            self.chunks.insert(at, chunk);
        }
    }

    fn compare(&mut self, z: i32, raw: &mut impl Read) {
        let mut bytes = vec![0; 2 * VOLUME];
        for x in FIRST - 1..=LAST + 1 {
            let at = [x, z];
            let chunk = self.chunks.remove(&at).unwrap();
            self.names.remove(&at);
            raw.read_exact(&mut bytes).unwrap();
            for (i, (actual, &word)) in chunk
                .blocks
                .iter()
                .zip(bytes.as_chunks::<2>().0)
                .enumerate()
            {
                let expected = u16::from_be_bytes(word);
                assert_eq!(actual.get(), expected, "chunk {at:?} cell {i}");
            }
        }
    }

    fn place(
        &mut self,
        pos @ [x, z]: [i32; 2],
        rules: &Icebergs,
        modifiers: &Modifiers,
        lines: &mut Lines<'_>,
    ) -> [usize; 3] {
        assert_eq!(lines.next().unwrap(), format!("chunk {x} {z}"));
        let mut names = Vec::new();
        for cz in z - 1..=z + 1 {
            for cx in x - 1..=x + 1 {
                names.extend_from_slice(&self.names[&[cx, cz]]);
            }
        }
        let plan = modifiers
            .schedule()
            .plan(self.terrain.seed(), pos, names, false)
            .unwrap();
        let mut counts = [0; 3];
        for slot in plan
            .entries()
            .filter(|e| matches!(e.id, PACKED | BLUE | PATCH))
        {
            let header = lines.next().unwrap();
            assert_eq!(header, format!("slot {}", slot.id));
            let mut rng = Random::new(Xoroshiro::new(0));
            let ok = modifiers
                .visit(slot, pos, &mut rng, self, |world, id, at, stream| {
                    rules.place(world, id, at, stream)
                })
                .unwrap();
            verify(
                &self.events,
                ok,
                &mut rng,
                lines,
                &format!("{header} at {pos:?}"),
            );
            counts[0] += 1;
            counts[1] += usize::from(ok);
            counts[2] += self.events.len();
            self.events.clear();
        }
        counts
    }
}

fn index([x, y, z]: Pos) -> usize {
    usize::try_from((x & 15) + 16 * (z & 15) + 256 * (y + 64)).unwrap()
}

impl PlacementContext for Window<'_> {
    fn biome(&self, at @ [x, _, z]: Pos) -> Option<&str> {
        let tile = self.chunks.get(&[x.div_euclid(16), z.div_euclid(16)])?;
        self.terrain.biomes().name(tile.biomes[index(at)])
    }
    fn height(&self, _: HeightSource, _: [i32; 2]) -> Option<i32> {
        None
    }
    fn block(&self, at @ [x, _, z]: Pos) -> Option<StateId> {
        Some(
            self.chunks
                .get(&[x.div_euclid(16), z.div_euclid(16)])?
                .blocks[index(at)],
        )
    }
}

impl OreWorld for Window<'_> {
    fn set_block(&mut self, at @ [x, _, z]: Pos, state: StateId) -> Result<(), ores::Error> {
        let tile = self
            .chunks
            .get_mut(&[x.div_euclid(16), z.div_euclid(16)])
            .unwrap();
        tile.blocks[index(at)] = state;
        self.events.push((at, state));
        Ok(())
    }
}

#[test]
#[ignore = "requires verified reports and CRABGEN_ICEBERG_VECTORS containing ice.txt and ice.bin"]
fn stock_pilot() {
    let data =
        DataPack::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/runs/data-dev/26.4"))
            .unwrap();
    let root = PathBuf::from(std::env::var_os("CRABGEN_ICEBERG_VECTORS").unwrap());
    let text = fs::read_to_string(root.join("ice.txt")).unwrap();
    let mut lines = text.lines();
    let terrain = Terrain::overworld(&data, 12345).unwrap();
    let rules = Icebergs::load(&data, terrain.blocks()).unwrap();
    direct(&rules, terrain.blocks(), &mut lines);

    let modifiers = Modifiers::with_blocks(&data, terrain.blocks()).unwrap();
    let mut raw = BufReader::new(File::open(root.join("ice.bin")).unwrap());
    let mut window = Window {
        terrain: &terrain,
        chunks: BTreeMap::new(),
        names: BTreeMap::new(),
        events: Vec::new(),
    };
    let mut worker = terrain.worker();
    let mut totals = [0; 3];
    for south in FIRST - 1..=LAST + 1 {
        window.prepare(&mut worker, south);
        if south <= FIRST {
            continue;
        }
        for x in FIRST..=LAST {
            let counts = window.place([x, south - 1], &rules, &modifiers, &mut lines);
            for (total, count) in totals.iter_mut().zip(counts) {
                *total += count;
            }
        }
        window.compare(south - 2, &mut raw);
    }
    window.compare(LAST, &mut raw);
    window.compare(LAST + 1, &mut raw);
    assert_eq!(raw.read(&mut [0]).unwrap(), 0);
    assert_eq!(lines.next(), None);
    assert_eq!(totals, [2436, 248, 87650]);
}
