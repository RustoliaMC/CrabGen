//! Ocean ruin decay and capped archaeology over the complete post-ignore list.

use super::{
    Archaeology, Compound, Error, Info, LegacyRandom, OreWorld, PositionalRandom, Processor,
    RandomSource, Settings, Tag, coordinate_seed,
};

pub(super) struct Decay {
    rules: Archaeology,
    integrity: f32,
}

impl Decay {
    pub(super) fn new(rules: Archaeology, integrity: f32) -> Self {
        Self { rules, integrity }
    }
}

impl<W: OreWorld> Processor<W> for Decay {
    fn entire_piece(&self) -> bool {
        true
    }

    fn process(
        &mut self,
        _: &W,
        _: &Settings,
        _: &Info,
        current: &mut Info,
    ) -> Result<bool, Error> {
        let [x, y, z] = current.at;
        Ok(LegacyRandom::new(coordinate_seed(x, y, z)).next_float() <= self.integrity)
    }

    fn finish(
        &mut self,
        _: &W,
        settings: &Settings,
        _: &[Info],
        current: &mut Vec<Info>,
    ) -> Result<(), Error> {
        let [x, y, z] = settings.transform.origin;
        let mut random = LegacyRandom::new(self.rules.seed)
            .fork_positional()
            .at(x, y, z);
        let mut order: Vec<_> = (0..current.len()).collect();
        for i in (1..order.len()).rev() {
            let bound = i32::try_from(i + 1).map_err(|_| Error::Field("ruin size"))?;
            let j = usize::try_from(random.next_int_bound(bound)?)
                .map_err(|_| Error::Field("shuffle"))?;
            order.swap(i, j);
        }
        let mut remaining = 5;
        for index in order {
            let block = &mut current[index];
            if block.state != self.rules.source {
                continue;
            }
            let [x, y, z] = block.at;
            let seed = LegacyRandom::new(coordinate_seed(x, y, z)).next_long();
            block.state = self.rules.replacement;
            block.nbt = Some(Compound::from([
                ("LootTable".into(), Tag::String(self.rules.table.into())),
                ("LootTableSeed".into(), Tag::Long(seed)),
            ]));
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
        Ok(())
    }
}
