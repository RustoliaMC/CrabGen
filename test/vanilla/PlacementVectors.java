// Java Edition 26.4 Overworld structure placement decisions before starts.
// Usage: PlacementVectors NEW_OUTPUT_FILE
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.Comparator;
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
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;

class PlacementVectors {
    private static RegistryAccess.Frozen loadRegistries() {
        // Structure eligibility depends on the actual world biome tags.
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

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = loadRegistries();
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.OVERWORLD).value();
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var biomes = MultiNoiseBiomeSource.createFromPreset(preset);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (long seed : new long[] {12345L, 0L, -1L, Long.MIN_VALUE, Long.MAX_VALUE}) {
                var state = RandomState.createForTesting(noises, seed, settings);
                var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), biomes, sets);
                var possible = context.possibleStructureSets().stream()
                        .sorted(Comparator.comparing(h -> h.unwrapKey().orElseThrow().identifier().toString())).toList();
                for (var holder : possible) {
                    String name = holder.unwrapKey().orElseThrow().identifier().toString();
                    var placement = holder.value().placement();
                    if (placement instanceof RandomSpreadStructurePlacement grid) {
                        sample(out, seed, name, context, grid);
                    } else if (placement instanceof ConcentricRingsStructurePlacement rings) {
                        out.write("rings " + seed + " " + name + " " + rings.count() + " "
                                + rings.distance() + " " + rings.spread() + " " + rings.preferredBiomes().size() + "\n");
                    } else {
                        throw new IllegalStateException("Unexpected placement " + name);
                    }
                }
            }
        }
    }

    private static void sample(BufferedWriter out, long seed, String name, ChunkGeneratorStructureState context,
                               RandomSpreadStructurePlacement grid) throws IOException {
        int size = grid.spacing();
        int[][] edges = {
            {0, 0}, {-1, -1}, {-size, size}, {size - 1, -size - 1}, {size, -size},
            {1008, 1008}, {1024, 1024}, {1039, 1039}, {-1875000, 1874999}, {1874999, -1875000}
        };
        for (int[] point : edges) write(out, context, grid, seed, name, point[0], point[1]);
        int count = switch (name) {
            case "minecraft:mineshafts", "minecraft:buried_treasures" -> 2048;
            case "minecraft:pillager_outposts" -> 1024;
            default -> 128;
        };
        var queries = new java.util.Random(732051);
        for (int i = 0; i < count; ++i) {
            int x = queries.nextInt(3750000) - 1875000;
            int z = queries.nextInt(3750000) - 1875000;
            write(out, context, grid, seed, name, x, z);
        }
    }

    private static void write(BufferedWriter out, ChunkGeneratorStructureState context,
                              RandomSpreadStructurePlacement grid, long seed, String name, int x, int z)
            throws IOException {
        var target = grid.getPotentialStructureChunk(seed, x, z);
        int tx = target.x(), tz = target.z();
        boolean frequency = grid.applyAdditionalChunkRestrictions(tx, tz, seed);
        boolean exclusion = grid.applyInteractionsWithOtherStructures(context, tx, tz);
        boolean targetAllowed = grid.isStructureChunk(context, tx, tz);
        boolean queryAllowed = grid.isStructureChunk(context, x, z);
        out.write("spread " + seed + " " + name + " " + x + " " + z + " " + tx + " " + tz
                + " " + frequency + " " + exclusion + " " + targetAllowed + " " + queryAllowed + "\n");
    }
}
