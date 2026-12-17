// Test-only stock Java Edition 26.4 raw masks. Usage: CarverVectors NEW_OUTPUT_FILE
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.IdMapper;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.WorldGenRegion;
import net.minecraft.util.Mth;
import net.minecraft.util.valueproviders.ConstantFloat;
import net.minecraft.util.valueproviders.TrapezoidFloat;
import net.minecraft.util.valueproviders.UniformFloat;
import net.minecraft.util.valueproviders.VeryBiasedToBottomInt;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.Strategy;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.VerticalAnchor;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.carver.CanyonWorldCarver;
import net.minecraft.world.level.levelgen.carver.CaveWorldCarver;
import net.minecraft.world.level.levelgen.carver.WorldCarver;
import net.minecraft.world.level.levelgen.heightproviders.UniformHeight;

class CarverVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output file");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var lookup = VanillaRegistries.createWorldLookup();
        var noises = lookup.lookupOrThrow(Registries.NOISE);
        var profile = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var settings = profile.value().noiseSettings();
        var height = LevelHeightAccessor.create(settings.minY(), settings.height());
        var biomes = lookup.lookupOrThrow(Registries.BIOME);
        var preset = lookup.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var generator = new NoiseBasedChunkGenerator(source, profile);
        var plains = biomes.getOrThrow(Biomes.PLAINS);
        var ordered = carvers(plains);
        for (var biome : source.possibleBiomes()) {
            if (!carvers(biome).equals(ordered)) throw new AssertionError("Carvers differ for " + biome);
        }
        // Every reachable biome uses the same ordered list, checked above.
        NoiseBiomeResolver resolver = (x, y, z) -> plains;
        var ids = new IdMapper<Holder<Biome>>();
        biomes.listElements().forEach(ids::add);
        var palettes = new PalettedContainerFactory(
                Strategy.createForBlockStates(Block.BLOCK_STATE_REGISTRY), Blocks.AIR.defaultBlockState(),
                null, plains, Strategy.createForNoiseBiomes(ids), null, Strategy.createForBiomes(ids), null);
        var method = NoiseBasedChunkGenerator.class.getDeclaredMethod("generateCarvingMask",
                ChunkAccess.class, Blender.class, RandomState.class, WorldGenRegion.class,
                NoiseBiomeResolver.class, LevelHeightAccessor.class, VerticalAnchor.Context.class);
        method.setAccessible(true);
        long hash = 0;
        for (int i = 0; i < 65536; i++) {
            hash = hash * 31 + Float.floatToRawIntBits(Mth.sin(i * (2.0 * Math.PI / 65536.0)));
        }
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            out.write("sine " + hash + " biomes " + source.possibleBiomes().size());
            out.newLine();
            synthetic(out, RandomState.createForTesting(noises, 0, profile.value()).verticalAnchors());
            for (long seed : new long[] {12345, 0, -1, 1, -1605467072, Long.MIN_VALUE, Long.MAX_VALUE}) {
                var state = RandomState.createForTesting(noises, seed, profile.value());
                var positions = new ArrayList<ChunkPos>();
                if (seed == 12345) {
                    for (int x = 1008; x < 1040; x++) {
                        for (int z = 1008; z < 1040; z++) positions.add(new ChunkPos(x, z));
                    }
                } else {
                    for (int x : new int[]{-1874999, -1, 0, 1874998}) {
                        for (int z : new int[]{-1874999, -1, 0, 1874998}) positions.add(new ChunkPos(x, z));
                    }
                }
                for (var position : positions) {
                    var chunk = new ProtoChunk(position, UpgradeData.EMPTY, height, palettes, null);
                    var mask = (CarvingMask)method.invoke(generator, chunk, Blender.empty(), state, null,
                            resolver, height, state.verticalAnchors());
                    write(out, seed, position, mask);
                }
            }
        }
    }

    // Invented providers exercise path generation in the offline Rust tests.
    private static void synthetic(BufferedWriter out, VerticalAnchor.Context context) throws IOException {
        var height = UniformHeight.of(VerticalAnchor.absolute(24), VerticalAnchor.absolute(48));
        var thickness = TrapezoidFloat.of(1, 5, 1.5f);
        var scale = UniformFloat.of(0.6f, 1.25f);
        var cave = new CaveWorldCarver(1, height, VeryBiasedToBottomInt.of(5, 7), thickness, true,
                scale, scale, scale, ConstantFloat.of(1.5f), UniformFloat.of(-0.8f, -0.1f));
        var canyon = new CanyonWorldCarver(1, height, UniformFloat.of(-0.2f, 0.2f),
                new CanyonWorldCarver.Shape(UniformFloat.of(0.8f, 1), thickness, 4, scale, 1.25f, 0.5f,
                        ConstantFloat.of(2)));
        var at = new ChunkPos(0, 0);
        for (var carver : List.<WorldCarver>of(cave, canyon)) {
            var random = new WorldgenRandom(new LegacyRandomSource(97));
            var mask = new CarvingMask(-63, 312);
            if (!carver.isStartChunk(random)) throw new AssertionError("Expected a start");
            carver.carve(context, random, at, at, mask);
            long hash = 0;
            for (int x = 0; x < 16; x++) {
                for (int z = 0; z < 16; z++) {
                    var column = mask.getColumn(x, z);
                    for (int y = -64; y < 320; y++) hash = 31 * hash + (column.isCarved(y) ? 1 : 0);
                }
            }
            out.write("synthetic " + hash);
            out.newLine();
        }
    }

    private static List<Holder<WorldCarver>> carvers(Holder<Biome> biome) {
        var ordered = new ArrayList<Holder<WorldCarver>>();
        biome.value().getGenerationSettings().getCarvers().forEach(ordered::add);
        return ordered;
    }

    private static void write(BufferedWriter out, long seed, ChunkPos position, CarvingMask mask) throws IOException {
        out.write(seed + " " + position.x() + " " + position.z());
        if (mask != null) {
            for (int x = 0; x < 16; x++) {
                for (int z = 0; z < 16; z++) {
                    var column = mask.getColumn(x, z);
                    for (int start = -64; start < 320; start += 64) {
                        long word = 0;
                        for (int bit = 0; bit < 64; bit++) {
                            if (column.isCarved(start + bit)) word |= 1L << bit;
                        }
                        if (word != 0) {
                            int index = (x * 16 + z) * 6 + (start + 64) / 64;
                            out.write(" " + index + "=" + HexFormat.of().toHexDigits(word));
                        }
                    }
                }
            }
        }
        out.newLine();
    }
}
