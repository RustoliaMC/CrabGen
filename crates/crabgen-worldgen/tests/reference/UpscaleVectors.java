// Apply the stock Java Edition 26.4 linear upscaler to its own seeded terrain.
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HexFormat;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityFunction;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.densityfunction.op.upscale.UpscaleFunction;

class UpscaleVectors {
    private static UpscaleFunction.Axis axis(int size) {
        return new UpscaleFunction.Axis(UpscaleFunction.Mode.INTERPOLATE_LINEAR, size);
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var lookup = VanillaRegistries.createWorldLookup();
        var settings = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(
                ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.parse("overworld"))).value();
        var state = RandomState.createForTesting(lookup.lookupOrThrow(Registries.NOISE), 12345L, settings);
        var samplers = state.samplersWithContext(SamplerContext.EMPTY_UNCACHED);
        var source = lookup.lookupOrThrow(Registries.DENSITY_FUNCTION).getOrThrow(
                ResourceKey.create(Registries.DENSITY_FUNCTION, Identifier.parse("overworld/base_3d_noise"))).value();
        var grids = List.of(
                new UpscaleFunction(source, axis(4), axis(8), axis(4)),
                new UpscaleFunction(source, axis(16), axis(1), axis(16)),
                new UpscaleFunction(source, axis(3), axis(7), axis(11)));
        int[][] points = {
                {0, 0, 0}, {-1, -1, -1}, {-4, -8, -4}, {6, 39, -9}, {16, 47, -32},
                {-16, 0, 17}, {-13, -62, 0}, {7, 8, 13}, {23, 201, -47}, {105, 5, -64},
                {16128, -64, 16128}, {16130, -45, 16137}, {16639, 319, 16639},
                {-29999983, 299, 29999983}, {29999983, 1, -29999983}
        };
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (int[] p : points) {
                out.write(p[0] + " " + p[1] + " " + p[2]);
                for (DensityFunction grid : grids) {
                    float value = state.sampleBlockValueUncached(grid, p[0], p[1], p[2]);
                    out.write(" " + HexFormat.of().toHexDigits(Float.floatToRawIntBits(value)));
                }
                var volume = new DensityVolume(16, 384, 16, p[0] & ~15, -64, p[2] & ~15);
                int index = volume.indexUnchecked(p[0] & 15, p[1] + 64, p[2] & 15);
                for (DensityFunction grid : grids) {
                    try (var data = samplers.get(grid).sampleVolume(volume)) {
                        out.write(" " + HexFormat.of().toHexDigits(Float.floatToRawIntBits(data.get(index))));
                    }
                }
                out.newLine();
            }
        }
    }
}
