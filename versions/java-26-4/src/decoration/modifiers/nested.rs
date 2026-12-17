//! Additional placement patterns used inside configured features.

use super::{
    BlockRegistry, Chain, Count, Error, Modifier, Modifiers, PlacementContext, Random, Traversal,
    Value,
};

/// An inline or registry-backed placement without chunk reseeding.
#[derive(Debug)]
pub(crate) struct Nested(Chain);

impl Nested {
    pub(crate) fn compile(
        value: &Value,
        id: String,
        blocks: &BlockRegistry,
    ) -> Result<Self, Error> {
        let chain = Chain::compile(value, id, 0, Some(blocks))?;
        let list = chain
            .modifiers
            .as_ref()
            .map_err(|_| Error::Field("nested placement"))?;
        if list.iter().any(|m| matches!(m, Modifier::Biome)) {
            // The game has no top-level feature reference in these contexts.
            return Err(Error::Field("biome filter in nested placement"));
        }
        Ok(Self(chain))
    }

    pub(crate) fn run<C: PlacementContext, E: From<Error>>(
        &self,
        catalog: &Modifiers,
        context: &mut C,
        at: [i32; 3],
        random: &mut Random,
        mut place: impl FnMut(&mut C, &str, [i32; 3], &mut Random) -> Result<bool, E>,
    ) -> Result<bool, E> {
        let list = self
            .0
            .modifiers
            .as_ref()
            .map_err(|_| Error::Field("nested placement"))?;
        Traversal {
            chain: &self.0,
            catalog,
            context,
        }
        .visit(list, at, random, &mut place)
    }
}

impl Modifiers {
    pub(crate) fn roots(&self) -> Result<impl Iterator<Item = &str>, Error> {
        if self.full.is_none() {
            return Err(Error::Field("nested features need full placement context"));
        }
        Ok(self.chains.values().map(|chain| chain.feature.as_str()))
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "stock random chance is a float"
)]
pub(super) fn chance(value: &Value) -> Result<f32, Error> {
    value
        .as_f64()
        .filter(|n| (0.0..=1.0).contains(n))
        .map(|n| n as f32)
        .ok_or(Error::Field("random chance"))
}

pub(super) enum Pattern {
    Repeat(i32),
    Faces([i32; 3]),
}

#[derive(Debug)]
pub(super) struct Cuboid {
    horizontal: Count,
    vertical: Count,
}

impl Cuboid {
    pub(super) fn parse(value: &Value) -> Result<Self, Error> {
        let horizontal = Count::parse(&value["xz_size"])?;
        let vertical = Count::parse(&value["y_size"])?;
        if horizontal.max() > 6
            || vertical.max() > 6
            || value["include_edges"] != false
            || value["include_interior"] != false
        {
            return Err(Error::Field("cuboid"));
        }
        Ok(Self {
            horizontal,
            vertical,
        })
    }

    pub(super) fn sample(&self, random: &mut Random) -> Result<Pattern, Error> {
        // The Java modifier draws Y before the independent X and Z sizes.
        let y = self.vertical.sample(random)?;
        let x = self.horizontal.sample(random)?;
        let z = self.horizontal.sample(random)?;
        Ok(Pattern::Faces([x, y, z]))
    }
}

// Coral cuboids include the six open faces, excluding edges, corners and
// interior cells. No RNG draws are consumed by walking these positions.
pub(super) fn faces(origin: [i32; 3], size: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
    let [width, height, depth] = size;
    (0..width).flat_map(move |x| {
        (0..height).flat_map(move |y| {
            (0..depth).filter_map(move |z| {
                let boundary = [x, y, z]
                    .into_iter()
                    .zip(size)
                    .filter(|&(d, n)| d == 0 || d == n - 1)
                    .count();
                (boundary == 1).then_some([origin[0] + x, origin[1] + y, origin[2] + z])
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cuboid_faces_exclude_edges_in_x_y_z_order() {
        let positions = faces([0; 3], [4, 5, 6]).collect::<Vec<_>>();
        assert_eq!(positions.len(), 2 * (2 * 3 + 2 * 4 + 3 * 4));
        assert_eq!(positions[0], [0, 1, 1]);
        assert_eq!(positions.last(), Some(&[3, 3, 4]));
        assert!(positions.is_sorted());
        assert!(!positions.contains(&[1, 1, 1]));
        assert!(!positions.contains(&[0, 0, 2]));
    }
}
