// 26.4 lava lake effects and counted draws on controlled and real terrain.
// Compile with TerrainVectors.java and DecorationVectors.java.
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
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.feature.LakeFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.ticks.ScheduledTick;

class LakeVectors {
    private final RegistryAccess.Frozen registry;
    private final NoiseBasedChunkGenerator generator;
    private final PalettedContainerFactory palettes;
    private final Map<ChunkPos, ProtoChunk> terrain = new HashMap<>();
    private final Map<ChunkPos, Sink> sinks = new HashMap<>();
    private final Map<BlockPos, BlockState> writes = new HashMap<>();
    private final WorldGenLevel world;
    private final BufferedWriter out;
    private final StringBuilder trace = new StringBuilder();
    private String fixture;
    private int waterline;
    private int ticks;
    private int marks;

    private final class Sink extends ProtoChunk {
        Sink(ChunkPos pos) {
            super(pos, UpgradeData.EMPTY, LevelHeightAccessor.create(-64, 384), palettes, null);
        }

        @Override public void markPosForPostProcessing(BlockPos pos) {
            super.markPosForPostProcessing(pos);
            marks++;
            event("mark", pos);
            trace.append('\n');
        }
    }

    LakeVectors(RegistryAccess.Frozen registry, BufferedWriter out) {
        this.registry = registry;
        this.out = out;
        palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> {
                        if (args == null) yield 384;
                        int x = (int)args[1], z = (int)args[2];
                        yield terrain.get(new ChunkPos(x >> 4, z >> 4))
                                .getHeight((Heightmap.Types)args[0], x, z) + 1;
                    }
                    case "getBiome" -> {
                        var pos = (BlockPos)args[0];
                        yield terrain.get(ChunkPos.containing(pos)).getBiome(pos.getX(), pos.getY(), pos.getZ());
                    }
                    case "getChunk" -> sink((BlockPos)args[0]);
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "ensureCanWrite" -> true;
                    case "setBlock" -> {
                        var pos = (BlockPos)args[0];
                        var state = (BlockState)args[1];
                        if ((int)args[2] != 2) throw new AssertionError("Unexpected update flags");
                        var chunk = sink(pos);
                        chunk.setBlockState(pos, state, 2);
                        if (chunk.isInsideBuildHeight(pos)) {
                            writes.put(pos.immutable(), state);
                            event("write", pos);
                            trace.append(' ').append(Block.getId(state)).append('\n');
                        } else if (!chunk.getBlockState(pos).is(Blocks.VOID_AIR)) {
                            throw new AssertionError("Out-of-height write retained");
                        }
                        if (state.getPostProcessPos((WorldGenLevel)proxy, pos) != null) {
                            throw new AssertionError("Unexpected generic mark");
                        }
                        yield true;
                    }
                    case "scheduleTick" -> {
                        var pos = (BlockPos)args[0];
                        if (args[1] != Blocks.CAVE_AIR || (int)args[2] != 0) throw new AssertionError("Tick type");
                        sink(pos).getBlockTicks().schedule(new ScheduledTick<>(Blocks.CAVE_AIR, pos.immutable(), 0, ticks++));
                        event("tick", pos);
                        trace.append(' ').append(Block.getId(Blocks.CAVE_AIR.defaultBlockState())).append(" 0\n");
                        yield null;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private Sink sink(BlockPos pos) {
        return sinks.computeIfAbsent(ChunkPos.containing(pos), Sink::new);
    }

    private void event(String kind, BlockPos pos) {
        trace.append(kind).append(' ').append(pos.getX()).append(' ').append(pos.getY()).append(' ').append(pos.getZ());
    }

    private BlockState read(BlockPos pos) {
        var state = writes.get(pos);
        if (state != null) return state;
        int y = pos.getY();
        if (y < -64 || y >= 320) return Blocks.VOID_AIR.defaultBlockState();
        if (fixture == null) return terrain.get(ChunkPos.containing(pos)).getBlockState(pos);
        boolean lower = y < waterline;
        int band = Math.floorMod(pos.getX() + 3 * pos.getZ(), 5);
        if (fixture.equals("flow") && lower) return Blocks.LAVA.defaultBlockState().setValue(LiquidBlock.LEVEL, 1);
        return (switch (fixture) {
            case "rock" -> Blocks.STONE;
            case "air" -> Blocks.AIR;
            case "bedrock" -> Blocks.BEDROCK;
            case "flat" -> lower ? Blocks.DIRT : Blocks.AIR;
            case "flow" -> Blocks.STONE;
            case "lava" -> lower ? Blocks.LAVA : Blocks.AIR;
            case "liquid" -> lower ? Blocks.STONE : Blocks.WATER;
            case "protected" -> switch (band) {
                case 0 -> Blocks.BEDROCK;
                case 1 -> Blocks.OAK_LOG;
                case 2 -> Blocks.CHEST;
                case 3 -> lower ? Blocks.DIRT : Blocks.OAK_LEAVES;
                default -> Blocks.STONE;
            };
            default -> throw new AssertionError(fixture);
        }).defaultBlockState();
    }

    private void finish(boolean success, WorldgenRandom random, int before) throws IOException {
        int storedTicks = 0, storedMarks = 0;
        for (var sink : sinks.values()) {
            var pending = sink.getTicksForSerialization(0L);
            if (!pending.fluids().isEmpty()) throw new AssertionError("Unexpected fluid tick");
            for (var tick : pending.blocks()) {
                if (tick.type() != Blocks.CAVE_AIR || tick.delay() != 0 || tick.priority().getValue() != 0) {
                    throw new AssertionError(tick);
                }
                storedTicks++;
            }
            for (var section : sink.getPostProcessing()) storedMarks += section == null ? 0 : section.size();
        }
        if (storedTicks != ticks || storedMarks != marks) throw new AssertionError("Protochunk event count changed");
        out.append(trace);
        out.write("end " + success + " " + (random.getCount() - before) + " " + random.nextLong() + "\n");
        trace.setLength(0);
        marks = ticks = 0;
        sinks.clear();
        writes.clear();
    }

    private void direct(LakeFeature lake) throws IOException {
        int index = 0;
        for (String name : List.of("rock", "air", "bedrock", "flat", "flow", "lava", "liquid", "protected")) {
            fixture = name;
            for (int y : new int[]{-64, -60, -59, -1, 0, 63, 104, 318, 319, 320}) {
                waterline = y;
                int x = index % 2 == 0 ? -1 : 16;
                int z = index % 3 == 0 ? -17 : 511;
                long seed = 12345L ^ (0x9e3779b97f4a7c15L * index++);
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                out.write("direct " + fixture + " " + seed + " " + x + " " + y + " " + z + "\n");
                finish(lake.place(world, generator, random, new BlockPos(x, y, z)), random, 0);
            }
        }
        fixture = null;
    }

    private void prepare(RandomState state, int cx, int cz) throws Exception {
        terrain.clear();
        var height = LevelHeightAccessor.create(-64, 384);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        for (int z = cz - 1; z <= cz + 1; ++z) {
            for (int x = cx - 1; x <= cx + 1; ++x) {
                var pos = new ChunkPos(x, z);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                TerrainVectors.materialize(state, generator, create, chunk, true);
                Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
                Heightmap.copyHeightmap(chunk, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
                Heightmap.copyHeightmap(chunk, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
                terrain.put(pos, chunk);
            }
        }
    }

    private void placed() throws Exception {
        long seed = 12345L;
        var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed,
                generator.generatorSettings().value());
        var table = FeatureSorter.buildFeaturesPerStep(List.copyOf(generator.getBiomeSource().possibleBiomes()),
                b -> b.value().getGenerationSettings().features(), true);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var placer = new FeaturePlacer(world, generator);
        int features = 0;
        for (int step = 0; step < table.size(); ++step) {
            var group = table.get(step);
            for (var slot : group.features()) {
                if (!(slot.feature().value() instanceof LakeFeature lake)) continue;
                if (++features == 1) direct(lake);
                int index = group.indexMapping().applyAsInt(slot);
                String id = placed.getKey(slot).toString();
                boolean surface = id.endsWith("_surface");
                int samples = 0;
                for (int n = 0; n < 50000 && samples < 10; ++n) {
                    int cx = n % 2 == 0 ? n : -n, cz = 17 - n;
                    var rng = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = rng.setDecorationSeed(seed, cx * 16, cz * 16);
                    rng.setFeatureSeed(decoration, index, step);
                    // Preselect likely attempts, then reseed for stock placement.
                    if (rng.nextFloat() >= 1.0F / (surface ? 200 : 9)) continue;
                    rng.nextInt(16);
                    rng.nextInt(16);
                    if (!surface && rng.nextInt(320) >= 48) continue;
                    prepare(state, cx, cz);
                    rng.setFeatureSeed(decoration, index, step);
                    int before = rng.getCount();
                    var origin = new BlockPos(cx * 16, -64, cz * 16);
                    out.write("placed " + id + " " + seed + " " + cx + " " + cz + "\n");
                    finish(placer.placeWithBiomeCheck(slot, rng, origin), rng, before);
                    ++samples;
                }
                if (samples != 10) throw new AssertionError("Could not select enough terrain samples");
            }
        }
        if (features != 2) throw new AssertionError("Unexpected lake slot count");
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            new LakeVectors(DecorationVectors.loadRegistries(), out).placed();
        }
    }
}
