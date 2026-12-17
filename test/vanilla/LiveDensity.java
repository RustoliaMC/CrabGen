// Capture Java 26.3 scalar and volume rounding independently of block thresholds.
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import net.minecraft.SharedConstants;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;

final class LiveDensity {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected NEW_FILE");
        SharedConstants.tryDetectVersion();
        if (!"26.3".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Version");
        Bootstrap.bootStrap();
        var lookup = VanillaRegistries.createWorldLookup();
        var noises = lookup.lookupOrThrow(Registries.NOISE);
        var settings = lookup.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.OVERWORLD).value();
        try (var output = new DataOutputStream(new BufferedOutputStream(
                Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW)))) {
            for (long[] request : new long[][]{{12345,1024,1024}, {0,-1,-1}, {12345,1018,1011}, {0,-8,7}}) {
                long seed = request[0];
                var state = RandomState.create(noises, seed, settings);
                int cx = (int)request[1], cz = (int)request[2];
                var volume = new DensityVolume(16, 384, 16, cx * 16, -64, cz * 16);
                var buffer = DensityBuffer.createUnpooled(volume.size());
                output.writeLong(seed);
                output.writeInt(cx);
                output.writeInt(cz);
                for (var density : new net.minecraft.world.level.levelgen.densityfunction.DensityFunction[]{
                        settings.noiseRouter().finalDensity(),settings.noiseRouter().chunkSurfaceLevel()}) {
                    var sampler = state.getSampler(density);
                    sampler.sampleVolume(SamplerContext.EMPTY_UNCACHED, buffer, volume);
                    for (int z = 0; z < 16; ++z) {
                        for (int x = 0; x < 16; ++x) {
                            for (int y = 0; y < 384; ++y) {
                                output.writeFloat(buffer.get(volume.indexUnchecked(x, y, z)));
                                if ((y & 31) == (x + z)) {
                                    output.writeFloat(state.sampleBlockValueUncached(
                                            density, volume.blockX(x), volume.blockY(y), volume.blockZ(z)));
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
