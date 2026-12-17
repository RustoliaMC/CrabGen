// Compare Java Edition 26.4 structure starts before any piece postprocessing.
// Usage: PieceVectors INPUT_FROM_START_VECTORS_COVERAGE NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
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
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.storage.SerializableChunkData;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;

class PieceVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected input and new output paths");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "piece-probe-"));
        try (var access = storage.createAccess("probe");
             var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                     List.of(ServerPacksSource.createVanillaPackSource().fullResources()));
             var out = new DataOutputStream(Files.newOutputStream(Path.of(args[1]), StandardOpenOption.CREATE_NEW))) {
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var lookups = TagLoader.buildUpdatedLookups(builtin, tags);
            var worldgen = RegistryDataLoader.load(resources, lookups,
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(pending -> pending.apply());
            var registry = new RegistryAccess.ImmutableRegistryAccess(
                    Stream.concat(builtin.registries(), worldgen.registries())).freeze();
            var templates = new StructureTemplateManager(resources, access,
                    DataFixers.getDataFixer(), builtin.lookupOrThrow(Registries.BLOCK));
            var groups = new ListTag();
            var rows = Files.readAllLines(Path.of(args[0]));
            if (rows.stream().filter(row -> row.split(" ").length == 11).count() != 20) {
                throw new IllegalArgumentException("Expected StartVectors --coverage output");
            }
            for (long seed : new long[] {12345L, 0L}) {
                groups.add(probe(registry, templates, seed, rows, false));
                groups.add(probe(registry, templates, seed, rows, true));
            }
            var root = new CompoundTag();
            root.put("groups", groups);
            root.putLongArray("halo", halo(registry));
            NbtIo.write(root, out);
        }
    }

    // Stress reference-set ordering across collisions, zero and resizes.
    // These synthetic links do not represent actual stock structure density.
    private static long[] halo(RegistryAccess.Frozen registry) {
        var palettes = PalettedContainerFactory.create(registry);
        var chunk = new ProtoChunk(new ChunkPos(0, 0), UpgradeData.EMPTY,
                LevelHeightAccessor.create(-64, 384), palettes, null);
        var key = ResourceKey.create(Registries.STRUCTURE, Identifier.parse("minecraft:igloo"));
        var structure = registry.lookupOrThrow(Registries.STRUCTURE).getOrThrow(key).value();
        for (int x = -8; x <= 8; ++x) {
            for (int z = -8; z <= 8; ++z) chunk.addReferenceForStructure(structure, ChunkPos.pack(x, z));
        }
        return chunk.getReferencesForStructure(structure).toLongArray();
    }

    private static CompoundTag probe(RegistryAccess.Frozen registry, StructureTemplateManager templates,
                                     long seed, List<String> rows, boolean forced) throws Exception {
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
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var starts = new ListTag();
        var chunks = new HashMap<ChunkPos, ProtoChunk>();
        var targets = new LinkedHashSet<ChunkPos>();
        var palettes = PalettedContainerFactory.create(registry);
        if (forced) {
            // Overlap nearby starts of each kind to exercise reference membership
            // and order. Bypass placement and biome only, retaining terrain checks.
            for (int x = -3; x <= 2; ++x) {
                for (int z = -3; z <= 2; ++z) {
                    var pos = new ChunkPos(x, z);
                    var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
                    for (String id : List.of("igloo", "shipwreck", "shipwreck_beached", "ocean_ruin_cold",
                            "ocean_ruin_warm", "buried_treasure", "swamp_hut", "jungle_pyramid", "desert_pyramid")) {
                        var key = ResourceKey.create(Registries.STRUCTURE, Identifier.parse("minecraft:" + id));
                        var holder = structures.getOrThrow(key);
                        var start = holder.value().generate(holder, Level.OVERWORLD, registry, generator, biomes,
                                climate, state, templates, seed, pos, height, ignored -> true);
                        if (start != null) add(starts, chunks, targets, serialization, palettes, height, start);
                    }
                }
            }
        } else {
            for (String line : rows) {
                var fields = line.split(" ");
                if (fields.length != 11 || Long.parseLong(fields[0]) != seed) continue;
                var pos = new ChunkPos(Integer.parseInt(fields[1]), Integer.parseInt(fields[2]));
                var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse(fields[3]))).value();
                if (!set.placement().isStructureChunk(context, pos.x(), pos.z())) throw new IllegalStateException(line);
                var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
                var start = set.tryGenerateStartInChunk(generator, registry, context, pos, height, templates, Level.OVERWORLD, climate);
                if (start == null || !structures.getKey(start.getStructure()).toString().equals(fields[4])) {
                    throw new IllegalStateException(line);
                }
                add(starts, chunks, targets, serialization, palettes, height, start);
            }
        }
        var result = new CompoundTag();
        result.putLong("seed", seed);
        result.putBoolean("forced", forced);
        result.put("starts", starts);
        result.put("chunks", references(chunks, targets, serialization, palettes, height, generator));
        return result;
    }

    private static void add(ListTag starts, Map<ChunkPos, ProtoChunk> chunks, LinkedHashSet<ChunkPos> targets,
                             StructurePieceSerializationContext serialization, PalettedContainerFactory palettes,
                             LevelHeightAccessor height, StructureStart start) {
        var pos = start.getChunkPos();
        var chunk = chunks.computeIfAbsent(pos, p -> new ProtoChunk(p, UpgradeData.EMPTY, height, palettes, null));
        chunk.setStartForStructure(start.getStructure(), start);
        var item = new CompoundTag();
        var key = serialization.registryAccess().lookupOrThrow(Registries.STRUCTURE).getKey(start.getStructure());
        var box = start.getBoundingBox();
        item.putString("id", key.toString());
        item.putIntArray("bounds", new int[]{box.minX(), box.minY(), box.minZ(), box.maxX(), box.maxY(), box.maxZ()});
        item.put("tag", start.createTag(serialization, pos));
        starts.add(item);
        for (int x = pos.x() - 2; x <= pos.x() + 2; ++x) {
            for (int z = pos.z() - 2; z <= pos.z() + 2; ++z) targets.add(new ChunkPos(x,z));
        }
    }

    private static ListTag references(Map<ChunkPos, ProtoChunk> chunks, LinkedHashSet<ChunkPos> targets,
                                      StructurePieceSerializationContext serialization,
                                      PalettedContainerFactory palettes, LevelHeightAccessor height,
                                      NoiseBasedChunkGenerator generator) throws Exception {
        var result = new ListTag();
        var empty = new ProtoChunk(new ChunkPos(0,0), UpgradeData.EMPTY, height, palettes, null);
        var world = (WorldGenLevel)Proxy.newProxyInstance(PieceVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getChunk" -> chunks.getOrDefault(new ChunkPos((int)args[0],(int)args[1]), empty);
                    case "registryAccess" -> serialization.registryAccess();
                    default -> throw new UnsupportedOperationException(method.toString());
                });
        var manager = new StructureManager(world, null, null);
        var pack = SerializableChunkData.class.getDeclaredMethod("packStructureData",
                StructurePieceSerializationContext.class, ChunkPos.class, Map.class, Map.class);
        pack.setAccessible(true);
        for (var pos : targets) {
            var chunk = chunks.computeIfAbsent(pos, p -> new ProtoChunk(p, UpgradeData.EMPTY, height, palettes, null));
            generator.createReferences(world, manager, chunk);
            var structures = (CompoundTag)pack.invoke(null, serialization, pos, chunk.getAllStarts(), chunk.getAllReferences());
            var item = new CompoundTag();
            item.putInt("x",pos.x());
            item.putInt("z",pos.z());
            item.put("structures", structures);
            result.add(item);
        }
        return result;
    }
}
