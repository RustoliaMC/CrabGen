// Test-only Java Edition 26.4 material rules. Usage: SurfaceVectors NEW_OUTPUT_FILE
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HexFormat;
import java.util.List;
import java.util.Set;

import net.minecraft.SharedConstants;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.levelgen.Noises;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.material.MaterialRuleContext;
import net.minecraft.world.level.levelgen.material.rule.BandlandsRule;
import net.minecraft.world.level.levelgen.material.rule.RuleEvaluator;

class SurfaceVectors {
    public static void main(String[] args) throws IOException {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = VanillaRegistries.createWorldLookup();
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(ResourceKey.create(Registries.NOISE_SETTINGS, Identifier.parse("overworld"))).value();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (long[] sample : new long[][] {
                    {12345, 1008, 1008}, {12345, 1039, 1039}, {0, 0, 0}, {-1, -1, -1},
                    {1, 37, -89}, {-1605467072, -172, 199},
                    {Long.MIN_VALUE, -1874999, 1874998}, {Long.MAX_VALUE, 1874998, -1874999}
            }) {
                var state = RandomState.createForTesting(noises, sample[0], profile);
                sampleChunk(out, state, sample[0], (int)sample[1] * 16, (int)sample[2] * 16);
            }
        }
    }

    private static void sampleChunk(BufferedWriter out, RandomState state, long seed,
                                    int minX, int minZ) throws IOException {
        var volume = new DensityVolume(16, 384, 16, minX, -64, minZ);
        var context = new MaterialRuleContext(state.materialSystem(), state, volume,
                state.samplersWithContext(SamplerContext.EMPTY_UNCACHED), (x, y, z) -> null, Set.of());
        var bands = BandlandsRule.INSTANCE.compile(context);
        int offset = Math.round(state.getOrCreateNoise(Noises.CLAY_BANDS_OFFSET).get(minX, 0, minZ) * 4);
        out.write("table " + seed + " " + tableHash(bands, minX, minZ, offset));
        out.newLine();
        for (int x = minX; x < minX + 16; x++) {
            for (int z = minZ; z < minZ + 16; z++) {
                context.updateXZ(x, z, 0, 0);
                long bits = Double.doubleToRawLongBits(context.getSurfaceSecondary());
                out.write(x + " " + z + " " + context.surfaceDepth() + " " +
                        HexFormat.of().toHexDigits(bits) + " " + context.getMinSurfaceLevel() + " ");
                for (int y = -64; y < 320; y++) {
                    int id = Block.getId(bands.tryApply(x, y, z));
                    if ((id & 0xffff) != id) throw new IllegalStateException("Invalid state ID");
                    out.write(HexFormat.of().toHexDigits((short)id));
                }
                out.newLine();
            }
        }
    }

    // A version-independent set of symbolic test labels for the unshifted table.
    private static long tableHash(RuleEvaluator rule, int x, int z, int offset) {
        var dyed = Blocks.DYED_TERRACOTTA;
        var labels = List.of(Blocks.TERRACOTTA, dyed.orange(), dyed.yellow(), dyed.brown(),
                dyed.red(), dyed.white(), dyed.lightGray());
        long hash = 0;
        for (int i = 0; i < 192; i++) {
            int label = labels.indexOf(rule.tryApply(x, i - offset, z).getBlock());
            if (label < 0) throw new IllegalStateException("Unknown band color");
            hash = hash * 31 + label;
        }
        return hash;
    }
}
