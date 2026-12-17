// Test-only calls into Java Edition 26.4, with explicit output to isolate server logs.
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensitySampler;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.synth.BlendedNoise;

class BlendedVectors {
    private static final int[][] POINTS = {
        {0, 0, 0}, {0, -64, 0}, {0, 319, 0}, {-1, -1, 1}, {13, 88, -36},
        {16128, -64, 16128}, {16639, 319, 16639}, {16384, 0, 16384},
        {-29999983, -37, 29999983}, {29999983, 240, -29999983}
    };

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        try (var out = new PrintWriter(args[0], StandardCharsets.UTF_8)) {
            for (long seed : new long[] {0L, -1L, 12345L, Long.MIN_VALUE, Long.MAX_VALUE}) {
                var key = new XoroshiroRandomSource(seed).forkPositional();
                sample(out, seed, "surface", key.fromHashOf(BlendedNoise.NOISE_SEED),
                        new BlendedNoise(0.25, 0.125, 80, 160, 8));
                sample(out, seed, "legacy", new LegacyRandomSource(seed),
                        new BlendedNoise(0.25, 0.375, 80, 60, 8));
                sample(out, seed, "custom", new XoroshiroRandomSource(seed),
                        new BlendedNoise(0.555, 0.019, 7.031, 43.25, 1.75));
            }
            if (out.checkError()) throw new IllegalStateException("Cannot write transcript");
        }
    }

    private static void sample(PrintWriter out, long seed, String kind, RandomSource random, BlendedNoise settings) {
        var sampler = settings.compileSampler(random);
        out.print(seed + " " + kind + " " + random.nextLong());
        for (var point : POINTS) {
            float value = sampler.sampleValue(SamplerContext.EMPTY_UNCACHED, point[0], point[1], point[2]);
            out.printf(" %08x", Float.floatToRawIntBits(value));
        }
        out.println(" " + checkGrid(sampler));
    }

    private static int checkGrid(DensitySampler sampler) {
        var grid = new DensityVolume(5, 49, 5, 16128, -64, 16128, 4, 8, 4);
        var result = DensityBuffer.createUnpooled(grid.size());
        var context = SamplerContext.EMPTY_UNCACHED;
        sampler.sampleVolume(context, result, grid);
        int hash = 1;
        for (int x = 0; x < grid.sizeX(); x++) {
            for (int z = 0; z < grid.sizeZ(); z++) {
                for (int y = 0; y < grid.sizeY(); y++) {
                    float value = sampler.sampleValue(context, grid.blockX(x), grid.blockY(y), grid.blockZ(z));
                    int bits = Float.floatToRawIntBits(value);
                    int actual = Float.floatToRawIntBits(result.get(grid.indexUnchecked(x, y, z)));
                    if (bits != actual) throw new IllegalStateException("Unexpected scalar and volume difference");
                    hash = 31 * hash + bits;
                }
            }
        }
        return hash;
    }
}
