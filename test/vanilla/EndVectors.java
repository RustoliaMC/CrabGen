// In-memory stock 26.4 End chunks. Usage: EndVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashSet;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.IdMapper;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.Strategy;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.ScopedDensityBuffer;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.TerrainAdjustment;

class EndVectors {
    private static final int[][] TARGETS = {
        {0,0}, {-1,-1}, {2,-3}, {5,0}, {-6,1}, {13,20}, {63,0}, {64,0}, {64,1}, {-64,-1},
        {65,0}, {-67,0}, {-45,46}, {71,-5}, {-98,-83}, {122,201}, {715,346}, {1008,1008},
        {1024,1024}, {-1025,-1024}, {2048,1}, {2896,2896}, {4096,0}, {-4096,33},
        {11052,-22103}, {-99999,100000}, {328123,100052}, {-550256,-562341},
        {1000000,-1176543}, {-1874999,1874998}, {1874998,1874998}, {-1874999,-1874999}
    };
    private static final List<String> NAMES = List.of(
        "minecraft:the_end", "minecraft:end_highlands", "minecraft:end_midlands",
        "minecraft:small_end_islands", "minecraft:end_barrens");

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var lookup = VanillaRegistries.createWorldLookup();
        var noises = lookup.lookupOrThrow(Registries.NOISE);
        var profile = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.END);
        var height = LevelHeightAccessor.create(0, 256);
        var biomes = lookup.lookupOrThrow(Registries.BIOME);
        var generator = new NoiseBasedChunkGenerator(TheEndBiomeSource.create(biomes), profile);
        var ids = new IdMapper<Holder<Biome>>();
        biomes.listElements().forEach(ids::add);
        var palettes = new PalettedContainerFactory(
                Strategy.createForBlockStates(Block.BLOCK_STATE_REGISTRY), Blocks.AIR.defaultBlockState(),
                null, biomes.getOrThrow(Biomes.PLAINS), Strategy.createForNoiseBiomes(ids),
                null, Strategy.createForBiomes(ids), null);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        var density = NoiseChunk.class.getDeclaredField("densityBuffer");
        density.setAccessible(true);
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW))) {
            var root = new CompoundTag();
            var rows = new ListTag();
            for (long seed : new long[]{0, 12345, -99892124, 0x7dd912345678abcdL, Long.MIN_VALUE, Long.MAX_VALUE}) {
                var state = RandomState.createForTesting(noises, seed, profile.value());
                for (var p : TARGETS) {
                    rows.add(sample(state, generator, height, palettes, new ChunkPos(p[0], p[1]), create, density, false));
                }
                rows.add(sample(state, generator, height, palettes, new ChunkPos(64, 1), create, density, true));
            }
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static CompoundTag sample(RandomState state, NoiseBasedChunkGenerator generator, LevelHeightAccessor height,
            PalettedContainerFactory palettes, ChunkPos pos, Method create, Field density, boolean adjusted) throws Exception {
        var row = new CompoundTag();
        row.putLong("seed", state.seed());
        row.putInt("x", pos.x());
        row.putInt("z", pos.z());
        row.putBoolean("adjusted", adjusted);
        // Record the noise biomes separately before the game drops that intermediate palette.
        var raw = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
        generator.createNoiseBiomes(state, Blender.empty(), raw, palettes).join();
        var quarts = new byte[16 * 64];
        for (int i = 0; i < quarts.length; ++i) {
            quarts[i] = id(raw.getNoiseBiomeChunk().getNoiseBiome(
                    pos.x() * 4 + (i & 3), i >> 4, pos.z() * 4 + ((i >> 2) & 3)));
        }
        row.putByteArray("quarts", quarts);
        int x = pos.getMinBlockX(), z = pos.getMinBlockZ();
        var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
        var settings = generator.generatorSettings().value();
        var shape = settings.noiseSettings();
        var volume = new DensityVolume(16, shape.height(), 16, x, shape.minY(), z);
        var edge = new int[9];
        for (int i = 0; i < 9; ++i) {
            edge[i] = Float.floatToRawIntBits(state.sampleBlockValueUncached(settings.noiseRouter().erosion(),
                    x + i % 3 * 8, 0, z + i / 3 * 8));
        }
        row.putIntArray("islands", edge);
        var fields = ContextMap.EMPTY;
        if (adjusted) {
            var bounds = new BoundingBox(x + 3, 68, z + 4, x + 12, 73, z + 9);
            var piece = new Beardifier.Rigid(bounds, TerrainAdjustment.BEARD_BOX, 1);
            var input = new Beardifier(List.of(piece), List.of(), bounds.inflatedBy(24));
            fields = ContextMap.builder().set(Beardifier.CONTEXT_KEY, input).build();
        }
        try (var noise = (NoiseChunk) create.invoke(generator, state, volume, fields)) {
            var buffer = (ScopedDensityBuffer) density.get(noise);
            var values = new int[volume.size()];
            for (int i = 0; i < values.length; ++i) {
                values[i] = Float.floatToRawIntBits(buffer.get(volume.indexUnchecked(i & 15, i >> 8, (i >> 4) & 15)));
            }
            row.putIntArray("density", values);
            var builder = new ChunkTerrainBuilder(state, noise.cachingSamplers(), noise.volumeWithBlocks(),
                    settings.materialRule().value(), chunk, chunk.collectBiomesInPalette(new HashSet<>()));
            builder.fillChunk(chunk, noise, null);
        }
        var entries = new byte[chunk.getHeight() * 256];
        var point = new BlockPos.MutableBlockPos();
        for (int i = 0; i < entries.length; ++i) {
            point.set(x + (i & 15), i >> 8, z + ((i >> 4) & 15));
            var block = chunk.getBlockState(point);
            if (!block.is(Blocks.END_STONE) && !block.is(Blocks.AIR)) throw new AssertionError(block);
            int biome = id(chunk.getBiome(point.getX(), point.getY(), point.getZ()));
            entries[i] = (byte) (2 * biome + (block.is(Blocks.END_STONE) ? 1 : 0));
        }
        for (var updates : chunk.getPostProcessing()) {
            if (updates != null && !updates.isEmpty()) throw new AssertionError("unexpected post-processing");
        }
        row.putByteArray("blocks", entries);
        return row;
    }

    private static byte id(Holder<Biome> biome) {
        String name = biome.unwrapKey().orElseThrow().identifier().toString();
        int index = NAMES.indexOf(name);
        if (index < 0) throw new AssertionError(name);
        return (byte) index;
    }
}
