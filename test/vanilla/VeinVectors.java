// Local verification against the stock 26.4 material rules. Usage: VeinVectors OUTPUT
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HexFormat;
import java.util.Set;

import net.minecraft.SharedConstants;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityFunctions;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.material.MaterialRuleContext;
import net.minecraft.world.level.levelgen.material.rule.OreVeinRule;

class VeinVectors {
    public static void main(String[] args) throws IOException {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output file");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = VanillaRegistries.createWorldLookup();
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.parse("overworld"))).value();
        var copper = rule(registry, "overworld/copper_ore_vein");
        var iron = rule(registry, "overworld/iron_ore_vein");
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (long[] sample : new long[][] {
                    {12345, 1017, 1031}, {12345, 1039, 1013},
                    {0, 0, 0}, {-1, -1, -1},
                    {Long.MIN_VALUE, -1874999, 1874998}, {Long.MAX_VALUE, 1874998, -1874999}
            }) {
                var state = RandomState.createForTesting(noises, sample[0], profile);
                int x = (int)sample[1] * 16, z = (int)sample[2] * 16;
                boundaries(out, sample[0], state, x, z);
                volume(out, sample[0], state, x, z, copper, iron);
            }
        }
    }

    private static OreVeinRule rule(HolderLookup.Provider registry, String name) {
        return (OreVeinRule)registry.lookupOrThrow(Registries.MATERIAL_RULE)
                .getOrThrow(ResourceKey.create(Registries.MATERIAL_RULE, Identifier.parse(name))).value();
    }

    private static MaterialRuleContext context(RandomState state, DensityVolume volume) {
        return new MaterialRuleContext(state.materialSystem(), state, volume,
                state.samplersWithContext(SamplerContext.EMPTY_UNCACHED), (x, y, z) -> null, Set.of());
    }

    // Force exact draw equality and the immediately adjacent binary32 values.
    private static void boundaries(BufferedWriter out, long seed, RandomState state, int x, int z) throws IOException {
        var factory = state.getOrCreateRandomFactory(Identifier.parse("ore"));
        for (int y : new int[]{-60, -9, 0, 49}) {
            var random = factory.at(x, y, z);
            float density = random.nextFloat(), richness = random.nextFloat();
            var type = y < 0 ? OreVeinRule.VeinType.IRON : OreVeinRule.VeinType.COPPER;
            for (float[] sample : new float[][] {
                    {0, 1, -1}, {Math.nextDown(density), 1, -1}, {density, 1, -1},
                    {1, richness, -1}, {1, Math.nextUp(richness), -1},
                    {1, 1, -0.0f}, {1, 1, Float.MIN_VALUE}, {1, 1, -Float.MIN_VALUE}
            }) {
                var ctx = context(state, new DensityVolume(1, 1, 1, x, y, z));
                var synthetic = type.create(DensityFunctions.constant(sample[0]),
                        DensityFunctions.constant(sample[1]), DensityFunctions.constant(sample[2]));
                var evaluator = synthetic.compile(ctx);
                ctx.updateXZ(x, z, 0, 0);
                ctx.updateY(0, 0, 0, y);
                row(out, "test", seed, x, y, z, sample[0], sample[1], sample[2], evaluator.tryApply(x, y, z));
            }
        }
    }

    // Use the registered rules' own density getters and the full chunk volume.
    private static void volume(BufferedWriter out, long seed, RandomState state, int minX, int minZ,
                               OreVeinRule copper, OreVeinRule iron) throws IOException {
        var ctx = context(state, new DensityVolume(16, 384, 16, minX, -64, minZ));
        var copperRule = copper.compile(ctx);
        var ironRule = iron.compile(ctx);
        var copperDensity = ctx.getDensitiesInChunk(copper.density(), true);
        var ironDensity = ctx.getDensitiesInChunk(iron.density(), true);
        var richness = ctx.getDensitiesInChunk(copper.richness(), true);
        var gap = ctx.getDensitiesInChunk(copper.fillerGap(), false);
        for (int x = minX; x < minX + 16; x++) {
            for (int z = minZ; z < minZ + 16; z++) {
                ctx.updateXZ(x, z, 0, 0);
                for (int y = 50; y >= -61; y--) {
                    ctx.updateY(0, 0, 0, y);
                    var result = copperRule.tryApply(x, y, z);
                    if (result == null) result = ironRule.tryApply(x, y, z);
                    float density = (y < 0 ? ironDensity : copperDensity).get();
                    row(out, "grid", seed, x, y, z, density, richness.get(), gap.get(), result);
                }
            }
        }
    }

    private static String bits(float value) {
        return HexFormat.of().toHexDigits(Float.floatToRawIntBits(value));
    }

    private static void row(BufferedWriter out, String kind, long seed, int x, int y, int z,
                            float density, float richness, float gap, BlockState result) throws IOException {
        String id = result == null ? "-" : BuiltInRegistries.BLOCK.getKey(result.getBlock()).toString();
        out.write(kind + " " + seed + " " + x + " " + y + " " + z + " " +
                bits(density) + " " + bits(richness) + " " + bits(gap) + " " + id);
        out.newLine();
    }
}
