// Test-only calls into the local 26.4 runtime. Run as described in README.md.
import net.minecraft.util.Mth;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;

class RandomVectors {
    public static void main(String[] args) {
        long[] seeds = {0L, 1L, -1L, 12345L, Long.MIN_VALUE, Long.MAX_VALUE, 0x0123456789abcdefL};
        for (long seed : seeds) {
            sample(new LegacyRandomSource(seed), seed);
            sample(new XoroshiroRandomSource(seed), seed);
            sample(new WorldgenRandom(new XoroshiroRandomSource(seed)), seed);
        }
        System.out.println("zero " + new XoroshiroRandomSource(0L, 0L).nextLong());
        System.out.println("hash " + "🦀\0世界".hashCode());
        System.out.println("coord " + Mth.getSeed(-12345678, -64, 29999983) + " "
                + Mth.getSeed(Integer.MIN_VALUE, Integer.MAX_VALUE, -1));
    }

    private static void sample(RandomSource source, long seed) {
        String header = source.getClass().getSimpleName() + " " + seed;
        System.out.print(header + " seq " + source.nextLong() + " " + source.nextInt()
                + " " + source.nextBoolean() + " " + Float.floatToRawIntBits(source.nextFloat())
                + " " + Double.doubleToRawLongBits(source.nextDouble()));
        for (int bound : new int[] {1, 16, 63, 1_073_741_825, 1_431_655_766, Integer.MAX_VALUE}) {
            System.out.print(" " + source.nextInt(bound));
        }
        source.consumeCount(262);
        System.out.println(" " + source.nextLong());

        source.setSeed(seed);
        var factory = source.forkPositional();
        System.out.println(header + " fork " + factory.at(-12345678, -64, 29999983).nextLong()
                + " " + factory.fromHashOf("minecraft:temperature").nextLong()
                + " " + factory.fromHashOf("🦀\0世界").nextLong()
                + " " + factory.fromSeed(-17).nextLong() + " " + source.fork().nextLong()
                + " " + source.nextLong());

        if (!(source instanceof WorldgenRandom)) {
            var counted = new WorldgenRandom(source);
            long decoration = counted.setDecorationSeed(seed, 16128, -16640);
            counted.setFeatureSeed(decoration, 21, 8);
            long feature = counted.nextLong();
            counted.setLargeFeatureSeed(seed, -1008, 1039);
            long largeFeature = counted.nextLong();
            counted.setLargeFeatureWithSalt(seed, Integer.MAX_VALUE, Integer.MIN_VALUE, 10387313);
            System.out.println(header + " worldgen " + decoration + " " + feature + " "
                    + largeFeature + " " + counted.nextLong() + " " + counted.getCount());
        }
    }
}
