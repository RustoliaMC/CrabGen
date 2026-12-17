// 26.4 Nether terrain before structures and decoration.
// Compile with TerrainVectors.java, then supply a new output file.
import java.io.DataOutputStream;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashSet;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.IdMapper;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.Strategy;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.TerrainAdjustment;

final class NetherVectors {
    private static final List<String> BIOMES = List.of("nether_wastes", "crimson_forest",
            "warped_forest", "soul_sand_valley", "basalt_deltas");
    private static final List<String> NOISES = List.of("surface", "nether_state_selector", "patch",
            "soul_sand_layer", "gravel_layer", "netherrack", "nether_wart");

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output file");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var tags = TerrainVectors.class.getDeclaredMethod("loadTags");
        tags.setAccessible(true);
        tags.invoke(null);
        var lookup = VanillaRegistries.createWorldLookup();
        var noises = lookup.lookupOrThrow(Registries.NOISE);
        var profile = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.NETHER);
        var settings = profile.value().noiseSettings();
        var height = LevelHeightAccessor.create(0, 256);
        var biomes = lookup.lookupOrThrow(Registries.BIOME);
        var preset = lookup.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.NETHER);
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

        var generate = TerrainVectors.class.getDeclaredMethod("generateMask", RandomState.class,
                NoiseBasedChunkGenerator.class, ProtoChunk.class, NoiseChunk.class);
        generate.setAccessible(true);
        var rows = new ListTag();
        long[] seeds = {0, 12345, -17, Long.MIN_VALUE, Long.MAX_VALUE};
        // The first two positions exercise both wart blocks on seed 0.
        int[][] chunks = {{775, 11101}, {972649, 1624802}, {1008, 1008}, {-9687, 13812}, {29, -25},
                {-155, 63}, {144, 0}, {-1874999, 1874998}, {1874998, -1874999}, {-34, 3}};
        for (long seed : seeds) {
            var state = RandomState.createForTesting(noises, seed, profile.value());
            for (int i = -9; i <= chunks.length; ++i) {
                // A 3 x 3 around the origin, distant controls and an adjusted copy of (0,0).
                boolean adjusted = i == chunks.length;
                var pos = i < 0 ? new ChunkPos((i + 9) % 3 - 1, (i + 9) / 3 - 1)
                        : adjusted ? new ChunkPos(0, 0) : new ChunkPos(chunks[i][0], chunks[i][1]);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                var volume = new DensityVolume(16, settings.height(), 16,
                        pos.getMinBlockX(), settings.minY(), pos.getMinBlockZ());
                var context = ContextMap.EMPTY;
                if (adjusted) {
                    var bounds = new BoundingBox(2, 37, 4, 11, 43, 12);
                    var piece = new Beardifier.Rigid(bounds, TerrainAdjustment.BEARD_BOX, 2);
                    var field = new Beardifier(List.of(piece), List.of(), bounds.inflatedBy(24));
                    context = ContextMap.builder().set(Beardifier.CONTEXT_KEY, field).build();
                }
                try (var noise = (NoiseChunk) create.invoke(generator, state, volume, context)) {
                    var mask = (CarvingMask) generate.invoke(null, state, generator, chunk, noise);
                    var builder = new ChunkTerrainBuilder(state, noise.cachingSamplers(), noise.volumeWithBlocks(),
                            profile.value().materialRule().value(), chunk, chunk.collectBiomesInPalette(new HashSet<>()));
                    builder.fillChunk(chunk, noise, mask);
                    var row = sample(chunk, mask, noise);
                    row.putBoolean("adjusted", adjusted);
                    row.putLong("seed", seed);
                    row.putInt("x", pos.x());
                    row.putInt("z", pos.z());
                    controls(row, state, generator, pos);
                    rows.add(row);
                }
            }
        }
        var root = new CompoundTag();
        root.put("rows", rows);
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW))) {
            NbtIo.write(root, out);
        }
    }

    private static int biome(Holder<Biome> biome) {
        int id = BIOMES.indexOf(biome.unwrapKey().orElseThrow().identifier().getPath());
        if (id < 0) throw new AssertionError(biome);
        return id;
    }

    private static CompoundTag sample(ProtoChunk chunk, CarvingMask mask, NoiseChunk noise) throws Exception {
        var field = NoiseChunk.class.getDeclaredField("densityBuffer");
        field.setAccessible(true);
        var values = (DensityBuffer) field.get(noise);
        var volume = noise.volume();
        var row = new CompoundTag();
        var blocks = new int[65536];
        var biomes = new byte[65536];
        var density = new int[32768];
        var carved = new byte[32768];
        var quarts = new byte[1024];
        var pos = chunk.getPos();
        var at = new BlockPos.MutableBlockPos();
        for (int i = 0; i < blocks.length; ++i) {
            int x = i & 15, z = (i >> 4) & 15, y = i >> 8;
            int bx = pos.getMinBlockX() + x, bz = pos.getMinBlockZ() + z;
            at.set(bx, y, bz);
            blocks[i] = Block.getId(chunk.getBlockState(at)) * 2;
            biomes[i] = (byte) biome(chunk.getBiome(bx, y, bz));
            if (i < density.length) {
                density[i] = Float.floatToRawIntBits(values.get(volume.indexUnchecked(x, y, z)));
                if (mask != null && mask.getColumn(x, z).isCarved(y)) carved[i] = 1;
            }
            if (i < quarts.length) {
                quarts[i] = (byte) biome(chunk.getNoiseBiomeChunk().getNoiseBiome(
                        pos.x() * 4 + (i & 3), i >> 4, pos.z() * 4 + ((i >> 2) & 3)));
            }
        }
        var ticks = chunk.getPostProcessing();
        for (int sy = 0; sy < ticks.length; ++sy) {
            if (ticks[sy] == null) continue;
            for (short packed : ticks[sy]) {
                var p = ProtoChunk.unpackOffsetCoordinates(packed, sy, pos);
                blocks[p.getY() * 256 + (p.getZ() & 15) * 16 + (p.getX() & 15)] |= 1;
            }
        }
        row.putIntArray("blocks", blocks);
        row.putByteArray("biomes", biomes);
        row.putIntArray("density", density);
        row.putByteArray("carved", carved);
        row.putByteArray("quarts", quarts);
        return row;
    }

    private static void controls(CompoundTag row, RandomState state, NoiseBasedChunkGenerator generator,
                                 ChunkPos pos) throws Exception {
        var material = state.materialSystem();
        Method depth = material.getClass().getDeclaredMethod("getSurfaceDepth", int.class, int.class);
        depth.setAccessible(true);
        var router = generator.generatorSettings().value().noiseRouter();
        var samples = new int[256 * (3 + NOISES.size())];
        int k = 0;
        for (int i = 0; i < 256; ++i) {
            int x = pos.getMinBlockX() + i % 16, z = pos.getMinBlockZ() + i / 16;
            samples[k++] = (int) depth.invoke(material, x, z);
            samples[k++] = Float.floatToRawIntBits(state.sampleBlockValueUncached(router.temperature(), x, 0, z));
            samples[k++] = Float.floatToRawIntBits(state.sampleBlockValueUncached(router.vegetation(), x, 0, z));
            for (String name : NOISES) {
                var key = ResourceKey.create(Registries.NOISE, Identifier.withDefaultNamespace(name));
                samples[k++] = Float.floatToRawIntBits(state.getOrCreateNoise(key).get(x, 0, z));
            }
        }
        row.putIntArray("samples", samples);
    }
}
