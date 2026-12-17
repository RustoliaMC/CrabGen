// Test-only calls into the local vanilla Java Edition 26.4 classes.
// Usage: DensityVectors INPUT OUTPUT [NOISE_SETTINGS [DENSITY_FUNCTION ...]]
// INPUT has one "seed blockX blockY blockZ" per line. Default settings: overworld.
// OUTPUT appends raw f32 bits as hexadecimal, in order:
// temperature vegetation continents erosion depth ridges finalDensity chunkSurfaceLevel
// followed by any requested named density functions. Output must be a new path.
// EMPTY_UNCACHED evaluates with no structure or old-chunk blending context.
import java.io.BufferedWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityFunction;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;

class DensityVectors {
    private record Probe(long seed, RandomState state, Climate.Sampler climate) {}

    public static void main(String[] args) throws Exception {
        if (args.length < 2) {
            throw new IllegalArgumentException("Expected input, output, optional settings and optional density keys");
        }
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registries = VanillaRegistries.createWorldLookup();
        var noises = registries.lookupOrThrow(Registries.NOISE);
        var settings = registries.lookupOrThrow(Registries.NOISE_SETTINGS);
        var name = Identifier.parse(args.length >= 3 ? args[2] : "overworld");
        var profile = settings.getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, name)).value();
        var router = profile.noiseRouter();
        var functions = new ArrayList<>(List.of(
                router.temperature(), router.vegetation(), router.continents(), router.erosion(),
                router.depth(), router.ridges(), router.finalDensity(), router.chunkSurfaceLevel()));
        var densities = registries.lookupOrThrow(Registries.DENSITY_FUNCTION);
        for (int index = 3; index < args.length; ++index) {
            var id = Identifier.parse(args[index]);
            functions.add(densities.getOrThrow(ResourceKey.create(Registries.DENSITY_FUNCTION, id)).value());
        }

        // Keep one world at a time even when the input contains many distinct seeds.
        Probe probe = null;
        try (var input = Files.newBufferedReader(Path.of(args[0]));
             var output = Files.newBufferedWriter(Path.of(args[1]), StandardOpenOption.CREATE_NEW)) {
            String line;
            while ((line = input.readLine()) != null) {
                if (line.isBlank() || line.stripLeading().startsWith("#")) continue;
                var columns = line.strip().split("\\s+");
                if (columns.length != 4) throw new IllegalArgumentException("Invalid sample row " + line);
                long seed = Long.parseLong(columns[0]);
                int x = Integer.parseInt(columns[1]);
                int y = Integer.parseInt(columns[2]);
                int z = Integer.parseInt(columns[3]);
                if (probe == null || probe.seed() != seed) {
                    var state = RandomState.createForTesting(noises, seed, profile);
                    probe = new Probe(seed, state, state.createClimateSampler(SamplerContext.EMPTY_UNCACHED));
                }
                sample(probe, functions, x, y, z, output);
            }
        }
    }

    private static void sample(Probe probe, List<DensityFunction> functions, int x, int y, int z,
                               BufferedWriter out) throws java.io.IOException {
        var values = new float[functions.size()];
        for (int i = 0; i < values.length; ++i) {
            values[i] = probe.state().sampleBlockValueUncached(functions.get(i), x, y, z);
            if (!Float.isFinite(values[i])) {
                throw new IllegalStateException("Non-finite density at " + x + " " + y + " " + z);
            }
        }
        // The biome sampler takes quart coordinates. Check its quantized result
        // only at points lying exactly on that grid.
        if (((x | y | z) & 3) == 0) {
            var point = Climate.target(values[0], values[1], values[2], values[3], values[4], values[5]);
            if (!point.equals(probe.climate().sample(x >> 2, y >> 2, z >> 2))) {
                throw new IllegalStateException("Unexpected climate sample at " + x + " " + y + " " + z);
            }
        }
        var row = new StringBuilder().append(probe.seed()).append(' ').append(x)
                .append(' ').append(y).append(' ').append(z);
        for (float value : values) {
            row.append(' ').append(HexFormat.of().toHexDigits(Float.floatToRawIntBits(value)));
        }
        out.write(row.toString());
        out.newLine();
    }
}
