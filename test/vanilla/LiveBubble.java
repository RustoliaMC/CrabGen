// Separate mutable Java 26.3 reference. Only confined, downward water columns
// with synchronous, non-mutating neighbor shape callbacks are supported.
import java.io.PrintWriter;
import java.lang.reflect.Method;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BubbleColumnBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.lighting.LightEngine;
import net.minecraft.world.level.redstone.NeighborUpdater;

final class LiveBubble extends LiveActivation {
    private boolean updating;

    private LiveBubble(Input input, PrintWriter out) {
        super(input, out);
    }

    @Override boolean supportsShape(BlockState state) {
        // Later marks can revisit a source already converted by a previous mark.
        return super.supportsShape(state) || state.is(Blocks.PACKED_ICE) || state.is(Blocks.BLUE_ICE)
                || state.is(Blocks.SAND) || state.is(Blocks.BUBBLE_COLUMN);
    }

    @Override void replaceWater(LevelAccessor level, BlockPos pos, BlockState target) {
        var old = state(pos);
        require(!updating && old.is(Blocks.WATER) && old.getFluidState().isSource()
                && target.getValue(BubbleColumnBlock.DRAG_DOWN), "Unsupported write at " + pos);
        require(!LightEngine.hasDifferentLightProperties(old, target), "Lighting work at " + pos);
        for (var kind : Heightmap.Types.values()) {
            var solid = kind.isOpaque();
            require(solid.test(old) == solid.test(target), "Heightmap change " + kind + " at " + pos);
        }

        // Level.setBlock with UPDATE_CLIENTS and the default recursion budget.
        // These states have no block entities or extra removal/placement behavior.
        int flags = Block.UPDATE_CLIENTS;
        cells.put(pos, target);
        event("write", pos, Block.getId(old), Block.getId(target), flags);
        updating = true;
        old.updateIndirectNeighbourShapes(level, pos, flags, 511);
        target.updateNeighbourShapes(level, pos, flags, 511);
        target.updateIndirectNeighbourShapes(level, pos, flags, 511);
        updating = false;
    }

    @Override public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        if (!method.getName().equals("neighborShapeChanged")) {
            return super.invoke(proxy, method, args);
        }
        var direction = (Direction) args[0];
        var pos = ((BlockPos) args[1]).immutable();
        var from = (BlockPos) args[2];
        var bubble = (BlockState) args[3];
        int flags = (int) args[4], limit = (int) args[5];
        require(updating && bubble.is(Blocks.BUBBLE_COLUMN) && state(from) == bubble
                && flags == Block.UPDATE_CLIENTS && limit == 511, "Unexpected callback at " + pos);
        var adjacent = state(pos);
        require(adjacent.is(Blocks.WATER) || adjacent.is(Blocks.BUBBLE_COLUMN)
                || adjacent.is(Blocks.STONE) || adjacent.is(Blocks.GRANITE)
                || adjacent.is(Blocks.MAGMA_BLOCK) || adjacent.is(Blocks.PACKED_ICE)
                || adjacent.is(Blocks.DIORITE) || adjacent.is(Blocks.LAPIS_ORE)
                || adjacent.is(Blocks.COPPER_ORE), "Unsupported neighbor at " + pos);
        event("callback", pos, Block.getId(adjacent), direction, flags, limit);
        // No pending external updates or chained mutations. Each top-level call
        // runs immediately, as in CollectingNeighborUpdater.ShapeUpdate.runNext.
        NeighborUpdater.executeShapeUpdate((LevelAccessor) proxy, direction, pos, from, bubble, flags, limit);
        return null;
    }

    public static void main(String[] args) throws Exception {
        probe(args, LiveBubble::new);
    }
}
