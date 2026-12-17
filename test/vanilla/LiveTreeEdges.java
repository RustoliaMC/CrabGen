// Serverless stock Java 26.3 tree edge callbacks and proto tick queues.
// The Python driver supplies the complete synthetic shape and one-cell halo.
import com.google.gson.Gson;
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
import java.util.Set;
import java.util.TreeMap;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Registry;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.RandomSource;
import net.minecraft.world.attribute.EnvironmentAttributeReader;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.levelgen.feature.TreeFeature;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate;
import net.minecraft.world.level.material.Fluid;
import net.minecraft.world.phys.shapes.BitSetDiscreteVoxelShape;
import net.minecraft.world.phys.shapes.DiscreteVoxelShape;
import net.minecraft.world.ticks.LevelChunkTicks;
import net.minecraft.world.ticks.ProtoChunkTicks;
import net.minecraft.world.ticks.ScheduledTick;
import net.minecraft.world.ticks.TickPriority;
import net.minecraft.world.ticks.WorldGenTickAccess;

final class LiveTreeEdges implements InvocationHandler {
    // Nonzero game time exposes any accidental use of an absolute deadline as a delay.
    private static final long TIME = 731;

    record Cell(int x, int y, int z, String id, int distance, boolean wet,
                boolean persistent, int level, boolean inside) {
        BlockState state() {
            var state = lookup(BuiltInRegistries.BLOCK, id).defaultBlockState();
            if (distance != 0) {
                state = state.setValue(BlockStateProperties.DISTANCE, distance)
                        .setValue(BlockStateProperties.PERSISTENT, persistent);
            }
            if (wet) state = state.setValue(BlockStateProperties.WATERLOGGED, true);
            if (level != 0) state = state.setValue(LiquidBlock.LEVEL, level);
            return state;
        }
    }

    record Prior(String queue, int x, int y, int z, String id, int delay, int priority) {}
    record Scene(String name, List<Cell> cells, List<Prior> prior, boolean deriveRoots, int passes) {}
    record Trace(String name, List<List<Object>> events, Map<String, List<List<Object>>> packed) {}

    private static void require(boolean test, Object detail) {
        if (!test) throw new IllegalStateException(String.valueOf(detail));
    }

    private static <T> T lookup(Registry<T> registry, String id) {
        var key = Identifier.parse(id);
        var value = registry.getValue(key);
        require(value != null && key.equals(registry.getKey(value)), id);
        return value;
    }

    // The same per-position dispatcher and proto queue types as WorldGenRegion.
    // Preserve both queue boundaries and the insertion order inside each chunk.
    private static final class Queues<T> {
        private final Map<String, ProtoChunkTicks<T>> chunks = new HashMap<>();
        private final Registry<T> registry;
        private final WorldGenTickAccess<T> access;

        Queues(String kind, Registry<T> registry) {
            this.registry = registry;
            access = new WorldGenTickAccess<>(p -> chunks.computeIfAbsent(
                    kind + ":" + (p.getX() >> 4) + "," + (p.getZ() >> 4), k -> new ProtoChunkTicks<>()));
        }

        int count() {
            return chunks.values().stream().mapToInt(ProtoChunkTicks::count).sum();
        }

        void save(Map<String, List<List<Object>>> output) {
            chunks.forEach((key, container) -> {
                var saved = List.copyOf(container.pack(TIME));
                require(saved.equals(container.scheduledTicks()), key);
                var reloaded = ProtoChunkTicks.load(saved);
                require(saved.equals(reloaded.scheduledTicks()), key);
                var live = new LevelChunkTicks<>(reloaded.scheduledTicks());
                require(saved.equals(live.pack(TIME)), key);
                live.unpack(TIME);
                require(saved.equals(live.pack(TIME)), key);
                var rows = new ArrayList<List<Object>>();
                for (var tick : saved) {
                    var p = tick.pos();
                    rows.add(List.of(p.getX(), p.getY(), p.getZ(), registry.getKey(tick.type()).toString(),
                            tick.delay(), tick.priority().getValue()));
                }
                output.put(key, rows);
            });
        }
    }

    private final Queues<Block> blocks = new Queues<>("block", BuiltInRegistries.BLOCK);
    private final Queues<Fluid> fluids = new Queues<>("fluid", BuiltInRegistries.FLUID);
    private final Map<BlockPos, BlockState> cells = new HashMap<>();
    private final List<List<Object>> events = new ArrayList<>();
    private final RandomSource random = RandomSource.create(12345);
    private long order;
    private ScheduledTick<?> created;

    private int count() {
        return blocks.count() + fluids.count();
    }

    private void record(int before) {
        var p = created.pos();
        boolean block = created.type() instanceof Block;
        String id = (block ? BuiltInRegistries.BLOCK.getKey((Block) created.type())
                : BuiltInRegistries.FLUID.getKey((Fluid) created.type())).toString();
        events.add(List.of(block ? "block" : "fluid", p.getX(), p.getY(), p.getZ(), id,
                created.triggerTick() - TIME, created.priority().getValue(), created.subTickOrder(),
                count() - before));
    }

    @Override public Object invoke(Object proxy, Method method, Object[] args) throws Throwable {
        return switch (method.getName()) {
            case "getBlockState" -> {
                var pos = (BlockPos) args[0];
                var state = cells.get(pos);
                require(state != null, pos);
                events.add(List.of("read", pos.getX(), pos.getY(), pos.getZ(),
                        BuiltInRegistries.BLOCK.getKey(state.getBlock()).toString()));
                yield state;
            }
            case "getRandom" -> {
                // Each side obtains the random source immediately before its updateShape call.
                events.add(List.of("random"));
                yield random;
            }
            case "environmentAttributes" -> EnvironmentAttributeReader.EMPTY;
            case "getGameTime" -> TIME;
            case "nextSubTickCount" -> order++;
            case "getBlockTicks" -> blocks.access;
            case "getFluidTicks" -> fluids.access;
            case "createTick" -> created = (ScheduledTick<?>) InvocationHandler.invokeDefault(proxy, method, args);
            case "scheduleTick" -> {
                int before = count();
                created = null;
                InvocationHandler.invokeDefault(proxy, method, args);
                require(created != null, method);
                record(before);
                yield null;
            }
            // A write or any additional interaction would need a different world model.
            default -> throw new UnsupportedOperationException(method.toString());
        };
    }

    // Exercise the preceding tree step on two stacked, already placed cells.
    // Pass the lower cell as a root, never as a trunk or a decoration.
    private DiscreteVoxelShape rooted(LevelAccessor view, BlockPos root) throws Exception {
        var method = TreeFeature.class.getDeclaredMethod("updateLeaves", LevelAccessor.class,
                BoundingBox.class, Set.class, Set.class, Set.class);
        method.setAccessible(true);
        var bounds = BoundingBox.fromCorners(root, root.above());
        var result = (DiscreteVoxelShape) method.invoke(null, view, bounds,
                Set.of(root.above()), Set.of(), Set.of(root));
        require(events.isEmpty(), "Unexpected callback before root edges");
        return result;
    }

    private Trace run(Scene scene) throws Exception {
        var view = (LevelAccessor) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{LevelAccessor.class}, this);
        var shapeCells = scene.cells().stream().filter(Cell::inside).toList();
        int x = shapeCells.stream().mapToInt(Cell::x).min().orElseThrow();
        int y = shapeCells.stream().mapToInt(Cell::y).min().orElseThrow();
        int z = shapeCells.stream().mapToInt(Cell::z).min().orElseThrow();
        DiscreteVoxelShape shape = new BitSetDiscreteVoxelShape(
                shapeCells.stream().mapToInt(Cell::x).max().orElseThrow() - x + 1,
                shapeCells.stream().mapToInt(Cell::y).max().orElseThrow() - y + 1,
                shapeCells.stream().mapToInt(Cell::z).max().orElseThrow() - z + 1);
        for (var c : scene.cells()) {
            var pos = new BlockPos(c.x(), c.y(), c.z());
            require(cells.put(pos, c.state()) == null, pos);
            if (c.inside()) shape.fill(c.x() - x, c.y() - y, c.z() - z);
        }
        if (scene.deriveRoots()) shape = rooted(view, new BlockPos(x, y, z));
        for (var t : scene.prior()) {
            var pos = new BlockPos(t.x(), t.y(), t.z());
            var priority = TickPriority.byValue(t.priority());
            switch (t.queue()) {
                case "block" -> view.scheduleTick(pos, lookup(BuiltInRegistries.BLOCK, t.id()), t.delay(), priority);
                case "fluid" -> view.scheduleTick(pos, lookup(BuiltInRegistries.FLUID, t.id()), t.delay(), priority);
                default -> throw new IllegalArgumentException(t.queue());
            }
        }
        // TreeFeature's placement callback uses flags 3 after its leaf-distance pass.
        for (int pass = 0; pass < scene.passes(); pass++) {
            StructureTemplate.updateShapeAtEdge(view, 3, shape, x, y, z);
        }
        var packed = new TreeMap<String, List<List<Object>>>();
        blocks.save(packed);
        fluids.save(packed);
        return new Trace(scene.name(), events, packed);
    }

    public static void main(String[] args) throws Exception {
        LiveStatus.bootstrap();
        var access = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            TagLoader.loadTagsForExistingRegistries(packs, access).forEach(tags -> tags.apply());
        }
        var gson = new Gson();
        var scenes = gson.fromJson(Files.readString(Path.of(args[0])), Scene[].class);
        var output = new ArrayList<Trace>();
        for (var scene : scenes) output.add(new LiveTreeEdges().run(scene));
        Files.writeString(Path.of(args[1]), gson.toJson(output), StandardOpenOption.CREATE_NEW);
    }
}
