// Java Edition 26.4 ordered decoration calls, without placing structures or features.
// Usage: DecorationVectors NEW_OUTPUT_FILE
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.LinkedHashSet;
import java.util.Set;
import java.util.TreeSet;
import java.util.List;

import net.minecraft.SharedConstants;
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
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.core.Holder;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.GenerationStep;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;

class DecorationVectors {
    private static RegistryAccess.Frozen loadRegistries() {
        // Load the same dynamic registries and tags as the unmodified server.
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

    private static final class TracedRandom extends XoroshiroRandomSource {
        private long lastSeed;
        TracedRandom() { super(0L); }
        @Override public void setSeed(long seed) {
            super.setSeed(seed);
            lastSeed = seed;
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
        var order = List.copyOf(source.possibleBiomes());
        var sorted = FeatureSorter.buildFeaturesPerStep(order,
                biome -> biome.value().getGenerationSettings().features(), true);
        var catalog = new Catalog(registry, generator, sorted);
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            catalog.sample(out, 12345L, 1008, 1008, true, order);
            for (var biome : order) {
                catalog.sample(out, -1L, -1, -1, false, List.of(biome));
            }
            for (long[] point : new long[][] {
                    {12345L, 1008, 1008}, {12345L, 1039, 1039}, {12345L, 4449, 7185},
                    {0L, 0, 0}, {-1L, -1, 0}, {42L, 1, -1},
                    {Long.MIN_VALUE, 17, -17}, {Long.MAX_VALUE, 1874997, -1874998}
            }) {
                long seed = point[0];
                int x = (int) point[1], z = (int) point[2];
                var neighbors = catalog.collect(seed, x, z);
                catalog.sample(out, seed, x, z, true, neighbors);
                catalog.sample(out, seed, x, z, false, neighbors);
            }
        }
    }

    private record Catalog(RegistryAccess.Frozen registry, NoiseBasedChunkGenerator generator,
                           List<FeatureSorter.StepFeatureData> sorted) {
        // Build the nine block-biome palettes from their 5x5 quart-biome neighborhood.
        private List<Holder<Biome>> collect(long seed, int cx, int cz) {
            var settings = generator.generatorSettings().value();
            var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed, settings);
            var height = LevelHeightAccessor.create(settings.noiseSettings().minY(), settings.noiseSettings().height());
            var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
            var chunks = new ProtoChunk[5][5];
            for (int i = 0; i < 5; ++i) {
                for (int j = 0; j < 5; ++j) {
                    var pos = new ChunkPos(cx + i - 2, cz + j - 2);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                    generator.createNoiseBiomes(state, Blender.empty(), chunk, palettes).join();
                    chunk.setPersistedStatus(ChunkStatus.NOISE_BIOMES);
                    chunks[i][j] = chunk;
                }
            }
            NoiseBiomeResolver source = (x, y, z) -> chunks[(x >> 2) - cx + 2][(z >> 2) - cz + 2]
                    .getNoiseBiomeChunk().getNoiseBiome(x, y, z);
            Set<Holder<Biome>> found = new LinkedHashSet<>();
            for (int i = 1; i <= 3; ++i) {
                for (int j = 1; j <= 3; ++j) {
                    var chunk = chunks[i][j];
                    generator.createBiomes(source, state, chunk).join();
                    chunk.setPersistedStatus(ChunkStatus.BIOMES);
                    chunk.collectBiomesInPalette(found);
                }
            }
            // Serialize in biome source order so palette iteration does not affect the transcript.
            return generator.getBiomeSource().possibleBiomes().stream().filter(found::contains).toList();
        }

        private void sample(BufferedWriter out, long seed, int cx, int cz, boolean enabled,
                            List<Holder<Biome>> biomes) throws IOException {
            var trace = new TracedRandom();
            var random = new WorldgenRandom(trace);
            long decoration = random.setDecorationSeed(seed, cx * 16, cz * 16);
            out.write("chunk " + seed + " " + cx + " " + cz + " " + enabled + " " + decoration);
            for (var biome : biomes) out.write(" " + biome.unwrapKey().orElseThrow().identifier());
            out.write('\n');
            var structures = registry.lookupOrThrow(Registries.STRUCTURE);
            var features = registry.lookupOrThrow(Registries.PLACED_FEATURE);
            for (var step : GenerationStep.Decoration.values()) {
                int n = step.ordinal();
                if (enabled) {
                    int index = 0;
                    for (var entry : structures) {
                        if (entry.step() != step) continue;
                        random.setFeatureSeed(decoration, index, n);
                        out.write("structure " + n + " " + index + " " + structures.getKey(entry)
                                + " " + trace.lastSeed + " " + random.nextLong() + "\n");
                        ++index;
                    }
                }
                var data = sorted.get(n);
                var selected = new TreeSet<Integer>();
                for (var biome : biomes) {
                    var steps = biome.value().getGenerationSettings().features();
                    if (n >= steps.size()) continue;
                    for (var feature : steps.get(n)) {
                        selected.add(data.indexMapping().applyAsInt(feature.value()));
                    }
                }
                for (int index : selected) {
                    random.setFeatureSeed(decoration, index, n);
                    var feature = data.features().get(index);
                    out.write("feature " + n + " " + index + " " + features.getKey(feature)
                            + " " + trace.lastSeed + " " + random.nextLong() + "\n");
                }
            }
        }
    }
}
