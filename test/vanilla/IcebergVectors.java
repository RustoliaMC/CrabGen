// 26.4 frozen-ocean features, including a rolling 512 by 512 block trial.
// Compile with TerrainVectors.java and DecorationVectors.java.
import java.io.BufferedOutputStream;
import java.io.BufferedWriter;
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
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.feature.BlueIceFeature;
import net.minecraft.world.level.levelgen.feature.Feature;
import net.minecraft.world.level.levelgen.feature.IcebergFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;

class IcebergVectors {
    private static final int FIRST = 1008, LAST = 1039;
    private static final long SEED = 12345L;
    private final RegistryAccess.Frozen registry;
    private final NoiseBasedChunkGenerator generator;
    private final Map<ChunkPos, ProtoChunk> terrain = new HashMap<>();
    private final Map<BlockPos, BlockState> writes = new HashMap<>();
    private final WorldGenLevel world;
    private final BufferedWriter out;
    private final DataOutputStream blocks;
    private final StringBuilder trace = new StringBuilder();
    private String fixture;
    private int flags;

    IcebergVectors(RegistryAccess.Frozen registry, BufferedWriter out, DataOutputStream blocks) {
        this.registry = registry;
        this.out = out;
        this.blocks = blocks;
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> 384;
                    case "getSeaLevel" -> 63;
                    case "getSeed" -> SEED;
                    case "getBiome" -> {
                        var pos = (BlockPos)args[0];
                        yield terrain.get(ChunkPos.containing(pos)).getBiome(pos.getX(), pos.getY(), pos.getZ());
                    }
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "ensureCanWrite" -> true;
                    case "setBlock" -> {
                        var pos = (BlockPos)args[0];
                        var value = (BlockState)args[1];
                        if ((int)args[2] != flags || value.getPostProcessPos((WorldGenLevel)proxy, pos) != null) {
                            throw new AssertionError("Unexpected flags or mark");
                        }
                        if (fixture == null) terrain.get(ChunkPos.containing(pos)).setBlockState(pos, value, flags);
                        else writes.put(pos.immutable(), value);
                        trace.append("write ").append(pos.getX()).append(' ').append(pos.getY()).append(' ')
                                .append(pos.getZ()).append(' ').append(Block.getId(value)).append('\n');
                        yield true;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private BlockState read(BlockPos pos) {
        if (fixture == null) return terrain.get(ChunkPos.containing(pos)).getBlockState(pos);
        var value = writes.get(pos);
        if (value != null) return value;
        int y = pos.getY();
        int band = Math.floorMod(pos.getX() + 3 * pos.getZ(), 5);
        return (switch (fixture) {
            case "sea" -> y < 63 ? Blocks.WATER : Blocks.AIR;
            case "dry" -> y < 63 ? Blocks.STONE : Blocks.CAVE_AIR;
            case "packed" -> y < 63 ? (band < 2 ? Blocks.PACKED_ICE : Blocks.WATER) : Blocks.AIR;
            case "snow" -> y == 64 ? Blocks.SNOW : y == 63 ? Blocks.SNOW_BLOCK
                    : y < 63 ? (band < 3 ? Blocks.ICE : Blocks.BLUE_ICE) : Blocks.AIR;
            default -> throw new AssertionError(fixture);
        }).defaultBlockState();
    }

    private void finish(boolean ok, WorldgenRandom rng, int before) throws IOException {
        out.append(trace);
        out.write("end " + ok + " " + (rng.getCount() - before) + " " + rng.nextLong() + "\n");
        trace.setLength(0);
    }

    private void direct(String id, Feature feature) throws IOException {
        flags = feature instanceof BlueIceFeature ? 2 : 3;
        for (String name : List.of("sea", "dry", "packed", "snow")) {
            fixture = name;
            for (int i = 0; i < 16; ++i) {
                long stream = SEED ^ (0x9e3779b97f4a7c15L * i);
                int x = i % 2 == 0 ? -1 : 16;
                int z = i % 3 == 0 ? -17 : 511;
                int y = 55 + i % 10;
                var random = new WorldgenRandom(new XoroshiroRandomSource(stream));
                var origin = new BlockPos(x, y, z);
                out.write("direct " + id + " " + name + " " + stream + " " + x + " " + y + " " + z + "\n");
                finish(feature.place(world, generator, random, origin), random, 0);
                writes.clear();
            }
        }
        fixture = null;
    }

    private void dumpRow(int cz) throws IOException {
        var pos = new BlockPos.MutableBlockPos();
        for (int cx = FIRST - 1; cx <= LAST + 1; ++cx) {
            var chunk = terrain.remove(new ChunkPos(cx, cz));
            for (int y = -64; y < 320; ++y) {
                for (int z = 0; z < 16; ++z) {
                    for (int x = 0; x < 16; ++x) {
                        pos.set(cx * 16 + x, y, cz * 16 + z);
                        blocks.writeShort(Block.getId(chunk.getBlockState(pos)));
                    }
                }
            }
        }
    }

    private void run() throws Exception {
        var table = FeatureSorter.buildFeaturesPerStep(List.copyOf(generator.getBiomeSource().possibleBiomes()),
                b -> b.value().getGenerationSettings().features(), true);
        var placer = new FeaturePlacer(world, generator);
        var configured = registry.lookupOrThrow(Registries.FEATURE);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        for (var group : table) {
            for (var slot : group.features()) {
                var feature = slot.feature().value();
                if (feature instanceof BlueIceFeature || feature instanceof IcebergFeature) {
                    direct(configured.getKey(feature).toString(), feature);
                }
            }
        }
        var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), SEED,
                generator.generatorSettings().value());
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var height = LevelHeightAccessor.create(-64, 384);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        for (int south = FIRST - 1; south <= LAST + 1; ++south) {
            for (int x = FIRST - 1; x <= LAST + 1; ++x) {
                var pos = new ChunkPos(x, south);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                TerrainVectors.materialize(state, generator, create, chunk, true);
                terrain.put(pos, chunk);
            }
            if (south <= FIRST) continue;
            int cz = south - 1;
            for (int cx = FIRST; cx <= LAST; ++cx) {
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
                        if (!(feature instanceof IcebergFeature || feature instanceof BlueIceFeature)) continue;
                        if (biomes.stream().noneMatch(b -> b.value().getGenerationSettings().hasFeature(slot))) continue;
                        flags = feature instanceof BlueIceFeature ? 2 : 3;
                        random.setFeatureSeed(decoration, group.indexMapping().applyAsInt(slot), step);
                        int before = random.getCount();
                        out.write("slot " + placed.getKey(slot) + "\n");
                        finish(placer.placeWithBiomeCheck(slot, random, origin), random, before);
                    }
                }
            }
            dumpRow(cz - 1);
            out.flush();
        }
        dumpRow(LAST);
        dumpRow(LAST + 1);
        if (!terrain.isEmpty()) throw new AssertionError("Expected no remaining terrain");
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected new trace and binary output paths");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW);
             var cells = new DataOutputStream(new BufferedOutputStream(
                     Files.newOutputStream(Path.of(args[1]), StandardOpenOption.CREATE_NEW)))) {
            new IcebergVectors(DecorationVectors.loadRegistries(), out, cells).run();
        }
    }
}
