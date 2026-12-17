// Java Edition 26.4 Overworld disk and spring effects in callback order.
// Usage: DepositVectors NEW_OUTPUT_FILE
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
import java.util.TreeMap;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.core.Holder;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.Feature;
import net.minecraft.world.level.levelgen.feature.DiskFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.levelgen.feature.SpringFeature;

class DepositVectors {
    private static RegistryAccess.Frozen loadRegistries() {
        var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var lookups = TagLoader.buildUpdatedLookups(builtin, tags);
            var registries = RegistryDataLoader.load(resources, lookups,
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(pending -> pending.apply());
            return registries;
        }
    }


    private static final class TraceChunk extends ProtoChunk {
        final Region region;

        TraceChunk(Region region, ChunkPos pos) {
            super(pos, UpgradeData.EMPTY, LevelHeightAccessor.create(-64, 384), region.palettes, null);
            this.region = region;
        }

        @Override public void markPosForPostProcessing(BlockPos pos) {
            region.event("mark", pos);
            region.trace.append('\n');
        }
    }

    private static final class Region {
        final PalettedContainerFactory palettes;
        final Map<ChunkPos, TraceChunk> chunks = new HashMap<>();
        final Map<BlockPos, BlockState> writes = new HashMap<>();
        final StringBuilder trace = new StringBuilder();
        final WorldGenLevel world;
        final Holder<Biome> outside;
        Holder<Biome> member;
        BlockPos origin;
        String material;

        Region(RegistryAccess.Frozen registry) {
            this.palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
            this.outside = registry.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.THE_VOID);
            world = (WorldGenLevel) Proxy.newProxyInstance(DepositVectors.class.getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                case "getMinY" -> -64;
                case "getHeight" -> args == null ? 384 : 64;
                case "getChunk" -> {
                    var pos = (BlockPos) args[0];
                    var key = new ChunkPos(pos.getX() >> 4, pos.getZ() >> 4);
                    yield chunks.computeIfAbsent(key, k -> new TraceChunk(this, k));
                }
                case "getBlockState" -> read((BlockPos) args[0]);
                case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                case "getBiome" -> {
                    var pos = (BlockPos)args[0];
                    yield Math.floorMod(pos.getX() + 3 * pos.getY() - pos.getZ(), 5) == 0 ? outside : member;
                }
                case "setBlock" -> {
                    var pos = (BlockPos) args[0];
                    var value = (BlockState) args[1];
                    if ((int)args[2] != 2) throw new AssertionError("Unexpected update flags");
                    event("write", pos);
                    trace.append(' ').append(Block.getId(value)).append('\n');
                    yield writes.put(pos.immutable(), value) != value;
                }
                case "scheduleTick" -> {
                    event("tick", (BlockPos) args[0]);
                    trace.append(' ').append(BuiltInRegistries.FLUID.getKey((Fluid) args[1]))
                         .append(' ').append((int)args[2]).append('\n');
                    yield null;
                }
                default -> InvocationHandler.invokeDefault(proxy, method, args);
            });
        }

        void event(String kind, BlockPos pos) {
            trace.append(kind).append(' ').append(pos.getX()).append(' ').append(pos.getY())
                 .append(' ').append(pos.getZ());
        }

        BlockState read(BlockPos pos) {
            var state = writes.get(pos);
            if (state != null) return state;
            int x = pos.getX(), y = pos.getY(), z = pos.getZ();
            if (y < -64 || y > 319) return Blocks.VOID_AIR.defaultBlockState();
            int band = Math.floorMod(x + 3*z, 12);
            int dy = y - origin.getY();
            return (switch (material) {
                case "dirt" -> Blocks.DIRT;
                case "clay" -> Blocks.CLAY;
                case "gaps" -> dy == -1 ? (band < 6 ? Blocks.AIR : Blocks.CAVE_AIR)
                        : dy == 1 ? Blocks.STONE : Blocks.DIRT;
                case "wet" -> dy < 1 ? Blocks.MUD : band < 6 ? Blocks.WATER : Blocks.AIR;
                case "stone" -> pos.equals(origin.east()) ? Blocks.AIR : Blocks.STONE;
                case "frozen" -> pos.equals(origin.west()) ? Blocks.CAVE_AIR : Blocks.PACKED_ICE;
                case "hollow" -> pos.equals(origin) || pos.equals(origin.north()) ? Blocks.AIR : Blocks.DIRT;
                case "blocked" -> pos.equals(origin.east()) ? Blocks.WATER : Blocks.STONE;
                case "mixed" -> {
                    if (y > 64) yield Blocks.AIR;
                    if (y == 64) yield band < 6 ? Blocks.WATER : Blocks.AIR;
                    if (y == 63) yield switch (band) {
                        case 0, 1, 2, 3, 4, 5 -> Blocks.DIRT;
                        case 6, 7, 8 -> Blocks.MUD;
                        default -> Blocks.SNOW_BLOCK;
                    };
                    if (y >= 60) yield Blocks.DIRT;
                    yield band == 0 ? Blocks.CAVE_AIR : y < 0 ? Blocks.STONE : Blocks.PACKED_ICE;
                }
                default -> throw new AssertionError(material);
            }).defaultBlockState();
        }

        void finish(BufferedWriter out, WorldgenRandom random, int start, boolean result) throws IOException {
            out.append(trace);
            out.write("end " + result + " " + (random.getCount() - start) + " " + random.nextLong() + "\n");
            trace.setLength(0);
        }
    }

    private static void direct(BufferedWriter out, NoiseBasedChunkGenerator generator, Region region,
                               Map<String, Feature> deposits) throws IOException {
        int index = 0;
        for (var entry : deposits.entrySet()) {
            for (String material : List.of("dirt", "clay", "gaps", "wet", "stone", "frozen",
                    "hollow", "blocked", "mixed")) {
                region.material = material;
                for (int y : new int[]{-64, -63, -1, 0, 63, 64, 318, 319}) {
                    region.writes.clear();
                    int x = index % 2 == 0 ? -1 : 16;
                    int z = index % 3 == 0 ? -17 : 29999967;
                    long seed = 12345L ^ (0x9e3779b97f4a7c15L * index++);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                    region.origin = new BlockPos(x, y, z);
                    out.write("attempt " + entry.getKey() + " " + material + " " + seed
                            + " " + x + " " + y + " " + z + "\n");
                    boolean result = entry.getValue().place(region.world, generator, random, region.origin);
                    region.finish(out, random, 0, result);
                }
            }
        }
    }

    private static void chains(BufferedWriter out, RegistryAccess.Frozen registry,
                               NoiseBasedChunkGenerator generator, Region region) throws IOException {
        var order = List.copyOf(generator.getBiomeSource().possibleBiomes());
        var table = FeatureSorter.buildFeaturesPerStep(order,
                biome -> biome.value().getGenerationSettings().features(), true);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var placer = new FeaturePlacer(region.world, generator);
        region.material = "mixed";
        for (int i = 0; i < 32; i++) {
            int cx = i - 16, cz = 15 - i;
            long seed = i * 0x9e3779b97f4a7c15L;
            var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
            region.origin = new BlockPos(cx * 16, -64, cz * 16);
            long decoration = random.setDecorationSeed(seed, cx * 16, cz * 16);
            region.writes.clear();
            out.write("chunk " + seed + " " + cx + " " + cz + "\n");
            int count = 0;
            for (int step = 0; step < table.size(); ++step) {
                var group = table.get(step);
                for (var slot : group.features()) {
                    var feature = slot.feature().value();
                    if (!(feature instanceof DiskFeature || feature instanceof SpringFeature)) continue;
                    region.member = order.stream().filter(b -> b.value().getGenerationSettings()
                            .hasFeature(slot)).findFirst().orElseThrow();
                    out.write("slot " + placed.getKey(slot) + " "
                            + region.member.unwrapKey().orElseThrow().identifier() + "\n");
                    random.setFeatureSeed(decoration, group.indexMapping().applyAsInt(slot), step);
                    int start = random.getCount();
                    boolean success = placer.placeWithBiomeCheck(slot, random, region.origin);
                    region.finish(out, random, start, success);
                    count++;
                }
            }
            if (count != 8) throw new AssertionError("Unexpected placed count " + count);
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = loadRegistries();
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(source, profile);
        var region = new Region(registry);
        var deposits = new TreeMap<String, Feature>();
        var features = registry.lookupOrThrow(Registries.FEATURE);
        for (var group : FeatureSorter.buildFeaturesPerStep(List.copyOf(source.possibleBiomes()),
                biome -> biome.value().getGenerationSettings().features(), true)) {
            for (var slot : group.features()) {
                var feature = slot.feature().value();
                if (feature instanceof DiskFeature || feature instanceof SpringFeature) {
                    deposits.put(features.getKey(feature).toString(), feature);
                }
            }
        }
        if (deposits.size() != 8) throw new AssertionError("Unexpected configured count " + deposits.size());
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            direct(out, generator, region, deposits);
            chains(out, registry, generator, region);
        }
    }
}
