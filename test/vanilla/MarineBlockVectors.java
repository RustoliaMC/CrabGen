// Unmodified Java Edition 26.4 shipwreck and ocean ruin placement into a controlled level.
// Usage: MarineBlockVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.HashSet;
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
import net.minecraft.world.entity.monster.zombie.Drowned;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.core.registries.BuiltInRegistries;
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
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.block.entity.BrushableBlockEntity;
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
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.ticks.BlackholeTickAccess;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;

class MarineBlockVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "marine-probe-"));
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
        var cases = new java.util.ArrayList<Case>();
        if (seed == 12345L) {
            cases.add(new Case("shipwreck", -1328108, 725630, true));
            cases.add(new Case("ocean_ruin_cold", 1021, 1020, true));
            cases.add(new Case("ocean_ruin_cold", 1026, 1006, true));
        } else {
            cases.add(new Case("shipwreck_beached", 14, 8, true));
            // Find one naturally accepted warm ruin and one cluster.
            var ruins = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET,
                    Identifier.parse("ocean_ruins"))).value();
            var grid = (RandomSpreadStructurePlacement) ruins.placement();
            var probe = new java.util.Random(3114L);
            var coverage = new HashSet<Boolean>();
            for (int i = 0; i < 3000 && coverage.size() < 2; ++i) {
                var pos = grid.getPotentialStructureChunk(seed,
                        probe.nextInt(3000000) - 1500000, probe.nextInt(3000000) - 1500000);
                if (!grid.isStructureChunk(context, pos.x(), pos.z())) continue;
                var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
                var start = ruins.tryGenerateStartInChunk(generator, registry, context, pos,
                        height, templates, Level.OVERWORLD, climate);
                if (start != null && structures.getKey(start.getStructure()).equals(Identifier.parse("ocean_ruin_warm"))
                        && coverage.add(start.getPieces().size() == 1)) {
                    cases.add(new Case("ocean_ruin_warm", pos.x(), pos.z(), true));
                }
            }
            if (coverage.size() != 2) throw new AssertionError("missing natural warm ruin coverage");
            for (int x = -6; x <= 5; ++x) {
                for (int z = -6; z <= 5; ++z) {
                    cases.add(new Case("shipwreck", x, z, false));
                    cases.add(new Case("shipwreck_beached", x, z, false));
                    if (x < -5) cases.add(new Case("ocean_ruin_cold", x, z, false));
                    cases.add(new Case("ocean_ruin_warm", x, z, false));
                }
            }
        }
        var seen = new HashSet<String>();
        for (var trial : cases) {
            var owner = new ChunkPos(trial.x(), trial.z());
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            var structure = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE,
                    Identifier.parse("minecraft:" + trial.name())));
            var key = trial.name().startsWith("ocean_ruin_") ? "ocean_ruins" : "shipwrecks";
            var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse(key))).value();
            if (trial.natural() && !set.placement().isStructureChunk(context, owner.x(), owner.z())) {
                throw new AssertionError(trial);
            }
            var start = trial.natural() ? set.tryGenerateStartInChunk(generator, registry, context, owner,
                    height, templates, Level.OVERWORLD, climate)
                    : structure.value().generate(structure, Level.OVERWORLD, registry, generator, biomes,
                            climate, state, templates, seed, owner, height, ignored -> true);
            if (start == null || start.getStructure() != structure.value()) throw new AssertionError(trial);
            var first = start.getPieces().getFirst().createTag(serialization);
            if (!trial.natural() && !trial.name().equals("ocean_ruin_cold") &&
                    !seen.add(trial.name() + first.getStringOr("Template", ""))) continue;
            var box = start.getBoundingBox();
            var item = new CompoundTag();
            item.putLong("seed", seed);
            item.putInt("x", owner.x());
            item.putInt("z", owner.z());
            item.putString("id", "minecraft:" + trial.name());
            item.putBoolean("natural", trial.natural());
            var targets = new ListTag();
            item.put("targets", targets);
            rows.add(item);
            int index = 0;
            for (var other : structures) {
                if (other == structure.value()) break;
                if (other.step() == structure.value().step()) ++index;
            }
            var capture = new Capture(server, trial);
            if (trial.natural()) {
                capture.generator = pos -> {
                    try {
                        var terrain = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                        TerrainVectors.materialize(state, generator, create, terrain, true);
                        Heightmap.primeHeightmaps(terrain, ChunkStatus.FINAL_HEIGHTMAPS);
                        return terrain;
                    } catch (Exception failure) {
                        throw new IllegalStateException(failure);
                    }
                };
            }
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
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
            item.putIntArray("initial", capture.initial.toIntArray());
        }
    }

    private record Case(String name, int x, int z, boolean natural) {}

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final IntArrayList initial = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final Map<BlockPos, BlockEntity> entities = new HashMap<>();
        final Map<ChunkPos, ProtoChunk> terrain = new HashMap<>();
        final WorldGenLevel level;
        final Case trial;
        final GameTestServer server;
        java.util.function.Function<ChunkPos, ProtoChunk> generator;

        Capture(GameTestServer server, Case trial) {
            this.trial = trial;
            this.server = server;
            var biome = server.registryAccess().lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.DEEP_OCEAN);
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getSeaLevel" -> 63;
                        case "getLevel" -> server.overworld();
                        case "getBiome" -> biome;
                        case "getEntities" -> List.of();
                        case "addFreshEntity" -> true;
                        case "getRandom" -> server.overworld().getRandom();
                        case "getServer" -> server;
                        case "getCurrentDifficultyAt" -> server.overworld().getCurrentDifficultyAt((BlockPos) args[0]);
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "isClientSide" -> false;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        case "getBlockTicks", "getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getHeight" -> {
                            if (args == null) yield 384;
                            boolean surface = args[0] == Heightmap.Types.WORLD_SURFACE_WG;
                            if (!surface && args[0] != Heightmap.Types.OCEAN_FLOOR_WG) throw new AssertionError(args[0]);
                            int x = (int) args[1];
                            int z = (int) args[2];
                            int height = floor(x, z);
                            if (trial.natural()) {
                                var chunk = terrain.computeIfAbsent(new ChunkPos(x >> 4, z >> 4), generator);
                                height = 1 + chunk.getHeight(surface ? Heightmap.Types.WORLD_SURFACE
                                        : Heightmap.Types.OCEAN_FLOOR, x & 15, z & 15);
                            } else if (surface) height = Math.max(height, 63);
                            event(surface ? -8 : -7, new BlockPos(x, height, z), 0);
                            yield height;
                        }
                        case "addFreshEntityWithPassengers" -> {
                            var mob = (Drowned) args[0];
                            var p = mob.blockPosition();
                            if (!mob.isPersistenceRequired() || mob.getX() != p.getX() + 0.5 ||
                                    mob.getY() != p.getY() || mob.getZ() != p.getZ() + 0.5) {
                                throw new AssertionError("unexpected mob");
                            }
                            event(-3, p, 0);
                            yield null;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock", "setBlockAndUpdate" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(Block.getId(state), p, args.length == 2 ? 3 : (int) args[2]);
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
                            event(-4, p, Block.getId(read(p)));
                            yield entities.get(p);
                        }
                        case "scheduleTick" -> {
                            int code;
                            if (args[1] == Fluids.WATER) code = -1;
                            else if (args[1] == Fluids.LAVA) code = -2;
                            else if (args[1] instanceof Block block) code = -10 - Block.getId(block.defaultBlockState());
                            else throw new AssertionError(args[1]);
                            event(code, (BlockPos) args[0], (int) args[2]);
                            yield null;
                        }
                        case "updateNeighborsAt" -> {
                            var p = (BlockPos) args[0];
                            event(-6, p, Block.getId(read(p)));
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        private int floor(int x, int z) {
            return (trial.name().equals("shipwreck_beached") ? 62 : 44) + Math.floorMod(3 * x + z, 7);
        }

        private BlockState read(BlockPos p) {
            var state = blocks.get(p);
            if (state != null) return state;
            if (trial.natural()) {
                state = terrain.computeIfAbsent(new ChunkPos(p.getX() >> 4, p.getZ() >> 4), generator).getBlockState(p);
            } else {
                int floor = floor(p.getX(), p.getZ());
                state = (p.getY() < floor ? Blocks.STONE : p.getY() < 63 ? Blocks.WATER : Blocks.AIR).defaultBlockState();
            }
            blocks.put(p.immutable(), state);
            initial.add(p.getX());
            initial.add(p.getY());
            initial.add(p.getZ());
            initial.add(Block.getId(state));
            return state;
        }

        private void event(int code, BlockPos p, int arg) {
            events.add(code);
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
            events.add(arg);
        }

        CompoundTag finish(WorldgenRandom random, int before) {
            var result = new CompoundTag();
            var loot = new ListTag();
            for (var entry : entities.entrySet()) {
                var entity = entry.getValue();
                var tag = new CompoundTag();
                if (entity instanceof ChestBlockEntity chest && chest.getLootTable() != null) {
                    tag.putString("table", chest.getLootTable().identifier().toString());
                    tag.putLong("seed", chest.getLootTableSeed());
                } else if (entity instanceof BrushableBlockEntity brushable) {
                    var nbt = brushable.saveWithoutMetadata(server.registryAccess());
                    tag.putString("table", nbt.getStringOr("LootTable", ""));
                    tag.putLong("seed", nbt.getLongOr("LootTableSeed", 0L));
                } else continue;
                var p = entry.getKey();
                tag.putIntArray("at", new int[]{p.getX(), p.getY(), p.getZ()});
                loot.add(tag);
            }
            result.put("loot", loot);
            result.putInt("draws", random.getCount() - before);
            result.putLong("next", random.nextLong());
            result.putIntArray("events", events.toIntArray());
            events.clear();
            return result;
        }
    }
}
