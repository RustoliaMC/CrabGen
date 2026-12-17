// Test-only climate probes for the local stock Java Edition 26.4 server.
import java.io.PrintWriter;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Random;

import com.mojang.datafixers.util.Pair;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.biome.Climate;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterList;

class ClimateVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 0) {
            calibrate(Path.of(args[0]));
            return;
        }
        for (int count : new int[]{1, 2, 5, 19, 20, 37, 361, 362, 6859, 6860}) {
            var rows = new ArrayList<Pair<Climate.ParameterPoint, Integer>>();
            for (int index = 0; index < count; index++) {
                rows.add(Pair.of(row(index), index));
            }
            var table = new Climate.ParameterList<>(rows);
            System.out.print(count);
            for (int i = 0; i < 128; i++) {
                float[] target = new float[6];
                for (int axis = 0; axis < 6; axis++) {
                    target[axis] = ((i * (11 + 5 * axis) + i / 9) % 21 - 10) / 8.0F;
                }
                System.out.print(" " + table.findValue(point(target)));
            }
            System.out.println();
        }
        // All rows are equally far from zero. Vary their centers and extent
        // to exercise stable sort order and the choice of bucket axis.
        System.out.print("order");
        for (int count : new int[]{19, 20, 360, 361, 362, 6859, 6860}) {
            var rows = new ArrayList<Pair<Climate.ParameterPoint, Integer>>();
            for (int i = 0; i < count; i++) {
                Climate.Parameter[] axes = new Climate.Parameter[6];
                for (int j = 0; j < 6; j++) {
                    float extent = 0.5F + ((i * (j + 4) + i / (j + 2) + 17) % 31) / 32.0F;
                    axes[j] = (i & (1 << j)) == 0 ? Climate.Parameter.span(-extent, -0.25F)
                            : Climate.Parameter.span(0.25015F, extent);
                }
                rows.add(Pair.of(Climate.parameters(axes[0], axes[1], axes[2], axes[3],
                        axes[4], axes[5], 0), i));
            }
            var table = new Climate.ParameterList<>(rows);
            System.out.print(" " + table.findValue(Climate.target(0, 0, 0, 0, 0, 0)));
        }
        System.out.println();
        var left = Climate.Parameter.span(-0.5F, -0.25F);
        var right = Climate.Parameter.span(0.25015F, 0.5F);
        var zero = Climate.Parameter.point(0);
        var ties = new Climate.ParameterList<>(List.of(
            Pair.of(Climate.parameters(left, zero, zero, zero, zero, zero, 0), 0),
            Pair.of(Climate.parameters(right, zero, zero, zero, zero, zero, 0), 1)));
        System.out.print("ties");
        for (float t : new float[]{0, 0.4F, 0, -0.4F, 0}) {
            System.out.print(" " + ties.findValue(Climate.target(t, 0, 0, 0, 0, 0)));
        }
        System.out.println();
    }

    private static Climate.ParameterPoint row(int i) {
        Climate.Parameter[] axes = new Climate.Parameter[6];
        for (int j = 0; j < 6; j++) {
            float low = ((i * (j + 4) + i / (j + 2)) % 17 - 8) / 8.0F;
            float width = ((i + j) % 4) / 7.0F;
            axes[j] = Climate.Parameter.span(low, low + width);
        }
        return Climate.parameters(axes[0], axes[1], axes[2], axes[3], axes[4], axes[5], i % 5 / 16.0F);
    }

    private static Climate.TargetPoint point(float[] values) {
        return Climate.target(values[0], values[1], values[2], values[3], values[4], values[5]);
    }

    // Optional local comparison. Emit only input coordinates and row indices into
    // a private directory. No biome names, reports or parameter tables are copied.
    private static void calibrate(Path output) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        var tables = MultiNoiseBiomeSourceParameterList.knownPresets();
        for (var preset : List.of(MultiNoiseBiomeSourceParameterList.Preset.OVERWORLD,
                MultiNoiseBiomeSourceParameterList.Preset.NETHER)) {
            var source = tables.get(preset).values();
            var rows = new ArrayList<Pair<Climate.ParameterPoint, Integer>>();
            for (int i = 0; i < source.size(); i++) rows.add(Pair.of(source.get(i).getFirst(), i));
            var table = new Climate.ParameterList<>(rows);
            var random = new Random(12345);
            var file = output.resolve(preset.id().getPath() + ".txt");
            try (var out = new PrintWriter(file.toFile())) {
                for (int i = 0; i < 32768; i++) {
                    float[] target = new float[6];
                    for (int j = 0; j < target.length; j++) {
                        target[j] = i % 2 == 0 ? random.nextFloat() * 3.0F - 1.5F :
                                (random.nextInt(41) - 20) / 20.0F;
                        out.print(Float.floatToIntBits(target[j]) + " ");
                    }
                    out.println(table.findValue(point(target)));
                }
                if (out.checkError()) throw new java.io.IOException("Cannot write " + file);
            }
        }
    }
}
