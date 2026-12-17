use super::*;
use crate::{decoration::HeightSource, heightmaps::Kind as HeightKind};
use std::{env, fs};

mod orders;

#[test]
fn rejects_empty_rows() {
    assert!(row_width(0).is_err());
    assert!(row_width(7).is_err());
    assert_eq!(row_width(12).unwrap(), 4);
}

struct Input<'a>(&'a [u8]);

impl Input<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (head, tail) = self.0.split_first_chunk::<N>().unwrap();
        self.0 = tail;
        *head
    }
    fn int(&mut self) -> i32 {
        i32::from_be_bytes(self.take())
    }
    fn size(&mut self) -> usize {
        usize::try_from(self.int()).unwrap()
    }
    fn short(&mut self) -> u16 {
        u16::from_be_bytes(self.take())
    }
    fn name(&mut self) -> String {
        let len = usize::from(self.short());
        let value = &self.0[..len];
        self.0 = &self.0[len..];
        std::str::from_utf8(value).unwrap().to_owned()
    }

    fn slots(&mut self, center: [i32; 2], slots: &[Slot]) -> usize {
        let mut errors = 0;
        for slot in slots {
            let step = self.take::<1>()[0];
            let index = self.short();
            let name = self.name();
            let success = self.take::<1>()[0] != 0;
            let count = self.int();
            assert_eq!((step, index), (slot.step, slot.index), "{center:?} {name}");
            if (slot.success, slot.draws) != (success, count) {
                if errors < 5 {
                    eprintln!(
                        "{center:?} {name} actual {}/{}, expected {success}/{count}",
                        slot.success, slot.draws
                    );
                }
                errors += 1;
            }
        }
        assert_eq!(self.take::<1>(), [255]);
        errors
    }

    fn chunk(&mut self, chunk: &DecorationChunk) -> usize {
        let mut errors = 0;
        let pos = chunk.terrain().position;
        for (i, actual) in chunk.terrain().blocks.iter().enumerate() {
            let id = self.short();
            if id != actual.get() {
                if errors == 0 {
                    eprintln!(
                        "{pos:?} local {:?} state {} expected {id}",
                        [i % 16, i / 256, i / 16 % 16],
                        actual.get()
                    );
                }
                errors += 1;
            }
        }
        for source in HeightKind::ALL
            .map(HeightSource::Live)
            .into_iter()
            .chain([HeightSource::WorldSurfaceWg, HeightSource::OceanFloorWg])
        {
            for (i, &height) in chunk.heightmap(source).iter().enumerate() {
                assert_eq!(height, self.short(), "{pos:?} {source:?} column {i}");
            }
        }
        for section in 0..16 {
            let marks = chunk
                .post_processing()
                .iter()
                .filter(|p| p[1] / 16 == section)
                .map(|[x, y, z]| {
                    u16::try_from((x & 15) + ((y & 15) << 4) + ((z & 15) << 8)).unwrap()
                })
                .collect::<Vec<_>>();
            let count = self.size();
            let expected: Vec<_> = (0..count).map(|_| self.short()).collect();
            if expected != marks {
                eprintln!(
                    "{pos:?} section {section} actual {} marks expected {count}",
                    marks.len()
                );
                errors += 1;
            }
        }
        let count = self.size();
        let expected: Vec<_> = (0..count)
            .map(|_| [self.int(), self.int(), self.int()])
            .collect();
        let actual: Vec<_> = chunk
            .fluid_ticks()
            .iter()
            .map(|tick| {
                assert_eq!(tick.fluid, Fluid::Lava);
                assert_eq!(tick.delay, 0);
                tick.at
            })
            .collect();
        if actual != expected {
            eprintln!("{pos:?} scheduled fluids {actual:?} expected {expected:?}");
            errors += 1;
        }
        assert_eq!(chunk.block_ticks(), []);
        assert!(chunk.block_entities().is_empty());
        errors
    }

    fn case(&mut self, catalog: &Features<'_>, worker: &mut crate::nether::Worker<'_>) -> usize {
        let [x, z] = [self.int(), self.int()];
        let size = self.size();
        for i in 0..16 {
            let at = [x * 16 + i, z * 16 + ((i * 7) & 15)];
            let column = catalog.source.base_column(at).unwrap();
            for (y, state) in column.iter().enumerate() {
                assert_eq!(state.get(), self.short(), "base column {at:?} at Y {y}");
            }
        }
        let width = size + 2;
        let mut chunks = Vec::new();
        for i in 0..width * width {
            let pos = [
                x - 1 + i32::try_from(i % width).unwrap(),
                z - 1 + i32::try_from(i / width).unwrap(),
            ];
            chunks.push(
                catalog
                    .prepare(worker.generate_terrain(pos).unwrap())
                    .unwrap(),
            );
        }
        let mut errors = 0;
        let traces = if x.rem_euclid(2) == 0 {
            catalog.decorate_rows(&mut chunks, width).unwrap()
        } else {
            let mut output = Vec::new();
            for row in 0..size {
                let rows = &mut chunks[row * width..(row + 3) * width];
                let slots = if row % 2 == 0 {
                    catalog.decorate_row(rows).unwrap()
                } else {
                    catalog
                        .decorate_row_with(rows, |window, chunk, entry, _| {
                            assert_eq!(window.center(), chunk);
                            assert_eq!(entry.kind, Kind::Structure);
                            Ok::<_, Error>(None)
                        })
                        .unwrap()
                };
                output.extend(slots);
            }
            output
        };
        assert_eq!(traces.len(), size * size);
        for (i, slots) in traces.iter().enumerate() {
            let center = [
                x + i32::try_from(i % size).unwrap(),
                z + i32::try_from(i / size).unwrap(),
            ];
            errors += self.slots(center, slots);
        }
        for chunk in &chunks {
            errors += self.chunk(chunk);
        }
        if errors > 0 {
            eprintln!("{} {x}/{z} differences {errors}", catalog.source.seed());
        }
        errors
    }
}

#[test]
#[ignore = "requires CRABGEN_DATA and CRABGEN_NETHER_FEATURES from NetherFeatureVectors"]
fn stock_nether_features() {
    let data = DataPack::open(env::var_os("CRABGEN_DATA").unwrap()).unwrap();
    let bytes = fs::read(env::var_os("CRABGEN_NETHER_FEATURES").unwrap()).unwrap();
    let mut input = Input(&bytes);
    let mut errors = 0;
    let mut n = input.size();
    assert_eq!(n, 16);
    while n > 0 {
        let seed = i64::from_be_bytes(input.0[..8].try_into().unwrap());
        let source = Terrain::new(&data, seed).unwrap();
        let catalog = Features::new(&data, &source).unwrap();
        let mut worker = source.worker();
        while n > 0 && input.0.starts_with(&seed.to_be_bytes()) {
            assert_eq!(input.take::<8>(), seed.to_be_bytes());
            errors += input.case(&catalog, &mut worker);
            n -= 1;
        }
    }
    assert_eq!(input.0, &[] as &[u8]);
    assert_eq!(errors, 0);
}
