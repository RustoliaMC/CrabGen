// Java Edition 26.4 OreFeature and ScatteredOreFeature placement transcripts.
// Usage: OreVectors NEW_OUTPUT_FILE [--chains]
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
import net.minecraft.core.Holder;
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
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.Feature;
import net.minecraft.world.level.levelgen.feature.OreFeature;
import net.minecraft.world.level.levelgen.feature.ScatteredOreFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;

class OreVectors {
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

    // OreFeature writes through BulkSectionAccess, bypassing world.setBlock.
    // Intercept the original section calls at local X/Y/Z and record their order.
    private static final class TraceSection extends LevelChunkSection {
        private final Region region;
        private final BlockPos base;

        TraceSection(Region region, BlockPos base) {
            super(region.palettes);
            this.region = region;
            this.base = base;
        }

        @Override public BlockState getBlockState(int x, int y, int z) {
            return region.read(base.offset(x, y, z));
        }

        @Override public BlockState setBlockState(int x, int y, int z, BlockState state, boolean lock) {
            return region.write(base.offset(x, y, z), state);
        }
    }

    private static final class TraceChunk extends ProtoChunk {
        private final Map<Integer, TraceSection> sections = new HashMap<>();
        private final Region region;

        TraceChunk(Region region, ChunkPos pos) {
            super(pos, UpgradeData.EMPTY, LevelHeightAccessor.create(-64, 384), region.palettes, null);
            this.region = region;
        }

        @Override public LevelChunkSection getSection(int index) {
            return sections.computeIfAbsent(index, i -> new TraceSection(region,
                    new BlockPos(getPos().x() * 16, i * 16 - 64, getPos().z() * 16)));
        }
    }

    private static final class Region {
        final PalettedContainerFactory palettes;
        final Map<ChunkPos, TraceChunk> chunks = new HashMap<>();
        final Map<BlockPos, BlockState> writes = new HashMap<>();
        final StringBuilder trace = new StringBuilder();
        final WorldGenLevel world;
        String material;
        Holder<Biome> member;
        Holder<Biome> outside;

        Region(PalettedContainerFactory palettes) {
            this.palettes = palettes;
            world = (WorldGenLevel) Proxy.newProxyInstance(OreVectors.class.getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                case "getMinY" -> -64;
                case "getHeight" -> args == null ? 384 :
                        height((Heightmap.Types) args[0], (int)args[1], (int)args[2]);
                case "getChunk" -> chunks.computeIfAbsent(new ChunkPos((int)args[0], (int)args[1]),
                        key -> new TraceChunk(this, key));
                case "getBlockState" -> read((BlockPos)args[0]);
                case "getBiome" -> {
                    var pos = (BlockPos)args[0];
                    yield Math.floorMod(pos.getX() + 3 * pos.getY() - pos.getZ(), 5) == 0
                            ? outside : member;
                }
                case "ensureCanWrite" -> true;
                case "setBlock" -> {
                    write((BlockPos)args[0], (BlockState)args[1]);
                    yield true;
                }
                default -> InvocationHandler.invokeDefault(proxy, method, args);
            });
        }

        private int height(Heightmap.Types type, int x, int z) {
            if (type != Heightmap.Types.OCEAN_FLOOR_WG) throw new AssertionError(type);
            return switch (material) {
                case "low" -> -64;
                case "mixed" -> 65 + Math.floorMod(x * 3 - z, 6);
                default -> 320;
            };
        }

        private BlockState read(BlockPos pos) {
            var existing = writes.get(pos);
            if (existing != null) return existing;
            int y = pos.getY();
            if (y < -64 || y > 319) return Blocks.VOID_AIR.defaultBlockState();
            int phase = Math.floorMod(pos.getX() * 3 + y * 5 + pos.getZ() * 7, 13);
            return (switch (material) {
                case "stone" -> Blocks.STONE;
                case "tuff" -> Blocks.TUFF;
                case "deep" -> Blocks.DEEPSLATE;
                case "ice" -> Blocks.PACKED_ICE;
                case "nether" -> Blocks.NETHERRACK;
                case "low" -> Blocks.AIR;
                case "mixed" -> switch (phase) {
                    case 0 -> Blocks.CAVE_AIR;
                    case 1 -> Blocks.WATER;
                    case 2 -> Blocks.TUFF;
                    case 3 -> Blocks.PACKED_ICE;
                    case 4 -> Blocks.DEEPSLATE;
                    case 5 -> Blocks.NETHERRACK;
                    case 6 -> Blocks.CALCITE;
                    default -> Blocks.STONE;
                };
                default -> throw new AssertionError(material);
            }).defaultBlockState();
        }

        private BlockState write(BlockPos pos, BlockState state) {
            var old = read(pos);
            writes.put(pos.immutable(), state);
            trace.append("write ").append(pos.getX()).append(' ').append(pos.getY()).append(' ')
                 .append(pos.getZ()).append(' ').append(Block.getId(state)).append('\n');
            return old;
        }

        void sample(BufferedWriter out, NoiseBasedChunkGenerator generator, String id, Feature feature,
                    String profile, long seed, BlockPos at) throws IOException {
            material = profile;
            writes.clear();
            trace.setLength(0);
            var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
            boolean success = feature.place(world, generator, random, at);
            out.write("attempt " + id + " " + profile + " " + seed + " "
                    + at.getX() + " " + at.getY() + " " + at.getZ() + "\n");
            out.append(trace);
            out.write("end " + success + " " + random.getCount() + " " + random.nextLong() + "\n");
        }
    }

    private static void chains(BufferedWriter out, RegistryAccess.Frozen registry,
                               NoiseBasedChunkGenerator generator, Region region) throws IOException {
        var order = List.copyOf(generator.getBiomeSource().possibleBiomes());
        var table = FeatureSorter.buildFeaturesPerStep(order,
                biome -> biome.value().getGenerationSettings().features(), true);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var placer = new FeaturePlacer(region.world, generator);
        region.outside = registry.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.THE_VOID);
        for (long[] point : new long[][] {
                {12345L, 1008, 1008}, {12345L, 1039, 1039}, {12345L, 4449, 7185},
                {0L, 0, 0}, {-1L, -1, 0}, {42L, 1, -1},
                {Long.MIN_VALUE, 17, -17}, {Long.MAX_VALUE, 1874997, -1874998}
        }) {
            int cx = (int) point[1], cz = (int) point[2];
            var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
            var origin = new BlockPos(cx * 16, -64, cz * 16);
            long decoration = random.setDecorationSeed(point[0], origin.getX(), origin.getZ());
            region.material = "mixed";
            region.writes.clear();
            out.write("chunk " + point[0] + " " + cx + " " + cz + "\n");
            int count = 0;
            for (int step = 0; step < table.size(); ++step) {
                var group = table.get(step);
                for (var slot : group.features()) {
                    var feature = slot.feature().value();
                    if (!(feature instanceof OreFeature || feature instanceof ScatteredOreFeature)) continue;
                    region.member = order.stream().filter(b -> b.value().getGenerationSettings()
                            .hasFeature(slot)).findFirst().orElseThrow();
                    out.write("slot " + placed.getKey(slot) + " "
                            + region.member.unwrapKey().orElseThrow().identifier() + "\n");
                    random.setFeatureSeed(decoration, group.indexMapping().applyAsInt(slot), step);
                    int start = random.getCount();
                    region.trace.setLength(0);
                    boolean success = placer.placeWithBiomeCheck(slot, random, origin);
                    out.append(region.trace);
                    out.write("end " + success + " " + (random.getCount() - start)
                            + " " + random.nextLong() + "\n");
                    count++;
                }
            }
            if (count != 35) throw new AssertionError("Unexpected placed ore count " + count);
        }
    }

    public static void main(String[] args) throws Exception {
        boolean chains = args.length == 2 && "--chains".equals(args[1]);
        if (args.length != 1 && !chains) throw new IllegalArgumentException("Expected a new output path [--chains]");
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
        var region = new Region(PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME)));
        var ores = new TreeMap<String, Feature>();
        var features = registry.lookupOrThrow(Registries.FEATURE);
        for (var feature : features) {
            if (feature instanceof OreFeature || feature instanceof ScatteredOreFeature) {
                ores.put(features.getKey(feature).toString(), feature);
            }
        }
        if (ores.size() != 35) throw new AssertionError("Unexpected registry " + ores.size());
        int[] ys = {-144, -64, -63, -48, -1, 3, 4, 5, 16, 63, 72, 319, 320, 480};
        var cases = List.of("stone", "deep", "tuff", "ice", "nether", "mixed", "low");
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            if (chains) {
                chains(out, registry, generator, region);
                return;
            }
            int slot = 0;
            for (var ore : ores.entrySet()) {
                for (var material : cases) {
                    for (int i = 0; i < ys.length; ++i) {
                        long seed = (slot++ * 0x9e3779b97f4a7c15L) ^ 12345L;
                        int x = i % 2 == 0 ? -17 : 16;
                        int z = i % 3 == 0 ? 29999967 : -1;
                        region.sample(out, generator, ore.getKey(), ore.getValue(),
                                material, seed, new BlockPos(x, ys[i], z));
                    }
                }
            }
        }
    }
}
