//! Generation height maps and ruin floor checks.

use super::{
    BTreeSet, Error, Family, HeightSource, OreWorld, Random, RandomSource, Segment, StateId,
    decoration, states,
};

fn height(world: &impl OreWorld, source: HeightSource, column: [i32; 2]) -> Result<i32, Error> {
    world
        .height(source, column)
        .filter(|h| (-64..=320).contains(h))
        .ok_or_else(|| decoration::Error::MissingHeight(source, column).into())
}

impl Segment<'_> {
    pub(super) fn ship_height(
        &self,
        world: &impl OreWorld,
        random: &mut Random,
    ) -> Result<i32, Error> {
        let [left, _, front] = self.transform.origin;
        let [width, rows, length] = self.resource.prepared.size();
        if width > 32 || rows > 32 || length > 32 {
            return Err(Error::Field("ship size"));
        }
        let beached = self.family == Family::Beached;
        let source = if beached {
            HeightSource::WorldSurfaceWg
        } else {
            HeightSource::OceanFloorWg
        };
        let mut sum = 0;
        let mut low = 320;
        // The footprint used here stays unrotated even for a sideways hull.
        for z in front..front + length {
            for x in left..left + width {
                let y = height(world, source, [x, z])?;
                sum += y;
                low = low.min(y);
            }
        }
        Ok(if beached {
            low - rows / 2 - random.next_int_bound(3)?
        } else {
            sum / (width * length)
        })
    }

    pub(super) fn ruin_height(
        &self,
        world: &impl OreWorld,
        ice: &BTreeSet<StateId>,
    ) -> Result<i32, Error> {
        let [left, _, front] = self.transform.origin;
        let template = &self.resource.prepared;
        let bounds = self.transform.bounds(template.size())?;
        let surface = height(world, HeightSource::OceanFloorWg, [left, front])?;
        let mut minimum = surface - 1;
        let mut deep = 0;
        for z in bounds.min[2]..=bounds.max[2] {
            for x in bounds.min[0]..=bounds.max[0] {
                let mut y = surface - 1;
                while y > -63 {
                    let at = [x, y, z];
                    let state = world.block(at).ok_or(decoration::Error::MissingBlock(at))?;
                    let info = template.state_info(state)?;
                    if !info.has(states::AIR | states::WATER) && !ice.contains(&info.default) {
                        break;
                    }
                    y -= 1;
                }
                minimum = minimum.min(y);
                deep += i32::from(y < surface - 3);
            }
        }
        Ok(adjust(
            surface,
            minimum,
            deep,
            bounds.max[0] - bounds.min[0],
        ))
    }
}

fn adjust(surface: i32, minimum: i32, deep: i32, span: i32) -> i32 {
    if surface - 1 - minimum > 2 && deep > span - 2 {
        minimum + 1
    } else {
        surface
    }
}

#[cfg(test)]
mod tests {
    use super::adjust;

    #[test]
    fn both_drop_and_column_thresholds_are_strict() {
        assert_eq!(adjust(60, 57, 15, 15), 60);
        assert_eq!(adjust(60, 56, 13, 15), 60);
        assert_eq!(adjust(60, 56, 14, 15), 57);
    }
}
