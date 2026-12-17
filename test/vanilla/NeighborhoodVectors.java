// Java 26.4 integration probe. See docs/project/neighborhood.md.
// Replay features over shared carved terrain with optional structure placements.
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
import net.minecraft.SharedConstants;
import net.minecraft.nbt.NbtIo;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.levelgen.feature.MonsterRoomFeature;
import net.minecraft.resources.Identifier;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.feature.BlueIceFeature;
import net.minecraft.world.level.levelgen.feature.BlockColumnFeature;
import net.minecraft.world.level.levelgen.feature.IcebergFeature;
import net.minecraft.world.level.levelgen.feature.GeodeFeature;
import net.minecraft.world.level.levelgen.feature.SimpleBlockFeature;
import net.minecraft.world.level.levelgen.feature.UnderwaterMagmaFeature;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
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
import net.minecraft.world.level.levelgen.feature.DiskFeature;
import net.minecraft.world.level.levelgen.feature.LakeFeature;
import net.minecraft.world.level.levelgen.feature.SequenceFeature;
import net.minecraft.world.level.levelgen.feature.SpringFeature;
import net.minecraft.world.level.levelgen.feature.SnowAndFreezeFeature;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.ticks.ScheduledTick;
import net.minecraft.world.level.levelgen.feature.OreFeature;
import net.minecraft.world.level.levelgen.feature.ScatteredOreFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;

class NeighborhoodVectors {
    private final Map<ChunkPos, ProtoChunk> chunks = new HashMap<>();
    private final NoiseBasedChunkGenerator generator;
    private final long seed;
    private final WorldGenLevel level;
    enum Pass { ORES, DEPOSITS, FREEZE, LAKES, PLANTS, OCEAN, ROOMS, VEGETATION, CAVES, PILOT, SPRINGS }
    private static final java.util.Set<String> VEGETATION = java.util.Set.of(
            "trees_snowy", "trees_taiga", "trees_water", "trees_birch", "trees_birch_and_oak_leaf_litter",
            "trees_plains", "trees_savanna", "forest_flowers", "seagrass_short", "seagrass_slightly_less_short",
            "glow_lichen", "sculk_vein");
    private static final java.util.Set<String> CAVES = java.util.Set.of(
            "ice_crevasse", "large_icicle", "icicle_cluster", "sulfur_spike", "sulfur_spike_cluster",
            "pointed_dripstone", "dripstone_cluster", "large_dripstone", "rooted_azalea_tree",
            "moss_patch", "moss_patch_ceiling", "lush_caves_clay", "vines");
    private final RegistryAccess.Frozen registry;
    private final RandomState state;
    private RandomSource regionRandom;
    private final Pass pass;
    private long order;
    private NeighborhoodStructures structures;

    NeighborhoodVectors(RegistryAccess.Frozen registry, long seed, int cx, int cz, Pass pass, int side) throws Exception {
        this.registry = registry;
        this.seed = seed;
        this.pass = pass;
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed, profile.value());
        var height = LevelHeightAccessor.create(-64, 384);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        for (int z = cz - 1; z <= cz + side; ++z) {
            for (int x = cx - 1; x <= cx + side; ++x) {
                var pos = new ChunkPos(x, z);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                TerrainVectors.materialize(state, generator, create, chunk, true);
                Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
                Heightmap.copyHeightmap(chunk, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
                Heightmap.copyHeightmap(chunk, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
                chunk.setPersistedStatus(ChunkStatus.TERRAIN);
                chunks.put(pos, chunk);
            }
        }
        level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getSeed" -> seed;
                    case "getMaxY" -> 319;
                    case "getLevel" -> structures.server.overworld();
                    case "addFreshEntity" -> structures.capture(args[0]);
                    case "getCurrentDifficultyAt" -> structures.server.overworld().getCurrentDifficultyAt((BlockPos)args[0]);
                    case "addFreshEntityWithPassengers" -> {
                        structures.guardian(args[0]);
                        yield null;
                    }
                    case "environmentAttributes" -> structures.server.overworld().environmentAttributes();
                    case "getServer" -> structures.server;
                    case "isClientSide" -> false;
                    case "registryAccess" -> registry;
                    case "enabledFeatures" -> structures.server.overworld().enabledFeatures();
                    case "updateNeighborsAt" -> null;
                    case "getRandom" -> regionRandom;
                    case "isStateAtPosition" -> testState((BlockPos)args[0], args[1]);
                    case "isFluidAtPosition" -> testFluid((BlockPos)args[0], args[1]);
                    case "getSeaLevel" -> 63;
                    case "getBrightness" -> {
                        if (args[0] != LightLayer.BLOCK) throw new AssertionError(args[0]);
                        yield 0;
                    }
                    case "getBlockEntity" -> {
                        var pos = ((BlockPos)args[0]).immutable();
                        var chunk = at(pos);
                        var block = chunk.getBlockState(pos);
                        if (chunk.getBlockEntity(pos) == null && block.getBlock() instanceof EntityBlock factory) {
                            var entity = factory.newBlockEntity(pos, block);
                            if (entity != null) chunk.setBlockEntity(entity);
                        }
                        var entity = chunk.getBlockEntity(pos);
                        yield args.length == 1 ? entity : java.util.Optional.ofNullable(entity)
                                .filter(e -> e.getType() == args[1]);
                    }
                    case "getHeight" -> args == null ? 384 : getHeight((Heightmap.Types)args[0],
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
                        var before = target.getBlockState(pos);
                        target.setBlockState(pos, block, flags);
                        if (before.hasBlockEntity() && before.getBlock() != block.getBlock()) {
                            target.removeBlockEntity(pos);
                        }
                        if (block.is(net.minecraft.world.level.block.Blocks.POTENT_SULFUR)
                                && target.getBlockEntity(pos) == null) {
                            var factory = (EntityBlock)block.getBlock();
                            target.setBlockEntity(factory.newBlockEntity(pos.immutable(), block));
                        }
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
        var origin = new BlockPos(cx * 16, -64, cz * 16);
        var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long decoration = random.setDecorationSeed(seed, origin.getX(), origin.getZ());
        for (int step = 0; step < table.size(); ++step) {
            if (structures != null) structures.place(out, level, chunk(cx, cz), step, decoration, random);
            var group = table.get(step);
            for (var slot : group.features()) {
                var feature = slot.feature().value();
                boolean ore = feature instanceof OreFeature || feature instanceof ScatteredOreFeature;
                boolean extra = feature instanceof DiskFeature || feature instanceof SpringFeature;
                boolean frost = feature instanceof SnowAndFreezeFeature;
                boolean underground = feature instanceof LakeFeature || (feature instanceof SequenceFeature
                        && slot.feature().unwrapKey().orElseThrow().identifier().toString().startsWith("minecraft:ice_cave_ore_"));
                boolean plants = feature instanceof GeodeFeature || feature instanceof UnderwaterMagmaFeature
                        || feature instanceof SimpleBlockFeature;
                boolean ocean = feature instanceof IcebergFeature || feature instanceof BlueIceFeature
                        || feature instanceof BlockColumnFeature;
                boolean enabled = pass == Pass.PILOT || ore
                        || extra && pass.compareTo(Pass.DEPOSITS) >= 0
                        || frost && pass.compareTo(Pass.FREEZE) >= 0
                        || underground && pass.compareTo(Pass.LAKES) >= 0
                        || plants && pass.compareTo(Pass.PLANTS) >= 0
                        || ocean && pass.compareTo(Pass.OCEAN) >= 0
                        || feature instanceof MonsterRoomFeature && pass.compareTo(Pass.ROOMS) >= 0
                        || pass.compareTo(Pass.VEGETATION) >= 0 && slot.feature().unwrapKey()
                                .map(key -> VEGETATION.contains(key.identifier().getPath())).orElse(false)
                        || pass.compareTo(Pass.CAVES) >= 0 && slot.feature().unwrapKey()
                                .map(key -> CAVES.contains(key.identifier().getPath())).orElse(false);
                if (!enabled) continue;
                if (biomes.stream().noneMatch(b -> b.value().getGenerationSettings().hasFeature(slot))) continue;
                int index = group.indexMapping().applyAsInt(slot);
                random.setFeatureSeed(decoration, index, step);
                int before = random.getCount();
                boolean success = placer.placeWithBiomeCheck(slot, random, origin);
                out.writeByte(step);
                out.writeShort(index);
                out.writeBoolean(success);
                out.writeInt(random.getCount() - before);
            }
        }
        out.writeByte(255);
    }

    private void dumpRow(DataOutputStream out, int cx, int z, int side) throws IOException {
        var pos = new BlockPos.MutableBlockPos();
        for (int x = cx - 1; x <= cx + side; ++x) {
            var chunk = chunk(x, z);
            for (int y = -64; y < 320; ++y) {
                for (int dz = 0; dz < 16; ++dz) {
                    for (int dx = 0; dx < 16; ++dx) {
                        pos.set(16 * x + dx, y, 16 * z + dz);
                        out.writeShort(Block.getId(chunk.getBlockState(pos)));
                    }
                }
            }
            for (var kind : List.of(Heightmap.Types.WORLD_SURFACE, Heightmap.Types.OCEAN_FLOOR,
                    Heightmap.Types.MOTION_BLOCKING, Heightmap.Types.MOTION_BLOCKING_NO_LEAVES,
                    Heightmap.Types.WORLD_SURFACE_WG, Heightmap.Types.OCEAN_FLOOR_WG)) {
                for (int dz = 0; dz < 16; ++dz) {
                    for (int dx = 0; dx < 16; ++dx) out.writeShort(chunk.getHeight(kind, dx, dz) + 1);
                }
            }
            if (pass != Pass.ORES) dumpPending(out, chunk);
            if (pass.compareTo(Pass.ROOMS) >= 0) {
                out.writeInt(chunk.getBlockEntities().size());
                for (var entity : chunk.getBlockEntities().values()) {
                    var bytes = new java.io.ByteArrayOutputStream();
                    NbtIo.write(entity.saveWithFullMetadata(registry), new DataOutputStream(bytes));
                    out.writeInt(bytes.size());
                    bytes.writeTo(out);
                }
            }
            if (structures != null) structures.dump(out, chunk.getPos());
        }
    }

    private void dumpPending(DataOutputStream out, ProtoChunk chunk) throws IOException {
        for (var section : chunk.getPostProcessing()) {
            out.writeInt(section == null ? 0 : section.size());
            if (section != null) for (short mark : section) out.writeShort(mark);
        }
        var ticks = chunk.getTicksForSerialization(0L);
        if (pass.compareTo(Pass.LAKES) >= 0) {
            out.writeInt(ticks.blocks().size());
            for (var tick : ticks.blocks()) {
                out.writeShort(Block.getId(tick.type().defaultBlockState()));
                out.writeInt(tick.pos().getX());
                out.writeInt(tick.pos().getY());
                out.writeInt(tick.pos().getZ());
                out.writeInt(tick.delay());
                out.writeInt(tick.priority().getValue());
            }
        } else if (!ticks.blocks().isEmpty()) throw new AssertionError("Unexpected block tick");
        out.writeInt(ticks.fluids().size());
        for (var tick : ticks.fluids()) {
            if (tick.type() != Fluids.WATER && tick.type() != Fluids.LAVA) throw new AssertionError(tick);
            out.writeBoolean(tick.type() == Fluids.LAVA);
            out.writeInt(tick.pos().getX());
            out.writeInt(tick.pos().getY());
            out.writeInt(tick.pos().getZ());
            out.writeInt(tick.delay());
            out.writeInt(tick.priority().getValue());
        }
    }

    static void square(Path output, net.minecraft.gametest.framework.GameTestServer server,
            Pass pass, boolean zero) throws Exception {
        if (pass == Pass.SPRINGS) {
            var region = new NeighborhoodVectors(server.registryAccess(), 0L, -1, -1, pass, 1);
            region.structures = new NeighborhoodStructures(server, region.generator, region.state,
                    LevelHeightAccessor.create(-64,384), 0L, -1, 1, false);
            region.springTrials(output);
            return;
        }
        int first = zero ? -17 : 1007, side = 34;
        var region = new NeighborhoodVectors(server.registryAccess(), zero ? 0L : 12345L, first, first, pass, side);
        region.structures = new NeighborhoodStructures(server, region.generator, region.state,
                LevelHeightAccessor.create(-64,384), region.seed, first, side, pass == Pass.PILOT);
        try (var out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(
                output, StandardOpenOption.CREATE_NEW)))) {
            region.dumpSquare(out, first, side);
        }
    }

    // Force a configured selector at multiple heights and chunk edges.
    // Reuse the same neighborhood to check overwrites and tick deduplication.
    private void springTrials(Path output) throws Exception {
        var key = net.minecraft.resources.ResourceKey.create(Registries.FEATURE,
                Identifier.withDefaultNamespace("sulfur_spring"));
        var feature = registry.lookupOrThrow(Registries.FEATURE).getOrThrow(key).value();
        regionRandom = state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random"))
                .at(new ChunkPos(-1, -1).getWorldPosition());
        try (var out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(
                output, StandardOpenOption.CREATE_NEW)))) {
            for (int i = 0; i < 256; ++i) {
                var at = new BlockPos(-16 + 15 * ((i >> 4) & 1), 20 * (i % 16) - 40, -1 - 15 * ((i >> 5) & 1));
                var random = new WorldgenRandom(new XoroshiroRandomSource(i));
                out.writeBoolean(feature.place(level, generator, random, at));
                out.writeInt(random.getCount());
            }
            for (int z = -2; z <= 0; ++z) dumpRow(out, -1, z, 1);
        }
    }

    private void dumpSquare(DataOutputStream out, int first, int side) throws Exception {
        for (int z = first; z < first + side; ++z) {
            for (int x = first; x < first + side; ++x) decorate(out, x, z);
            dumpRow(out, first, z - 1, side);
        }
        dumpRow(out, first, first + side - 1, side);
        dumpRow(out, first, first + side, side);
    }

    public static void main(String[] args) throws Exception {
        if (args.length < 1 || args.length > 2) {
            throw new IllegalArgumentException("Expected new file [--deposits|--freeze|--lakes|--plants|--square|--rooms|--mines|--vegetation|--vegetation-zero|--caves|--caves-zero|--pilot|--pilot-zero|--springs]");
        }
        var pass = args.length == 1 ? Pass.ORES : switch (args[1]) {
            case "--deposits" -> Pass.DEPOSITS;
            case "--freeze" -> Pass.FREEZE;
            case "--lakes" -> Pass.LAKES;
            case "--plants" -> Pass.PLANTS;
            case "--square" -> Pass.OCEAN;
            case "--rooms", "--mines" -> Pass.ROOMS;
            case "--vegetation", "--vegetation-zero" -> Pass.VEGETATION;
            case "--caves", "--caves-zero" -> Pass.CAVES;
            case "--pilot", "--pilot-zero" -> Pass.PILOT;
            case "--springs" -> Pass.SPRINGS;
            default -> throw new IllegalArgumentException(args[1]);
        };
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        if (args.length == 2 && (args[1].equals("--mines") || pass.compareTo(Pass.VEGETATION) >= 0)) {
            NeighborhoodStructures.run(Path.of(args[0]), pass, args[1].endsWith("-zero"));
            return;
        }
        var registry = DecorationVectors.loadRegistries();
        try (var out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(
                Path.of(args[0]), StandardOpenOption.CREATE_NEW)))) {
            if (pass.compareTo(Pass.OCEAN) >= 0) {
                // The selected 32 x 32 pilot needs a one-chunk decoration
                // border plus another one-chunk halo of carved terrain.
                int first = 1007, side = 34;
                var region = new NeighborhoodVectors(registry, 12345L, first, first, pass, side);
                region.dumpSquare(out, first, side);
                return;
            }
            var points = new java.util.ArrayList<>(List.of(new long[][] {
                    {12345L, 1023, 1023}, {0L, -1, -1}, {12345L, 4449, 7185}, {-1L, 0, -1}
            }));
            if (pass == Pass.FREEZE) points.addAll(List.of(new long[][] {
                    {172L, 7, -8}, {12345L, 534, 1638}, {12345L, 1693, 3635}, {12345L, -8972, 1849}
            }));
            if (pass == Pass.LAKES) points.addAll(List.of(new long[][] {
                    {12345L, -11305, 4147}, {12345L, -700, -7022}, {12345L, 480, -463}, {12345L, -349, -332}
            }));
            if (pass == Pass.PLANTS) points.addAll(List.of(new long[][] {
                    {12345L, 4, 13}, {12345L, -353, -336}, {12345L, -21, -4}, {12345L, 480, -463}
            }));
            for (long[] point : points) {
                int cx = (int)point[1], cz = (int)point[2];
                out.writeLong(point[0]);
                out.writeInt(cx);
                out.writeInt(cz);
                var region = new NeighborhoodVectors(registry, point[0], cx, cz, pass, 2);
                for (int z = cz; z <= cz + 1; ++z) {
                    for (int x = cx; x <= cx + 1; ++x) region.decorate(out, x, z);
                }
                for (int z = cz - 1; z <= cz + 2; ++z) region.dumpRow(out, cx, z, 2);
            }
        }
    }
}
