// Stock Java Edition 26.4 wrapper cache and polar Gaussian draws.
// Usage: GaussianVectors NEW_OUTPUT_PATH
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;

class GaussianVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        var random = new WorldgenRandom(new XoroshiroRandomSource(12345L));
        try (var out = new DataOutputStream(new BufferedOutputStream(
                Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW)))) {
            for (int i = 0; i < 100000; i++) {
                if (i == 1) random.setFeatureSeed(-37L, 6, 3);
                double value = random.nextGaussian();
                out.writeDouble(value);
                out.writeInt(random.getCount());
                if (i < 8) System.out.printf("%016x %d%n",
                        Double.doubleToRawLongBits(value), random.getCount());
            }
        }
    }
}
