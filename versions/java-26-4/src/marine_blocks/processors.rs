//! Ocean ruin decay and capped archaeology over the complete post-ignore list.

use super::{
    Archaeology, Error, Info, LegacyRandom, OreWorld, Processor, RandomSource, Settings,
    coordinate_seed,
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
        crate::template_blocks::archaeology::capped(
            settings,
            current,
            self.rules.seed,
            5,
            self.rules.replacement,
            self.rules.table,
            |state| Ok(state == self.rules.source),
        )
    }
}
