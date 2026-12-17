// Java Edition 26.4 placement modifier traversal without block writes.
// Usage: ModifierVectors NEW_OUTPUT_FILE [--all]
import com.mojang.serialization.MapCodec;
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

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
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeGenerationSettings;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MobSpawnSettings;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.Feature;
import net.minecraft.world.level.levelgen.placement.*;

class ModifierVectors {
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

    // Consume an actual draw per terminal call, even for an unsuccessful attempt.
    private static final class Recorder implements Feature {
        private final StringBuilder trace = new StringBuilder();
        public MapCodec<? extends Feature> codec() { throw new UnsupportedOperationException(); }
        public boolean place(WorldGenLevel level, ChunkGenerator generator, RandomSource random, BlockPos pos) {
            int draw = random.nextInt();
            trace.append("call ").append(pos.getX()).append(' ').append(pos.getY()).append(' ')
                 .append(pos.getZ()).append(' ').append(draw).append('\n');
            return draw < 0;
        }
    }

    private static int height(Heightmap.Types type, int x, int z, boolean withBlocks) {
        int phase = Math.floorMod(7 * x + 5 * z, 31);
        if (phase == 0) return -64;
        if (withBlocks) return type == Heightmap.Types.WORLD_SURFACE ? 64 + phase % 4 : 64;
        return switch (type) {
            case WORLD_SURFACE_WG -> 65 + phase;
            case WORLD_SURFACE -> 58 + phase + phase % 4;
            case OCEAN_FLOOR_WG -> 55 + phase;
            case OCEAN_FLOOR -> 58 + phase;
            case MOTION_BLOCKING -> 67 + phase;
            case MOTION_BLOCKING_NO_LEAVES -> 61 + phase;
        };
    }

    // Horizontal strips of supporting surfaces, pools and cave layers.
    // Deliberately artificial so the same view is easy to replay in Rust.
    private static BlockState state(BlockPos pos) {
        int y = pos.getY();
        int band = Math.floorMod(pos.getX() + 5 * pos.getZ(), 12);
        if (y < -64 || y > 319) return Blocks.VOID_AIR.defaultBlockState();
        if (y >= 64) {
            if (y <= 65 && (band == 4 || band == 11)) return Blocks.WATER.defaultBlockState();
            return Blocks.AIR.defaultBlockState();
        }
        if (y == 63) return (switch (band) {
            case 0, 8 -> Blocks.SAND;
            case 1, 7 -> Blocks.GRASS_BLOCK;
            case 2, 9 -> Blocks.WATER;
            case 3 -> Blocks.SNOW_BLOCK;
            case 4 -> Blocks.MUD;
            case 5 -> Blocks.PODZOL;
            case 6 -> Blocks.PACKED_ICE;
            case 10 -> Blocks.SULFUR;
            default -> Blocks.MAGMA_BLOCK;
        }).defaultBlockState();
        if (y >= 60) return Blocks.STONE.defaultBlockState();
        return (switch (Math.floorMod(y, 20)) {
            case 0, 1, 2, 3, 4, 5, 6 -> Blocks.STONE;
            case 7 -> band % 2 == 0 ? Blocks.PACKED_ICE : Blocks.SULFUR;
            default -> Blocks.CAVE_AIR;
        }).defaultBlockState();
    }

    // Stock BiomeFilter looks for the *recording* feature, so supply a
    // temporary biome containing it whenever the real biome contains the
    // corresponding original. No global registry or stock feature is mutated.
    private static WorldGenLevel view(Holder<Biome> member, Holder<Biome> outside, PlacedFeature probe,
                                      boolean withBlocks) {
        var settings = new BiomeGenerationSettings.PlainBuilder().addFeature(0, Holder.direct(probe)).build();
        var accepted = Holder.direct(new Biome.BiomeBuilder()
                .temperature(0.5f).downfall(0.5f).specialEffects(member.value().getSpecialEffects())
                .mobSpawnSettings(MobSpawnSettings.EMPTY).generationSettings(settings).build());
        return (WorldGenLevel) Proxy.newProxyInstance(ModifierVectors.class.getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> args == null ? 384 :
                            height((Heightmap.Types) args[0], (int) args[1], (int) args[2], withBlocks);
                    case "getBlockState" -> state((BlockPos) args[0]);
                    case "getFluidState" -> state((BlockPos) args[0]).getFluidState();
                    case "isOutsideBuildHeight", "isInsideBuildHeight" -> {
                        int y = args[0] instanceof BlockPos pos ? pos.getY() : (int) args[0];
                        yield method.getName().equals("isOutsideBuildHeight") == (y < -64 || y > 319);
                    }
                    case "getBiome" -> {
                        var pos = (BlockPos) args[0];
                        yield (pos.getX() + 3 * pos.getY() - pos.getZ()) % 5 == 1 ? outside : accepted;
                    }
                    default -> throw new UnsupportedOperationException(method.toString());
                });
    }

    private static boolean supported(PlacementModifier modifier) {
        return modifier instanceof BiomeFilter || modifier instanceof CountPlacement
                || modifier instanceof HeightRangePlacement || modifier instanceof HeightmapPlacement
                || modifier instanceof InSquarePlacement || modifier instanceof OffsetPlacement
                || modifier instanceof RarityFilter || modifier instanceof SurfaceRelativeThresholdFilter
                || modifier instanceof SurfaceWaterDepthFilter;
    }

    private record Case(String id, int step, int index, String member, String original,
                        PlacedFeature probe, FeaturePlacer placer, Recorder recorder) {
        boolean run(BufferedWriter out, WorldgenRandom random, long decoration, BlockPos origin,
                    boolean rareSearch) throws IOException {
            random.setFeatureSeed(decoration, index, step);
            int start = random.getCount();
            recorder.trace.setLength(0);
            boolean success = placer.placeWithBiomeCheck(probe, random, origin);
            if (rareSearch) {
                if (recorder.trace.isEmpty()) return false;
                // At X=Z=0 the decoration seed equals the world seed.
                out.write("chunk " + decoration + " 0 0\n");
            }
            out.write("slot " + id + " " + member + " " + original + "\n");
            out.append(recorder.trace);
            out.write("end " + success + " " + (random.getCount() - start) + " " + random.nextLong() + "\n");
            return !recorder.trace.isEmpty();
        }
    }

    public static void main(String[] args) throws Exception {
        boolean all = args.length == 2 && "--all".equals(args[1]);
        if (args.length != 1 && !all) throw new IllegalArgumentException("Expected a new output path [--all]");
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
        var order = List.copyOf(source.possibleBiomes());
        var sorted = FeatureSorter.buildFeaturesPerStep(order,
                biome -> biome.value().getGenerationSettings().features(), true);
        var outside = registry.lookupOrThrow(Registries.BIOME).getOrThrow(net.minecraft.world.level.biome.Biomes.THE_VOID);
        var features = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var cases = new java.util.ArrayList<Case>();
        for (int step = 0; step < sorted.size(); step++) {
            var data = sorted.get(step);
            for (var original : data.features()) {
                if (!all && !original.placement().stream().allMatch(ModifierVectors::supported)) continue;
                var member = order.stream().filter(b -> b.value().getGenerationSettings()
                        .hasFeature(original)).findFirst().orElseThrow();
                var recorder = new Recorder();
                var probe = new PlacedFeature(Holder.direct(recorder), original.placement());
                var placer = new FeaturePlacer(view(member, outside, probe, all), generator);
                cases.add(new Case(features.getKey(original).toString(), step,
                        data.indexMapping().applyAsInt(original), member.unwrapKey().orElseThrow().identifier().toString(),
                        original.feature().unwrapKey().orElseThrow().identifier().toString(), probe, placer, recorder));
            }
        }
        if (cases.size() != (all ? 197 : 105)) throw new AssertionError("Unexpected count " + cases.size());
        Set<String> hit = new HashSet<>();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (long[] point : new long[][] {
                    {12345L, 1008, 1008}, {12345L, 1039, 1039}, {12345L, 4449, 7185},
                    {0L, 0, 0}, {-1L, -1, 0}, {42L, 1, -1},
                    {Long.MIN_VALUE, 17, -17}, {Long.MAX_VALUE, 1874997, -1874998}
            }) {
                int cx = (int) point[1], cz = (int) point[2];
                var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                var origin = new BlockPos(16 * cx, -64, 16 * cz);
                long seed = random.setDecorationSeed(point[0], origin.getX(), origin.getZ());
                out.write("chunk " + point[0] + " " + cx + " " + cz + "\n");
                for (var c : cases) if (c.run(out, random, seed, origin, false)) hit.add(c.id());
            }
            // Deliberately find one successful traversal for every rare chain.
            for (var c : cases) {
                if (hit.contains(c.id())) continue;
                for (long seed = 0; seed < 100000; ++seed) {
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    if (c.run(out, random, seed, new BlockPos(0, -64, 0), true)) {
                        hit.add(c.id());
                        break;
                    }
                }
                if (!hit.contains(c.id())) throw new AssertionError("No positions for " + c.id());
            }
        }
    }
}
