// Unmodified Java Edition 26.4 flat world preset, generator metadata and structure starts.
// Usage: FlatVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.Arrays;
import java.util.List;
import java.util.stream.Stream;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtOps;
import net.minecraft.nbt.StringTag;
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
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.FlatLevelSource;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.presets.WorldPresets;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.placement.ConcentricRingsStructurePlacement;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;

class FlatVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "flat-probe-"));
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
            var preset = registry.lookupOrThrow(Registries.WORLD_PRESET)
                    .getOrThrow(WorldPresets.FLAT).value().overworld().orElseThrow();
            var type = preset.type().value();
            var height = LevelHeightAccessor.create(type.minY(), type.height());
            var generator = (FlatLevelSource) preset.generator();
            var ops = registry.createSerializationContext(NbtOps.INSTANCE);
            var metadata = ChunkGenerator.CODEC.encodeStart(ops, generator).getOrThrow();
            System.out.println(metadata);
            var root = new CompoundTag();
            root.put("generator", metadata);
            root.putInt("minY", height.getMinY());
            root.putInt("height", height.getHeight());
            root.putInt("generatorMinY", generator.getMinY());
            root.putInt("depth", generator.getGenDepth());
            root.putInt("seaLevel", generator.getSeaLevel());
            root.putInt("spawnHeight", generator.getSpawnHeight(height));
            var biomes = generator.getBiomeSource().possibleBiomes();
            if (biomes.size() != 1) throw new AssertionError(biomes);
            var biome = biomes.iterator().next();
            root.putString("biome", biome.unwrapKey().orElseThrow().identifier().toString());
            var settings = generator.getBiomeGenerationSettings(biome);
            if (settings.getCarvers().iterator().hasNext() || !settings.features().isEmpty()) {
                throw new AssertionError("Unexpected flat biome passes");
            }
            generator.spawnOriginalMobs(null);
            var rows = new ListTag();
            var probe = new Probe(registry, templates, height, generator);
            for (long seed : new long[]{0L, 12345L}) rows.add(probe.sample(seed));
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private record Probe(RegistryAccess.Frozen registry, StructureTemplateManager templates,
                         LevelHeightAccessor height, FlatLevelSource generator) {
        CompoundTag sample(long seed) {
            var noises = registry.lookupOrThrow(Registries.NOISE);
            var state = RandomState.createForGenerator(noises, seed, generator, height);
            var structures = registry.lookupOrThrow(Registries.STRUCTURE_SET);
            var placement = generator.createState(structures, state, seed);
            var row = new CompoundTag();
            row.putLong("seed", seed);
            var sets = new ListTag();
            var starts = new ListTag();
            for (var holder : placement.possibleStructureSets()) {
                var set = holder.value();
                sets.add(StringTag.valueOf(structures.getKey(set).toString()));
                if (set.placement() instanceof ConcentricRingsStructurePlacement rings) {
                    var positions = placement.getRingPositionsFor(rings);
                    int[] locations = new int[positions.size() * 2];
                    int i = 0;
                    for (var pos : positions) {
                        locations[i++] = pos.x();
                        locations[i++] = pos.z();
                    }
                    row.putIntArray("rings", locations);
                    for (var pos : positions.subList(0, 4)) starts.add(start(set, pos, placement));
                } else if (set.placement() instanceof RandomSpreadStructurePlacement spread) {
                    for (int x : new int[]{-65, -1, 0, 64}) for (int z : new int[]{-1, 0}) {
                        var pos = spread.getPotentialStructureChunk(seed, x, z);
                        starts.add(start(set, pos, placement));
                    }
                } else throw new AssertionError(set);
            }
            row.put("sets", sets);
            row.put("starts", starts);
            var chunks = new ListTag();
            for (var pos : List.of(ChunkPos.ZERO, new ChunkPos(-1, -17), new ChunkPos(1874999, -1875000))) {
                chunks.add(terrain(pos, state));
            }
            row.put("chunks", chunks);
            return row;
        }

        CompoundTag start(net.minecraft.world.level.levelgen.structure.StructureSet set,
                          ChunkPos pos, ChunkGeneratorStructureState placement) {
            var climate = placement.randomState().createClimateSampler(SamplerContext.builder().enableCaches().build());
            var start = set.tryGenerateStartInChunk(generator, registry, placement, pos, height, templates,
                    Level.OVERWORLD, climate);
            var serialization = new StructurePieceSerializationContext(registry, templates);
            var row = new CompoundTag();
            row.putInt("x", pos.x());
            row.putInt("z", pos.z());
            row.putString("set", registry.lookupOrThrow(Registries.STRUCTURE_SET).getKey(set).toString());
            if (start != null) {
                row.put("tag", start.createTag(serialization, pos));
                var b = start.getBoundingBox();
                row.putIntArray("bounds", new int[]{b.minX(), b.minY(), b.minZ(), b.maxX(), b.maxY(), b.maxZ()});
            }
            return row;
        }

        CompoundTag terrain(ChunkPos pos, RandomState state) {
            var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
            var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
            generator.createNoiseBiomes(state, Blender.empty(), chunk, palettes).join();
            chunk.setPersistedStatus(ChunkStatus.NOISE_BIOMES);
            var noise = chunk.getNoiseBiomeChunk();
            var expected = generator.getBiomeSource().possibleBiomes().iterator().next();
            generator.createBiomes((x, y, z) -> expected, state, chunk).join();
            chunk.setPersistedStatus(ChunkStatus.BIOMES);
            generator.buildTerrain(chunk, Blender.empty(), state, null, null,
                    generator.getBiomeSource().possibleBiomes()).join();
            var row = new CompoundTag();
            row.putInt("x", pos.x());
            row.putInt("z", pos.z());
            var layers = new int[height.getHeight()];
            for (int dy = 0; dy < layers.length; dy++) {
                int y = dy + height.getMinY();
                for (int dx = 0; dx < 16; dx++) for (int dz = 0; dz < 16; dz++) {
                    int x = pos.getBlockX(dx), z = pos.getBlockZ(dz);
                    int id = Block.getId(chunk.getBlockState(new BlockPos(x, y, z)));
                    if (dx == 0 && dz == 0) layers[dy] = id;
                    if (layers[dy] != id || !expected.equals(chunk.getBiome(x, y, z)) ||
                            !expected.equals(noise.getNoiseBiome(x >> 2, y >> 2, z >> 2))) {
                        throw new AssertionError("Non-uniform layer at " + y);
                    }
                }
            }
            row.putIntArray("layers", layers);
            if (Arrays.stream(chunk.getPostProcessing()).anyMatch(list -> list != null && !list.isEmpty())) {
                throw new AssertionError("Unexpected postprocessing");
            }
            for (var type : Heightmap.Types.values()) {
                row.putInt(type.name(), generator.getFirstFreeHeight(pos.getMinBlockX(), pos.getMinBlockZ(),
                        type, height, state));
            }
            return row;
        }
    }
}
