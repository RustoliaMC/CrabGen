//! Mob equipment for new chunks at the saved local difficulty.
mod choices;
#[cfg(test)]
mod tests;

use super::Difficulty;
use choices::Kind;
use crabgen_nbt::{Compound, Tag};
use crabgen_worldgen::random::{InvalidBound, RandomSource};

/// Raw armor rolled before enchantments, in head-to-feet order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Armor {
    tier: Tier,
    slots: [bool; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tier {
    Leather,
    Copper,
    Gold,
    Chainmail,
    Iron,
    Diamond,
}

impl Tier {
    fn material(self) -> (&'static str, i32) {
        match self {
            Self::Leather => ("leather", 15),
            Self::Copper => ("copper", 8),
            Self::Gold => ("golden", 25),
            Self::Chainmail => ("chainmail", 12),
            Self::Iron => ("iron", 9),
            Self::Diamond => ("diamond", 10),
        }
    }
}

impl Armor {
    pub(crate) fn gold(slots: [bool; 4]) -> Self {
        Self {
            tier: Tier::Gold,
            slots,
        }
    }

    pub(crate) fn draw(
        difficulty: Difficulty,
        random: &mut impl RandomSource,
    ) -> Result<Option<Self>, InvalidBound> {
        if random.next_float() >= 0.15 * difficulty.multiplier() {
            return Ok(None);
        }
        let mut tier = random.next_int_bound(3)?;
        for _ in 0..3 {
            tier += i32::from(random.next_float() < 0.1087);
        }
        let tier = match tier {
            0 => Tier::Leather,
            1 => Tier::Copper,
            2 => Tier::Gold,
            3 => Tier::Chainmail,
            4 => Tier::Iron,
            _ => Tier::Diamond,
        };
        let mut slots = [true, false, false, false];
        let stop = if difficulty.base() == Difficulty::Hard {
            0.1
        } else {
            0.25
        };
        for slot in slots.iter_mut().skip(1) {
            if random.next_float() < stop {
                break;
            }
            *slot = true;
        }
        Ok(Some(Self { tier, slots }))
    }

    /// Populate the equipment compound before applying enchantments.
    pub fn equip(self, equipment: &mut Compound) {
        let (material, _) = self.tier.material();
        let names = ["helmet", "chestplate", "leggings", "boots"];
        for ((worn, slot), item) in self.slots.into_iter().zip(SLOTS).zip(names) {
            if worn {
                let id = format!("minecraft:{material}_{item}");
                equipment.insert(
                    slot.into(),
                    Tag::Compound(Compound::from([
                        ("id".into(), Tag::String(id)),
                        ("count".into(), Tag::Int(1)),
                    ])),
                );
            }
        }
    }
}

const SLOTS: [&str; 4] = ["head", "chest", "legs", "feet"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Upgrade {
    kind: Kind,
    levels: [u8; 8],
}

impl Upgrade {
    fn roll(
        kind: Kind,
        value: i32,
        difficulty: Difficulty,
        random: &mut impl RandomSource,
    ) -> Result<Self, InvalidBound> {
        // by_cost_with_difficulty uses an inclusive draw even at zero span.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "Stock truncates the nonnegative cost span in 0..=14"
        )]
        let span = (17.0 * difficulty.multiplier()) as i32;
        let mut cost = 5 + random.next_int_bound(span + 1)?;
        let bound = value / 4 + 1;
        cost += 1 + random.next_int_bound(bound)? + random.next_int_bound(bound)?;
        let spread = (random.next_float() + random.next_float() - 1.) * 0.15;
        #[expect(clippy::cast_precision_loss, reason = "stock base costs are in 6..=32")]
        let base = cost as f32;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "positive stock cost cannot exceed 37"
        )]
        let mut cost = (base + base * spread).round() as i32;
        let mut levels = [0; 8];
        let mut choices = kind.choices(cost);
        let mut first = true;
        while !choices.is_empty() {
            let total = choices.iter().map(|c| c.weight).sum();
            let mut draw = random.next_int_bound(total)?;
            let Some(&selected) = choices.iter().find(|candidate| {
                draw -= candidate.weight;
                draw < 0
            }) else {
                break;
            };
            levels[selected.index] = selected.level;
            if selected.compatibility == 0 {
                choices.retain(|choice| choice.index != selected.index);
            } else {
                choices.retain(|choice| choice.compatibility & selected.compatibility == 0);
            }
            if !first {
                cost /= 2;
            }
            first = false;
            if random.next_int_bound(50)? > cost {
                break;
            }
        }
        Ok(Self { kind, levels })
    }

    fn levels(self) -> Compound {
        self.kind
            .rules()
            .iter()
            .zip(self.levels)
            .filter(|(_, level)| *level > 0)
            .map(|(rule, level)| {
                (
                    format!("minecraft:{}", rule.name),
                    Tag::Int(i32::from(level)),
                )
            })
            .collect()
    }
}

/// Enchantments rolled by the region stream for an existing equipment set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Enchantments {
    hand: Option<Upgrade>,
    armor: [Option<Upgrade>; 4],
}

impl Enchantments {
    pub(crate) fn draw(
        difficulty: Difficulty,
        hand: Option<&str>,
        armor: Option<Armor>,
        random: &mut impl RandomSource,
    ) -> Result<Self, InvalidBound> {
        let mut result = Self::default();
        let multiplier = difficulty.multiplier();
        if let Some((kind, value)) = hand.and_then(Kind::tool)
            && random.next_float() < 0.25 * multiplier
        {
            result.hand = Some(Upgrade::roll(kind, value, difficulty, random)?);
        }
        if let Some(armor) = armor {
            // EquipmentSlot.VALUES visits armor in reverse of the population order.
            let (_, value) = armor.tier.material();
            for ((output, worn), kind) in result
                .armor
                .iter_mut()
                .zip(armor.slots)
                .zip(Kind::ARMOR)
                .rev()
            {
                if worn && random.next_float() < 0.5 * multiplier {
                    *output = Some(Upgrade::roll(kind, value, difficulty, random)?);
                }
            }
        }
        Ok(result)
    }

    /// Add the enchantment component to the corresponding vanilla item stacks.
    /// Returns `None` when an enchanted stack is missing or malformed.
    pub fn apply(self, equipment: &mut Compound) -> Option<()> {
        let stacks =
            std::iter::once(("mainhand", self.hand)).chain(SLOTS.into_iter().zip(self.armor));
        for (slot, upgrade) in stacks {
            if let Some(upgrade) = upgrade {
                let Tag::Compound(stack) = equipment.get_mut(slot)? else {
                    return None;
                };
                let components = Compound::from([(
                    "minecraft:enchantments".into(),
                    Tag::Compound(upgrade.levels()),
                )]);
                stack.insert("components".into(), Tag::Compound(components));
            }
        }
        Some(())
    }
}
