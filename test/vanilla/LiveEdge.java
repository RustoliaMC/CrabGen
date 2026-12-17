// Stock Java 26.3 activation across an east chunk boundary. The second
// owner's initial cells and queue see every completed source effect.
import java.io.PrintWriter;
import java.lang.reflect.Method;
import java.util.function.BiFunction;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BubbleColumnBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.lighting.LightEngine;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.redstone.NeighborUpdater;
import net.minecraft.world.ticks.LevelChunkTicks;
import net.minecraft.world.ticks.LevelTicks;

final class LiveEdge extends LiveActivation {
    private final Input input;
    private final ChunkPos receiver;
    private final LevelChunkTicks<Fluid> crossing = new LevelChunkTicks<>();
    private boolean registered;
    private boolean updating;

    private LiveEdge(Input input, PrintWriter out, boolean source) {
        super(input, out);
        this.input = input;
        receiver = source ? new ChunkPos(input.x() + 1, input.z()) : null;
        require(input.blocks().isEmpty() && input.fluids().isEmpty(), "Expected empty initial queues");
    }

    private static boolean owns(ChunkPos chunk, BlockPos pos) {
        return (pos.getX() >> 4) == chunk.x() && (pos.getZ() >> 4) == chunk.z();
    }

    @Override boolean supportsShape(BlockState state) {
        return super.supportsShape(state) || state.is(Blocks.DEEPSLATE) || state.is(Blocks.BUBBLE_COLUMN);
    }

    @Override void replaceWater(LevelAccessor level, BlockPos pos, BlockState target) {
        var old = state(pos);
        require(receiver != null && !updating && owns(new ChunkPos(input.x(), input.z()), pos)
                && old.is(Blocks.WATER) && old.getFluidState().isSource()
                && target.getValue(BubbleColumnBlock.DRAG_DOWN), "Unexpected write at " + pos);
        require(!LightEngine.hasDifferentLightProperties(old, target), "Lighting work at " + pos);
        for (var kind : Heightmap.Types.values()) {
            var solid = kind.isOpaque();
            require(solid.test(old) == solid.test(target), "Heightmap change " + kind);
        }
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
            var result = super.invoke(proxy, method, args);
            if (receiver != null && !registered && method.getName().equals("getFluidTicks")) {
                // Registration precedes the first call to schedule on this interface.
                @SuppressWarnings("unchecked")
                var ticks = (LevelTicks<Fluid>) result;
                ticks.addContainer(receiver, crossing);
                registered = true;
            }
            return result;
        }
        var face = (Direction) args[0];
        var pos = ((BlockPos) args[1]).immutable();
        var from = (BlockPos) args[2];
        var bubble = (BlockState) args[3];
        int flags = (int) args[4], limit = (int) args[5];
        require(updating && bubble.is(Blocks.BUBBLE_COLUMN) && state(from) == bubble
                && flags == Block.UPDATE_CLIENTS && limit == 511, "Unexpected callback at " + pos);
        var adjacent = state(pos);
        require(adjacent.is(Blocks.WATER) || adjacent.is(Blocks.BUBBLE_COLUMN)
                || adjacent.is(Blocks.STONE) || adjacent.is(Blocks.DEEPSLATE)
                || adjacent.is(Blocks.MAGMA_BLOCK), "Unsupported neighbor at " + pos);
        event("callback", pos, Block.getId(adjacent), face, flags, limit);
        NeighborUpdater.executeShapeUpdate((LevelAccessor) proxy, face, pos, from, bubble, flags, limit);
        return null;
    }

    private void handOff(LiveEdge east) {
        require(registered && east.input.time() == input.time()
                && receiver.equals(new ChunkPos(east.input.x(), east.input.z())), "Expected east neighbor");
        for (var c : input.cells()) {
            var pos = new BlockPos(c[0], c[1], c[2]);
            if (east.cells.containsKey(pos)) {
                require(Block.getId(east.state(pos)) == c[3], "Unequal starting states at " + pos);
                east.cells.put(pos, state(pos));
            }
        }
        // LiveActivation restores the receiver's pending work before its first mark.
        var ticks = crossing.pack(input.time());
        require(!ticks.isEmpty(), "No crossing tick");
        for (var tick : ticks) {
            var pos = tick.pos();
            require(owns(receiver, pos) && tick.type() == Fluids.WATER, tick);
            east.input.fluids().add(new Pending("minecraft:water", pos.getX(), pos.getY(),
                    pos.getZ(), tick.delay(), tick.priority().getValue()));
        }
    }

    private static final class Pair implements BiFunction<Input, PrintWriter, LiveActivation> {
        private LiveEdge source;

        @Override public LiveActivation apply(Input input, PrintWriter out) {
            var view = new LiveEdge(input, out, source == null);
            if (source == null) source = view;
            else source.handOff(view);
            return view;
        }
    }

    public static void main(String[] args) throws Exception {
        probe(new String[]{"source", "receiver"}, new Pair());
    }
}
