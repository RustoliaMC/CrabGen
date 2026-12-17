// Development probe for the pre-material, pre-carver NoiseChunk in Java Edition 26.4.
// Usage: AquiferVectors INPUT OUTPUT [--compare]. INPUT rows hold seed chunkX chunkZ.
// Output has one row per block: seed x y z density_hex substance schedule_fluid_update.
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HexFormat;

import net.minecraft.SharedConstants;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FixedBiomeSource;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseColumn;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;

class AquiferVectors {
    private record World(long seed, RandomState state) {}

    public static void main(String[] args) throws Exception {
        boolean compare = args.length == 3 && "--compare".equals(args[2]);
        if (args.length != 2 && !compare) throw new IllegalArgumentException("Expected INPUT OUTPUT [--compare]");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var lookup = VanillaRegistries.createWorldLookup();
        var noises = lookup.lookupOrThrow(Registries.NOISE);
        var profile = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var dimensions = profile.value().noiseSettings();
        // This path does not query a biome. Supply a valid source for the generator constructor.
        var biome = lookup.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.PLAINS);
        var generator = new NoiseBasedChunkGenerator(new FixedBiomeSource(biome), profile);

        // Use the same private factory and density buffer as buildTerrain so there
        // is no copy of vanilla's fluid picker or a separate density evaluation.
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        var densities = NoiseChunk.class.getDeclaredField("densityBuffer");
        densities.setAccessible(true);
        World world = null;
        try (var input = Files.newBufferedReader(Path.of(args[0]));
             var output = Files.newBufferedWriter(Path.of(args[1]), StandardOpenOption.CREATE_NEW)) {
            String line;
            while ((line = input.readLine()) != null) {
                if (line.isBlank() || line.stripLeading().startsWith("#")) continue;
                var fields = line.strip().split("\\s+");
                if (fields.length != 3) throw new IllegalArgumentException("Invalid chunk row " + line);
                long seed = Long.parseLong(fields[0]);
                int minX = Math.multiplyExact(16, Integer.parseInt(fields[1]));
                int minZ = Math.multiplyExact(16, Integer.parseInt(fields[2]));
                if (world == null || world.seed() != seed) {
                    world = new World(seed, RandomState.createForTesting(noises, seed, profile.value()));
                }
                var volume = new DensityVolume(16, dimensions.height(), 16, minX, dimensions.minY(), minZ);
                try (var chunk = (NoiseChunk) create.invoke(generator, world.state(), volume, ContextMap.EMPTY)) {
                    writeChunk(output, world, chunk, (DensityBuffer) densities.get(chunk), compare ? generator : null);
                }
            }
        }
    }

    private static void writeChunk(BufferedWriter out, World world, NoiseChunk chunk, DensityBuffer densities,
                                   NoiseBasedChunkGenerator compare) throws IOException {
        var volume = chunk.volume();
        if (volume.size() != densities.size()) throw new IllegalStateException("Mismatched volume");
        var height = LevelHeightAccessor.create(volume.minBlockY(), volume.sizeY());
        for (int x = 0; x < volume.sizeX(); ++x) {
            for (int z = 0; z < volume.sizeZ(); ++z) {
                // prepareColumn reuses one mutable column, so consume each immediately.
                var column = chunk.prepareColumn(x, z);
                int bx = volume.blockX(x);
                int bz = volume.blockZ(z);
                var base = compare == null ? null : compare.getBaseColumn(bx, bz, height, world.state());
                for (int y = 0; y < volume.sizeY(); ++y) {
                    float density = densities.get(volume.indexUnchecked(x, y, z));
                    if (!Float.isFinite(density)) throw new IllegalStateException("Non-finite density");
                    String hex = HexFormat.of().toHexDigits(Float.floatToRawIntBits(density));
                    String material = substance(column.getBlockForIndex(y));
                    int update = column.scheduleFluidUpdateForIndex(y) ? 1 : 0;
                    int by = volume.blockY(y);
                    out.write(world.seed() + " " + bx + " " + by + " " + bz + " " + hex + " " + material + " " + update);
                    if (base != null) {
                        var finalDensity = compare.generatorSettings().value().noiseRouter().finalDensity();
                        float scalar = world.state().sampleBlockValueUncached(finalDensity, bx, by, bz);
                        int baseUpdate = base.scheduleFluidUpdateForIndex(y) ? 1 : 0;
                        out.write(" " + HexFormat.of().toHexDigits(Float.floatToRawIntBits(scalar))
                                + " " + substance(base.getBlockForIndex(y)) + " " + baseUpdate);
                    }
                    out.write('\n');
                }
            }
        }
    }

    private static String substance(BlockState block) {
        if (block == NoiseColumn.SOLID) return "solid";
        if (block == NoiseColumn.AIR) return "air";
        if (block == Blocks.WATER.defaultBlockState()) return "water";
        if (block == Blocks.LAVA.defaultBlockState()) return "lava";
        throw new IllegalStateException("Unexpected pre-material state " + block);
    }
}
