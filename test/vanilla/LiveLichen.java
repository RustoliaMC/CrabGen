// Stock Java Edition 26.3 dry lichen shape calls. The test contains only the
// marked cell and its six neighbors. Nothing can touch a level or execute ticks.
import com.google.gson.Gson;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.lighting.LightEngine;

final class LiveLichen implements InvocationHandler {
    record Site(String name, int[] pos, int initial, int[] neighbors, int marks) {}
    record Trace(String name, List<Integer> results, List<Boolean> light, List<Boolean> heights,
                 List<int[]> steps, int ticks, List<Integer> randomCalls) {}

    private static final Direction[] ORDER = {Direction.WEST, Direction.EAST, Direction.NORTH,
            Direction.SOUTH, Direction.DOWN, Direction.UP};
    private final Map<BlockPos, BlockState> cells = new HashMap<>();
    private final List<BlockPos> reads = new ArrayList<>();
    private final RandomSource random = RandomSource.create(0L);
    private final LevelAccessor view = (LevelAccessor) Proxy.newProxyInstance(
            LiveLichen.class.getClassLoader(), new Class<?>[]{LevelAccessor.class}, this);
    private int randomAccesses;
    private int ticks;

    private static void require(boolean ok, Object detail) {
        if (!ok) throw new IllegalStateException(String.valueOf(detail));
    }

    private static BlockState state(int id) {
        var state = Block.stateById(id);
        require(Block.getId(state) == id, id);
        return state;
    }

    @Override public Object invoke(Object proxy, Method method, Object[] args) {
        return switch (method.getName()) {
            case "getBlockState" -> {
                var pos = (BlockPos) args[0];
                require(cells.containsKey(pos), pos);
                reads.add(pos.immutable());
                yield cells.get(pos);
            }
            case "getRandom" -> {
                ++randomAccesses;
                yield random;
            }
            case "scheduleTick" -> {
                ++ticks;
                throw new IllegalStateException("Unexpected dry tick at " + args[0]);
            }
            // Includes any direct world writes and neighbor notifications.
            default -> throw new UnsupportedOperationException(method.toString());
        };
    }

    // Inspect individual stock callbacks independently of the aggregate result.
    // The aggregate always determines the state seen by a repeated mark.
    private int[] inspect(BlockPos pos, BlockState before, BlockState expected) {
        var originalReads = List.copyOf(reads);
        reads.clear();
        randomAccesses = 0;
        int[] steps = new int[ORDER.length];
        var current = before;
        for (int i = 0; i < ORDER.length; ++i) {
            var face = ORDER[i];
            var neighbor = pos.relative(face);
            current = current.updateShape(view, view, pos, face, neighbor,
                    view.getBlockState(neighbor), view.getRandom());
            steps[i] = Block.getId(current);
        }
        require(current == expected && reads.equals(originalReads),
                "Individual shape calls differ from Block.updateFromNeighbourShapes at " + pos);
        return steps;
    }

    private Trace run(Site site) {
        require(site.pos.length == 3 && site.neighbors.length == ORDER.length
                && site.marks > 0 && site.marks <= 2, site.name);
        var pos = new BlockPos(site.pos[0], site.pos[1], site.pos[2]);
        var initial = state(site.initial);
        require(initial.is(Blocks.GLOW_LICHEN) && initial.getFluidState().isEmpty(), site.name);
        cells.put(pos, initial);
        for (int i = 0; i < ORDER.length; ++i) {
            cells.put(pos.relative(ORDER[i]), state(site.neighbors[i]));
        }
        var results = new ArrayList<Integer>();
        var light = new ArrayList<Boolean>();
        var heights = new ArrayList<Boolean>();
        var steps = new ArrayList<int[]>();
        var calls = new ArrayList<Integer>();
        for (int i = 0; i < site.marks; ++i) {
            var before = cells.get(pos);
            reads.clear();
            randomAccesses = 0;
            var after = Block.updateFromNeighbourShapes(before, view, pos);
            require(after.isAir() || after.is(Blocks.GLOW_LICHEN), after);
            calls.add(randomAccesses);
            steps.add(inspect(pos, before, after));
            results.add(Block.getId(after));
            light.add(LightEngine.hasDifferentLightProperties(before, after));
            heights.add(Arrays.stream(Heightmap.Types.values()).anyMatch(
                    t -> t.isOpaque().test(before) != t.isOpaque().test(after)));
            // Simulate just the marked cell replacement after the shape call.
            cells.put(pos, after);
        }
        return new Trace(site.name, results, light, heights, steps, ticks, calls);
    }

    public static void main(String[] args) throws Exception {
        LiveStatus.bootstrap();
        var access = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            TagLoader.loadTagsForExistingRegistries(packs, access).forEach(tags -> tags.apply());
        }
        var gson = new Gson();
        var sites = gson.fromJson(Files.readString(Path.of("sites.json")), Site[].class);
        require(sites.length > 0 && sites.length <= 800, sites.length);
        var traces = new ArrayList<Trace>();
        for (var site : sites) traces.add(new LiveLichen().run(site));
        Files.writeString(Path.of("traces.json"), gson.toJson(traces), StandardOpenOption.CREATE_NEW);
    }
}
