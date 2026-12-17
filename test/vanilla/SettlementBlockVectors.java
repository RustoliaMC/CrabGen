// Unmodified Java Edition 26.4 village and abandoned camp placement on a controlled level.
// Usage: SettlementBlockVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

import it.unimi.dsi.fastutil.ints.IntArrayList;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.util.RandomSource;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.structure.PoolElementStructurePiece;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.PiecesContainer;
import net.minecraft.world.level.levelgen.structure.pools.FeaturePoolElement;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.ticks.BlackholeTickAccess;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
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
import net.minecraft.world.level.storage.LevelStorageSource;

class SettlementBlockVectors {
    public static void main(String[] args) {
        launch(args, (server, rows) -> {
            sample(server, rows, 12345L, "villages", List.of(
                    new ChunkPos(1007, 1045), new ChunkPos(-863687, 677179),
                    new ChunkPos(-1477601, -530888), new ChunkPos(229725, -1279267),
                    new ChunkPos(-252359, -398706), new ChunkPos(-937017, -360172)));
            sample(server, rows, 12345L, "abandoned_camp", List.of(new ChunkPos(-784010, -95496)));
            sample(server, rows, 0L, "abandoned_camp", List.of(new ChunkPos(11, -11), new ChunkPos(19, 11)));
        });
    }

    @FunctionalInterface
    interface Samples {
        void collect(GameTestServer server, ListTag rows) throws Exception;
    }

    static void launch(String[] args, Samples samples) {
        // The stock game test runtime leaves non-daemon worker threads.
        // Close all local resources before ending this standalone JVM.
        try {
            run(args, samples);
        } catch (Exception | AssertionError failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    private static void run(String[] args, Samples samples) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "settlement-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Construct an actual ServerLevel for block entity creation. No game
            // tests run and this process never enters the server tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            samples.collect(server, rows);
            var root = new CompoundTag();
            root.putLong("level_seed", server.overworld().getSeed());
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    static void sample(GameTestServer server, ListTag rows, long seed, String setName,
                               List<ChunkPos> owners) throws Exception {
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
        var name = Identifier.parse("minecraft:" + setName);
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
            var capture = new Capture(server, setName.equals("ancient_cities"));
            var instrumented = capture.interceptFeatures(start, serialization);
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
                    capture.clip = clip;
                    instrumented.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = capture.finish(random, before);
                    target.putInt("x", x);
                    target.putInt("z", z);
                    targets.add(target);
                }
            }
            if (!saved.equals(start.createTag(serialization, owner))) throw new AssertionError("changed start");
        }
    }

    static final class Capture {
        final IntArrayList events = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final WorldGenLevel level;
        BoundingBox clip;
        ListTag entities = new ListTag();
        ListTag defaults = new ListTag();
        ListTag mobs = new ListTag();
        ListTag features = new ListTag();

        final boolean protect;
        final boolean nether;
        RandomSource region;
        ListTag residents = new ListTag();

        Capture(GameTestServer server, boolean protect) {
            this(server, protect, false);
        }

        Capture(GameTestServer server, boolean protect, boolean nether) {
            this.protect = protect;
            this.nether = nether;
            var registry = server.registryAccess();
            var biome = registry.lookupOrThrow(Registries.BIOME).getOrThrow(nether ? Biomes.NETHER_WASTES : Biomes.PLAINS);
            var actualLevel = nether ? java.util.Objects.requireNonNull(server.getLevel(Level.NETHER)) : server.overworld();
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> nether ? 0 : -64;
                        case "getMaxY" -> nether ? 255 : 319;
                        case "getSeaLevel" -> nether ? 32 : 63;
                        case "getLevel" -> actualLevel;
                        case "getBiome" -> biome;
                        case "getEntities" -> List.of();
                        case "addFreshEntity" -> true;
                        case "getRandom" -> nether ? region : actualLevel.getRandom();
                        case "getServer" -> server;
                        case "getCurrentDifficultyAt" -> actualLevel.getCurrentDifficultyAt((BlockPos) args[0]);
                        case "environmentAttributes" -> actualLevel.environmentAttributes();
                        case "isClientSide" -> false;
                        case "playSound", "gameEvent", "addParticle" -> null;
                        case "registryAccess" -> registry;
                        case "enabledFeatures" -> actualLevel.enabledFeatures();
                        case "getBlockTicks", "getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getHeight" -> {
                            if (args == null) yield nether ? 256 : 384;
                            if (args[0] != Heightmap.Types.WORLD_SURFACE_WG) throw new AssertionError(args[0]);
                            int x = (int) args[1];
                            int z = (int) args[2];
                            yield 66 + Math.floorMod(x + 3 * z, 7);
                        }
                        case "addFreshEntityWithPassengers" -> {
                            var entity = (Entity) args[0];
                            var tag = new CompoundTag();
                            tag.putString("id", BuiltInRegistries.ENTITY_TYPE.getKey(entity.getType()).toString());
                            tag.putBoolean("finalize", entity instanceof Mob);
                            tag.putDouble("x", entity.getX());
                            tag.putDouble("y", entity.getY());
                            tag.putDouble("z", entity.getZ());
                            tag.putFloat("yaw", entity.getYRot());
                            tag.putFloat("pitch", entity.getXRot());
                            event(entity.blockPosition(), -3, mobs.size());
                            mobs.add(tag);
                            if (nether) {
                                var out = net.minecraft.world.level.storage.TagValueOutput.createWithContext(
                                        net.minecraft.util.ProblemReporter.DISCARDING, registry);
                                if (!entity.save(out)) throw new AssertionError("Failed to save bastion resident");
                                residents.add(out.buildResult());
                            }
                            yield null;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            if (!clip.isInside(p)) throw new AssertionError(p);
                            event(p, Block.getId(state), (int) args[2]);
                            blocks.put(p, state);
                            if (state.getBlock() instanceof EntityBlock block) {
                                var actual = block.newBlockEntity(p, state);
                                if (actual != null) {
                                    var tag = new CompoundTag();
                                    tag.putInt("state", Block.getId(state));
                                    tag.putIntArray("at", new int[]{p.getX(), p.getY(), p.getZ()});
                                    tag.put("saved", actual.saveWithFullMetadata(registry));
                                    defaults.add(tag);
                                }
                            }
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            var state = read(p);
                            event(p, -4, Block.getId(state));
                            var actual = ((EntityBlock) state.getBlock()).newBlockEntity(p, state);
                            yield TrialBlockVectors.recorder(registry, entities, actual);
                        }
                        case "scheduleTick" -> {
                            if (args[1] != Fluids.WATER) throw new AssertionError(args[1]);
                            event((BlockPos) args[0], -1, (int) args[2]);
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        // Isolate the feature dispatch boundary. Vanilla still picks the
        // targets, piece order, position and stream. Each feature call
        // consumes one test draw in place of running a configured feature.
        StructureStart interceptFeatures(StructureStart start, StructurePieceSerializationContext serialization) {
            var pieces = new ArrayList<StructurePiece>();
            for (var child : start.getPieces()) {
                if (child instanceof PoolElementStructurePiece pool && pool.getElement() instanceof FeaturePoolElement) {
                    var tag = pool.createTag(serialization);
                    var id = tag.getCompoundOrEmpty("pool_element").getStringOr("feature", "");
                    if (id.isEmpty()) throw new AssertionError("missing feature");
                    pieces.add(new PoolElementStructurePiece(serialization, tag) {
                        @Override public void postProcess(WorldGenLevel world, StructureManager structures,
                                ChunkGenerator generator, RandomSource random, BoundingBox area,
                                ChunkPos chunk, BlockPos pivot) {
                            var feature = new CompoundTag();
                            feature.putString("id", id);
                            feature.putInt("draw", random.nextInt());
                            event(getPosition(), -5, features.size());
                            features.add(feature);
                        }
                    });
                } else {
                    pieces.add(child);
                }
            }
            return new StructureStart(start.getStructure(), start.getChunkPos(), start.getReferences(),
                    new PiecesContainer(pieces));
        }

        private BlockState read(BlockPos p) {
            var written = blocks.get(p);
            if (written != null) return written;
            if (nether) return (p.getY() < 32 ? Blocks.LAVA : p.getY() < 55
                    ? Blocks.NETHERRACK : Blocks.AIR).defaultBlockState();
            return switch (Math.floorMod(3 * p.getX() + 7 * p.getY() + 11 * p.getZ(), 17)) {
                case 0 -> Blocks.ICE.defaultBlockState();
                case 1 -> Blocks.GRASS_BLOCK.defaultBlockState();
                case 2, 3, 4 -> Blocks.WATER.defaultBlockState();
                case 5 -> (protect ? Blocks.BEDROCK : p.getY() < 70 ? Blocks.DIRT : Blocks.AIR).defaultBlockState();
                default -> (p.getY() < 70 ? Blocks.DIRT : Blocks.AIR).defaultBlockState();
            };
        }

        private void event(BlockPos p, int code, int argument) {
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
            events.add(code);
            events.add(argument);
        }

        CompoundTag finish(WorldgenRandom random, int before) {
            var result = new CompoundTag();
            result.putIntArray("events", events.toIntArray());
            events.clear();
            result.put("entities", entities);
            result.put("defaults", defaults);
            result.put("mobs", mobs);
            result.put("features", features);
            if (nether) {
                result.put("residents", residents);
                residents = new ListTag();
                result.putLong("region", region.nextLong());
            }
            entities = new ListTag();
            defaults = new ListTag();
            mobs = new ListTag();
            features = new ListTag();
            result.putInt("draws", random.getCount() - before);
            result.putLong("next", random.nextLong());
            return result;
        }
    }
}
