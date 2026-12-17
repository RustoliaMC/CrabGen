// Unmodified Java Edition 26.4 portal starts before block placement.
// Usage: PortalVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashSet;
import java.util.List;
import java.util.stream.Stream;

import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;

class PortalVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "portal-probe-"));
        try (var access = storage.createAccess("probe");
             var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                     List.of(ServerPacksSource.createVanillaPackSource().fullResources()));
             var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW))) {
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var lookups = TagLoader.buildUpdatedLookups(builtin, tags);
            var worldgen = RegistryDataLoader.load(resources, lookups,
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(pending -> pending.apply());
            var registry = new RegistryAccess.ImmutableRegistryAccess(
                    Stream.concat(builtin.registries(), worldgen.registries())).freeze();
            var templates = new StructureTemplateManager(resources, access,
                    DataFixers.getDataFixer(), builtin.lookupOrThrow(Registries.BLOCK));
            var rows = new ListTag();
            sample(registry, templates, rows, 12345L, 1000);
            sample(registry, templates, rows, 0L, -24);
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static void sample(RegistryAccess.Frozen registry, StructureTemplateManager templates,
                               ListTag rows, long seed, int low) {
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
        var state = RandomState.createForTesting(noises, seed, settings.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), biomes, sets);
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var key = ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse("minecraft:ruined_portals"));
        var set = sets.getOrThrow(key).value();
        var probe = new Probe(generator, serialization, height, context, set, state);
        for (int x = low; x < low + 48; ++x) {
            for (int z = low; z < low + 48; ++z) {
                if (set.placement().isStructureChunk(context, x, z)) rows.add(probe.row(new ChunkPos(x,z)));
            }
        }
        if (seed == 12345L) probe.extras(rows);
    }

    private record Probe(NoiseBasedChunkGenerator generator, StructurePieceSerializationContext serialization,
                         LevelHeightAccessor height, ChunkGeneratorStructureState context, StructureSet set,
                         RandomState state) {
        void extras(ListTag rows) {
            // Keep the first 32 natural candidates, the first rejection,
            // and new setup, cold, template or rotation/mirror coverage.
            var random = new java.util.Random(152059L);
            var grid = (RandomSpreadStructurePlacement)set.placement();
            var variants = new HashSet<String>();
            var templates = new HashSet<String>();
            var setups = new HashSet<String>();
            var turns = new HashSet<String>();
            boolean rejected = false;
            for (int i = 0; i < 1200; ++i) {
                var pos = grid.getPotentialStructureChunk(context.getLevelSeed(),
                        random.nextInt(3400000)-1700000, random.nextInt(3400000)-1700000);
                if (!grid.isStructureChunk(context,pos.x(),pos.z())) continue;
                var item = row(pos);
                boolean include = i < 32;
                if (item.contains("tag")) {
                    var winner = item.getStringOr("winner", "-");
                    var child = item.getCompoundOrEmpty("tag").getListOrEmpty("Children").getCompoundOrEmpty(0);
                    include |= variants.add(winner);
                    include |= templates.add(child.getStringOr("Template", "-"));
                    include |= setups.add(winner + child.getStringOr("VerticalPlacement", "-")
                            + child.getCompoundOrEmpty("Properties").getBooleanOr("cold", false));
                    include |= turns.add(child.getStringOr("Rotation", "-") + child.getStringOr("Mirror", "-"));
                } else if (!rejected) {
                    include = true;
                    rejected = true;
                }
                if (include) rows.add(item);
                if (i >= 32 && rejected && variants.size() == 6 && templates.size() == 13 &&
                        setups.size() >= 11 && turns.size() == 8) return;
            }
            throw new IllegalStateException("Insufficient stock coverage " + setups + " " + templates + " " + turns);
        }

        CompoundTag row(ChunkPos pos) {
            var registry = serialization.registryAccess();
            var templates = serialization.structureTemplateManager();
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            var start = set.tryGenerateStartInChunk(generator, registry, context, pos, height, templates, Level.OVERWORLD, climate);
            var row = new CompoundTag();
            row.putLong("seed", context.getLevelSeed());
            row.putString("set", registry.lookupOrThrow(Registries.STRUCTURE_SET).getKey(set).toString());
            row.putInt("x", pos.x());
            row.putInt("z", pos.z());
            if (start == null) return row;
            var structure = start.getStructure();
            var key = registry.lookupOrThrow(Registries.STRUCTURE).getKey(structure);
            var generation = new Structure.GenerationContext(registry, generator, generator.getBiomeSource(), climate,
                    state, templates, context.getLevelSeed(), pos, height, structure.biomes()::contains);
            var point = structure.findValidGenerationPoint(generation).orElseThrow().position();
            var box = start.getBoundingBox();
            row.putString("winner", key.toString());
            row.putIntArray("point", new int[]{point.getX(), point.getY(), point.getZ()});
            row.putIntArray("bounds", new int[]{box.minX(), box.minY(), box.minZ(), box.maxX(), box.maxY(), box.maxZ()});
            row.put("tag", start.createTag(serialization, pos));
            return row;
        }
    }
}
