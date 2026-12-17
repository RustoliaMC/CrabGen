// Stock forest rocks and ice spikes on controlled substrates.
// Compile with TerrainVectors.java and DecorationVectors.java.
import java.io.BufferedWriter;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;

class OutcropVectors {
    private final Map<BlockPos, BlockState> writes = new HashMap<>();
    private final StringBuilder trace = new StringBuilder();
    private final WorldGenLevel world;
    private int floor;
    private String ground;

    OutcropVectors() {
        world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> 384;
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "setBlock" -> {
                        var at = (BlockPos)args[0];
                        var state = (BlockState)args[1];
                        if (at.getY() >= -64 && at.getY() < 320) {
                            writes.put(at.immutable(), state);
                            trace.append("write ").append(at.getX()).append(' ').append(at.getY())
                                 .append(' ').append(at.getZ()).append(' ').append(Block.getId(state)).append('\n');
                        }
                        yield true;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private BlockState read(BlockPos pos) {
        var state = writes.get(pos);
        if (state != null) return state;
        int y = pos.getY();
        if (y < -64 || y >= 320) return Blocks.VOID_AIR.defaultBlockState();
        int dy = y - floor;
        return (switch (ground) {
            case "air" -> Blocks.AIR;
            case "snow" -> dy > 0 ? Blocks.AIR : dy == 0 ? Blocks.SNOW_BLOCK : Blocks.DIRT;
            case "packed" -> dy > 0 ? Blocks.CAVE_AIR : dy == 0 ? Blocks.SNOW_BLOCK : Blocks.PACKED_ICE;
            case "stone" -> dy > 0 ? Blocks.AIR : Blocks.STONE;
            case "mixed" -> dy == 0 ? Blocks.SNOW_BLOCK : dy > 0 ? Blocks.AIR
                    : Math.floorMod(pos.getX() + y * 3 + pos.getZ(), 13) == 0 ? Blocks.STONE : Blocks.ICE;
            case "leaves" -> dy <= 0 ? Blocks.GRASS_BLOCK : dy < 4 ? Blocks.OAK_LEAVES : Blocks.AIR;
            default -> throw new AssertionError(ground);
        }).defaultBlockState();
    }

    private void run(BufferedWriter out) throws Exception {
        var configured = DecorationVectors.loadRegistries().lookupOrThrow(Registries.FEATURE);
        for (String name : List.of("forest_rock", "ice_spike")) {
            var feature = configured.getOrThrow(ResourceKey.create(
                    Registries.FEATURE, Identifier.withDefaultNamespace(name))).value();
            for (String kind : List.of("snow", "mixed", "packed", "leaves", "stone", "air")) {
                ground = kind;
                for (int i = 0; i < 128; ++i) {
                    long seed = 12345L ^ (0x9e3779b97f4a7c15L * i);
                    floor = switch (i % 11) {
                        case 0 -> -62;
                        case 1 -> 319;
                        case 2 -> 49;
                        default -> 82;
                    };
                    var origin = new BlockPos(-16, Math.min(320, floor + 6), 511);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                    writes.clear();
                    trace.setLength(0);
                    out.write("start " + name + " " + ground + " " + floor + " " + seed + "\n");
                    boolean ok = feature.place(world, null, random, origin);
                    out.append(trace);
                    out.write("end " + ok + " " + random.getCount() + " " + random.nextLong() + "\n");
                }
            }
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new trace path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            new OutcropVectors().run(out);
        }
    }
}
