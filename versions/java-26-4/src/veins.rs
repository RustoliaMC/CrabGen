//! Java 26.4 Overworld ore-vein material overrides.
//!
//! Apply these rules after bedrock and before surface or underground
//! materials. They operate on solid terrain selected by the caller.

use crabgen_worldgen::random::{PositionalRandom, RandomSource, Xoroshiro, XoroshiroFactory};

/// Material returned by the vanilla copper or iron vein rule.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Material {
    /// Copper ore embedded in granite.
    CopperOre,
    /// Solid block of raw copper.
    RawCopperBlock,
    /// Copper vein filler.
    Granite,
    /// Iron ore embedded in tuff.
    DeepslateIronOre,
    /// Solid block of raw iron.
    RawIronBlock,
    /// Iron vein filler.
    Tuff,
}

impl Material {
    /// Namespaced block ID for palette lookup.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::CopperOre => "minecraft:copper_ore",
            Self::RawCopperBlock => "minecraft:raw_copper_block",
            Self::Granite => "minecraft:granite",
            Self::DeepslateIronOre => "minecraft:deepslate_iron_ore",
            Self::RawIronBlock => "minecraft:raw_iron_block",
            Self::Tuff => "minecraft:tuff",
        }
    }
}

/// Immutable positional random factory shared by both Overworld vein rules.
#[derive(Clone, Copy, Debug)]
pub struct OreVeins {
    random: XoroshiroFactory,
}

impl OreVeins {
    /// Derives the `minecraft:ore` stream from the signed world seed.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        let random = Xoroshiro::new(seed)
            .fork_positional()
            .by_name("minecraft:ore")
            .fork_positional();
        Self { random }
    }

    /// Selects a material at absolute block coordinates `[x, y, z]`.
    ///
    /// Provide the sampled `overworld/ore_vein` functions. Use `iron_density`
    /// for Y in `-60..-8` or `copper_density` for Y in `0..50` along with
    /// `richness` and `gap`. A `None` result continues to the next rule.
    ///
    /// ```
    /// use crabgen_java_26_4::veins::{Material, OreVeins};
    ///
    /// let veins = OreVeins::new(12345);
    /// assert_eq!(
    ///     veins.material([16273, 37, 16500], 0.7, 0.3, -1.0),
    ///     Some(Material::RawCopperBlock),
    /// );
    /// ```
    #[must_use]
    pub fn material(self, at: [i32; 3], density: f32, richness: f32, gap: f32) -> Option<Material> {
        self.material_with(at, density, || (richness, gap))
    }

    /// Like [`Self::material`], sampling `(richness, gap)` only after the
    /// position passes both the density and first random checks.
    #[must_use]
    pub fn material_with(
        self,
        [x, y, z]: [i32; 3],
        density: f32,
        sample: impl FnOnce() -> (f32, f32),
    ) -> Option<Material> {
        if density <= 0.0 {
            return None;
        }

        // These disjoint intervals come from the two 26.4 density graphs.
        let (ore, raw, filler) = match y {
            -60..=-9 => (
                Material::DeepslateIronOre,
                Material::RawIronBlock,
                Material::Tuff,
            ),
            0..=49 => (
                Material::CopperOre,
                Material::RawCopperBlock,
                Material::Granite,
            ),
            _ => return None,
        };
        let mut random = self.random.at(x, y, z);
        // OreVeinRule admits equality for density only. The remaining
        // comparisons are strict, including the sign test on the gap.
        if random.next_float() > density {
            return None;
        }
        let (richness, gap) = sample();
        if random.next_float() < richness && gap < 0.0 {
            return Some(if random.next_float() < 0.02 { raw } else { ore });
        }
        Some(filler)
    }
}

#[cfg(test)]
mod tests {
    use super::{Material, OreVeins};
    use crate::density::Router;
    use crabgen_data::DataPack;

    #[test]
    fn equality_and_adjacent_floats_follow_java() {
        // The first two draws from the stock probe's synthetic cases.
        let at = [16272, -60, 16496];
        let density = f32::from_bits(0x3f30_eaea);
        let richness = f32::from_bits(0x3f74_e56f);
        let veins = OreVeins::new(12345);
        let ore = Some(Material::DeepslateIronOre);
        let filler = Some(Material::Tuff);
        assert_eq!(veins.material(at, density.next_down(), 1.0, -1.0), None);
        assert_eq!(veins.material(at, density, 1.0, -1.0), ore);
        assert_eq!(veins.material(at, 1.0, richness, -1.0), filler);
        assert_eq!(veins.material(at, 1.0, richness.next_up(), -1.0), ore);
        assert_eq!(veins.material(at, 1.0, 1.0, -0.0), filler);
        assert_eq!(veins.material(at, 1.0, 1.0, 0.0_f32.next_up()), filler);
        assert_eq!(veins.material(at, 1.0, 1.0, 0.0_f32.next_down()), ore);
    }

    #[test]
    fn samples_are_lazy_and_y_ranges_disjoint() {
        let veins = OreVeins::new(12345);
        let unexpected = || panic!("rejected position should not need richness or gap");
        for y in [-61, -8, -1, 50] {
            assert_eq!(veins.material_with([0, y, 0], 1.0, unexpected), None);
        }
        assert_eq!(veins.material_with([0, 0, 0], 0.0, unexpected), None);
        assert_eq!(
            veins.material_with([16272, -60, 16496], 0.1, unexpected),
            None
        );
        for (y, material) in [
            (-60, Material::Tuff),
            (-9, Material::Tuff),
            (0, Material::Granite),
            (49, Material::Granite),
        ] {
            assert_eq!(
                veins.material_with([0, y, 0], 1.0, || (0.0, -1.0)),
                Some(material)
            );
        }
    }

    #[test]
    fn raw_blocks_use_the_third_draw_independently_per_position() {
        let veins = OreVeins::new(12345);
        for _ in 0..2 {
            for (at, material) in [
                ([16273, 37, 16500], Material::RawCopperBlock),
                ([16624, -9, 16209], Material::RawIronBlock),
                ([16272, 37, 16497], Material::CopperOre),
                ([16624, -12, 16209], Material::DeepslateIronOre),
            ] {
                assert_eq!(veins.material(at, 0.7, 0.3, -1.0), Some(material));
            }
        }
    }

    #[test]
    #[ignore = "requires verified local data and VeinVectors output from docs/project/veins.md"]
    fn stock_material_rule_and_inputs() {
        let data = DataPack::open(std::env::var_os("CRABGEN_DATA").unwrap()).unwrap();
        let reference =
            std::fs::read_to_string(std::env::var_os("CRABGEN_VEINS").unwrap()).unwrap();
        let mut lines = reference.lines().peekable();
        let mut grid = 0;
        let mut synthetic = 0;
        while let Some(first) = lines.peek() {
            let seed = first
                .split_ascii_whitespace()
                .nth(1)
                .unwrap()
                .parse::<i64>()
                .unwrap();
            let router = Router::overworld(&data, seed).unwrap();
            let sampler = router.volume_sampler();
            let veins = OreVeins::new(seed);
            while let Some(line) = lines.peek() {
                let mut fields = line.split_ascii_whitespace();
                let kind = fields.next().unwrap();
                if fields.next().unwrap().parse::<i64>().unwrap() != seed {
                    break;
                }
                let at = std::array::from_fn(|_| fields.next().unwrap().parse().unwrap());
                let [density, richness, gap] = std::array::from_fn(|_| {
                    f32::from_bits(u32::from_str_radix(fields.next().unwrap(), 16).unwrap())
                });
                if kind == "grid" {
                    let key = if at[1] < 0 {
                        "iron_density"
                    } else {
                        "copper_density"
                    };
                    for (field, value) in [(key, density), ("richness", richness), ("gap", gap)] {
                        let name = format!("minecraft:overworld/ore_vein/{field}");
                        let computed = sampler.named(&name, at).unwrap();
                        assert_eq!(computed.to_bits(), value.to_bits(), "{field} at {line}");
                    }
                    grid += 1;
                } else {
                    assert_eq!(kind, "test");
                    synthetic += 1;
                }
                let actual = veins.material(at, density, richness, gap);
                assert_eq!(
                    actual.map_or("-", Material::id),
                    fields.next().unwrap(),
                    "{line}"
                );
                assert!(fields.next().is_none());
                lines.next();
            }
        }
        assert_eq!((grid, synthetic), (172_032, 192));
    }
}
