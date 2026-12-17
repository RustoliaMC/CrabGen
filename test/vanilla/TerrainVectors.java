// Materialized Overworld terrain without structures, blending or decoration.
// Usage: TerrainVectors INPUT OUTPUT [--carvers] [--postprocessing], or INPUT OUTPUT --audit-extensions.
// Each input line is seed chunkX chunkZ.
// Normal output appends 98,304 decimal (stateId * 2 + postprocessing flag) values in X/Z/Y order.
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.BitSet;
import java.util.HashSet;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.IdMapper;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.BlockTags;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.NoiseBiomeChunk;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.Strategy;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.VerticalAnchor;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;

class TerrainVectors {
    private record World(long seed, RandomState state) {}

    public static void main(String[] args) throws Exception {
        boolean extended = args.length == 5 && "--carvers".equals(args[2]) && "--preset".equals(args[3]);
        boolean audit = args.length == 3 && "--audit-extensions".equals(args[2]);
        boolean carve = args.length >= 3 && "--carvers".equals(args[2]);
        int option = carve ? 3 : 2;
        boolean post = args.length > option && "--postprocessing".equals(args[option]);
        if (!extended && !audit && args.length != option + (post ? 1 : 0)) {
            throw new IllegalArgumentException("Expected INPUT OUTPUT [--carvers] [--postprocessing], INPUT OUTPUT --audit-extensions or INPUT OUTPUT --carvers --preset NAME");
        }
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        loadTags();
        var lookup = VanillaRegistries.createWorldLookup();
        var noises = lookup.lookupOrThrow(Registries.NOISE);
        var noiseKey = !extended ? NoiseGeneratorSettings.OVERWORLD : switch (args[4]) {
            case "large_biomes" -> NoiseGeneratorSettings.LARGE_BIOMES;
            case "amplified" -> NoiseGeneratorSettings.AMPLIFIED;
            default -> throw new IllegalArgumentException("Unsupported extended preset " + args[4]);
        };
        var profile = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(noiseKey);
        var settings = profile.value().noiseSettings();
        var height = LevelHeightAccessor.create(settings.minY(), settings.height());
        var biomes = lookup.lookupOrThrow(Registries.BIOME);
        var preset = lookup.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        // In-memory palettes only. No chunk codecs or saved world needed.
        var ids = new IdMapper<Holder<Biome>>();
        biomes.listElements().forEach(ids::add);
        var palettes = new PalettedContainerFactory(
                Strategy.createForBlockStates(Block.BLOCK_STATE_REGISTRY), Blocks.AIR.defaultBlockState(),
                null, biomes.getOrThrow(Biomes.PLAINS), Strategy.createForNoiseBiomes(ids),
                null, Strategy.createForBiomes(ids), null);

        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        World world = null;
        try (var input = Files.newBufferedReader(Path.of(args[0]));
             var output = Files.newBufferedWriter(Path.of(args[1]), StandardOpenOption.CREATE_NEW)) {
            String line;
            while ((line = input.readLine()) != null) {
                if (line.isBlank() || line.stripLeading().startsWith("#")) continue;
                var fields = line.strip().split("\\s+");
                if (fields.length != 3) throw new IllegalArgumentException("Invalid chunk row " + line);
                long seed = Long.parseLong(fields[0]);
                var position = new ChunkPos(Integer.parseInt(fields[1]), Integer.parseInt(fields[2]));
                if (position.x() < -1875000 || position.x() >= 1875000
                        || position.z() < -1875000 || position.z() >= 1875000) {
                    throw new IllegalArgumentException("Chunk outside world bounds " + position);
                }
                if (world == null || seed != world.seed()) {
                    world = new World(seed, RandomState.createForTesting(noises, seed, profile.value()));
                }
                var chunk = prepareBiomes(world.state(), generator, height, palettes, position);
                materialize(world.state(), generator, create, chunk, carve);
                if (audit) {
                    var plain = new ProtoChunk(position, UpgradeData.EMPTY, height, palettes, null);
                    auditExtensions(output, world, generator, create, chunk, plain);
                } else if (post) {
                    writePostProcessing(output, seed, chunk);
                } else {
                    writeChunk(output, seed, chunk);
                    if (extended) writeBiomes(output, args[4], chunk);
                }
            }
        }
    }

    private static void loadTags() {
        // Bare bootstrap has no block tags. The terrain builder needs these
        // to protect bedrock and re-evaluate dirt exposed by a carving mask.
        var registries = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            TagLoader.loadTagsForExistingRegistries(resources, registries).forEach(tags -> tags.apply());
        }
        if (!Blocks.BEDROCK.defaultBlockState().is(BlockTags.UNCARVABLE)
                || !Blocks.DIRT.defaultBlockState().is(BlockTags.DIRT)) {
            throw new IllegalStateException("Stock terrain tags missing");
        }
    }

    static ProtoChunk prepareBiomes(RandomState state, NoiseBasedChunkGenerator generator,
                                             LevelHeightAccessor height, PalettedContainerFactory palettes,
                                             ChunkPos position) {
        // The game's block lookup uses quart samples from neighboring chunks.
        var sources = new NoiseBiomeChunk[3][3];
        var chunk = new ProtoChunk(position, UpgradeData.EMPTY, height, palettes, null);
        for (int dx = -1; dx <= 1; ++dx) {
            for (int dz = -1; dz <= 1; ++dz) {
                var neighbor = new ChunkPos(position.x() + dx, position.z() + dz);
                var target = neighbor.equals(position) ? chunk
                        : new ProtoChunk(neighbor, UpgradeData.EMPTY, height, palettes, null);
                generator.createNoiseBiomes(state, Blender.empty(), target, palettes).join();
                target.setPersistedStatus(ChunkStatus.NOISE_BIOMES);
                sources[dx + 1][dz + 1] = target.getNoiseBiomeChunk();
            }
        }
        NoiseBiomeResolver source = (x, y, z) -> sources[(x >> 2) - position.x() + 1][(z >> 2) - position.z() + 1]
                .getNoiseBiome(x, y, z);
        generator.createBiomes(source, state, chunk).join();
        chunk.setPersistedStatus(ChunkStatus.BIOMES);
        return chunk;
    }

    static void materialize(RandomState state, NoiseBasedChunkGenerator generator, Method create,
                                    ProtoChunk chunk, boolean carve) throws Exception {
        var pos = chunk.getPos();
        var volume = new DensityVolume(16, chunk.getHeight(), 16, pos.getMinBlockX(), chunk.getMinY(), pos.getMinBlockZ());
        var rule = generator.generatorSettings().value().materialRule().value();
        try (var noise = (NoiseChunk) create.invoke(generator, state, volume, ContextMap.EMPTY)) {
            CarvingMask mask = carve ? generateMask(state, generator, chunk, noise) : null;
            var builder = new ChunkTerrainBuilder(state, noise.cachingSamplers(), noise.volumeWithBlocks(),
                    rule, chunk, chunk.collectBiomesInPalette(new HashSet<>()));
            builder.fillChunk(chunk, noise, mask);
        }
    }

    private static CarvingMask generateMask(RandomState state, NoiseBasedChunkGenerator generator,
                                            ProtoChunk chunk, NoiseChunk noise) throws Exception {
        var climate = generator.generatorSettings().value().noiseRouter().createClimateSampler(noise.cachingSamplers());
        var source = generator.getBiomeSource().createResolver(climate);
        var generate = NoiseBasedChunkGenerator.class.getDeclaredMethod("generateCarvingMask", ChunkAccess.class,
                Blender.class, RandomState.class, WorldGenRegion.class, NoiseBiomeResolver.class,
                LevelHeightAccessor.class, VerticalAnchor.Context.class);
        generate.setAccessible(true);
        // Without a region the stock method directly resolves each source biome.
        return (CarvingMask) generate.invoke(generator, chunk, Blender.empty(), state, null, source,
                chunk.getHeightAccessorForGeneration(), state.verticalAnchors());
    }

    // Compare fillChunk with direct fillColumn calls on fresh noise using
    // the exact same biomes. The latter skip the two surface extensions.
    private static void auditExtensions(BufferedWriter out, World world, NoiseBasedChunkGenerator generator,
                                        Method create, ProtoChunk chunk, ProtoChunk plain) throws Exception {
        var pos = chunk.getPos();
        var volume = new DensityVolume(16, chunk.getHeight(), 16, pos.getMinBlockX(), chunk.getMinY(), pos.getMinBlockZ());
        var rule = generator.generatorSettings().value().materialRule().value();
        var types = List.of(Biomes.ERODED_BADLANDS, Biomes.FROZEN_OCEAN, Biomes.DEEP_FROZEN_OCEAN);
        var columns = new int[types.size()];
        var changed = new int[types.size()];
        var point = new BlockPos.MutableBlockPos();
        try (var noise = (NoiseChunk) create.invoke(generator, world.state(), volume, ContextMap.EMPTY)) {
            var builder = new ChunkTerrainBuilder(world.state(), noise.cachingSamplers(), noise.volumeWithBlocks(),
                    rule, chunk, chunk.collectBiomesInPalette(new HashSet<>()));
            for (int x = 0; x < 16; ++x) {
                for (int z = 0; z < 16; ++z) {
                    int bx = volume.blockX(x), bz = volume.blockZ(z);
                    var column = noise.prepareColumn(x, z);
                    var biome = chunk.getBiome(bx, column.topBlockY() + 1, bz).unwrapKey().orElseThrow();
                    builder.fillColumn(plain, column, bx, bz, null, noise.aquifer());
                    int count = 0;
                    for (int y = chunk.getMinY(); y <= chunk.getMaxY(); ++y) {
                        point.set(bx, y, bz);
                        if (chunk.getBlockState(point) != plain.getBlockState(point)) ++count;
                    }
                    if (count == 0) continue;
                    int type = types.indexOf(biome);
                    if (type < 0) throw new IllegalStateException("Unexpected extension in " + biome);
                    ++columns[type];
                    changed[type] += count;
                }
            }
        }
        out.write(world.seed() + " " + pos.x() + " " + pos.z());
        for (int i = 0; i < types.size(); i++) out.write(" " + columns[i] + " " + changed[i]);
        out.write('\n');
    }

    // Keep raw order, multiplicity and empty sections before the BitSet projection.
    private static void writePostProcessing(BufferedWriter output, long seed, ProtoChunk chunk) throws IOException {
        var pos = chunk.getPos();
        output.write(seed + " " + pos.x() + " " + pos.z());
        for (var values : chunk.getPostProcessing()) {
            output.write(" /");
            if (values != null) {
                for (short packed : values) output.write(" " + packed);
            }
        }
        output.write('\n');
    }

    private static void writeBiomes(BufferedWriter out, String profile, ProtoChunk chunk) throws IOException {
        // Use section order and a run length for consecutive names, independent of registry IDs.
        var pos = chunk.getPos();
        out.write(profile);
        Holder<Biome> previous = null;
        int length = 0;
        for (int y = chunk.getMinY(); y <= chunk.getMaxY(); ++y) {
            for (int z = pos.getMinBlockZ(); z < pos.getMinBlockZ() + 16; ++z) {
                for (int x = pos.getMinBlockX(); x < pos.getMinBlockX() + 16; ++x) {
                    var value = chunk.getBiome(x, y, z);
                    if (!value.equals(previous)) {
                        if (previous != null) out.write(" " + length + " " + previous.unwrapKey().orElseThrow().identifier());
                        previous = value;
                        length = 0;
                    }
                    ++length;
                }
            }
        }
        out.write(" " + length + " " + previous.unwrapKey().orElseThrow().identifier() + "\n");
    }

    private static void writeChunk(BufferedWriter output, long seed, ProtoChunk chunk) throws IOException {
        var pos = chunk.getPos();
        var marked = new BitSet(16 * 16 * chunk.getHeight());
        var sections = chunk.getPostProcessing();
        for (int i = 0; i < sections.length; i++) {
            if (sections[i] == null) continue;
            for (short packed : sections[i]) {
                var block = ProtoChunk.unpackOffsetCoordinates(packed, chunk.getSectionYFromSectionIndex(i), pos);
                int column = (block.getX() & 15) * 16 + (block.getZ() & 15);
                marked.set(column * chunk.getHeight() + block.getY() - chunk.getMinY());
            }
        }
        output.write(seed + " " + pos.x() + " " + pos.z());
        int index = 0;
        var point = new BlockPos.MutableBlockPos();
        for (int x = 0; x < 16; x++) {
            for (int z = 0; z < 16; z++) {
                for (int y = chunk.getMinY(); y <= chunk.getMaxY(); y++) {
                    point.set(pos.getMinBlockX() + x, y, pos.getMinBlockZ() + z);
                    int id = Block.BLOCK_STATE_REGISTRY.getId(chunk.getBlockState(point));
                    if (id < 0) throw new IllegalStateException("Unregistered state at " + point);
                    output.write(" " + (2 * id + (marked.get(index++) ? 1 : 0)));
                }
            }
        }
        if (index != 98304) throw new IllegalStateException("Unexpected Overworld dimensions");
        output.write('\n');
    }
}
