// 26.4 cave effects and counted draws on controlled and real terrain.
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
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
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
import net.minecraft.world.level.levelgen.feature.CrevasseFeature;
import net.minecraft.world.level.levelgen.feature.Feature;
import net.minecraft.world.level.levelgen.feature.LargeSpeleothemFeature;
import net.minecraft.world.level.levelgen.feature.SpeleothemClusterFeature;
import net.minecraft.world.level.levelgen.feature.SimpleRandomSelectorFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;

class IceCaveVectors {
    private final RegistryAccess.Frozen registry;
    private final NoiseBasedChunkGenerator generator;
    private final PalettedContainerFactory palettes;
    private final Map<ChunkPos, ProtoChunk> terrain = new HashMap<>();
    private final Map<BlockPos, BlockState> writes = new HashMap<>();
    private final WorldGenLevel world;
    private final BufferedWriter out;
    private final StringBuilder trace = new StringBuilder();
    private static final int SIDE = 12;
    private static final long SEED = 12345L;
    private String fixture;
    private BlockPos origin;

    IceCaveVectors(RegistryAccess.Frozen registry, BufferedWriter out) {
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
                        if (args[0] != Heightmap.Types.WORLD_SURFACE_WG) throw new AssertionError(args[0]);
                        if (fixture != null) yield origin.getY() + 14;
                        int x = (int)args[1], z = (int)args[2];
                        yield terrain.get(new ChunkPos(x >> 4, z >> 4))
                                .getHeight((Heightmap.Types)args[0], x, z) + 1;
                    }
                    case "getBiome" -> {
                        var pos = (BlockPos)args[0];
                        yield terrain.get(ChunkPos.containing(pos)).getBiome(pos.getX(), pos.getY(), pos.getZ());
                    }
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "isStateAtPosition" -> test((BlockPos)args[0], args[1]);
                    case "ensureCanWrite" -> true;
                    case "setBlock" -> {
                        var pos = (BlockPos)args[0];
                        var value = (BlockState)args[1];
                        if ((int)args[2] != 2 || value.getPostProcessPos((WorldGenLevel)proxy, pos) != null) {
                            throw new AssertionError("Unexpected write flags or mark");
                        }
                        if (pos.getY() >= -64 && pos.getY() < 320) {
                            writes.put(pos.immutable(), value);
                            trace.append("write ").append(pos.getX()).append(' ').append(pos.getY()).append(' ')
                                    .append(pos.getZ()).append(' ').append(Block.getId(value)).append('\n');
                        }
                        yield true;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    @SuppressWarnings("unchecked")
    private boolean test(BlockPos pos, Object condition) {
        return ((java.util.function.Predicate<BlockState>)condition).test(read(pos));
    }

    private static boolean matches(String id) {
        return id.equals("minecraft:ice_crevasse") || id.equals("minecraft:icicle_cluster")
                || id.equals("minecraft:large_icicle") || id.equals("minecraft:large_dripstone")
                || id.equals("minecraft:dripstone_cluster") || id.equals("minecraft:pointed_dripstone")
                || id.equals("minecraft:sulfur_spike_cluster") || id.equals("minecraft:sulfur_spike");
    }

    private BlockState read(BlockPos pos) {
        if (pos.getY() < -64 || pos.getY() >= 320) return Blocks.VOID_AIR.defaultBlockState();
        var value = writes.get(pos);
        if (value != null) return value;
        if (fixture == null) return terrain.get(ChunkPos.containing(pos)).getBlockState(pos);
        int x = pos.getX() - origin.getX();
        int y = pos.getY() - origin.getY();
        int z = pos.getZ() - origin.getZ();
        int band = Math.floorMod(x + 3 * z, 5);
        var material = switch (fixture) {
            case "blocked" -> Blocks.STONE;
            case "floor", "bottom" -> y <= 0 ? Blocks.PACKED_ICE : Blocks.AIR;
            case "slope" -> y <= Math.floorDiv(x, 3) ? Blocks.CALCITE : Blocks.AIR;
            case "cliff" -> y <= (x >= 1 ? 3 : 0) ? Blocks.STONE : Blocks.AIR;
            case "pockets" -> y > 0 || y == -7 ? Blocks.AIR : y < -1 && band == 1 ? Blocks.WATER
                    : y == -4 && band == 3 ? Blocks.CAVE_AIR : band == 0 ? Blocks.CALCITE : Blocks.PACKED_ICE;
            case "inlets" -> x < -3 ? Blocks.WATER : y > 0 ? Blocks.AIR : y == -6 ? Blocks.CAVE_AIR : Blocks.STONE;
            case "room" -> y >= 12 || y <= -12 ? Blocks.PACKED_ICE : Blocks.CAVE_AIR;
            case "lake" -> y >= 12 || y <= -12 ? Blocks.PACKED_ICE : y <= 0 ? Blocks.WATER : Blocks.AIR;
            case "lava" -> y >= 12 ? Blocks.PACKED_ICE : y <= -12 ? Blocks.LAVA : Blocks.AIR;
            case "thin" -> y >= 2 || y <= -1 ? Blocks.PACKED_ICE : Blocks.AIR;
            case "tall" -> Math.abs(y) >= 27 ? Blocks.PACKED_ICE : Blocks.AIR;
            case "irregular" -> x > 5 || y <= -10 || y >= 5 + band
                    ? band < 2 ? Blocks.DEEPSLATE : Blocks.PACKED_ICE : Blocks.AIR;
            case "stone" -> Math.abs(y) >= 12 ? Blocks.STONE : Blocks.AIR;
            case "dry" -> Math.abs(y) >= 5 ? Blocks.STONE : Blocks.CAVE_AIR;
            case "flood" -> Math.abs(y) >= 5 ? Blocks.STONE : y <= 0 ? Blocks.WATER : Blocks.AIR;
            case "short" -> Math.abs(y) >= 2 ? Blocks.STONE : Blocks.AIR;
            case "mixed" -> y > 4 ? Blocks.DRIPSTONE_BLOCK : y <= -4 ? Blocks.DEEPSLATE : Blocks.AIR;
            case "sulfur" -> Math.abs(y) >= 5 ? band < 3 ? Blocks.SULFUR : Blocks.CINNABAR : Blocks.AIR;
            case "springs" -> Math.abs(y) >= 3 ? Blocks.CINNABAR : y <= 1 ? Blocks.WATER : Blocks.AIR;
            case "tight" -> y == 0 ? Blocks.WATER : x < 1 ? Blocks.CINNABAR : Blocks.STONE;
            case "open" -> Blocks.AIR;
            default -> throw new AssertionError(fixture);
        };
        return material.defaultBlockState();
    }

    private void finish(boolean ok, WorldgenRandom rng, int before) throws IOException {
        out.append(trace);
        out.write("end " + ok + " " + (rng.getCount() - before) + " " + rng.nextLong() + "\n");
        trace.setLength(0);
    }

    private void direct(String id, Feature feature) throws IOException {
        if (!(feature instanceof CrevasseFeature || feature instanceof LargeSpeleothemFeature
                || feature instanceof SpeleothemClusterFeature
                || feature instanceof SimpleRandomSelectorFeature)) throw new AssertionError(id);
        var cases = switch (id) {
            case "minecraft:ice_crevasse" -> List.of("floor", "slope", "cliff", "pockets", "inlets", "blocked", "bottom");
            case "minecraft:large_icicle", "minecraft:icicle_cluster", "minecraft:large_dripstone" ->
                    List.of("room", "lake", "lava", "thin", "tall", "irregular", "stone", "open", "blocked");
            default -> List.of("dry", "flood", "short", "mixed", "sulfur", "springs", "tight", "open", "blocked");
        };
        for (String name : cases) {
            fixture = name;
            for (int i = 0; i < 12; ++i) {
                long seed = SEED ^ (0x9e3779b97f4a7c15L * i);
                int x = i % 2 == 0 ? -1 : 16;
                int z = i % 3 == 0 ? -17 : 511;
                int y = name.equals("bottom") ? -61 : 0;
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                origin = new BlockPos(x, y, z);
                out.write("direct " + id + " " + name + " " + seed + " " + x + " " + y + " " + z + "\n");
                finish(feature.place(world, generator, random, origin), random, 0);
                writes.clear();
            }
        }
        fixture = null;
    }

    private void run() throws Exception {
        var table = FeatureSorter.buildFeaturesPerStep(List.copyOf(generator.getBiomeSource().possibleBiomes()),
                b -> b.value().getGenerationSettings().features(), true);
        var configured = registry.lookupOrThrow(Registries.FEATURE);
        for (var group : table) {
            for (var slot : group.features()) {
                var feature = slot.feature().value();
                if (matches(configured.getKey(feature).toString())) {
                    direct(configured.getKey(feature).toString(), feature);
                }
            }
        }
        var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), SEED,
                generator.generatorSettings().value());
        var biome = generator.getBiomeSource().createUncachedResolver(state);
        for (var wanted : List.of(Biomes.ICE_CAVES, Biomes.DRIPSTONE_CAVES, Biomes.SULFUR_CAVES)) {
            boolean found = false;
            for (int z = -128; z <= 128 && !found; z += 4) {
                for (int x = -128; x <= 128; x += 4) {
                    if (biome.getNoiseBiome(x * 4, -10, z * 4).is(wanted)) {
                        square(state, x - SIDE / 2, z - SIDE / 2, table);
                        found = true;
                        break;
                    }
                }
            }
            if (!found) throw new AssertionError("Missing sample for " + wanted);
        }
    }

    private void square(RandomState state, int west, int north,
                        List<FeatureSorter.StepFeatureData> table) throws Exception {
        terrain.clear();
        writes.clear();
        out.write("square " + west + " " + north + " " + SIDE + "\n");
        var placer = new FeaturePlacer(world, generator);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var configured = registry.lookupOrThrow(Registries.FEATURE);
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
                Heightmap.copyHeightmap(chunk, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.WORLD_SURFACE_WG);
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
                        if (!matches(configured.getKey(feature).toString())) continue;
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
            new IceCaveVectors(registry, out).run();
        }
    }
}
