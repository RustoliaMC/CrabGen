// 26.4 magma exclusion and occlusion checks on every stock state.
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import net.minecraft.SharedConstants;
import net.minecraft.core.Direction;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;

class MagmaVectors {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        var order = new Direction[] {Direction.DOWN, Direction.UP, Direction.NORTH, Direction.SOUTH,
                Direction.WEST, Direction.EAST};
        try (var out = new DataOutputStream(new BufferedOutputStream(
                Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW)))) {
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                int bits = state.is(Blocks.WATER) ? 64 : state.isAir() ? 128 : 0;
                for (int i = 0; i < order.length; ++i) {
                    if (Block.isShapeFullBlock(state.getFaceOcclusionShape(order[i]))) bits |= 1 << i;
                }
                out.writeShort(Block.getId(state));
                out.writeByte(bits);
            }
        }
    }
}
