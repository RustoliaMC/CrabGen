// Stock 26.3 mushroom placement and shape callbacks. No live server or light propagation.
import com.google.gson.Gson;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Base64;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.SectionPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.DataLayer;
import net.minecraft.world.level.chunk.LightChunk;
import net.minecraft.world.level.chunk.LightChunkGetter;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.SimpleBlockFeature;
import net.minecraft.world.level.levelgen.feature.stateproviders.BlockStateProvider;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.lighting.LevelLightEngine;

final class LiveMushroom implements InvocationHandler, LightChunkGetter {
    record Layer(int x, int y, int z, String sky, String block) {}
    record Site(int x, int y, int z, int recorded, int mushroom, int[] neighbors, Layer light) {}
    record Input(long seed, int height, int[][] cells, int[][] quarts, String[] names,
                 Layer[] layers, Site[] sites) {}
    record Event(String call, int x, int y, int z, int value) {}
    record Case(String mode, int site, int support, int brightness, boolean placed,
                int shape, List<Event> placement, List<Event> updates) {}
    record Attempt(String mode, int step, int index, long seed, String biome,
                   int initial, int pending, int visible, boolean placed, List<Event> events) {}
    record Result(List<Case> cases, List<Attempt> attempts) {}

    private static final Direction[] ORDER = {Direction.WEST, Direction.EAST, Direction.NORTH,
            Direction.SOUTH, Direction.DOWN, Direction.UP};
    private final Map<BlockPos, BlockState> states = new HashMap<>();
    private final Map<Long, Holder<Biome>> biomes = new HashMap<>();
    private final RandomSource random = RandomSource.create(0);
    private final WorldGenLevel world = (WorldGenLevel) Proxy.newProxyInstance(
            LiveMushroom.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, this);
    private final LevelLightEngine light = new LevelLightEngine(this, true, true);
    private final List<Event> events = new ArrayList<>();
    private BiomeManager manager;
    private String biome;
    private int height;

    private static void require(boolean ok, Object detail) {
        if (!ok) throw new IllegalStateException(String.valueOf(detail));
    }

    @Override public BlockGetter getLevel() { return world; }
    @Override public LightChunk getChunkForLighting(int x, int z) {
        throw new UnsupportedOperationException("Unexpected propagation");
    }

    private void record(String call, BlockPos pos, int value) {
        events.add(new Event(call, pos.getX(), pos.getY(), pos.getZ(), value));
    }

    @Override public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        return switch (method.getName()) {
            case "getMinY" -> -64;
            case "getMaxY", "getMinSectionY", "getMaxSectionY", "getSectionsCount" ->
                    InvocationHandler.invokeDefault(proxy, method, args);
            case "getHeight" -> {
                if (method.getParameterCount() == 0) yield 384;
                require(args[0] == Heightmap.Types.MOTION_BLOCKING && (int) args[1] == 16400
                        && (int) args[2] == 16392 && height == 63, "Unexpected feature origin");
                record("height", new BlockPos(16400, height, 16392), height);
                yield height;
            }
            case "getBiome" -> {
                var pos = (BlockPos) args[0];
                var holder = manager.getBiome(pos);
                biome = holder.unwrapKey().orElseThrow().identifier().toString();
                record("biome", pos, 0);
                yield holder;
            }
            case "getBlockState" -> {
                var pos = (BlockPos) args[0];
                var state = Objects.requireNonNull(states.get(pos), pos.toString());
                record("state", pos, Block.getId(state));
                yield state;
            }
            case "getLightEngine" -> light;
            case "getRawBrightness" -> {
                require((int) args[1] == 0, "Unexpected sky subtraction");
                int raw = (int) InvocationHandler.invokeDefault(proxy, method, args);
                record("raw", (BlockPos) args[0], raw);
                yield raw;
            }
            case "getRandom" -> random;
            case "setBlock" -> {
                var pos = ((BlockPos) args[0]).immutable();
                var state = (BlockState) args[1];
                require((int) args[2] == Block.UPDATE_CLIENTS && states.get(pos).isAir(), pos);
                states.put(pos, state);
                record("set", pos, Block.getId(state));
                var mark = state.getPostProcessPos(world, pos);
                require(pos.equals(mark), "Unexpected mark at " + pos);
                record("mark", mark, Block.UPDATE_CLIENTS);
                yield true;
            }
            // In particular, fail on any scheduling attempt.
            default -> throw new UnsupportedOperationException(method.toString());
        };
    }

    private void queue(SectionPos section, DataLayer sky, DataLayer block) {
        light.queueSectionData(LightLayer.SKY, section, sky);
        light.queueSectionData(LightLayer.BLOCK, section, block);
        light.updateSectionStatus(section, false);
    }

    private void queue(Layer layer) {
        var decode = Base64.getDecoder();
        queue(SectionPos.of(layer.x, layer.y, layer.z), new DataLayer(decode.decode(layer.sky)),
                new DataLayer(decode.decode(layer.block)));
    }

    private void publish() {
        light.runLightUpdates();
        require(!light.hasLightWork(), "Unsettled light engine");
    }

    private Case checkSite(String mode, int index, Site sample, Block support, int value) {
        var pos = new BlockPos(sample.x, sample.y, sample.z);
        var mushroom = Block.stateById(sample.mushroom);
        states.put(pos, Blocks.AIR.defaultBlockState());
        for (int i = 0; i < ORDER.length; ++i) {
            states.put(pos.relative(ORDER[i]), Block.stateById(sample.neighbors[i]));
        }
        if (support != null) {
            states.put(pos.below(), support.defaultBlockState());
            queue(SectionPos.of(pos), new DataLayer(mode.equals("sky") ? value : 0),
                    new DataLayer(mode.equals("block") ? value : 0));
        } else if (mode.equals("saved")) {
            queue(sample.light);
        }
        publish();
        int raw = light.getRawBrightness(pos, 0);
        var feature = new SimpleBlockFeature(BlockStateProvider.of(mushroom));
        boolean placed = feature.place(world, null, random, pos);
        var placement = List.copyOf(events);
        events.clear();
        // Explicit control. A rejected placement never reaches activation in a real chunk.
        states.put(pos, mushroom);
        var shape = Block.updateFromNeighbourShapes(mushroom, world, pos);
        return new Case(mode, index, Block.getId(states.get(pos.below())), raw, placed,
                Block.getId(shape), placement, events);
    }

    private Attempt replay(String mode, Input data, HolderLookup.Provider registry) {
        var labels = new HashMap<String, Holder<Biome>>();
        registry.lookupOrThrow(Registries.BIOME).listElements().forEach(holder ->
                labels.put(holder.key().identifier().toString(), holder));
        for (var v : data.quarts) {
            biomes.put(BlockPos.asLong(v[0], v[1], v[2]), Objects.requireNonNull(labels.get(data.names[v[3]])));
        }
        manager = new BiomeManager((x, y, z) -> Objects.requireNonNull(biomes.get(BlockPos.asLong(x, y, z))),
                BiomeManager.obfuscateSeed(data.seed));
        height = data.height;
        for (var v : data.cells) states.put(new BlockPos(v[0], v[1], v[2]), Block.stateById(v[3]));
        var target = new BlockPos(16404, 65, 16393);
        int initial = light.getRawBrightness(target, 0);
        if (mode.equals("west")) {
            // A nonempty neighboring section. The target column itself stays disabled.
            light.updateSectionStatus(SectionPos.of(1024, 3, 1024), false);
        } else if (mode.equals("saved")) {
            for (var layer : data.layers) queue(layer);
        }
        int pending = light.getRawBrightness(target, 0);
        publish();
        int visible = light.getRawBrightness(target, 0);
        var source = MultiNoiseBiomeSource.createFromPreset(registry.lookupOrThrow(
                Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST).getOrThrow(
                MultiNoiseBiomeSourceParameterLists.OVERWORLD));
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(source, settings);
        var sorted = FeatureSorter.buildFeaturesPerStep(List.copyOf(source.possibleBiomes()),
                b -> b.value().getGenerationSettings().features(), true);
        var selected = registry.lookupOrThrow(Registries.PLACED_FEATURE).listElements()
                .filter(h -> h.key().identifier().toString().equals("minecraft:brown_mushroom_normal"))
                .findFirst().orElseThrow().value();
        for (int step = 0; step < sorted.size(); ++step) {
            int index = sorted.get(step).features().indexOf(selected);
            if (index < 0) continue;
            var rng = new WorldgenRandom(new XoroshiroRandomSource(0L));
            var origin = new BlockPos(1025 * 16, -64, 1024 * 16);
            long seed = rng.setDecorationSeed(data.seed, origin.getX(), origin.getZ());
            rng.setFeatureSeed(seed, index, step);
            var placer = new FeaturePlacer(world, generator);
            boolean placed = placer.placeWithBiomeCheck(selected, rng, origin);
            return new Attempt(mode, step, index, seed, biome, initial, pending, visible, placed, events);
        }
        throw new IllegalStateException("Missing Overworld feature");
    }

    public static void main(String[] args) throws Exception {
        LiveStatus.bootstrap();
        var raw = WorldGenRegion.class.getMethod("getRawBrightness", BlockPos.class, int.class);
        require(raw.isDefault() && raw.equals(WorldGenLevel.class.getMethod(
                "getRawBrightness", BlockPos.class, int.class)), "Unexpected region light access");
        require(ChunkStatus.INITIALIZE_LIGHT.getParent() == ChunkStatus.FEATURES, "Unexpected status graph");
        var access = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            TagLoader.loadTagsForExistingRegistries(packs, access).forEach(tags -> tags.apply());
        }
        var gson = new Gson();
        var data = gson.fromJson(Files.readString(Path.of("input.json")), Input.class);
        var attempts = new ArrayList<Attempt>();
        var registry = VanillaRegistries.createWorldLookup();
        for (String mode : List.of("empty", "west", "saved")) {
            attempts.add(new LiveMushroom().replay(mode, data, registry));
        }
        var cases = new ArrayList<Case>();
        for (int i = 0; i < data.sites.length; ++i) {
            for (String mode : List.of("empty", "saved")) {
                cases.add(new LiveMushroom().checkSite(mode, i, data.sites[i], null, 0));
            }
        }
        for (var material : List.of(Blocks.PACKED_ICE, Blocks.PODZOL, Blocks.ICE, Blocks.STONE)) {
            for (String mode : List.of("sky", "block")) {
                for (int value = 0; value <= 15; ++value) {
                    cases.add(new LiveMushroom().checkSite(mode, 0, data.sites[0], material, value));
                }
            }
        }
        Files.writeString(Path.of("probe.json"), gson.toJson(new Result(cases, attempts)));
    }
}
