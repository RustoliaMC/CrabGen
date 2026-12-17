//! Java 26.3 records postprocessing separately for fill, surface and carving.

use super::{
    AREA, Aquifer, Beardifier, BiomeId, CarvingMask, Chunk, Error, HEIGHT, Sampler, Scratch,
    Substance, Terrain, VOLUME, Worker, fill::gradient, world_position, y_at,
};
use crate::material::Solid;
use crabgen_data::blocks::StateId;

type Offsets = [Vec<u16>; 24];

impl Worker<'_> {
    /// Generate carved Java 26.3 terrain with vanilla's ordered postprocessing
    /// requests per section, from section −4 through 19. Offsets pack local
    /// X, Y, Z in successive nibbles, starting at the least significant bit.
    /// Repeated requests are significant. Coordinates are in chunks.
    ///
    /// # Errors
    ///
    /// Rejects a different release, out-of-range coordinates or invalid generation data.
    pub fn with_updates(
        &mut self,
        position: [i32; 2],
        influences: Option<&Beardifier>,
    ) -> Result<(Chunk, [Vec<u16>; 24]), Error> {
        let mask = self.carving_mask(position)?;
        let biomes = self.sample_biomes(position)?;
        self.ordered(position, biomes, influences, &mask)
    }

    /// Generate the same terrain as [`Self::with_updates`] using a supplied
    /// 98,304-cell zoomed biome volume, ordered X then Z then Y. The caller
    /// must use this world's biome table, seed and neighborhood.
    ///
    /// # Errors
    ///
    /// Also rejects a wrong volume length or IDs outside the loaded table.
    pub fn from_biomes(
        &mut self,
        position: [i32; 2],
        biomes: Vec<BiomeId>,
        influences: Option<&Beardifier>,
    ) -> Result<(Chunk, [Vec<u16>; 24]), Error> {
        if biomes.len() != VOLUME {
            return Err(Error::BiomeCount(biomes.len()));
        }
        if let Some(&id) = biomes
            .iter()
            .find(|&&id| self.source.biomes.name(id).is_none())
        {
            return Err(Error::UnknownBiome(id.index()));
        }
        let mask = self.carving_mask(position)?;
        self.ordered(position, biomes, influences, &mask)
    }

    fn carving_mask(&self, position: [i32; 2]) -> Result<CarvingMask, Error> {
        if self.source.version != "26.3" {
            return Err(Error::Version {
                expected: "26.3",
                actual: self.source.version,
            });
        }
        Ok(self.source.carvers.mask(position)?)
    }

    fn ordered(
        &mut self,
        position: [i32; 2],
        biomes: Vec<BiomeId>,
        influences: Option<&Beardifier>,
        mask: &CarvingMask,
    ) -> Result<(Chunk, Offsets), Error> {
        let mut offsets = Offsets::default();
        let chunk = self.build(position, biomes, influences, Some(mask), Some(&mut offsets))?;
        Ok((chunk, offsets))
    }
}

impl Scratch {
    pub(super) fn staged(
        &mut self,
        source: &Terrain,
        density: &Sampler<'_>,
        chunk: &mut Chunk,
        fluids: &mut Aquifer<'_>,
        mask: Option<&CarvingMask>,
        mut offsets: Option<&mut Offsets>,
    ) -> Result<(), Error> {
        if let Some(output) = offsets.as_deref_mut() {
            initial(&chunk.updates, output);
        }
        self.fill(source, density, chunk, fluids, None)?;
        if let Some(output) = offsets.as_deref_mut() {
            surface(self, chunk, output);
        }
        let Some(mask) = mask.filter(|mask| !mask.is_empty()) else {
            return Ok(());
        };
        let carver = Carve::new(source)?;
        if let Some(output) = offsets {
            carver.apply(self, density, chunk, fluids, mask, |index, level| {
                mark(output, index, level);
            })
        } else {
            carver.apply(self, density, chunk, fluids, mask, |_, _| {})
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "Three local coordinates fit in 12 bits"
)]
fn mark(offsets: &mut Offsets, index: usize, level: usize) {
    let (x, y, z) = (index % 16, level % 16, index / 16);
    offsets[level / 16].push((x | (y << 4) | (z << 8)) as u16);
}

// NoiseBasedChunkGenerator.doFill visits Z outermost, then X, then Y descending.
fn initial(flags: &[bool], offsets: &mut Offsets) {
    for index in 0..AREA {
        for level in (0..HEIGHT).rev() {
            if flags[level * AREA + index] {
                mark(offsets, index, level);
            }
        }
    }
}

// MaterialSystem applies rules to the solids in X/Z order. Existing fluids
// already have their positions recorded by the noise fill above.
fn surface(scratch: &Scratch, chunk: &Chunk, offsets: &mut Offsets) {
    for x in 0..16 {
        for z in 0..16 {
            let index = z * 16 + x;
            for level in (0..HEIGHT).rev() {
                if chunk.updates[level * AREA + index]
                    && scratch.columns[index][level] == Substance::Solid
                {
                    mark(offsets, index, level);
                }
            }
        }
    }
}

struct Carve<'a> {
    source: &'a Terrain,
    soil: [StateId; 2],
}

impl<'a> Carve<'a> {
    fn new(source: &'a Terrain) -> Result<Self, Error> {
        let state = |name| {
            source
                .blocks
                .default_state(name)
                .ok_or(Error::Missing(name))
        };
        Ok(Self {
            source,
            soil: [state("grass_block")?, state("mycelium")?],
        })
    }

    fn apply(
        &self,
        scratch: &mut Scratch,
        density: &Sampler<'_>,
        chunk: &mut Chunk,
        fluids: &mut Aquifer<'_>,
        mask: &CarvingMask,
        mut record: impl FnMut(usize, usize),
    ) -> Result<(), Error> {
        // CarvingMask visits increasing runs of set bits in X/Z columns.
        // Each run is carved from top to bottom, including pre-existing fluids.
        for x in 0..16 {
            for z in 0..16 {
                let index = z * 16 + x;
                let [wx, wz] = world_position(chunk.position, index);
                let carved = |level| mask.contains([wx, y_at(level), wz]);
                let mut end = 0;
                while end < HEIGHT {
                    if !carved(end) {
                        end += 1;
                        continue;
                    }
                    let start = end;
                    end += 1;
                    while end < HEIGHT && carved(end) {
                        end += 1;
                    }
                    let mut exposed = false;
                    for level in (start..end).rev() {
                        let slot = level * AREA + index;
                        let original = chunk.blocks[slot];
                        if original == self.source.bedrock {
                            continue;
                        }
                        exposed |= self.soil.contains(&original);
                        let (cut, update) = fluids.sample([wx, y_at(level), wz], 0.0)?;
                        let state = match cut {
                            Substance::Solid => continue,
                            Substance::Air => self.source.air,
                            Substance::Water => self.source.water,
                            Substance::Lava => self.source.lava,
                        };
                        chunk.blocks[slot] = state;
                        if update {
                            chunk.updates[slot] = true;
                            record(index, level);
                        }
                        if exposed && level > 0 && chunk.blocks[slot - AREA] == self.source.dirt {
                            let below = slot - AREA;
                            let top =
                                self.top(scratch, density, chunk, below, cut != Substance::Air)?;
                            chunk.blocks[below] = top;
                            if top == self.source.water || top == self.source.lava {
                                chunk.updates[below] = true;
                                record(index, level - 1);
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn top(
        &self,
        scratch: &mut Scratch,
        density: &Sampler<'_>,
        chunk: &Chunk,
        slot: usize,
        wet: bool,
    ) -> Result<StateId, Error> {
        let index = slot % AREA;
        let [x, z] = world_position(chunk.position, index);
        let y = y_at(slot / AREA);
        let rules = self.source.materials.column(
            density,
            [x, z],
            gradient(&scratch.tops, index),
            &mut scratch.cache,
        );
        Ok(rules.state(Solid {
            at: [x, y, z],
            biome: chunk.biomes[slot],
            water: wet.then_some(y + 1),
            above: 1,
            below: 1,
        })?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crabgen_data::DataPack;

    #[test]
    fn fill_order_and_packed_coordinates_are_distinct() {
        let mut flags = vec![false; VOLUME];
        for (column, level) in [(19, 17), (19, 18), (32, 31), (15, 17), (255, 383)] {
            flags[level * AREA + column] = true;
        }
        let mut offsets = Offsets::default();
        initial(&flags, &mut offsets);
        mark(&mut offsets, 19, 18);
        assert_eq!(offsets[1], [0x01f, 0x123, 0x113, 0x2f0, 0x123]);
        assert_eq!(offsets[23], [0xfff]);
        assert_eq!(offsets.iter().map(Vec::len).sum::<usize>(), 6);
    }

    #[test]
    #[ignore = "requires CRABGEN_DATA_263 with reports"]
    fn supplied_biomes_reproduce_overlapping_fluid_and_carver_requests() {
        let path = std::path::PathBuf::from(std::env::var_os("CRABGEN_DATA_263").unwrap());
        let pack = DataPack::open_for(path, "26.3").unwrap();
        let source = Terrain::overworld(&pack, 12345).unwrap();
        let mut worker = source.worker();
        let position = [1036, 1016];
        let (chunk, marks) = worker.with_updates(position, None).unwrap();
        assert_eq!(marks.iter().map(Vec::len).sum::<usize>(), 2080);
        assert_eq!(chunk.updates.iter().filter(|&&flag| flag).count(), 1415);
        assert_eq!(marks[4].len(), 1941);
        assert_eq!((marks[4][0], marks[4][1664]), (153, 153));
        let flags_only = worker.generate_terrain(position).unwrap();
        assert_eq!(flags_only.blocks, chunk.blocks);
        assert_eq!(flags_only.updates, chunk.updates);
        let structures = worker
            .with_structures(position, &Beardifier::default())
            .unwrap();
        assert_eq!(structures.blocks, chunk.blocks);
        assert_eq!(structures.updates, chunk.updates);
        assert!(matches!(
            worker.from_biomes(position, vec![], None),
            Err(Error::BiomeCount(0))
        ));
        assert!(matches!(
            worker.from_biomes([i32::MAX, 0], chunk.biomes.clone(), None),
            Err(Error::Carvers(_))
        ));
        let (other, ordered) = worker
            .from_biomes(position, chunk.biomes, Some(&Beardifier::default()))
            .unwrap();
        assert_eq!(chunk.blocks, other.blocks);
        assert_eq!(chunk.updates, other.updates);
        assert_eq!(marks, ordered);
    }
}
