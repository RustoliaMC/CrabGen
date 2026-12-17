// Java Edition 26.4 normal Overworld structure starts. Run in an ignored trial directory.
// Usage: StartVectors NEW_OUTPUT_FILE [--coverage]
import java.io.BufferedWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import java.util.stream.Stream;

import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderSet;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.StructureType;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;

class StartVectors {
    // Additional placement candidates beyond the two pilot squares. The temple
    // cases include suitable center biomes rejected by a low corner.
    private static final int[][] EXTRA = {
        {-222491, -918546}, {-1433880, 166802}, {-1184976, 970253}, {-635344, -652274},
        {1545605, 665892}, {-1310254, 1506377}, {1569186, -1410474}, {1227319, 618562},
        {-1001511, 197709}, {1388801, -416633}, {-1328108, 725630}, {-930759, 1036160},
        {-824433, -989290}, {1182317, -1220139}
    };

    public static void main(String[] args) throws Exception {
        boolean coverage = args.length == 2 && args[1].equals("--coverage");
        if (args.length != 1 && !coverage) throw new IllegalArgumentException("Expected NEW_OUTPUT_FILE [--coverage]");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "start-probe-"));
        try (var access = storage.createAccess("probe");
             var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                     List.of(ServerPacksSource.createVanillaPackSource().fullResources()));
             var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var lookups = TagLoader.buildUpdatedLookups(builtin, tags);
            var worldgen = RegistryDataLoader.load(resources, lookups,
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(pending -> pending.apply());
            var registry = new RegistryAccess.ImmutableRegistryAccess(
                    Stream.concat(builtin.registries(), worldgen.registries())).freeze();
            var templates = new StructureTemplateManager(resources, access,
                    DataFixers.getDataFixer(), builtin.lookupOrThrow(Registries.BLOCK));
            square(registry, templates, out, 12345L, 1008, coverage);
            square(registry, templates, out, 0L, -16, coverage);
        }
    }

    private static void square(RegistryAccess.Frozen registry, StructureTemplateManager templates,
                               BufferedWriter out, long seed, int min, boolean coverage) throws Exception {
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var noise = settings.value().noiseSettings();
        var height = LevelHeightAccessor.create(noise.minY(), noise.height());
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var biomes = MultiNoiseBiomeSource.createFromPreset(preset);
        var generator = new NoiseBasedChunkGenerator(biomes, settings);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var state = RandomState.createForTesting(noises, seed, settings.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), biomes, sets);
        var possible = context.possibleStructureSets();
        var positions = new ArrayList<ChunkPos>();
        // Include the eight neighboring chunks used to collect references on each side.
        for (int z = min - 8; z < min + 40; ++z) {
            for (int x = min - 8; x < min + 40; ++x) {
                positions.add(new ChunkPos(x, z));
            }
        }
        if (coverage) {
            if (seed == 12345L) {
                for (int[] extra : EXTRA) positions.add(new ChunkPos(extra[0], extra[1]));
            }
            weighted(out, context, registry, height, templates, generator);
        }
        for (var pos : positions) {
            int x = pos.x(), z = pos.z();
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            for (var holder : possible) {
                var set = holder.value();
                if (!set.placement().isStructureChunk(context, x, z)) continue;
                var name = holder.unwrapKey().orElseThrow().identifier().toString();
                var start = set.tryGenerateStartInChunk(generator, registry, context, pos,
                        height, templates, Level.OVERWORLD, climate);
                String chosen = start == null ? "-" : structures.getKey(start.getStructure()).toString();
                int count = start == null ? 0 : start.getPieces().size();
                out.write(seed + " " + x + " " + z + " " + name + " " + chosen + " " + count);
                switch (name) {
                    case "minecraft:buried_treasures", "minecraft:ocean_ruins", "minecraft:shipwrecks",
                         "minecraft:desert_pyramids", "minecraft:jungle_temples", "minecraft:swamp_huts",
                         "minecraft:igloos", "minecraft:ocean_monuments" -> {
                        int bx = pos.getMiddleBlockX(), bz = pos.getMiddleBlockZ();
                        int surface = generator.getFirstOccupiedHeight(bx, bz, Heightmap.Types.WORLD_SURFACE_WG, height, state);
                        int floor = generator.getFirstOccupiedHeight(bx, bz, Heightmap.Types.OCEAN_FLOOR_WG, height, state);
                        out.write(" " + surface + " " + floor);
                        if (start != null) {
                            var structure = start.getStructure();
                            var generation = new Structure.GenerationContext(registry, generator, biomes, climate, state,
                                    templates, seed, pos, height, structure.biomes()::contains);
                            var point = structure.findValidGenerationPoint(generation).orElseThrow().position();
                            out.write(" " + point.getX() + " " + point.getY() + " " + point.getZ());
                        }
                    }
                }
                out.newLine();
            }
        }
    }

    private static void weighted(BufferedWriter out, ChunkGeneratorStructureState context,
                                 RegistryAccess.Frozen registry, LevelHeightAccessor height,
                                 StructureTemplateManager templates, NoiseBasedChunkGenerator generator) throws Exception {
        var state = context.randomState();
        var seed = context.getLevelSeed();
        var possible = context.possibleStructureSets();
        for (int[] point : new int[][] {{0, 0}, {1008, 1023}, {-1, -17}, {35147, -8192}}) {
            var trace = new StringBuilder();
            var entries = new ArrayList<StructureSet.StructureSelectionEntry>();
            for (int weight : new int[] {3, 1, 5, 2, 7}) {
                var invalid = new Rejected(entries.size(), trace);
                entries.add(StructureSet.entry(Holder.direct(invalid), weight));
            }
            var test = new StructureSet(entries, possible.getFirst().value().placement());
            var pos = new ChunkPos(point[0], point[1]);
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            test.tryGenerateStartInChunk(generator, registry, context, pos,
                    height, templates, Level.OVERWORLD, climate);
            out.write("order " + seed + " " + pos.x() + " " + pos.z() + " " + trace + "\n");
        }
    }

    // Every synthetic entry rejects its generation point so vanilla must draw
    // the entire weighted retry order. Never registered or saved.
    private static final class Rejected extends Structure {
        private final int index;
        private final StringBuilder trace;
        Rejected(int index, StringBuilder trace) {
            super(new StructureSettings(HolderSet.direct()));
            this.index = index;
            this.trace = trace;
        }
        @Override
        protected Optional<GenerationStub> findGenerationPoint(GenerationContext ignored) {
            trace.append(index);
            return Optional.empty();
        }
        @Override
        public StructureType<?> type() { throw new UnsupportedOperationException(); }
    }
}
