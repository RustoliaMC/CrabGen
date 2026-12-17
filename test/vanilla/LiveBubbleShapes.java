// Serverless 26.3 reference for one enclosed downward bubble column.
// Preserve immediate shape callbacks and reject any cascading block change.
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

final class LiveBubbleShapes extends LiveActivation {
    private static final class Cascade extends RuntimeException {}
    private static final BlockPos SNOW = new BlockPos(-8, -5, -8);
    private boolean notifying;
    private boolean cascade;

    private LiveBubbleShapes(Input input, PrintWriter out) {
        super(input, out);
    }

    @Override boolean supportsShape(BlockState state) {
        return super.supportsShape(state) || state.is(Blocks.SAND)
                || state.is(Blocks.DEEPSLATE) || state.is(Blocks.BUBBLE_COLUMN);
    }

    @Override void replaceWater(LevelAccessor level, BlockPos pos, BlockState target) {
        var old = state(pos);
        require(!notifying && old.is(Blocks.WATER) && old.getFluidState().isSource()
                && target.getValue(BubbleColumnBlock.DRAG_DOWN), "Unsupported write at " + pos);
        require(!LightEngine.hasDifferentLightProperties(old, target), "Lighting work at " + pos);
        for (var type : Heightmap.Types.values()) {
            require(type.isOpaque().test(old) == type.isOpaque().test(target), type);
        }
        int flags = Block.UPDATE_CLIENTS;
        cells.put(pos, target);
        event("write", pos, Block.getId(old), Block.getId(target), flags);
        notifying = true;
        old.updateIndirectNeighbourShapes(level, pos, flags, 511);
        target.updateNeighbourShapes(level, pos, flags, 511);
        target.updateIndirectNeighbourShapes(level, pos, flags, 511);
        notifying = false;
    }

    @Override public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        if (notifying && method.getName().equals("isClientSide")) return false;
        if (notifying && method.getName().equals("destroyBlock")) {
            // Only the synthetic unsupported snow cap may reach this point.
            require(SNOW.equals(args[0]) && state(SNOW).is(Blocks.SNOW), "Unexpected destruction");
            event("destroy", SNOW, args[1]);
            cascade = true;
            return false;
        }
        if (!method.getName().equals("neighborShapeChanged")) return super.invoke(proxy, method, args);
        var face = (Direction) args[0];
        var pos = ((BlockPos) args[1]).immutable();
        var from = (BlockPos) args[2];
        var bubble = (BlockState) args[3];
        int flags = (int) args[4], limit = (int) args[5];
        require(notifying && bubble.is(Blocks.BUBBLE_COLUMN) && state(from) == bubble
                && flags == Block.UPDATE_CLIENTS && limit == 511, "Unexpected callback at " + pos);
        var adjacent = state(pos);
        require(adjacent.is(Blocks.WATER) || adjacent.is(Blocks.BUBBLE_COLUMN)
                || adjacent.is(Blocks.MAGMA_BLOCK) || adjacent.is(Blocks.STONE)
                || adjacent.is(Blocks.AIR) || adjacent.is(Blocks.ICE) || adjacent.is(Blocks.PACKED_ICE)
                || adjacent.is(Blocks.GRAVEL) || adjacent.is(Blocks.SAND)
                || (pos.equals(SNOW) && adjacent.is(Blocks.SNOW)), "Unsupported neighbor at " + pos);
        event("callback", pos, Block.getId(adjacent), face, flags, limit);
        NeighborUpdater.executeShapeUpdate((LevelAccessor) proxy, face, pos, from, bubble, flags, limit);
        if (cascade) throw new Cascade();
        return null;
    }

    public static void main(String[] args) throws Exception {
        // The caller places the negative control last. Abandon its temporary
        // states and queues immediately, before the probe can pack them.
        require(args.length > 0 && args[args.length - 1].equals("snow"), "Missing snow control");
        try {
            probe(args, LiveBubbleShapes::new);
        } catch (Cascade expected) {
            return;
        }
        throw new IllegalStateException("Expected a destruction request for unsupported snow");
    }
}
