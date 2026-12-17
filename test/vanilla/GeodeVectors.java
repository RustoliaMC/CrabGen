// Vanilla 26.4 amethyst geode state rules, counted draws and ordered effects.
// Compile with DecorationVectors.java and TerrainVectors.java.
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BuddingAmethystBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.feature.GeodeFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.ticks.ProtoChunkTicks;
import net.minecraft.world.ticks.ScheduledTick;

class GeodeVectors {
    private final RegistryAccess.Frozen registry;
    private final NoiseBasedChunkGenerator generator;
    private final Map<ChunkPos, ProtoChunk> terrain = new HashMap<>();
    private final Map<BlockPos, BlockState> writes = new HashMap<>();
    private final WorldGenLevel world;
    private final BufferedWriter out;
    private final StringBuilder trace = new StringBuilder();
    private ProtoChunkTicks<Fluid> ticks = new ProtoChunkTicks<>();
    private long seed;
    private BlockPos origin;
    private String fixture;

    GeodeVectors(RegistryAccess.Frozen registry, BufferedWriter out) {
        this.registry = registry;
        this.out = out;
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> 384;
                    case "getSeed" -> seed;
                    case "getBiome" -> {
                        var pos = (BlockPos)args[0];
                        yield terrain.get(ChunkPos.containing(pos)).getBiome(pos.getX(), pos.getY(), pos.getZ());
                    }
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "ensureCanWrite" -> true;
                    case "setBlock" -> {
                        var pos = (BlockPos)args[0];
                        var value = (BlockState)args[1];
                        if ((int)args[2] != 2 || value.getPostProcessPos((WorldGenLevel)proxy, pos) != null) {
                            throw new AssertionError("Unexpected write flags or mark");
                        }
                        if (pos.getY() >= -64 && pos.getY() < 320) {
                            writes.put(pos.immutable(), value);
                            event("write", pos, Block.getId(value));
                        }
                        yield true;
                    }
                    case "scheduleTick" -> {
                        var pos = (BlockPos)args[0];
                        var fluid = (Fluid)args[1];
                        if ((int)args[2] != 0) throw new AssertionError("Unexpected tick delay");
                        ticks.schedule(new ScheduledTick<>(fluid, pos.immutable(), 0L, 0L));
                        event("tick", pos, BuiltInRegistries.FLUID.getKey(fluid));
                        yield null;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private void event(String kind, BlockPos pos, Object value) {
        trace.append(kind).append(' ').append(pos.getX()).append(' ').append(pos.getY()).append(' ')
                .append(pos.getZ()).append(' ').append(value).append('\n');
    }

    private BlockState read(BlockPos pos) {
        var value = writes.get(pos);
        if (value != null) return value;
        if (pos.getY() < -64 || pos.getY() >= 320) return Blocks.VOID_AIR.defaultBlockState();
        if (fixture == null) return terrain.get(ChunkPos.containing(pos)).getBlockState(pos);
        int x = pos.getX() - origin.getX();
        int y = pos.getY() - origin.getY();
        int z = pos.getZ() - origin.getZ();
        int band = Math.floorMod(x + 3 * y - z, 6);
        if (fixture.equals("wet") && (x < 4 || x > 6 || y < 4 || y > 6 || z < 4 || z > 6)) {
            return switch (band) {
                case 0 -> Blocks.LAVA.defaultBlockState();
                case 1 -> Blocks.LAVA.defaultBlockState().setValue(LiquidBlock.LEVEL, 2);
                case 2 -> Blocks.WATER.defaultBlockState().setValue(LiquidBlock.LEVEL, 8);
                default -> Blocks.WATER.defaultBlockState();
            };
        }
        return (switch (fixture) {
            case "rock", "wet" -> Blocks.STONE;
            case "air" -> Blocks.CAVE_AIR;
            case "invalid" -> Blocks.PACKED_ICE;
            case "partial" -> band < 2 ? Blocks.BEDROCK : Blocks.STONE;
            case "protected" -> band < 4 ? Blocks.CHEST : Blocks.DIRT;
            default -> throw new AssertionError(fixture);
        }).defaultBlockState();
    }

    private void finish(boolean success, WorldgenRandom random, int before) throws IOException {
        for (var tick : ticks.pack(0L)) {
            if (tick.delay() != 0 || tick.priority().getValue() != 0) throw new AssertionError(tick);
            event("stored", tick.pos(), BuiltInRegistries.FLUID.getKey(tick.type()));
        }
        out.append(trace);
        out.write("end " + success + " " + (random.getCount() - before) + " " + random.nextLong() + "\n");
        trace.setLength(0);
        ticks = new ProtoChunkTicks<>();
        writes.clear();
    }

    private void states(GeodeFeature feature) throws IOException {
        var settings = feature.blockSettings();
        var layers = feature.layerSettings();
        var crack = feature.crackSettings();
        if (feature.minGenOffset() != -16 || feature.maxGenOffset() != 16
                || feature.noiseMultiplier() != 0.05 || !feature.placementsRequireLayer0Alternate()
                || feature.usePotentialPlacementsChance() != 0.35
                || feature.distributionPoints().minInclusive() != 3 || feature.distributionPoints().maxInclusive() != 4
                || feature.pointOffset().minInclusive() != 1 || feature.pointOffset().maxInclusive() != 2
                || layers.filling != 1.7 || layers.innerLayer != 2.2 || layers.middleLayer != 3.2 || layers.outerLayer != 4.2
                || crack.baseCrackSize != 2.0 || crack.crackPointOffset != 2) {
            throw new AssertionError("Unexpected geode codec defaults");
        }
        for (var state : Block.BLOCK_STATE_REGISTRY) {
            var fluid = state.getFluidState();
            var type = fluid.isEmpty() ? "-" : BuiltInRegistries.FLUID.getKey(fluid.getType()).toString();
            var grow = BuddingAmethystBlock.canClusterGrowAtState(state) ? Boolean.toString(fluid.isSource()) : "-";
            out.write(Block.getId(state) + " " + (state.isAir() || state.is(settings.invalidBlocks()))
                    + " " + state.is(settings.cannotReplace()) + " " + type + " " + grow + "\n");
        }
    }

    private void direct(GeodeFeature feature) throws IOException {
        int index = 0;
        for (long worldSeed : new long[] {0L, -1L, 12345L}) {
            seed = worldSeed;
            for (String name : List.of("rock", "wet", "air", "invalid", "partial", "protected")) {
                fixture = name;
                for (int y : new int[]{-58, -16, 0, 30, 312}) {
                    int x = index % 2 == 0 ? -1 : 16;
                    int z = index % 3 == 0 ? -17 : 511;
                    origin = new BlockPos(x, y, z);
                    long stream = 47291L ^ (0x9e3779b97f4a7c15L * index++);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(stream));
                    out.write("direct " + seed + " " + name + " " + stream + " " + x + " " + y + " " + z + "\n");
                    finish(feature.place(world, generator, random, origin), random, 0);
                }
            }
        }
        fixture = null;
    }

    private void prepare(RandomState state, int cx, int cz) throws Exception {
        terrain.clear();
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var height = LevelHeightAccessor.create(-64, 384);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        for (int z = cz - 1; z <= cz + 1; ++z) {
            for (int x = cx - 1; x <= cx + 1; ++x) {
                var pos = new ChunkPos(x, z);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                TerrainVectors.materialize(state, generator, create, chunk, true);
                terrain.put(pos, chunk);
            }
        }
    }

    private void run() throws Exception {
        var table = FeatureSorter.buildFeaturesPerStep(List.copyOf(generator.getBiomeSource().possibleBiomes()),
                b -> b.value().getGenerationSettings().features(), true);
        var placer = new FeaturePlacer(world, generator);
        int samples = 0;
        for (int step = 0; step < table.size(); ++step) {
            var group = table.get(step);
            for (var slot : group.features()) {
                if (!(slot.feature().value() instanceof GeodeFeature feature)) continue;
                states(feature);
                direct(feature);
                seed = 12345L;
                var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed,
                        generator.generatorSettings().value());
                int index = group.indexMapping().applyAsInt(slot);
                for (int n = 0; n < 10000 && samples < 20; ++n) {
                    int cx = n % 2 == 0 ? n : -n, cz = 17 - n;
                    var rng = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = rng.setDecorationSeed(seed, cx * 16, cz * 16);
                    rng.setFeatureSeed(decoration, index, step);
                    if (rng.nextFloat() >= 1.0F / 24) continue;
                    prepare(state, cx, cz);
                    rng.setFeatureSeed(decoration, index, step);
                    int before = rng.getCount();
                    origin = new BlockPos(cx * 16, -64, cz * 16);
                    out.write("placed " + seed + " " + cx + " " + cz + "\n");
                    finish(placer.placeWithBiomeCheck(slot, rng, origin), rng, before);
                    ++samples;
                }
            }
        }
        if (samples != 20) throw new AssertionError("Geode placements missing");
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            new GeodeVectors(DecorationVectors.loadRegistries(), out).run();
        }
    }
}
