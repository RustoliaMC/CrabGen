// Test-only 26.4 column and temperature oracle. Supply one new output filename.
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.Arrays;
import java.util.Random;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.BlockColumn;
import net.minecraft.world.level.levelgen.NoiseColumn;
import net.minecraft.world.level.levelgen.RandomState;

class ExtensionVectors {
    public static void main(String[] args) throws IOException {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = VanillaRegistries.createWorldLookup();
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.parse("overworld"))).value();
        var biomes = registry.lookupOrThrow(Registries.BIOME);
        var frozen = biomes.getOrThrow(Biomes.FROZEN_OCEAN).value();
        var deep = biomes.getOrThrow(Biomes.DEEP_FROZEN_OCEAN).value();
        var positions = new Random(264);
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (long seed : new long[] {0, 12345, -1, Long.MIN_VALUE, Long.MAX_VALUE}) {
                var state = RandomState.createForTesting(noises, seed, settings);
                out.write("seed " + seed + "\n");
                for (int i = 0; i < 2048; i++) {
                    int x = positions.nextInt(59_999_968) - 29_999_984;
                    int z = positions.nextInt(59_999_968) - 29_999_984;
                    int y = positions.nextInt(384) - 64;
                    int min = positions.nextInt(120) - 32;
                    boolean isDeep = (i & 8) != 0;
                    sample(out, state, x, y, z, min, i % 8,
                            isDeep ? deep : frozen, isDeep);
                }
            }
        }
    }

    private static void sample(BufferedWriter out, RandomState state,
                               int x, int y, int z, int min, int mode,
                               Biome biome, boolean deep) throws IOException {
        var extensions = state.materialSystem().surfaceExtensions();
        var badlands = badlands(mode);
        var ocean = new Ocean(mode);
        extensions.extendErodedBadlands(badlands, x, z);
        extensions.extendFrozenOcean(min, biome, ocean, x, z, ocean.top());
        var pos = new BlockPos(x, 63, z);
        boolean melt = biome.shouldMeltFrozenOceanIcebergSlightly(pos, 63);
        boolean cold = biome.coldEnoughToSnow(new BlockPos(x, y, z), 63);
        int noise = Float.floatToRawIntBits(Biome.FROZEN_TEMPERATURE_NOISE.get(x * 0.05, z * 0.05));
        var row = new StringBuilder().append(x).append(' ').append(y).append(' ').append(z)
                .append(' ').append(min).append(' ').append(mode).append(' ').append(deep)
                .append(' ').append(melt).append(' ').append(cold).append(' ').append(noise).append(' ');
        for (int h = -64; h <= 319; h++) {
            if (badlands.isSolid(h)) row.append('S');
            else if (badlands.isEmpty(h)) row.append('A');
            else if (badlands.getBlock(h).is(Blocks.WATER)) row.append('W');
            else if (badlands.getBlock(h).is(Blocks.LAVA)) row.append('L');
            else throw new IllegalStateException("Unexpected noise column state");
        }
        row.append(' ');
        for (int h = -64; h <= 319; h++) {
            var block = ocean.getBlock(h);
            if (block.is(Blocks.PACKED_ICE)) row.append('P');
            else if (block.is(Blocks.SNOW_BLOCK)) row.append('N');
            else if (block.is(Blocks.WATER)) row.append('W');
            else if (block.is(Blocks.STONE)) row.append('S');
            else if (block.is(Blocks.CAVE_AIR)) row.append('C');
            else if (block.isAir()) row.append('A');
            else throw new IllegalStateException("Unexpected ocean state");
        }
        out.write(row.append('\n').toString());
    }

    private static NoiseColumn badlands(int mode) {
        var column = new NoiseColumn(-64, 384);
        int floor = switch (mode) {
            case 1 -> 78;
            case 2 -> 120;
            case 3 -> -65;
            default -> 48;
        };
        for (int h = -64; h <= floor; h++) column.setSolid(h);
        if (mode == 4 || mode == 5 || mode == 6) column.setFluid(56, Blocks.WATER.defaultBlockState());
        if (mode == 5) column.setSolid(59);
        if (mode == 6 || mode == 7) column.setFluid(61, Blocks.LAVA.defaultBlockState());
        return column;
    }

    private static final class Ocean implements BlockColumn {
        private final BlockState[] blocks = new BlockState[384];

        Ocean(int mode) {
            Arrays.fill(blocks, Blocks.AIR.defaultBlockState());
            for (int h = -64; h <= 62; h++) {
                setBlock(h, (h <= 20 ? Blocks.STONE : Blocks.WATER).defaultBlockState());
            }
            if (mode == 1) setBlock(77, Blocks.STONE.defaultBlockState());
            if (mode == 2) setBlock(54, Blocks.AIR.defaultBlockState());
            if (mode == 3) setBlock(68, Blocks.CAVE_AIR.defaultBlockState());
            if (mode == 4) setBlock(63, Blocks.WATER.defaultBlockState());
            if (mode == 5) setBlock(60, Blocks.STONE.defaultBlockState());
            if (mode == 6) setBlock(61, Blocks.CAVE_AIR.defaultBlockState());
            if (mode == 7) setBlock(319, Blocks.STONE.defaultBlockState());
        }

        int top() {
            for (int h = 319; h >= -64; --h) if (!getBlock(h).isAir()) return h + 1;
            return -64;
        }

        public BlockState getBlock(int y) {
            return y < -64 || y > 319 ? Blocks.AIR.defaultBlockState() : blocks[y + 64];
        }
        public void setBlock(int y, BlockState block) { blocks[y + 64] = block; }
    }
}
