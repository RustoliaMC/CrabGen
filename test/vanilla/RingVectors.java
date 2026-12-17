// Compare the 26.4 Overworld stronghold ring output with an all-ocean control.
// Usage: RingVectors NEW_OUTPUT_FILE
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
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
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FixedBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement;
import net.minecraft.world.level.levelgen.structure.BuiltinStructureSets;

class RingVectors {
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
        var set = sets.getOrThrow(BuiltinStructureSets.STRONGHOLDS).value();
        var rings = (ConcentricRingsStructurePlacement) set.placement();
        var ocean = registry.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.OCEAN);
        if (rings.preferredBiomes().contains(ocean)) throw new IllegalStateException("Ocean is preferred");
        var control = new FixedBiomeSource(ocean);
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (long seed : new long[] {12345L, 0L, -1L, Long.MIN_VALUE, Long.MAX_VALUE}) {
                var state = RandomState.createForTesting(noises, seed, settings);
                var origin = new ChunkPos(0, 0);
                // No preferred biome exists in the control. Vanilla retains each ring's initial position.
                var fixed = ChunkGeneratorStructureState.createForNormal(state, seed, origin, control, sets);
                var normal = ChunkGeneratorStructureState.createForNormal(state, seed, origin, biomes, sets);
                var raw = fixed.getRingPositionsFor(rings);
                var adjusted = normal.getRingPositionsFor(rings);
                if (raw == null || adjusted == null || raw.size() != rings.count() || adjusted.size() != rings.count()) {
                    throw new IllegalStateException("Missing stronghold positions for " + seed);
                }
                for (int i = 0; i < rings.count(); ++i) {
                    var from = raw.get(i);
                    var to = adjusted.get(i);
                    out.write(seed + " " + i + " " + from.x() + " " + from.z() + " "
                            + to.x() + " " + to.z() + "\n");
                }
                out.flush();
            }
        }
    }
}
