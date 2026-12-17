// 26.4 Nether decoration over fresh, overlapping terrain chunks.
// Compile alongside TerrainVectors.java.
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import jdk.jfr.consumer.RecordedEvent;
import jdk.jfr.consumer.RecordingFile;
import net.minecraft.SharedConstants;
import net.minecraft.resources.Identifier;
import net.minecraft.util.RandomSource;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.LevelSettings;
import net.minecraft.world.level.WorldDataConfiguration;
import net.minecraft.world.level.levelgen.WorldGenSettings;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.minecraft.world.level.storage.LevelDataAndDimensions;
import net.minecraft.world.level.storage.PrimaryLevelData;
import net.minecraft.world.level.dimension.LevelStem;
import net.minecraft.commands.Commands;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.WorldLoader;
import net.minecraft.server.WorldStem;
import net.minecraft.server.packs.repository.PackRepository;
import net.minecraft.util.Util;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.ticks.ScheduledTick;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;


import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.NoiseChunk;

final class NetherFeatureVectors {
    private final Map<ChunkPos, ProtoChunk> chunks = new HashMap<>();
    private final NoiseBasedChunkGenerator generator;
    private final long seed;
    private final WorldGenLevel level;
    private final RandomState state;
    private RandomSource regionRandom;
    private long order;

    private NetherFeatureVectors(GameTestServer server, long seed, int cx, int cz, int side) throws Exception {
        this.seed = seed;
        var registry = server.registryAccess();
        var nether = java.util.Objects.requireNonNull(server.getLevel(Level.NETHER));
        if (nether.getChunkSource().getGenerator().getSeaLevel() != 32) throw new AssertionError("Nether profile");
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.NETHER);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.NETHER);
        generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed, profile.value());
        var height = LevelHeightAccessor.create(0, 256);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);

        var generate = TerrainVectors.class.getDeclaredMethod("generateMask", RandomState.class,
                NoiseBasedChunkGenerator.class, ProtoChunk.class, NoiseChunk.class);
        generate.setAccessible(true);
        int heightY = profile.value().noiseSettings().height();
        for (int z = cz - 1; z <= cz + side; ++z) {
            for (int x = cx - 1; x <= cx + side; ++x) {
                var pos = new ChunkPos(x, z);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                var volume = new DensityVolume(16, heightY, 16, x * 16, 0, z * 16);
                try (var noise = (NoiseChunk) create.invoke(generator, state, volume, ContextMap.EMPTY)) {
                    var mask = (CarvingMask) generate.invoke(null, state, generator, chunk, noise);
                    var builder = new ChunkTerrainBuilder(state, noise.cachingSamplers(), noise.volumeWithBlocks(),
                            profile.value().materialRule().value(), chunk, chunk.collectBiomesInPalette(new HashSet<>()));
                    builder.fillChunk(chunk, noise, mask);
                }
                Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
                Heightmap.copyHeightmap(chunk, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
                Heightmap.copyHeightmap(chunk, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
                chunk.setPersistedStatus(ChunkStatus.TERRAIN);
                chunks.put(pos, chunk);
            }
        }
        level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> 0;
                    case "getLevel" -> nether;
                    case "getServer" -> server;
                    case "enabledFeatures" -> nether.enabledFeatures();
                    case "getSeed" -> seed;
                    case "getMaxY" -> 255;
                    case "isClientSide" -> false;
                    case "registryAccess" -> registry;
                    case "getRandom" -> regionRandom;
                    case "isStateAtPosition" -> testState((BlockPos)args[0], args[1]);
                    case "isFluidAtPosition" -> testFluid((BlockPos)args[0], args[1]);
                    case "getSeaLevel" -> 32;
                    case "getBrightness" -> 0;
                    case "getRawBrightness", "getMaxLocalRawBrightness" -> 0;
                    case "getHeight" -> args == null ? 256 : getHeight((Heightmap.Types)args[0],
                            (int)args[1], (int)args[2]);
                    case "getChunk" -> args[0] instanceof BlockPos pos ? at(pos) : chunk((int)args[0], (int)args[1]);
                    case "getFluidState" -> at((BlockPos)args[0]).getFluidState((BlockPos)args[0]);
                    case "getBlockState" -> at((BlockPos)args[0]).getBlockState((BlockPos)args[0]);
                    case "getBiome" -> {
                        var pos = (BlockPos)args[0];
                        yield at(pos).getBiome(pos.getX(), pos.getY(), pos.getZ());
                    }
                    case "ensureCanWrite" -> true;
                    case "setBlock", "setBlockAndUpdate" -> {
                        var pos = (BlockPos)args[0];
                        var block = (BlockState)args[1];
                        int flags = args.length == 2 ? 3 : (int)args[2];
                        var target = at(pos);
                        if (!target.isOutsideBuildHeight(pos)) target.setBlockState(pos, block, flags);
                        if ((flags & 16) == 0) {
                            var mark = block.getPostProcessPos((WorldGenLevel)proxy, pos);
                            if (mark != null) at(mark).markPosForPostProcessing(mark);
                        }
                        yield true;
                    }
                    case "scheduleTick" -> {
                        var pos = (BlockPos)args[0];
                        if (args[1] instanceof Block block) {
                            at(pos).getBlockTicks().schedule(new ScheduledTick<>(block,
                                    pos.immutable(), (int)args[2], order++));
                        } else {
                            at(pos).getFluidTicks().schedule(new ScheduledTick<>((Fluid)args[1],
                                    pos.immutable(), (int)args[2], order++));
                        }
                        yield null;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    @SuppressWarnings("unchecked")
    private boolean testState(BlockPos pos, Object predicate) {
        return ((java.util.function.Predicate<BlockState>)predicate).test(at(pos).getBlockState(pos));
    }

    @SuppressWarnings("unchecked")
    private boolean testFluid(BlockPos pos, Object predicate) {
        return ((java.util.function.Predicate<net.minecraft.world.level.material.FluidState>)predicate)
                .test(at(pos).getFluidState(pos));
    }

    private ProtoChunk chunk(int x, int z) {
        var found = chunks.get(new ChunkPos(x, z));
        if (found == null) throw new AssertionError("Read outside terrain " + x + "," + z);
        return found;
    }

    private ProtoChunk at(BlockPos pos) {
        return chunk(pos.getX() >> 4, pos.getZ() >> 4);
    }

    private int getHeight(Heightmap.Types type, int x, int z) {
        return 1 + chunk(x >> 4, z >> 4).getHeight(type, x, z);
    }

    private void decorate(DataOutputStream out, int cx, int cz) throws Exception {
        regionRandom = state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random"))
                .at(new ChunkPos(cx, cz).getWorldPosition());
        var biomes = new HashSet<Holder<Biome>>();
        for (int z = cz - 1; z <= cz + 1; ++z) {
            for (int x = cx - 1; x <= cx + 1; ++x) chunk(x, z).collectBiomesInPalette(biomes);
        }
        var order = List.copyOf(generator.getBiomeSource().possibleBiomes());
        var table = FeatureSorter.buildFeaturesPerStep(order,
                b -> b.value().getGenerationSettings().features(), true);
        var placer = new FeaturePlacer(level, generator);
        var origin = new BlockPos(cx * 16, 0, cz * 16);
        var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long decoration = random.setDecorationSeed(seed, origin.getX(), origin.getZ());
        for (int step = 0; step < table.size(); ++step) {
            var group = table.get(step);
            for (var slot : group.features()) {
                if (biomes.stream().noneMatch(b -> b.value().getGenerationSettings().hasFeature(slot))) continue;
                int index = group.indexMapping().applyAsInt(slot);
                random.setFeatureSeed(decoration, index, step);
                int before = random.getCount();
                boolean success = placer.placeWithBiomeCheck(slot, random, origin);
                out.writeByte(step);
                out.writeShort(index);
                out.writeUTF(slot.feature().unwrapKey().orElseThrow().identifier().toString());
                out.writeBoolean(success);
                out.writeInt(random.getCount() - before);
            }
        }
        out.writeByte(255);
    }

    private void dump(DataOutputStream out, int cx, int cz, int side) throws Exception {
        var pos = new BlockPos.MutableBlockPos();
        for (int z = cz - 1; z <= cz + side; ++z) {
            for (int x = cx - 1; x <= cx + side; ++x) {
                var chunk = chunk(x, z);
                for (int i = 0; i < 65536; ++i) {
                    pos.set(16*x+(i&15), i>>8, 16*z+((i>>4)&15));
                    out.writeShort(Block.getId(chunk.getBlockState(pos)));
                }
                for (var kind : List.of(Heightmap.Types.WORLD_SURFACE, Heightmap.Types.OCEAN_FLOOR,
                        Heightmap.Types.MOTION_BLOCKING, Heightmap.Types.MOTION_BLOCKING_NO_LEAVES,
                        Heightmap.Types.WORLD_SURFACE_WG, Heightmap.Types.OCEAN_FLOOR_WG)) {
                    for (int c = 0; c < 256; ++c) out.writeShort(1 + chunk.getHeight(kind, c & 15, c >> 4));
                }
                for (var section : chunk.getPostProcessing()) {
                    out.writeInt(section == null ? 0 : section.size());
                    if (section != null) for (short mark : section) out.writeShort(mark);
                }
                var ticks = chunk.getTicksForSerialization(0L);
                if (!ticks.blocks().isEmpty()) throw new AssertionError("Unexpected scheduled block");
                out.writeInt(ticks.fluids().size());
                for (var tick : ticks.fluids()) {
                    if (tick.type() != Fluids.LAVA || tick.priority().getValue() != 0 || tick.delay() != 0) {
                        throw new AssertionError(tick);
                    }
                    out.writeInt(tick.pos().getX());
                    out.writeInt(tick.pos().getY());
                    out.writeInt(tick.pos().getZ());
                }
            }
        }
    }

    public static void main(String[] args) throws Exception {
        boolean orders = (args.length == 2 || args.length == 4) && args[1].equals("--orders");
        if (!orders && args.length != 1) {
            throw new IllegalArgumentException("Expected NEW_OUTPUT [--orders [BASTION_JFR ORIGIN_JFR]]");
        }
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "nether-replay-"));
        try (var access = storage.createAccess("probe");
             var server = server(access, ServerPacksSource.createPackRepository(access),
                     new WorldOptions(0L, false, false))) {
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            if (orders) runOrders(args, server);
            else run(Path.of(args[0]), server);
        } catch (Exception | AssertionError e) {
            e.printStackTrace();
            System.exit(1);
        }
        System.exit(0); // GameTestServer leaves non-daemon workers behind.
    }

    // The stock test server factory normally creates a flat Nether. Basalt column
    // placement resolves height anchors via the server world's real chunk generator.
    static GameTestServer server(LevelStorageSource.LevelStorageAccess access,
                                 PackRepository packs, WorldOptions options) throws Exception {
        var config = WorldDataConfiguration.DEFAULT;
        var init = new WorldLoader.InitConfig(new WorldLoader.PackConfig(packs, config, false, true),
                Commands.CommandSelection.DEDICATED, LevelBasedPermissionSet.OWNER);
        WorldStem stem = Util.blockUntilDone(executor -> WorldLoader.load(init, world -> {
            var dimensions = world.datapackWorldRegistries().lookupOrThrow(Registries.WORLD_PRESET)
                    .getOrThrow(WorldPresets.NORMAL).value().createWorldDimensions();
            var empty = new net.minecraft.core.MappedRegistry<LevelStem>(Registries.LEVEL_STEM,
                    com.mojang.serialization.Lifecycle.stable()).freeze();
            var complete = dimensions.bake(empty);
            var settings = new LevelSettings("Nether probe", GameType.CREATIVE,
                    LevelSettings.DifficultySettings.DEFAULT, true, config);
            var data = new PrimaryLevelData(settings, complete.specialWorldProperty(), complete.lifecycle());
            var generation = new WorldGenSettings(options, dimensions);
            return new WorldLoader.DataLoadOutput<>(
                    new LevelDataAndDimensions.WorldDataAndGenSettings(data, generation),
                    complete.dimensionsRegistryAccess());
        }, WorldStem::new, Util.backgroundExecutor(), executor)).get();
        var create = GameTestServer.class.getDeclaredConstructor(Thread.class,
                LevelStorageSource.LevelStorageAccess.class, PackRepository.class, WorldStem.class,
                java.util.Optional.class, boolean.class, int.class);
        create.setAccessible(true);
        return create.newInstance(Thread.currentThread(), access, packs, stem,
                java.util.Optional.empty(), false, 1);
    }

    private enum Order { ROWS, REVERSE, COLUMNS }

    // Write the explicit sequence of centers so the reader can replay each
    // overlapping window, independent of the production scheduler.
    private record Replay(int x, int z, int side, Order order) {
        void capture(GameTestServer server, DataOutputStream out) throws Exception {
            var region = new NetherFeatureVectors(server, 12345L, x, z, side);
            out.writeInt(x);
            out.writeInt(z);
            out.writeInt(side);
            for (int i = 0; i < side * side; ++i) {
                int j = order == Order.REVERSE ? side * side - 1 - i : i;
                int cx = x + (order == Order.COLUMNS ? j / side : j % side);
                int cz = z + (order == Order.COLUMNS ? j % side : j / side);
                out.writeInt(cx);
                out.writeInt(cz);
                region.decorate(out, cx, cz);
            }
            region.dump(out, x, z, side);
        }
    }

    private static void captureTrace(GameTestServer server, DataOutputStream out, Path path, int x, int z)
            throws Exception {
        var centers = RecordingFile.readAllEvents(path).stream()
                .filter(e -> e.getEventType().getName().equals("minecraft.ChunkGeneration")
                        && e.getString("level").equals("minecraft:the_nether")
                        && e.getString("status").equals("minecraft:features"))
                .sorted(java.util.Comparator.comparing(RecordedEvent::getStartTime))
                .map(e -> new ChunkPos(e.getInt("chunkPosX"), e.getInt("chunkPosZ"))).toList();
        int side = 14;
        if (centers.size() != side * side || new HashSet<>(centers).size() != centers.size()) {
            throw new IllegalArgumentException("Expected a fresh 8 by 8 forced-load area and three rings");
        }
        var region = new NetherFeatureVectors(server, 12345L, x, z, side);
        out.writeInt(x);
        out.writeInt(z);
        out.writeInt(side);
        for (var pos : centers) {
            if (pos.x() < x || pos.x() >= x + side || pos.z() < z || pos.z() >= z + side) {
                throw new IllegalArgumentException("Wrong forced-load area " + pos);
            }
            out.writeInt(pos.x());
            out.writeInt(pos.z());
            region.decorate(out, pos.x(), pos.z());
        }
        region.dump(out, x, z, side);
    }

    private static void runOrders(String[] args, GameTestServer server) throws Exception {
        var cases = List.of(
                new Replay(-102, 0, 12, Order.ROWS),
                new Replay(-102, 0, 12, Order.REVERSE),
                new Replay(-6, -6, 12, Order.ROWS),
                new Replay(-6, -6, 12, Order.REVERSE),
                new Replay(-5, -5, 10, Order.ROWS),
                new Replay(-5, -5, 10, Order.COLUMNS));
        try (var out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(
                Path.of(args[0]), StandardOpenOption.CREATE_NEW)))) {
            out.writeBytes("NRO1");
            out.writeInt(cases.size() + (args.length == 4 ? 2 : 0));
            for (var replay : cases) replay.capture(server, out);
            if (args.length == 4) {
                captureTrace(server, out, Path.of(args[2]), -103, -1);
                captureTrace(server, out, Path.of(args[3]), -7, -7);
            }
        }
    }

    private static void run(Path file, GameTestServer server) throws Exception {
        var cases = new long[][] {
            {0,-1,-1,5}, {0,775,11101,5}, {0,972649,1624802,5}, {0,29,-25,5},
            {0,-155,63,5}, {0,-9687,13812,5}, {0,-34,3,5},
            // Seed-zero centers selected for both rare heightmap mushroom draws.
            {0,-3,6,1}, {0,8,-11,1}, {0,15,-19,1}, {0,-12,22,1}, {0,33,25,1}, {0,-13,-34,1},
            {12345,144,0,5}, {12345,1008,1008,5}, {12345,-155,63,5}
        };
        try (var out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(
                file, StandardOpenOption.CREATE_NEW)))) {
            out.writeInt(cases.length);
            for (long[] point : cases) {
                int x = (int)point[1], z = (int)point[2], side = (int)point[3];
                var region = new NetherFeatureVectors(server, point[0], x, z, side);
                out.writeLong(point[0]);
                out.writeInt(x);
                out.writeInt(z);
                out.writeInt(side);
                // The structure API queries a separate, uncarved 1 x 128 x 1 volume.
                var height = LevelHeightAccessor.create(0, 256);
                for (int i = 0; i < 16; ++i) {
                    var base = region.generator.getBaseColumn(x*16+i, z*16+((i*7)&15), height, region.state);
                    if (base.minBlockY() != 0 || base.sizeY() != 128) throw new AssertionError("Base column");
                    for (int y = 0; y < 128; ++y) {
                        var block = base.getBlockForIndex(y);
                        out.writeShort(Block.getId(block == null
                                ? net.minecraft.world.level.block.Blocks.NETHERRACK.defaultBlockState() : block));
                    }
                }
                for (int dz = 0; dz < side; ++dz) {
                    for (int dx = 0; dx < side; ++dx) region.decorate(out, x+dx, z+dz);
                }
                region.dump(out, x, z, side);
            }
        }
    }
}
