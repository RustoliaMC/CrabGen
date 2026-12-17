// Vanilla 26.4 post-process targets for generic region writes.
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.Objects;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.block.Block;

class PostProcessVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output file");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var world = (BlockGetter) Proxy.newProxyInstance(
                BlockGetter.class.getClassLoader(), new Class<?>[] {BlockGetter.class},
                (proxy, method, params) -> {
                    throw new AssertionError("Unexpected world read " + method);
                });
        var positions = new BlockPos[] {
                new BlockPos(0, -64, 0), new BlockPos(-31, 15, 16), new BlockPos(512, 319, -33)
        };
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            out.write(Block.UPDATE_KNOWN_SHAPE + " " + Block.BLOCK_STATE_REGISTRY.size() + "\n");
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                String expected = null;
                for (var pos : positions) {
                    var target = state.getPostProcessPos(world, pos);
                    String result;
                    if (target == null) result = "none";
                    else if (target.equals(pos)) result = "self";
                    else if (target.equals(pos.above())) result = "above";
                    else throw new AssertionError("Unexpected target for " + state);
                    if (expected != null && !Objects.equals(expected, result)) {
                        throw new AssertionError("Position-dependent rule for " + state);
                    }
                    expected = result;
                }
                out.write(Block.getId(state) + " " + expected + "\n");
            }
        }
    }
}
