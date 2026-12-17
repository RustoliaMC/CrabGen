// 26.4 multiface growth effects and counted draws on controlled and real terrain.
// Compile with TerrainVectors.java and DecorationVectors.java.
import java.io.BufferedWriter;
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
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.MultifaceBlock;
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
import net.minecraft.world.level.levelgen.feature.MultifaceGrowthFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;

class MultifaceVectors {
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
    private static final long SEED = 12345L;
    private static final int SIDE = 8;
    private BlockPos origin;
    private Block growth;
    private boolean primary;

    private final class Sink extends ProtoChunk {
        Sink(ChunkPos pos) {
            super(pos, UpgradeData.EMPTY, LevelHeightAccessor.create(-64, 384), palettes, null);
        }

        @Override public void markPosForPostProcessing(BlockPos pos) {
            super.markPosForPostProcessing(pos);
            if (!isInsideBuildHeight(pos)) return;
            event("mark", pos);
            trace.append('\n');
        }
    }

    MultifaceVectors(RegistryAccess.Frozen registry, BufferedWriter out) {
        this.registry = registry;
        this.out = out;
        palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "setBlockAndUpdate" -> {
                        primary = true;
                        try {
                            yield InvocationHandler.invokeDefault(proxy, method, args);
                        } finally {
                            primary = false;
                        }
                    }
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
                        if ((int)args[2] != (primary ? 3 : 2)) throw new AssertionError("Unexpected update flags");
                        var chunk = sink(pos);
                        chunk.setBlockState(pos, state, (int)args[2]);
                        if (chunk.isInsideBuildHeight(pos)) {
                            writes.put(pos.immutable(), state);
                            event(primary ? "place" : "spread", pos);
                            trace.append(' ').append(Block.getId(state)).append('\n');
                        } else if (!chunk.getBlockState(pos).is(Blocks.VOID_AIR)) {
                            throw new AssertionError("Out-of-height write retained");
                        }
                        if (state.getPostProcessPos((WorldGenLevel)proxy, pos) != null) {
                            throw new AssertionError("Unexpected generic mark");
                        }
                        yield true;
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
        int x = pos.getX() - origin.getX(), z = pos.getZ() - origin.getZ();
        int dy = y - origin.getY();
        boolean center = x == 0 && dy == 0 && z == 0;
        if (fixture.equals("merge") || fixture.equals("occupied")) {
            var face = fixture.equals("merge") ? Direction.NORTH : Direction.EAST;
            if (x == 1) return growth.defaultBlockState().setValue(MultifaceBlock.getFaceProperty(face), true)
                    .setValue(MultifaceBlock.WATERLOGGED, true);
            return (x == 2 ? Blocks.STONE : Blocks.AIR).defaultBlockState();
        }
        if (fixture.equals("flow") && x != 1) {
            return Blocks.WATER.defaultBlockState().setValue(LiquidBlock.LEVEL, 5);
        }
        boolean pillar = x == 1 && dy == 0 && z == 0;
        return (switch (fixture) {
            case "shell" -> center ? Blocks.WATER : Blocks.STONE;
            case "plane", "flow" -> x == 1 ? Blocks.STONE : Blocks.CAVE_AIR;
            case "source" -> x == 1 ? Blocks.STONE : Blocks.WATER;
            case "wrap", "edge" -> pillar ? Blocks.STONE : Blocks.AIR;
            case "leaves" -> pillar ? Blocks.STONE : x == 1 ? Blocks.OAK_LEAVES : Blocks.AIR;
            case "sculk" -> pillar ? Blocks.STONE : x == 1 ? Blocks.SCULK : Blocks.AIR;
            case "grass" -> x == 1 ? Blocks.STONE : center ? Blocks.AIR : Blocks.SHORT_GRASS;
            case "fire" -> x == 1 ? Blocks.STONE : center ? Blocks.AIR : Blocks.FIRE;
            case "near" -> x == 2 ? Blocks.STONE : Blocks.AIR;
            case "far" -> x == 3 ? Blocks.STONE : Blocks.AIR;
            case "floor" -> dy == -1 ? Blocks.STONE : Blocks.AIR;
            case "sulfur" -> x == 1 ? Blocks.SULFUR : Blocks.AIR;
            case "blocked" -> Blocks.STONE;
            default -> throw new AssertionError(fixture);
        }).defaultBlockState();
    }

    private void finish(boolean ok, WorldgenRandom rng, int before) throws IOException {
        out.append(trace);
        out.write("end " + ok + " " + (rng.getCount() - before) + " " + rng.nextLong() + "\n");
        trace.setLength(0);
    }

    private void direct(String id, MultifaceGrowthFeature feature) throws IOException {
        growth = feature.placeBlock();
        for (String name : List.of("shell", "plane", "flow", "source", "wrap", "edge", "leaves", "sculk",
                "grass", "fire", "near", "far", "floor", "sulfur", "blocked", "merge", "occupied")) {
            fixture = name;
            for (int i = 0; i < 32; ++i) {
                long seed = SEED ^ (0x9e3779b97f4a7c15L * i);
                int x = i % 2 == 0 ? -1 : 16;
                int z = i % 3 == 0 ? -17 : 511;
                int y = name.equals("edge") ? (i % 2 == 0 ? -64 : 319) : -31;
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                origin = new BlockPos(x, y, z);
                out.write("direct " + id + " " + name + " " + seed + " " + x + " " + y + " " + z + "\n");
                finish(feature.place(world, generator, random, origin), random, 0);
                writes.clear();
            }
        }
        fixture = null;
    }

    private static void states(BufferedWriter out) throws IOException {
        var view = EmptyBlockGetter.INSTANCE;
        for (var state : Block.BLOCK_STATE_REGISTRY) {
            int attach = 0, sturdy = 0;
            for (var side : Direction.values()) {
                int bit = 1 << side.ordinal();
                if (MultifaceBlock.canAttachTo(view, side.getOpposite(), BlockPos.ZERO, state)) attach |= bit;
                if (state.isFaceSturdy(view, BlockPos.ZERO, side)) sturdy |= bit;
            }
            out.write(Block.getId(state) + " " + attach + " " + sturdy + "\n");
        }
    }

    private void run() throws Exception {
        var table = FeatureSorter.buildFeaturesPerStep(List.copyOf(generator.getBiomeSource().possibleBiomes()),
                b -> b.value().getGenerationSettings().features(), true);
        var configured = registry.lookupOrThrow(Registries.FEATURE);
        for (var group : table) {
            for (var slot : group.features()) {
                var feature = slot.feature().value();
                if (feature instanceof MultifaceGrowthFeature multiface) {
                    direct(configured.getKey(feature).toString(), multiface);
                }
            }
        }
        var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), SEED,
                generator.generatorSettings().value());
        var biome = generator.getBiomeSource().createUncachedResolver(state);
        for (int z = -128; z <= 128; z += 4) {
            for (int x = -128; x <= 128; x += 4) {
                if (biome.getNoiseBiome(x * 4, -10, z * 4).is(Biomes.DEEP_DARK)) {
                    square(state, x - SIDE / 2, z - SIDE / 2, table);
                    square(state, 1008, 1008, table);
                    return;
                }
            }
        }
        throw new AssertionError("Expected a deep dark sample");
    }

    private void square(RandomState state, int west, int north,
                        List<FeatureSorter.StepFeatureData> table) throws Exception {
        terrain.clear();
        sinks.clear();
        writes.clear();
        out.write("square " + west + " " + north + " " + SIDE + "\n");
        var placer = new FeaturePlacer(world, generator);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var height = LevelHeightAccessor.create(-64, 384);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        for (int south = north - 1; south <= north + SIDE; ++south) {
            for (int x = west - 1; x <= west + SIDE; ++x) {
                var pos = new ChunkPos(x, south);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                TerrainVectors.materialize(state, generator, create, chunk, true);
                Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
                Heightmap.copyHeightmap(chunk, Heightmap.Types.OCEAN_FLOOR, Heightmap.Types.OCEAN_FLOOR_WG);
                terrain.put(pos, chunk);
            }
            if (south <= north) continue;
            int cz = south - 1;
            for (int cx = west; cx < west + SIDE; ++cx) {
                var biomes = new HashSet<Holder<Biome>>();
                for (int z = cz - 1; z <= cz + 1; ++z) {
                    for (int x = cx - 1; x <= cx + 1; ++x) {
                        terrain.get(new ChunkPos(x, z)).collectBiomesInPalette(biomes);
                    }
                }
                var origin = new BlockPos(cx * 16, -64, cz * 16);
                var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                long decoration = random.setDecorationSeed(SEED, cx * 16, cz * 16);
                out.write("chunk " + cx + " " + cz + "\n");
                for (int step = 0; step < table.size(); ++step) {
                    var group = table.get(step);
                    for (var slot : group.features()) {
                        var feature = slot.feature().value();
                        if (!(feature instanceof MultifaceGrowthFeature)) continue;
                        if (biomes.stream().noneMatch(b -> b.value().getGenerationSettings().hasFeature(slot))) continue;
                        random.setFeatureSeed(decoration, group.indexMapping().applyAsInt(slot), step);
                        int before = random.getCount();
                        out.write("slot " + placed.getKey(slot) + "\n");
                        finish(placer.placeWithBiomeCheck(slot, random, origin), random, before);
                    }
                }
            }
            terrain.keySet().removeIf(p -> p.z() < cz);
            out.flush();
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new trace path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            var registry = DecorationVectors.loadRegistries();
            states(out);
            new MultifaceVectors(registry, out).run();
        }
    }
}
