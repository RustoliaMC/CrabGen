// Unmodified 26.4 mansion placement on a controlled level.
// Compile with SettlementBlockVectors and TrialBlockVectors.
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import it.unimi.dsi.fastutil.ints.IntArrayList;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.ticks.BlackholeTickAccess;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntitySpawnRequest;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.TagValueOutput;

final class MansionBlockVectors {
    public static void main(String[] args) {
        SettlementBlockVectors.launch(args, (server, rows) -> sample(server, rows, 12345L,
                List.of(new ChunkPos(1656684, -350365), new ChunkPos(494496, 298275))));
    }

    private static void sample(GameTestServer server, ListTag rows, long seed, List<ChunkPos> owners)
            throws Exception {
        var registry = server.registryAccess();
        var templates = server.getStructureTemplateManager();
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var noise = settings.value().noiseSettings();
        var height = LevelHeightAccessor.create(noise.minY(), noise.height());
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var biomes = MultiNoiseBiomeSource.createFromPreset(preset);
        var generator = new NoiseBasedChunkGenerator(biomes, settings);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var state = RandomState.createForTesting(noises, seed, settings.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), biomes, sets);
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var name = Identifier.parse("minecraft:woodland_mansions");
        var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET, name)).value();
        for (var owner : owners) {
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            if (!set.placement().isStructureChunk(context, owner.x(), owner.z())) throw new AssertionError(owner);
            var start = set.tryGenerateStartInChunk(generator, registry, context, owner, height, templates,
                    Level.OVERWORLD, climate);
            if (start == null) throw new AssertionError(owner);
            var structure = start.getStructure();
            int index = 0;
            for (var other : structures) {
                if (other == structure) break;
                if (other.step() == structure.step()) ++index;
            }
            var capture = new Capture(server,start.getBoundingBox().minY());
            var box = start.getBoundingBox();
            var item = new CompoundTag();
            item.putLong("seed", seed);
            item.putString("id", structures.getKey(structure).toString());
            item.putInt("x", owner.x());
            item.putInt("z", owner.z());
            var saved = start.createTag(serialization, owner);
            item.put("saved", saved);
            var targets = new ListTag();
            item.put("targets", targets);
            rows.add(item);
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                    var clip = (BoundingBox) writable.invoke(null, chunk);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, start.getStructure().step().ordinal());
                    int before = random.getCount();
                    long regionSeed = ((long)x << 32) ^ Integer.toUnsignedLong(z);
                    capture.region = new XoroshiroRandomSource(regionSeed);
                    start.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = capture.finish(random, before);
                    target.putLong("regionSeed", regionSeed);
                    target.putInt("x", x);
                    target.putInt("z", z);
                    targets.add(target);
                }
            }
            if (!saved.equals(start.createTag(serialization, owner))) throw new AssertionError("changed start");
        }
    }

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final WorldGenLevel level;
        XoroshiroRandomSource region;
        final int base;
        final Map<BlockPos,BlockEntity> contents = new HashMap<>();
        final List<ChestBlockEntity> markers = new ArrayList<>();
        ListTag entities = new ListTag();
        ListTag defaults = new ListTag();
        ListTag mobs = new ListTag();

        Capture(GameTestServer server, int base) {
            this.base = base;
            var registry = server.registryAccess();
            var biome = registry.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.PLAINS);
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getSeaLevel" -> 63;
                        case "getLevel" -> server.overworld();
                        case "getBiome" -> biome;
                        case "getEntities" -> List.of();
                        case "addFreshEntity" -> true;
                        case "getRandom" -> region;
                        case "getServer" -> server;
                        case "getCurrentDifficultyAt" -> new DifficultyInstance(Difficulty.NORMAL, 0, 0, 0);
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "isClientSide" -> false;
                        case "playSound", "gameEvent", "addParticle" -> null;
                        case "registryAccess" -> registry;
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        case "getBlockTicks", "getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getHeight" -> 384;
                        case "getRawBrightness", "getBrightness", "getMaxLocalRawBrightness" -> 15;
                        case "canSeeSky" -> true;
                        case "addFreshEntityWithPassengers" -> {
                            var mob = (Mob) args[0];
                            var p = mob.blockPosition();
                            if (!mob.isPersistenceRequired() || mob.getX() != p.getX() + 0.5 ||
                                    mob.getY() != p.getY() || mob.getZ() != p.getZ() + 0.5 ||
                                    mob.getYRot() != 0 || mob.getXRot() != 0) throw new AssertionError("mob pose");
                            var placed = save(server, mob);
                            var input = TagValueInput.create(ProblemReporter.DISCARDING, registry, placed);
                            var restored = EntityType.create(input, server.overworld(),
                                    new EntitySpawnRequest(EntitySpawnReason.LOAD, false)).orElseThrow();
                            event(p, -3, mobs.size());
                            mobs.add(save(server, restored));
                            yield null;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "isEmptyBlock" -> read((BlockPos) args[0]).isAir();
                        case "setBlock", "setBlockAndUpdate" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(p, Block.getId(state), args.length == 2 ? 3 : (int) args[2]);
                            var old = blocks.put(p, state);
                            if (old != null && old.is(state.getBlock())) yield true;
                            contents.remove(p);
                            if (state.getBlock() instanceof EntityBlock block) {
                                var actual = block.newBlockEntity(p, state);
                                if (actual != null) {
                                    var fresh = new CompoundTag();
                                    fresh.putInt("state", Block.getId(state));
                                    fresh.putIntArray("at", new int[]{p.getX(), p.getY(), p.getZ()});
                                    fresh.put("saved", actual.saveWithFullMetadata(registry));
                                    defaults.add(fresh);
                                    var entity = old != null && old.is(Blocks.BARRIER)
                                            ? TrialBlockVectors.recorder(registry, entities, actual) : actual;
                                    contents.put(p, entity);
                                    if (entity == actual && entity instanceof ChestBlockEntity chest) markers.add(chest);
                                }
                            }
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            event(p, -4, Block.getId(read(p)));
                            yield contents.get(p);
                        }
                        case "scheduleTick" -> {
                            int code;
                            if (args[1] == Fluids.WATER) code = -1;
                            else if (args[1] == Fluids.LAVA) code = -2;
                            else if (args[1] instanceof Block block) code = -10 - Block.getId(block.defaultBlockState());
                            else throw new AssertionError(args[1]);
                            event((BlockPos) args[0], code, (int) args[2]);
                            yield null;
                        }
                        case "updateNeighborsAt" -> {
                            var p = (BlockPos) args[0];
                            event(p, -6, Block.getId(read(p)));
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        private CompoundTag save(GameTestServer server, Entity entity) {
            var output = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, server.registryAccess());
            if (!entity.save(output)) throw new AssertionError("failed to save resident");
            return output.buildResult();
        }

        private BlockState read(BlockPos p) {
            var written = blocks.get(p);
            if (written != null) return written;
            int floor = base - 4 + Math.floorMod(3 * p.getX() + 5 * p.getZ(), 7);
            if (p.getY() < floor) return Blocks.STONE.defaultBlockState();
            return (p.getY() < base - 1 ? Blocks.WATER : Blocks.AIR).defaultBlockState();
        }

        private void event(BlockPos p, int code, int arg) {
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
            events.add(code);
            events.add(arg);
        }

        CompoundTag finish(WorldgenRandom random, int before) {
            var result = new CompoundTag();
            result.putIntArray("events", events.toIntArray());
            events.clear();
            result.put("entities", entities);
            result.put("defaults", defaults);
            result.put("mobs", mobs);
            entities = new ListTag();
            defaults = new ListTag();
            mobs = new ListTag();
            var loot = new ListTag();
            for (var chest : markers) {
                if (chest.getLootTable() == null) throw new AssertionError("chest missing loot table");
                var tag = new CompoundTag();
                var pos = chest.getBlockPos();
                tag.putIntArray("at", new int[]{pos.getX(), pos.getY(), pos.getZ()});
                tag.putString("table", chest.getLootTable().identifier().toString());
                tag.putLong("seed", chest.getLootTableSeed());
                loot.add(tag);
            }
            result.put("loot", loot);
            markers.clear();
            result.putLong("regionNext", region.nextLong());
            result.putInt("draws", random.getCount() - before);
            result.putLong("next", random.nextLong());
            return result;
        }
    }
}
