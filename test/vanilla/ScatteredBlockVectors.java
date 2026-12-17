// Unmodified Java Edition 26.4 buried treasure and scattered building placement.
// Usage: ScatteredBlockVectors NEW_OUTPUT_FILE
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
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.util.context.ContextMap;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntitySpawnRequest;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.TagValueOutput;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.PiecesContainer;
import net.minecraft.world.level.levelgen.structure.structures.DesertPyramidPiece;
import net.minecraft.world.level.levelgen.structure.structures.JungleTemplePiece;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.storage.LevelStorageSource;

class ScatteredBlockVectors {
    public static void main(String[] args) {
        // The stock game test runtime leaves non-daemon worker threads.
        // Close all local resources before ending this standalone JVM.
        try {
            run(args);
        } catch (Exception | AssertionError failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    private static void run(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "scattered-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Construct an actual ServerLevel for template entity creation. No game
            // tests run and this process never enters the server tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            sample(server, rows, 12345L);
            sample(server, rows, 0L);
            var root = new CompoundTag();
            root.putLong("level_seed", server.overworld().getSeed());
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static void sample(GameTestServer server, ListTag rows, long seed) throws Exception {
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
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var cases = new ArrayList<Case>();
        if (seed == 0L) {
            cases.add(new Case("buried_treasure", 0, -22, -1));
            cases.add(new Case("buried_treasure", 15, -22, -1));
            for (int i = 0; i < 23; ++i) cases.add(new Case("buried_treasure", i - 15, 11, i));
        } else {
            cases.add(new Case("swamp_hut", -824433, -989290, -1));
            cases.add(new Case("swamp_hut", 1182317, -1220139, -1));
            for (int i = 0; i < 16; ++i) cases.add(new Case("swamp_hut", i - 8, 0, i));
            cases.add(new Case("desert_pyramid", -1184976, 970253, -1));
            cases.add(new Case("desert_pyramid", -635344, -652274, -1));
            cases.add(new Case("jungle_pyramid", 1545605, 665892, -1));
            cases.add(new Case("jungle_pyramid", -1310254, 1506377, -1));
            for (int i = 0; i <= 10; ++i) {
                cases.add(new Case("desert_pyramid", i - 6, 0, i));
                cases.add(new Case("jungle_pyramid", i - 6, 0, i));
            }
        }
        for (var trial : cases) {
            var owner = new ChunkPos(trial.x(), trial.z());
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            var structure = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE,
                    Identifier.withDefaultNamespace(trial.id())));
            var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET,
                    Identifier.withDefaultNamespace(trial.id().equals("jungle_pyramid")
                            ? "jungle_temples" : trial.id() + "s"))).value();
            if (trial.natural() && !set.placement().isStructureChunk(context, owner.x(), owner.z())) {
                throw new AssertionError(trial);
            }
            var start = trial.natural() ? set.tryGenerateStartInChunk(generator, registry, context, owner,
                    height, templates, Level.OVERWORLD, climate)
                    : structure.value().generate(structure, Level.OVERWORLD, registry, generator, biomes,
                            climate, state, templates, seed, owner, height, ignored -> true);
            if (!trial.natural() && trial.id().endsWith("_pyramid")) {
                // Skip the sea level veto for the synthetic foundation cases.
                var pieceRandom = new WorldgenRandom(new LegacyRandomSource(0L));
                pieceRandom.setLargeFeatureSeed(seed, owner.x(), owner.z());
                int x = owner.x() * 16, z = owner.z() * 16;
                var piece = trial.id().equals("desert_pyramid")
                        ? new DesertPyramidPiece(pieceRandom, x, z)
                        : new JungleTemplePiece(pieceRandom, x, z);
                start = new StructureStart(structure.value(), owner, 0, new PiecesContainer(List.of(piece)));
            }
            if (start == null || start.getStructure() != structure.value()) throw new AssertionError(trial);
            if (trial.id().equals("swamp_hut")) {
                // Cat appearance queries the actual ServerLevel's StructureManager.
                var live = server.overworld().getChunk(owner.x(), owner.z());
                live.setStartForStructure(structure.value(), start);
                live.addReferenceForStructure(structure.value(), ChunkPos.pack(owner.x(), owner.z()));
            }
            int index = 0;
            for (var other : structures) {
                if (other == structure.value()) break;
                if (other.step() == structure.value().step()) ++index;
            }
            var capture = new Capture(server, trial, seed, pos -> {
                try {
                    var terrain = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                    TerrainVectors.materialize(state, generator, create, terrain, true);
                    Heightmap.primeHeightmaps(terrain, ChunkStatus.FINAL_HEIGHTMAPS);
                    return terrain;
                } catch (Exception failure) {
                    throw new IllegalStateException(failure);
                }
            });
            var item = new CompoundTag();
            item.putLong("seed", seed);
            item.putString("id", "minecraft:" + trial.id());
            item.putInt("x", owner.x());
            item.putInt("z", owner.z());
            item.putInt("mode", trial.mode());
            item.put("before", start.createTag(serialization, owner));
            var targets = new ListTag();
            var box = start.getBoundingBox();
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null) {
                        @Override public void markPosForPostProcessing(BlockPos at) {
                            Capture.event(capture.events, -4, at);
                        }
                    };
                    capture.current = chunk;
                    capture.startTarget(pos);
                    var clip = (BoundingBox) writable.invoke(null, chunk);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, structure.value().step().ordinal());
                    int before = random.getCount();
                    start.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = capture.finish(random, before);
                    target.putInt("x", x);
                    target.putInt("z", z);
                    target.put("saved", start.createTag(serialization, owner));
                    targets.add(target);
                }
            }
            item.put("targets", targets);
            item.putIntArray("initial", capture.initial.toIntArray());
            rows.add(item);
        }
    }

    private record Case(String id, int x, int z, int mode) {
        boolean natural() { return mode < 0; }

        BlockState ground(BlockPos p) {
            if (id.equals("swamp_hut")) {
                int floor = 55 + Math.floorMod(p.getX() - 2 * p.getZ(), 6);
                return (p.getY() < floor ? Blocks.STONE : p.getY() >= 63 ? Blocks.AIR :
                        (p.getY() == floor ? Blocks.SEAGRASS : Blocks.WATER)).defaultBlockState();
            }
            if (id.endsWith("_pyramid")) {
                int floor = 48 + Math.floorMod(3 * p.getX() + p.getZ(), 16);
                return (p.getY() < floor ? Blocks.STONE : p.getY() >= 63 ? Blocks.AIR :
                        (mode % 2 == 0 ? Blocks.AIR : Blocks.WATER)).defaultBlockState();
            }
            int dx = p.getX() - (x * 16 + 9);
            int dz = p.getZ() - (z * 16 + 9);
            int y = p.getY();
            if (mode == 22) return Blocks.DEEPSLATE.defaultBlockState();
            if (Math.abs(dx) + Math.abs(dz) == 1 && y == 56) {
                int side = dz < 0 ? 0 : dx > 0 ? 1 : dz > 0 ? 2 : 3;
                if (mode < 16) return ((mode & (1 << side)) == 0 ? Blocks.GLASS : Blocks.STONE).defaultBlockState();
                if (mode == 20 && side == 0) return Blocks.CHEST.defaultBlockState();
            }
            if (y <= 55) {
                if (Math.abs(dx) == 1 && mode >= 16) return Blocks.CAVE_AIR.defaultBlockState();
                return switch (mode % 5) {
                    case 0 -> Blocks.SANDSTONE.defaultBlockState();
                    case 1 -> Blocks.ANDESITE.defaultBlockState();
                    case 2 -> Blocks.GRANITE.defaultBlockState();
                    case 3 -> Blocks.DIORITE.defaultBlockState();
                    default -> Blocks.STONE.defaultBlockState();
                };
            }
            if (dx == 0 && dz == 0 && y == 56) {
                if (mode == 21) return Blocks.CHEST.defaultBlockState();
                if (mode == 17) return Blocks.GRAVEL.defaultBlockState();
            }
            return switch (mode % 3) {
                case 0 -> Blocks.WATER.defaultBlockState();
                case 1 -> Blocks.AIR.defaultBlockState();
                default -> Blocks.LAVA.defaultBlockState();
            };
        }
    }

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final IntArrayList initial = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final Map<BlockPos, BlockEntity> entities = new HashMap<>();
        final Map<ChunkPos, ProtoChunk> terrain = new HashMap<>();
        final WorldGenLevel level;
        final Case trial;
        final GameTestServer server;
        ProtoChunk current;
        XoroshiroRandomSource region;
        long initialSeed;
        ListTag residents = new ListTag();
        final java.util.function.Function<ChunkPos, ProtoChunk> generator;

        Capture(GameTestServer server, Case trial, long seed,
                java.util.function.Function<ChunkPos, ProtoChunk> generator) {
            this.trial = trial;
            this.server = server;
            this.generator = generator;
            var biome = server.registryAccess().lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.SWAMP);
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getSeaLevel" -> 63;
                        case "getSeed" -> seed;
                        case "getLevel" -> server.overworld();
                        case "getBiome" -> biome;
                        case "getServer" -> server;
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "isClientSide" -> false;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        case "getChunk" -> current;
                        case "getRandom" -> region;
                        case "getCurrentDifficultyAt" -> new DifficultyInstance(Difficulty.NORMAL, 0, 0, 0);
                        case "addFreshEntityWithPassengers" -> {
                            var entity = (Entity) args[0];
                            var saved = save(entity);
                            var input = TagValueInput.create(ProblemReporter.DISCARDING, server.registryAccess(), saved);
                            var loaded = EntityType.create(input, server.overworld(),
                                    new EntitySpawnRequest(EntitySpawnReason.LOAD, false)).orElseThrow();
                            residents.add(save(loaded));
                            event(events, entity.getType() == net.minecraft.world.entity.EntityTypes.WITCH ? -5 : -6,
                                    entity.blockPosition());
                            yield null;
                        }
                        case "getHeight" -> {
                            if (args == null) yield 384;
                            int x = (int) args[1], z = (int) args[2];
                            var kind = (Heightmap.Types) args[0];
                            boolean floor = kind == Heightmap.Types.OCEAN_FLOOR_WG;
                            if (!floor && kind != Heightmap.Types.MOTION_BLOCKING_NO_LEAVES) throw new AssertionError(kind);
                            int h = floor ? 62 : 62 + Math.floorMod(x * 3 + z, 4);
                            if (trial.natural()) {
                                var chunk = terrain.computeIfAbsent(new ChunkPos(x >> 4, z >> 4), generator);
                                h = 1 + chunk.getHeight(floor ? Heightmap.Types.OCEAN_FLOOR : kind, x & 15, z & 15);
                            }
                            event(events, floor ? -1 : -2, new BlockPos(x, h, z));
                            yield h;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock", "setBlockAndUpdate" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(events, Block.getId(state), p);
                            var old = blocks.put(p, state);
                            if (old == null || !old.is(state.getBlock())) {
                                entities.remove(p);
                                if (state.getBlock() instanceof EntityBlock block) {
                                    var entity = block.newBlockEntity(p, state);
                                    if (entity != null) entities.put(p, entity);
                                }
                            }
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            event(events, -3, p);
                            var entity = entities.get(p);
                            if (args.length == 2) {
                                yield Optional.ofNullable(entity).filter(e -> e.getType() == args[1]);
                            }
                            yield entity;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        void startTarget(ChunkPos pos) {
            initialSeed = (long) pos.x() * 31L + pos.z();
            region = new XoroshiroRandomSource(initialSeed);
        }

        private CompoundTag save(Entity mob) {
            var out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, server.registryAccess());
            if (!mob.save(out)) throw new AssertionError("resident did not save");
            return out.buildResult();
        }

        private BlockState read(BlockPos p) {
            var state = blocks.get(p);
            if (state != null) return state;
            if (trial.natural()) {
                state = terrain.computeIfAbsent(new ChunkPos(p.getX() >> 4, p.getZ() >> 4), generator).getBlockState(p);
            } else state = trial.ground(p);
            blocks.put(p.immutable(), state);
            event(initial, Block.getId(state), p);
            return state;
        }

        private static void event(IntArrayList dst, int code, BlockPos p) {
            dst.add(code);
            dst.add(p.getX());
            dst.add(p.getY());
            dst.add(p.getZ());
        }

        CompoundTag finish(WorldgenRandom random, int before) {
            var result = new CompoundTag();
            var loot = new ListTag();
            for (var entity : entities.values()) loot.add(entity.saveWithFullMetadata(server.registryAccess()));
            result.put("loot", loot);
            result.put("residents", residents);
            residents = new ListTag();
            result.putLong("region_seed", initialSeed);
            result.putLong("region_next", region.nextLong());
            result.putInt("draws", random.getCount() - before);
            result.putLong("next", random.nextLong());
            result.putIntArray("events", events.toIntArray());
            events.clear();
            return result;
        }
    }
}
