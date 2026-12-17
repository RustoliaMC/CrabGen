// Java 26.3 one-cell horizontal water pocket. No ServerLevel or simulation.
// Selection is a bounded eligibility check, not a replacement for FluidState.tick.
// The chosen transition calls the real protected spreadTo and the live Level write path.
import com.google.gson.Gson;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Stream;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.LevelReader;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.BubbleColumnBlock;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.lighting.LightEngine;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;

final class LiveWater {
    record Site(String name, int[] source, int[] target, int[][] cells, boolean prior) {}
    record Trace(String name, boolean accepted, int result, List<List<Object>> events, List<List<Object>> packed) {}

    private static final Direction[] SPREAD = {Direction.DOWN, Direction.NORTH,
            Direction.EAST, Direction.SOUTH, Direction.WEST};

    private static void require(boolean ok, Object detail) {
        if (!ok) throw new IllegalStateException(String.valueOf(detail));
    }

    private static Method method(String name, Class<?>... parameters) throws ReflectiveOperationException {
        var result = FlowingFluid.class.getDeclaredMethod(name, parameters);
        result.setAccessible(true);
        return result;
    }

    private static boolean wall(BlockState state) {
        return state.is(Blocks.STONE) || state.is(Blocks.DEEPSLATE);
    }

    private static boolean eligible(PocketLevel view, BlockPos source, BlockPos target, Direction side)
            throws ReflectiveOperationException {
        var water = Blocks.WATER.defaultBlockState();
        var origin = view.getBlockState(source);
        if (origin != water || !view.getBlockState(source.above()).is(Blocks.AIR)) return false;
        var maybe = method("canMaybePassThrough", BlockGetter.class, BlockPos.class, BlockState.class,
                Direction.class, BlockPos.class, BlockState.class, FluidState.class);
        for (var face : SPREAD) {
            var pos = source.relative(face);
            var adjacent = view.getBlockState(pos);
            boolean open = (boolean) maybe.invoke(Fluids.WATER, view, source, water, face,
                    pos, adjacent, adjacent.getFluidState());
            view.event("outlet", pos, open);
            if (open != (face == side)) return false;
            if (face == side) {
                if (!adjacent.is(Blocks.AIR)) return false;
            } else if (face == side.getOpposite()) {
                if (adjacent != water) return false;
            } else if (!wall(adjacent)) return false;
        }
        // Exactly one source can feed the destination. No conversion, drop,
        // alternate route, or vertical feed can be resolved by this probe.
        if (!view.getBlockState(target.above()).is(Blocks.AIR)) return false;
        for (var face : SPREAD) {
            if (face != side.getOpposite() && !wall(view.getBlockState(target.relative(face)))) return false;
        }
        return true;
    }

    private static void spread(PocketLevel view, BlockPos source, BlockPos target, Direction side)
            throws ReflectiveOperationException {
        var water = view.getBlockState(source);
        var air = view.getBlockState(target);
        var pass = method("canPassThrough", BlockGetter.class, Fluid.class, BlockPos.class, BlockState.class,
                Direction.class, BlockPos.class, BlockState.class, FluidState.class);
        require((boolean) pass.invoke(Fluids.WATER, view, Fluids.FLOWING_WATER, source, water,
                side, target, air, air.getFluidState()), "Blocked opening");
        var context = Class.forName(FlowingFluid.class.getName() + "$SpreadContext");
        var constructor = context.getDeclaredConstructor(FlowingFluid.class, BlockGetter.class, BlockPos.class);
        constructor.setAccessible(true);
        var checks = constructor.newInstance(Fluids.WATER, view, source);
        var hole = context.getDeclaredMethod("isHole", BlockPos.class);
        hole.setAccessible(true);
        require(!(boolean) hole.invoke(checks, target), "Unexpected drain");
        var slope = method("getSlopeDistance", LevelReader.class, BlockPos.class, int.class,
                Direction.class, BlockState.class, context);
        int distance = (int) slope.invoke(Fluids.WATER, view, target, 1, side.getOpposite(), air, checks);
        require(distance == 1000, "Unexpected slope " + distance);
        int loss = (int) method("getDropOff", LevelReader.class).invoke(Fluids.WATER, view);
        int amount = water.getFluidState().getAmount() - loss;
        var flow = Fluids.WATER.getFlowing(amount, false);
        require(amount == 7 && flow.getType() == Fluids.FLOWING_WATER
                && air.getFluidState().canBeReplacedWith(view, target, flow.getType(), side), "Expected shallow water");
        view.event("flow", target, distance, loss, amount);
        method("spreadTo", LevelAccessor.class, BlockPos.class, BlockState.class, Direction.class,
                FluidState.class).invoke(Fluids.WATER, view, target, air, side, flow);
        var next = view.getBlockState(target);
        require(next == flow.createLegacyBlock() && view.writes == 1, "Unexpected write");
        view.event("light", target, LightEngine.hasDifferentLightProperties(air, next));
        for (var type : ChunkStatus.FULL.heightmapsAfter()) {
            view.event("height", target, type.name(), type.isOpaque().test(air), type.isOpaque().test(next));
        }
    }

    private static Trace replay(RegistryAccess.Frozen registry, Site site) throws ReflectiveOperationException {
        require(site.cells.length == 12 && site.source.length == 3 && site.target.length == 3, site.name);
        var source = new BlockPos(site.source[0], site.source[1], site.source[2]);
        var target = new BlockPos(site.target[0], site.target[1], site.target[2]);
        var side = Direction.Plane.HORIZONTAL.stream().filter(d -> source.relative(d).equals(target))
                .findFirst().orElseThrow();
        var view = new PocketLevel(registry, site.cells, target, site.prior);
        boolean accepted = eligible(view, source, target, side);
        if (accepted) {
            spread(view, source, target, side);
            // Same post-fluid block callback as LiveActivation. No ServerLevel dispatch.
            var occupies = LiquidBlock.class.getDeclaredMethod("shouldBubbleColumnOccupy", BlockState.class);
            occupies.setAccessible(true);
            require((boolean) occupies.invoke(null, view.getBlockState(source)), "Unexpected post-spread state");
            BubbleColumnBlock.updateColumn(Blocks.BUBBLE_COLUMN, view, source, view.getBlockState(source.below()));
        }
        return new Trace(site.name, accepted, Block.getId(view.getBlockState(target)), view.events, view.packed());
    }

    public static void main(String[] args) throws Exception {
        LiveStatus.bootstrap();
        var gson = new Gson();
        var sites = gson.fromJson(Files.readString(Path.of("sites.json")), Site[].class);
        require(sites.length > 0 && sites.length <= 16, "Unexpected case count");
        var traces = new ArrayList<Trace>();
        try (var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var world = RegistryDataLoader.load(resources, TagLoader.buildUpdatedLookups(builtin, tags),
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(t -> t.apply());
            var registry = new RegistryAccess.ImmutableRegistryAccess(
                    Stream.concat(builtin.registries(), world.registries())).freeze();
            for (var site : sites) traces.add(replay(registry, site));
        }
        Files.writeString(Path.of("traces.json"), gson.toJson(traces), StandardOpenOption.CREATE_NEW);
    }
}
