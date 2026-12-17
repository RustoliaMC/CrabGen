// Test-only calls into the supplied Java Edition 26.4 runtime.
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.synth.Noise;
import net.minecraft.world.level.levelgen.synth.NormalNoise;
import net.minecraft.world.level.levelgen.synth.PerlinNoise;
import net.minecraft.world.level.levelgen.synth.SmearedPerlinNoise;

class NoiseVectors {
    private static final double[][] SAMPLES = {
        {0, 0, 0}, {-0.5, 0.0625, 0.75}, {-1.25, -0.8, 3.1},
        {16128, -64, 16128}, {16639, 319, 16639}, {16384, 0, 16384},
        {16777216, 19, -16777216}, {Math.nextDown(16777216.0), 0.15, 1.875},
        {-29999983, -37, 29999983}, {67108864.125, -174.15, -67108864.875}
    };

    public static void main(String[] args) {
        for (long seed : new long[] {0L, -1L, 12345L, Long.MIN_VALUE, Long.MAX_VALUE}) {
            var source = new XoroshiroRandomSource(seed);
            var legacy = new LegacyRandomSource(seed);
            record(seed, "perlin", source, new PerlinNoise(source));
            record(seed, "perlin_legacy", legacy, new PerlinNoise(legacy));
            record(seed, "smeared", source, new SmearedPerlinNoise(source, 0.125));
            record(seed, "smeared_small", source, new SmearedPerlinNoise(source, 0.000034));
            record(seed, "default", source, NormalNoise.builder().build().create(source));
            record(seed, "pair", source, NormalNoise.builder().setBaseOctave(-7)
                    .setOctaveCount(2).setBaseAmplitude(0.875).build().create(source));
            record(seed, "sparse", source, sparse().build().create(source));
            record(seed, "disabled", source, sparse().setNormalize(false).build().create(source));
            record(seed, "legacy", source, sparse().setLegacyNormalization().build().create(source));
            record(seed, "nether", legacy, sparse().build().createForLegacyNetherBiome(legacy));
            record(seed, "parity", source, NormalNoise.createParity(-4, 0, 2, 1, 0, 0.25).create(source));
            record(seed, "muted", source, NormalNoise.createParity(-2, 0, 0).create(source));
        }
    }

    private static NormalNoise.Builder sparse() {
        return NormalNoise.builder().setBaseOctave(-8).setOctaveCount(6)
                .setBaseAmplitude(0.9375).setAmplitudeModifier(0, 2)
                .setAmplitudeModifier(1, 0).setAmplitudeModifier(4, 0.125);
    }

    private static void record(long seed, String label, RandomSource source, Noise sampler) {
        System.out.print(seed + " " + label + " " + source.nextLong());
        for (double[] point : SAMPLES) {
            float value = sampler.get(point[0], point[1], point[2]);
            System.out.printf(" %08x", Float.floatToRawIntBits(value));
        }
        System.out.println();
    }
}
