// Serverless 26.3 forest comparison. Run one stock placed feature on
// fresh terrain with and without the neighboring source's earlier writes.
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;

import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.RandomSource;
import net.minecraft.world.attribute.EnvironmentAttributeReader;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.levelgen.placement.PlacedFeature;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.material.FluidState;

final class LiveForest implements InvocationHandler {
    private static final int STEP = 9, INDEX = 28;
    private static final String FEATURE = "minecraft:trees_birch_and_oak_leaf_litter";

    private static final class EmptyStarts extends StructureManager {
        EmptyStarts() {
            super(null, new WorldOptions(0L, false, false), null);
        }
        @Override public List<StructureStart> startsForStructure(int x, int z, Predicate<Structure> condition) {
            return List.of();
        }
    }

    private final Map<ChunkPos, LiveTerrain.Sample> samples = new HashMap<>();
    private final LiveTerrain terrain;
    private final RandomState state;
    private final PlacedFeature feature;
    private BufferedWriter trace;
    private RandomSource region;
    private WorldgenRandom random;
    private int initial;
    private int regionAccesses;
    private int sourceZ;

    private LiveForest(Path out, RegistryAccess.Frozen registry) throws IOException {
        terrain = new LiveTerrain(out, registry);
        state = terrain.states.apply(0L);
        var biomes = List.copyOf(terrain.generator.getBiomeSource().possibleBiomes());
        var row = FeatureSorter.buildFeaturesPerStep(biomes,
                b -> b.value().getGenerationSettings().features(), true).get(STEP);
        feature = row.features().get(INDEX);
        var key = registry.lookupOrThrow(Registries.PLACED_FEATURE).getKey(feature);
        if (!FEATURE.equals(String.valueOf(key)) || row.indexMapping().applyAsInt(feature) != INDEX) {
            throw new IllegalStateException("Stock feature slot mismatch: " + key);
        }
    }

    // Build each scene from scratch, including the same terrain records
    // as the zero.bin baseline. The driver compares each record before accepting the trace.
    private void prepare(Path prefix) throws IOException {
        samples.clear();
        var requests = new ArrayList<LiveTerrain.Request>();
        for (int z = -16; z <= -13; ++z) {
            for (int x = 2; x <= 4; ++x) requests.add(new LiveTerrain.Request(0L, new ChunkPos(x, z)));
        }
        var empty = new EmptyStarts();
        terrain.write(prefix, requests, request -> {
            var result = terrain.build(request, state, empty, at -> {
                var chunk = new ProtoChunk(at, UpgradeData.EMPTY, terrain.height, terrain.palettes, null);
                chunk.setPersistedStatus(ChunkStatus.STRUCTURE_REFERENCES);
                return chunk;
            });
            samples.put(request.pos(), result);
            return result;
        }, false);
    }

    private LiveTerrain.Sample sample(BlockPos pos) {
        if (Math.abs((pos.getZ() >> 4) - sourceZ) > 1)
            throw new IllegalStateException("Outside active 3x3 source window at " + pos);
        var value = samples.get(ChunkPos.containing(pos));
        if (value == null) throw new IllegalStateException("Outside terrain: " + pos);
        return value;
    }

    private BlockState read(BlockPos pos) {
        return sample(pos).chunk().getBlockState(pos);
    }

    private void event(String kind, BlockPos pos, String detail) throws IOException {
        trace.write((random.getCount() - initial) + " " + kind + " " + pos.getX() + " " + pos.getY()
                + " " + pos.getZ() + " " + detail + "\n");
    }

    private int height(Heightmap.Types type, int x, int z) throws IOException {
        var chunk = sample(new BlockPos(x, 0, z)).chunk();
        if (!chunk.hasPrimedHeightmap(type)) throw new IllegalStateException("Missing height " + type);
        int firstFree = chunk.getHeight(type, x & 15, z & 15) + 1;
        var pos = new BlockPos(x, firstFree, z);
        event(type.name(), pos, Block.getId(read(pos.below())) + " " + Block.getId(read(pos)));
        return firstFree;
    }

    @SuppressWarnings("unchecked")
    @Override public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        return switch (method.getName()) {
            case "getMinY" -> terrain.height.getMinY();
            case "getMaxY" -> terrain.height.getMaxY();
            case "getHeight" -> args == null ? terrain.height.getHeight() :
                    height((Heightmap.Types) args[0], (int) args[1], (int) args[2]);
            case "getBlockState" -> read((BlockPos) args[0]);
            case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
            case "isFluidAtPosition" -> ((Predicate<FluidState>) args[1]).test(read((BlockPos) args[0]).getFluidState());
            case "isStateAtPosition" -> ((Predicate<BlockState>) args[1]).test(read((BlockPos) args[0]));
            case "getBiome" -> {
                var pos = (BlockPos) args[0];
                var biome = sample(pos).lookup().getBiome(pos);
                event("biome", pos, biome.unwrapKey().orElseThrow().identifier().toString());
                yield biome;
            }
            case "setBlock" -> {
                var pos = (BlockPos) args[0];
                var next = (BlockState) args[1];
                int flags = (int) args[2];
                var old = sample(pos).chunk().setBlockState(pos, next, flags);
                if (read(pos) != next) throw new IllegalStateException("Missed write at " + pos);
                event("write", pos, Block.getId(old) + " " + Block.getId(next) + " " + flags);
                yield old != null && old != next;
            }
            case "getRandom" -> {
                ++regionAccesses;
                yield region;
            }
            case "environmentAttributes" -> EnvironmentAttributeReader.EMPTY;
            case "scheduleTick" -> {
                var block = (Block) args[1];
                event("tick", (BlockPos) args[0], BuiltInRegistries.BLOCK.getKey(block) + " " + args[2]);
                yield null;
            }
            default -> {
                if (!method.isDefault()) throw new UnsupportedOperationException(method.toString());
                yield InvocationHandler.invokeDefault(proxy, method, args);
            }
        };
    }

    private void place(int z) throws IOException {
        var world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, this);
        var origin = new BlockPos(48, terrain.height.getMinY(), z * 16);
        region = state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random"))
                .at(new BlockPos(48, 0, z * 16));
        sourceZ = z;
        regionAccesses = 0;
        random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long seed = random.setDecorationSeed(0L, origin.getX(), origin.getZ());
        random.setFeatureSeed(seed, INDEX, STEP);
        initial = random.getCount();
        trace.write("source 3 " + z + " " + STEP + " " + INDEX + " " + FEATURE + " " + seed + "\n");
        boolean success = new FeaturePlacer(world, terrain.generator).placeWithBiomeCheck(feature, random, origin);
        trace.write("end " + success + " " + (random.getCount() - initial) + " " + regionAccesses + "\n");
    }

    private void run(Path prefix, int... sources) throws IOException {
        prepare(prefix);
        try (var file = Files.newBufferedWriter(Path.of(prefix + ".txt"), StandardOpenOption.CREATE_NEW)) {
            trace = file;
            for (int source : sources) place(source);
        }
    }

    public static void main(String[] args) throws IOException {
        if (args.length != 1) throw new IllegalArgumentException("Expected OUTPUT_DIRECTORY");
        LiveStatus.bootstrap();
        var directory = Path.of(args[0]).toAbsolutePath();
        try (var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            var builtins = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtins);
            var registry = RegistryDataLoader.load(resources, TagLoader.buildUpdatedLookups(builtins, tags),
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(t -> t.apply());
            var probe = new LiveForest(directory, registry);
            probe.run(directory.resolve("alone"), -14);
            probe.run(directory.resolve("together"), -15, -14);
            probe.run(directory.resolve("reversed"), -14, -15);
        }
    }
}
