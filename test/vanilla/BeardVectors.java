// Synthetic structure-density checks for vanilla Java Edition 26.4.
// Usage: BeardVectors NEW_OUTPUT_FILE
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.TerrainAdjustment;
import net.minecraft.world.level.levelgen.structure.pools.JigsawJunction;
import net.minecraft.world.level.levelgen.structure.pools.StructureTemplatePool;

class BeardVectors {
    public static void main(String[] args) throws IOException {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output file");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            sample(out, "empty", List.of(), List.of(), 0, 0, 0);
            var bounds = new BoundingBox(-3, -4, -5, 4, 6, 5);
            for (var adjustment : TerrainAdjustment.values()) {
                var item = new Beardifier.Rigid(bounds, adjustment, 2);
                sample(out, adjustment.getSerializedName(), List.of(item), List.of(), 0, 0, 0);
            }
            var point = joint(0, 0, 0);
            sample(out, "junction", List.of(), List.of(point), 0, 0, 0);
            var clipped = new Beardifier.Rigid(new BoundingBox(0, 0, 0, 0, 0, 0), TerrainAdjustment.BURY, 26);
            sample(out, "clipped", List.of(clipped), List.of(), 0, 0, 0);
            var pieces = List.of(new Beardifier.Rigid(bounds, TerrainAdjustment.BEARD_THIN, 2),
                    new Beardifier.Rigid(new BoundingBox(1, 2, -6, 4, 9, 5), TerrainAdjustment.BEARD_BOX, -2),
                    new Beardifier.Rigid(new BoundingBox(-6, 1, -4, -3, 8, 2), TerrainAdjustment.ENCAPSULATE, 3),
                    new Beardifier.Rigid(new BoundingBox(-3, -2, -7, 3, 3, 2), TerrainAdjustment.BURY, 1));
            var joints = List.of(point, joint(-1, -2, 4), joint(3, 5, 0));
            sample(out, "mixed", pieces, joints, 0, 0, 0);
            sample(out, "reverse", pieces.reversed(), joints.reversed(), 0, 0, 0);
            int x = 29990000, y = 250, z = -29990000;
            var shifted = new Beardifier.Rigid(bounds.moved(x, y, z), TerrainAdjustment.BEARD_BOX, -1);
            sample(out, "edge", List.of(shifted), List.of(joint(x, y, z)), x, y, z);
        }
    }

    private static JigsawJunction joint(int x, int y, int z) {
        return new JigsawJunction(x, y, z, 7, StructureTemplatePool.Projection.RIGID);
    }

    private static void sample(BufferedWriter out, String name, List<Beardifier.Rigid> pieces,
                               List<JigsawJunction> joints, int ox, int oy, int oz) throws IOException {
        var boxes = new ArrayList<BoundingBox>();
        pieces.forEach(p -> boxes.add(p.box()));
        for (var j : joints) {
            int x = j.getSourceX(), y = j.getSourceGroundY(), z = j.getSourceZ();
            boxes.add(new BoundingBox(x, y, z, x, y, z));
        }
        var area = BoundingBox.encapsulatingBoxes(boxes).map(box -> box.inflatedBy(24)).orElse(null);
        var sampler = new Beardifier(pieces, joints, area);
        var context = SamplerContext.EMPTY_UNCACHED;
        var volume = new DensityVolume(48, 64, 48, ox - 24, oy - 32, oz - 24);
        var buffer = DensityBuffer.createUnpooled(volume.size());
        sampler.sampleVolume(context, buffer, volume);
        long hash = 0;
        out.write(name);
        out.newLine();
        for (int x = ox - 24; x < ox + 24; x++) {
            for (int z = oz - 24; z < oz + 24; z++) {
                for (int y = oy - 32; y < oy + 32; y++) {
                    int bits = Float.floatToRawIntBits(sampler.sampleValue(context, x, y, z));
                    int index = volume.indexOfBlock(x, y, z);
                    if (Float.floatToRawIntBits(buffer.get(index)) != bits) {
                        throw new AssertionError("Volume differs at " + x + " " + y + " " + z);
                    }
                    hash = hash * 31 + bits;
                    out.write(HexFormat.of().toHexDigits(bits));
                }
                out.newLine();
            }
        }
        System.out.println(name + " " + hash);
    }
}
