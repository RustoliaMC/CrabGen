//! Block ordering, two processor passes, local palette draws and effects.

use super::{
    Bounds, Effect, Error, Info, LegacyRandom, Mirror, OreWorld, PaletteSource, Placement, Pos,
    Prepared, Processor, Random, RandomSource, Rotation, Settings, StateId, Tag, TagType,
    Transform, coordinate_seed, decoration, states, variant,
};
use std::collections::BTreeSet;

pub(super) fn inside(clip: Option<Bounds>, at: Pos) -> bool {
    clip.is_none_or(|bounds| (0..3).all(|i| (bounds.min[i]..=bounds.max[i]).contains(&at[i])))
}

impl Prepared {
    /// Place a processor-free sulfur spring template at an already rotated
    /// origin. The caller selects the resource, rotation and translation.
    ///
    /// # Errors
    /// Propagates invalid inputs, unavailable world data and failed updates.
    pub fn place_feature<W: OreWorld>(
        &self,
        world: &mut W,
        origin: Pos,
        rotation: Rotation,
        random: &mut Random,
        sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        self.place(
            world,
            Settings {
                transform: Transform {
                    origin,
                    rotation,
                    ..Transform::default()
                },
                clip: None,
                palette: PaletteSource::Decoration,
                waterlogging: true,
                ignore_entities: false,
                known_shape: false,
            },
            random,
            &mut [],
            sink,
        )
    }

    /// Visit selected template blocks, run processors, then apply live writes
    /// and immediate effects. The return value reports a nonempty input.
    ///
    /// # Errors
    /// Stops on invalid palette data, unsupported entities, processor errors
    /// or missing context. No writes, effects or draws are rolled back.
    pub fn place<W: OreWorld>(
        &self,
        world: &mut W,
        settings: Settings,
        random: &mut Random,
        processors: &mut [&mut dyn Processor<W>],
        sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
    ) -> Result<bool, Error> {
        self.place_inner(world, settings, random, processors, sink, false)
    }

    pub(crate) fn place_inner<W: OreWorld>(
        &self,
        world: &mut W,
        settings: Settings,
        random: &mut Random,
        processors: &mut [&mut dyn Processor<W>],
        mut sink: impl FnMut(&mut W, Effect) -> Result<(), Error>,
        pool: bool,
    ) -> Result<bool, Error> {
        let mut placement = Placement {
            template: self,
            world,
            random,
            settings,
            sink: &mut sink,
        };
        let count = i32::try_from(self.order.len()).map_err(|_| Error::Field("palette count"))?;
        let palette = if settings.palette == PaletteSource::Decoration {
            placement.random.next_int_bound(count)?
        } else {
            let [x, y, z] = settings.transform.origin;
            LegacyRandom::new(coordinate_seed(x, y, z)).next_int_bound(count)?
        };
        if self.template.blocks().is_empty()
            && (settings.ignore_entities || self.template.entities().is_empty())
        {
            return Ok(false);
        }
        let index = usize::try_from(palette).map_err(|_| Error::Field("palette index"))?;
        let processed = placement.process(index, processors)?;
        placement.apply(processed)?;
        if !settings.ignore_entities {
            placement.entities(pool)?;
        }
        Ok(true)
    }
}

impl<W: OreWorld, F: FnMut(&mut W, Effect) -> Result<(), Error>> Placement<'_, W, F> {
    fn process(
        &self,
        index: usize,
        processors: &mut [&mut dyn Processor<W>],
    ) -> Result<Vec<Info>, Error> {
        let template = &self.template.template;
        let palette = &template.palettes()[index];
        let order = &self.template.order[index];
        let clip_early = !processors.iter().any(|p| p.entire_piece());
        let mut originals = Vec::new();
        let mut result = Vec::with_capacity(order.len());
        'blocks: for &slot in order {
            let source = &template.blocks()[slot];
            let at = self.settings.transform.block(source.position)?;
            if clip_early && !inside(self.settings.clip, at) {
                continue;
            }
            let mut current = Info {
                at,
                state: palette[source.palette_index],
                nbt: source.nbt.clone(),
            };
            if !processors.is_empty() {
                let original = Info {
                    at: source.position,
                    ..current.clone()
                };
                for processor in &mut *processors {
                    if !processor.process(self.world, &self.settings, &original, &mut current)? {
                        continue 'blocks;
                    }
                }
                originals.push(original);
            }
            result.push(current);
        }
        for processor in processors {
            processor.finish(self.world, &self.settings, &originals, &mut result)?;
        }
        Ok(result)
    }

    fn apply(&mut self, blocks: Vec<Info>) -> Result<(), Error> {
        let mut placed = Vec::with_capacity(blocks.len());
        let mut sources = BTreeSet::new();
        let mut pending = Vec::new();
        let variant = variant(self.settings.transform);
        let catalog = &self.template.catalog;
        for block in blocks {
            let at = block.at;
            if !inside(self.settings.clip, at) {
                continue;
            }
            // The shape pass can visit a neighbor and inspect its support.
            if at
                .into_iter()
                .any(|v| !(-31_000_000..=31_000_000).contains(&v))
            {
                return Err(Error::Field("position"));
            }
            let state = self
                .template
                .transforms
                .get(&block.state)
                .ok_or(Error::Transform(block.state))?[variant];
            let original = if self.settings.waterlogging {
                Some(self.read(at)?)
            } else {
                None
            };
            if block.nbt.is_some() {
                self.world.set_block(at, catalog.barrier)?;
            }
            self.world.set_block(at, state)?;
            placed.push((at, block.nbt.is_some()));
            if let Some(mut nbt) = block.nbt {
                let info = catalog.states.get(state)?;
                if catalog.loot.contains(&info.default) {
                    nbt.insert("LootTableSeed".into(), Tag::Long(self.random.next_long()));
                }
                (self.sink)(
                    self.world,
                    Effect::BlockEntity {
                        at,
                        state,
                        nbt: Box::new(nbt),
                    },
                )?;
            }
            if let Some(previous) = original {
                if self.source(state)? {
                    sources.insert(at);
                } else if let Some(logged) = catalog.neighbor(state)?.logged {
                    if self.source(previous)? {
                        if catalog.states.get(previous)?.has(states::WATER_SOURCE) {
                            self.waterlog(at, logged)?;
                        }
                    } else {
                        pending.push(at);
                    }
                }
            }
        }
        self.restore_water(&sources, pending)?;
        if !self.settings.known_shape {
            self.edge_shapes(&placed)?;
        }
        for (at, changed) in placed {
            if !self.settings.known_shape {
                let state = self.neighbor_shapes(at)?;
                (self.sink)(self.world, Effect::Neighbors { at, state })?;
            }
            if changed {
                (self.sink)(self.world, Effect::Changed(at))?;
            }
        }
        Ok(())
    }

    pub(super) fn read(&self, at: Pos) -> Result<StateId, Error> {
        self.world
            .block(at)
            .ok_or_else(|| decoration::Error::MissingBlock(at).into())
    }

    pub(super) fn source(&self, state: StateId) -> Result<bool, Error> {
        let catalog = &self.template.catalog;
        Ok(state == catalog.lava || catalog.states.get(state)?.has(states::WATER_SOURCE))
    }

    fn entities(&mut self, pool: bool) -> Result<(), Error> {
        let transform = self.settings.transform;
        for entity in self.template.template.entities() {
            let anchor = transform.block(entity.block_position)?;
            if !inside(self.settings.clip, anchor) {
                continue;
            }
            let mut nbt = entity.nbt.clone();
            let id = nbt
                .get("id")
                .and_then(Tag::as_str)
                .ok_or(Error::Field("entity id"))?;
            let finalize = match id {
                "minecraft:villager" | "minecraft:zombie_villager" => true,
                "minecraft:cushion" | "minecraft:armor_stand" if pool => false,
                "minecraft:iron_golem"
                | "minecraft:allay"
                | "minecraft:cat"
                | "minecraft:horse"
                | "minecraft:sheep"
                | "minecraft:cow"
                | "minecraft:pig"
                | "minecraft:hoglin"
                | "minecraft:piglin"
                | "minecraft:piglin_brute"
                | "minecraft:camel"
                    if pool =>
                {
                    true
                }
                _ => return Err(Error::Entity(id.into())),
            };
            let position = transform.point(entity.position)?;
            nbt.insert(
                "Pos".into(),
                Tag::List(TagType::Double, position.map(Tag::Double).to_vec()),
            );
            nbt.remove("UUID");
            if nbt.contains_key("block_pos") {
                nbt.insert("block_pos".into(), Tag::IntArray(anchor.to_vec()));
            }
            let rotation = nbt.entry("Rotation".into()).or_insert_with(|| {
                Tag::List(TagType::Float, vec![Tag::Float(0.0), Tag::Float(0.0)])
            });
            let Tag::List(TagType::Float, values) = rotation else {
                return Err(Error::Field("entity rotation"));
            };
            let [Tag::Float(yaw), Tag::Float(_)] = values.as_mut_slice() else {
                return Err(Error::Field("entity rotation"));
            };
            *yaw = entity_yaw(transform, *yaw);
            let nbt = Box::new(nbt);
            let effect = if pool {
                Effect::PoolEntity {
                    anchor,
                    nbt,
                    finalize,
                }
            } else {
                Effect::Entity { anchor, nbt }
            };
            (self.sink)(self.world, effect)?;
        }
        Ok(())
    }
}

// Both rotate and mirror wrap the loaded angle independently. A 180°
// input therefore also contributes a full negative turn in the delta.
fn entity_yaw(transform: Transform, angle: f32) -> f32 {
    let mut wrapped = angle % 360.0;
    if wrapped >= 180.0 {
        wrapped -= 360.0;
    } else if wrapped < -180.0 {
        wrapped += 360.0;
    }
    let mirrored = match transform.mirror {
        Mirror::None => wrapped,
        Mirror::FrontBack => -wrapped,
        Mirror::LeftRight => 180.0 - wrapped,
    };
    let rotation = match transform.rotation {
        Rotation::None => 0.0,
        Rotation::Clockwise90 => 90.0,
        Rotation::Clockwise180 => 180.0,
        Rotation::Counterclockwise90 => 270.0,
    };
    wrapped + rotation + (mirrored - angle)
}
