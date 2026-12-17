// Java 26.3 reference for full supports and confined, default source lava.
// Reuse the activation harness for the shape, lichen and source-water cases.
import com.google.gson.Gson;
import java.io.PrintWriter;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;

final class LiveSupports extends LiveActivation {
    private LiveSupports(Input input, PrintWriter out) {
        super(input, out);
    }

    @Override boolean supportsShape(BlockState state) {
        return state.is(Blocks.GLOW_LICHEN) || (state.getFluidState().isEmpty()
                && state.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
    }

    // A full lava source skips fluid recomputation. If every candidate is
    // closed we never need getNewLiquid, spreadTo or a mutable ServerLevel.
    private static final class Lava {
        private final Method pass;
        private final Method bubble;
        private final ArrayList<Direction> spread = new ArrayList<>();
        private final BlockGetter guard = (BlockGetter) Proxy.newProxyInstance(
                LiveSupports.class.getClassLoader(), new Class<?>[]{BlockGetter.class},
                (proxy, method, args) -> { throw new UnsupportedOperationException(method.toString()); });

        Lava() throws ReflectiveOperationException {
            spread.add(Direction.DOWN);
            Direction.Plane.HORIZONTAL.forEach(spread::add);
            pass = FlowingFluid.class.getDeclaredMethod("canMaybePassThrough", BlockGetter.class,
                    BlockPos.class, BlockState.class, Direction.class, BlockPos.class,
                    BlockState.class, FluidState.class);
            pass.setAccessible(true);
            bubble = LiquidBlock.class.getDeclaredMethod("shouldBubbleColumnOccupy", BlockState.class);
            bubble.setAccessible(true);
        }

        private String check(Input input, PrintWriter out) throws ReflectiveOperationException {
            require(input.blocks().isEmpty() && input.fluids().isEmpty(), "Unexpected pending tick");
            var view = new LiveSupports(input, out);
            var center = new ChunkPos(input.x(), input.z());
            int visit = 0;
            for (var mark : input.marks()) {
                var pos = ProtoChunk.unpackOffsetCoordinates((short) mark[1], mark[0], center);
                var state = view.state(pos);
                out.printf("%d\tmark\t%d\t%d\t%d\t%d\t%d\t%d%n", ++visit, pos.getX(), pos.getY(),
                        pos.getZ(), Block.getId(state), mark[0], mark[1]);
                require(state.is(Blocks.LAVA), state);
                var fluid = state.getFluidState();
                if (!fluid.isSource()) return "flowing";
                require(state == Blocks.LAVA.defaultBlockState() && fluid.getType() == Fluids.LAVA
                        && fluid.isFull(), state);
                for (var face : spread) {
                    var next = pos.relative(face);
                    if (!view.cells.containsKey(next)) return "missing";
                    var other = view.state(next);
                    out.printf("%d\tread\t%d\t%d\t%d\t%d%n", visit, next.getX(), next.getY(),
                            next.getZ(), Block.getId(other));
                    if ((boolean) pass.invoke(Fluids.LAVA, guard, pos, state, face, next, other,
                            other.getFluidState())) return "open";
                }
                // The separate LiquidBlock.tick path only updates eligible bubble columns.
                require(!(boolean) bubble.invoke(null, state), "Unexpected bubble eligibility");
            }
            return "resolved";
        }

        void run(String name) throws Exception {
            var input = new Gson().fromJson(Files.readString(Path.of(name + ".json")), Input.class);
            try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(name + ".tsv"),
                    StandardOpenOption.CREATE_NEW))) {
                out.println(check(input, out));
                require(!out.checkError(), "Lava trace write failed");
            }
        }
    }

    public static void main(String[] args) throws Exception {
        probe(new String[]{"supports"}, LiveSupports::new);
        var lava = new Lava();
        for (var name : args) lava.run(name);
    }
}
