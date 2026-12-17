// Synthetic Java 26.3 activation controls. Never apply a state change.
import java.io.PrintWriter;
import java.io.Writer;
import java.lang.reflect.Proxy;
import java.util.List;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;

final class LiveWet extends LiveActivation {
    private LiveWet(Input input, PrintWriter out) {
        super(input, out);
    }

    @Override boolean supportsShape(BlockState state) {
        return super.supportsShape(state) || state.is(Blocks.ICE) || state.is(Blocks.SANDSTONE)
                || state.is(Blocks.GRASS_BLOCK) || state.is(Blocks.SNOW);
    }

    // Independently exercise cases which would require a real write. These
    // calls return a replacement state and never enter the accepted fixtures.
    private static void changed(BlockState initial, Direction face, BlockState adjacent, BlockState expected) {
        var input = new Input(-1, -1, 1, List.of(), List.of(), List.of(), List.of());
        var handler = new LiveWet(input, new PrintWriter(Writer.nullWriter()));
        var view = (LevelAccessor) Proxy.newProxyInstance(LiveWet.class.getClassLoader(),
                new Class<?>[]{LevelAccessor.class}, handler);
        var pos = new BlockPos(-8, 70, -8);
        handler.cells.put(pos, initial);
        for (var direction : Direction.values()) {
            handler.cells.put(pos.relative(direction),
                    direction == face ? adjacent : Blocks.STONE.defaultBlockState());
        }
        var result = Block.updateFromNeighbourShapes(initial, view, pos);
        require(result != initial && result == expected && handler.state(pos) == initial,
                "Unexpected unsupported shape outcome at " + pos);
    }

    public static void main(String[] args) throws Exception {
        probe(args, LiveWet::new);
        var grass = Blocks.GRASS_BLOCK.defaultBlockState();
        var snowy = grass.setValue(BlockStateProperties.SNOWY, true);
        var snow = Blocks.SNOW.defaultBlockState();
        var air = Blocks.AIR.defaultBlockState();
        changed(grass, Direction.UP, snow, snowy);
        changed(snowy, Direction.UP, air, grass);
        changed(snow, Direction.DOWN, Blocks.ICE.defaultBlockState(), air);
        changed(Blocks.GLOW_LICHEN.defaultBlockState().setValue(BlockStateProperties.DOWN, true),
                Direction.DOWN, air, air);
    }
}
