// Serverless 26.3 probe for the confined source-water subset of LevelChunk activation.
// live263_activation.py supplies a sparse one-block halo and checks both stopped saves.
import com.google.gson.Gson;
import java.io.PrintWriter;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BiFunction;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BubbleColumnBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.ticks.LevelChunkTicks;
import net.minecraft.world.ticks.LevelTicks;
import net.minecraft.world.ticks.SavedTick;
import net.minecraft.world.ticks.ScheduledTick;
import net.minecraft.world.ticks.TickPriority;

class LiveActivation implements InvocationHandler {
    record Pending(String id, int x, int y, int z, int delay, int priority) {}
    record Input(int x, int z, long time, List<int[]> cells, List<int[]> marks,
                 List<Pending> blocks, List<Pending> fluids) {}

    final Map<BlockPos, BlockState> cells = new HashMap<>();
    private final LevelTicks<Block> blockTicks = new LevelTicks<>(k -> true);
    private final LevelTicks<Fluid> fluidTicks = new LevelTicks<>(k -> true);
    private final RandomSource random = RandomSource.create(0);
    private final long time;
    private final PrintWriter out;
    private int index;
    private long order;
    private ScheduledTick<?> created;
    private final LevelAccessor view = (LevelAccessor) Proxy.newProxyInstance(getClass().getClassLoader(),
            new Class<?>[]{LevelAccessor.class}, this);
    private final Method pass = lookup(FlowingFluid.class, "canMaybePassThrough", BlockGetter.class,
            BlockPos.class, BlockState.class, Direction.class, BlockPos.class, BlockState.class, FluidState.class);
    private final Method bubble = lookup(LiquidBlock.class, "shouldBubbleColumnOccupy", BlockState.class);

    LiveActivation(Input input, PrintWriter out) {
        this.out = out;
        time = input.time();
        for (var c : input.cells()) {
            var state = Block.stateById(c[3]);
            var pos = new BlockPos(c[0], c[1], c[2]);
            require(Block.getId(state) == c[3] && cells.put(pos, state) == null, pos);
        }
    }

    private static Method lookup(Class<?> type, String name, Class<?>... args) {
        try {
            var method = type.getDeclaredMethod(name, args);
            method.setAccessible(true);
            return method;
        } catch (ReflectiveOperationException error) {
            throw new IllegalStateException(error);
        }
    }

    static void require(boolean condition, Object message) {
        if (!condition) throw new IllegalStateException(message.toString());
    }

    final void event(String kind, BlockPos pos, Object... values) {
        out.print(index + "\t" + kind + "\t" + pos.getX() + "\t" + pos.getY() + "\t" + pos.getZ());
        for (Object v : values) out.print("\t" + v);
        out.println();
    }

    final BlockState state(BlockPos pos) {
        var value = cells.get(pos);
        require(value != null, "Read beyond supplied neighborhood at " + pos);
        return value;
    }

    private static String name(Object type) {
        return (type instanceof Block b ? BuiltInRegistries.BLOCK.getKey(b)
                : BuiltInRegistries.FLUID.getKey((Fluid) type)).toString();
    }

    private int count() {
        return fluidTicks.count() + blockTicks.count();
    }

    // Abandon the private queues on the first genuine write. No mutation is applied.
    private static final class BubbleWrite extends RuntimeException {}

    // Only the separate mutable reference overrides this hook.
    void replaceWater(LevelAccessor level, BlockPos pos, BlockState target) {
        throw new BubbleWrite();
    }

    // Restrict the probe to the observed shape paths. They do not consume randomness.
    boolean supportsShape(BlockState state) {
        return state.is(Blocks.GLOW_LICHEN) || state.is(Blocks.GRAVEL) || state.is(Blocks.DIRT)
                || state.is(Blocks.STONE) || state.is(Blocks.DIORITE) || state.is(Blocks.MAGMA_BLOCK);
    }

    @Override public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        return switch (method.getName()) {
            case "getBlockState" -> {
                var pos = (BlockPos) args[0];
                var value = state(pos);
                event("read", pos, Block.getId(value));
                yield value;
            }
            case "getRandom" -> random;
            case "getGameTime" -> time;
            case "nextSubTickCount" -> order++;
            case "getBlockTicks" -> blockTicks;
            case "getFluidTicks" -> fluidTicks;
            case "createTick" -> created = (ScheduledTick<?>) InvocationHandler.invokeDefault(proxy, method, args);
            case "scheduleTick" -> {
                int before = count();
                created = null;
                InvocationHandler.invokeDefault(proxy, method, args);
                require(created != null, method);
                event("schedule", created.pos(), name(created.type()), created.triggerTick() - time,
                        created.subTickOrder(), count() - before, created.priority().getValue());
                yield null;
            }
            case "setBlock" -> {
                var pos = (BlockPos) args[0];
                var target = (BlockState) args[1];
                event("attempt", pos, Block.getId(target), args[2]);
                if (target != state(pos)) {
                    require(args.length == 3 && (int) args[2] == 2 && target.is(Blocks.BUBBLE_COLUMN), target);
                    replaceWater(view, pos.immutable(), target);
                    yield true;
                }
                // LevelChunk.setBlockState returns null for the identical state.
                yield false;
            }
            default -> throw new UnsupportedOperationException(method.toString());
        };
    }

    private void confined(BlockPos pos, BlockState state, Direction direction) throws Exception {
        var next = pos.relative(direction);
        var other = view.getBlockState(next);
        boolean open = (boolean) pass.invoke(Fluids.WATER, view, pos, state, direction, next,
                other, other.getFluidState());
        require(!open, "Water can spread at " + pos + " " + direction);
    }

    private void visit(BlockPos pos, int section, int packed) throws Exception {
        index++;
        var state = state(pos);
        event("mark", pos, Block.getId(state), section, packed);
        var fluid = state.getFluidState();
        if (!fluid.isEmpty()) {
            // A full source skips recomputation. Only continue where getNewLiquid and
            // spreadTo cannot be reached on any candidate face in FlowingFluid.spread.
            require(fluid.isSource() && fluid.getType() == Fluids.WATER && fluid.getAmount() == 8, fluid);
            confined(pos, state, Direction.DOWN);
            for (var d : Direction.Plane.HORIZONTAL) confined(pos, state, d);
        }
        if (state.getBlock() instanceof LiquidBlock) {
            require((boolean) bubble.invoke(null, state), state);
            BubbleColumnBlock.updateColumn(Blocks.BUBBLE_COLUMN, view, pos, view.getBlockState(pos.below()));
        } else {
            require(supportsShape(state), "Unverified shape path at " + pos + " " + state);
            var result = Block.updateFromNeighbourShapes(state, view, pos);
            require(result == state, "Shape change at " + pos + " needs a live level");
        }
    }

    private <T> LevelChunkTicks<T> restore(List<Pending> pending, LevelTicks<T> world, ChunkPos pos,
                                           Registry<T> registry) {
        var ticks = new ArrayList<SavedTick<T>>();
        for (var p : pending) {
            var type = registry.stream().filter(t -> name(t).equals(p.id())).findFirst().orElseThrow();
            ticks.add(new SavedTick<>(type, new BlockPos(p.x(), p.y(), p.z()), p.delay(),
                    TickPriority.byValue(p.priority())));
        }
        var queue = new LevelChunkTicks<>(ticks);
        world.addContainer(pos, queue);
        return queue;
    }

    private void save(String kind, LevelChunkTicks<?> queue) {
        var pending = queue.pack(time);
        queue.unpack(time);
        var packed = queue.pack(time);
        require(pending.equals(packed), packed);
        for (var tick : packed) {
            event(kind, tick.pos(), name(tick.type()), tick.delay(), tick.priority().getValue());
        }
    }

    private void run(Input input) throws Exception {
        var center = new ChunkPos(input.x(), input.z());
        var blocks = restore(input.blocks(), blockTicks, center, BuiltInRegistries.BLOCK);
        var fluids = restore(input.fluids(), fluidTicks, center, BuiltInRegistries.FLUID);
        try {
            for (var mark : input.marks()) {
                var pos = ProtoChunk.unpackOffsetCoordinates((short) mark[1], mark[0], center);
                visit(pos, mark[0], mark[1]);
            }
        } catch (BubbleWrite stopped) {
            out.println("unresolved");
            return;
        }
        save("block_ticks", blocks);
        save("fluid_ticks", fluids);
        out.println("resolved");
    }

    // Same type + equal position deduplicates, even against pending ticks with
    // different delay and priority. Packing preserves sub-tick order, not deadline order.
    private static void queueControl() {
        var pos = new BlockPos(1, 2, 3);
        var water = Fluids.WATER;
        var queue = new LevelChunkTicks<Fluid>(List.of(new SavedTick<>(water, pos, 10, TickPriority.NORMAL)));
        queue.schedule(new ScheduledTick<>(water, new BlockPos(1, 2, 3), 0, TickPriority.HIGH, 0));
        queue.schedule(new ScheduledTick<>(Fluids.LAVA, pos, 6, TickPriority.NORMAL, 1));
        queue.schedule(new ScheduledTick<>(water, pos.above(), 5, TickPriority.NORMAL, 2));
        queue.schedule(new ScheduledTick<>(water, pos.above(), 1, TickPriority.HIGH, 3));
        queue.unpack(0);
        var delays = queue.pack(0).stream().map(SavedTick::delay).toList();
        require(delays.equals(List.of(10, 6, 5)), delays);
    }

    public static void main(String[] args) throws Exception {
        probe(args, LiveActivation::new);
    }

    static void probe(String[] args, BiFunction<Input, PrintWriter, LiveActivation> factory) throws Exception {
        LiveStatus.bootstrap();
        var access = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            TagLoader.loadTagsForExistingRegistries(packs, access).forEach(tags -> tags.apply());
        }
        queueControl();
        for (String base : args) {
            var input = new Gson().fromJson(Files.readString(Path.of(base + ".json")), Input.class);
            try (var writer = Files.newBufferedWriter(Path.of(base + ".tsv"), StandardOpenOption.CREATE_NEW);
                 var out = new PrintWriter(writer)) {
                factory.apply(input, out).run(input);
                require(!out.checkError(), "Trace write failed");
            }
        }
    }
}
