// Capture ordered inputs from the stock 26.3 Beardifier, then sample it directly.
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.List;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.densityfunction.DensityBuffer;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.pools.JigsawJunction;

final class LiveStructureDensity {
    private static List<?> ordered(Beardifier source, String name) throws ReflectiveOperationException {
        var field = Beardifier.class.getDeclaredField(name);
        field.setAccessible(true);
        return (List<?>) field.get(source);
    }

    static CompoundTag sample(StructureManager manager, LiveTerrain.Request request,
                              DataOutputStream raw) throws ReflectiveOperationException, IOException {
        var pos = request.pos();
        var result = LiveStructures.position(pos);
        var source = Beardifier.forStructuresInChunk(manager, pos);
        var pieces = new ListTag();
        for (var entry : ordered(source, "pieces")) {
            var piece = (Beardifier.Rigid) entry;
            var record = new CompoundTag();
            record.putIntArray("box", LiveStructures.bounds(piece.box()));
            record.putString("adjustment", piece.terrainAdjustment().getSerializedName());
            record.putInt("delta", piece.groundLevelDelta());
            pieces.add(record);
        }
        var junctions = new ListTag();
        for (var entry : ordered(source, "junctions")) {
            var joint = (JigsawJunction) entry;
            var record = new CompoundTag();
            record.putIntArray("source", new int[]{
                    joint.getSourceX(), joint.getSourceGroundY(), joint.getSourceZ()});
            junctions.add(record);
        }
        result.put("rigid", pieces);
        result.put("junctions", junctions);
        int nonzero = 0;
        if (!pieces.isEmpty() || !junctions.isEmpty()) nonzero = volume(source, request, raw);
        result.putInt("nonzero", nonzero);
        return result;
    }

    private static int volume(Beardifier source, LiveTerrain.Request request,
                              DataOutputStream raw) throws IOException {
        var pos = request.pos();
        raw.writeLong(request.seed());
        raw.writeInt(pos.x());
        raw.writeInt(pos.z());
        var grid = new DensityVolume(16, 384, 16, pos.getMinBlockX(), -64, pos.getMinBlockZ());
        var values = DensityBuffer.createUnpooled(grid.size());
        var context = SamplerContext.EMPTY_UNCACHED;
        source.sampleVolume(context, values, grid);
        int nonzero = 0;
        for (int y = 0; y < 384; ++y) {
            for (int z = 0; z < 16; ++z) {
                for (int x = 0; x < 16; ++x) {
                    float cell = values.get(grid.indexUnchecked(x, y, z));
                    float scalar = source.sampleValue(context, grid.blockX(x), grid.blockY(y), grid.blockZ(z));
                    int bits = Float.floatToRawIntBits(cell);
                    if (!Float.isFinite(cell) || bits != Float.floatToRawIntBits(scalar)) {
                        throw new AssertionError("Density mismatch at " + pos + " local " + x + "," + y + "," + z);
                    }
                    if (cell != 0.0f) ++nonzero;
                    raw.writeInt(bits);
                }
            }
        }
        return nonzero;
    }
}
