// Controlled stock sculk growth traces. Compile with DecorationVectors and TerrainVectors.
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
import net.minecraft.core.Direction;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.MultifaceBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.SculkPatchFeature;

class SculkVectors {
    private final PalettedContainerFactory palettes;
    private final Map<BlockPos, BlockState> writes = new HashMap<>();
    private final Map<ChunkPos, Sink> sinks = new HashMap<>();
    private final StringBuilder trace = new StringBuilder();
    private final WorldGenLevel world;
    private final BlockPos origin = new BlockPos(-16, -37, 511);
    private String ground;

    private final class Sink extends ProtoChunk {
        Sink(ChunkPos pos) {
            super(pos, UpgradeData.EMPTY, LevelHeightAccessor.create(-64, 384), palettes, null);
        }

        @Override public void markPosForPostProcessing(BlockPos pos) {
            super.markPosForPostProcessing(pos);
            event("mark", pos);
            trace.append('\n');
        }
    }

    SculkVectors() throws Exception {
        var registry = DecorationVectors.loadRegistries();
        for (var block : List.of(Blocks.SCULK_SHRIEKER, Blocks.SCULK_SENSOR, Blocks.SCULK_CATALYST, Blocks.CREAKING_HEART)) {
            var entity = ((EntityBlock)block).newBlockEntity(origin, block.defaultBlockState());
            System.out.println(entity.saveWithFullMetadata(registry));
        }
        palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "registryAccess" -> registry;
                    case "getMinY" -> -64;
                    case "getHeight" -> 384;
                    case "playSound", "levelEvent" -> null;
                    case "getChunk" -> sinks.computeIfAbsent(args[0] instanceof BlockPos pos
                            ? ChunkPos.containing(pos) : new ChunkPos((int)args[0], (int)args[1]), Sink::new);
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "setBlock" -> {
                        var pos = (BlockPos)args[0];
                        var state = (BlockState)args[1];
                        writes.put(pos.immutable(), state);
                        sinks.computeIfAbsent(ChunkPos.containing(pos), Sink::new).setBlockState(pos, state, (int)args[2]);
                        event("write", pos);
                        trace.append(' ').append(Block.getId(state)).append('\n');
                        yield true;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private void event(String kind, BlockPos pos) {
        trace.append(kind).append(' ').append(pos.getX()).append(' ').append(pos.getY()).append(' ').append(pos.getZ());
    }

    private BlockState read(BlockPos pos) {
        var state = writes.get(pos);
        if (state != null) return state;
        int x = pos.getX() - origin.getX(), y = pos.getY() - origin.getY(), z = pos.getZ() - origin.getZ();
        if (ground.equals("vein") && pos.equals(origin))
            return Blocks.SCULK_VEIN.defaultBlockState().setValue(MultifaceBlock.getFaceProperty(Direction.DOWN), true);
        return (switch (ground) {
            case "solid" -> Blocks.DEEPSLATE;
            case "void" -> Blocks.AIR;
            case "floor", "vein" -> y < 0 ? Blocks.STONE : Blocks.AIR;
            case "wet" -> y < 0 ? Blocks.DEEPSLATE : Blocks.WATER;
            case "wall" -> x > 0 ? Blocks.TUFF : Blocks.CAVE_AIR;
            case "ore" -> y < 0 ? Blocks.IRON_ORE : Blocks.AIR;
            case "sculk" -> y > 0 ? Blocks.AIR : Blocks.SCULK;
            case "rough" -> y < 0 || (x * x + 3 * z * z + y * y + 3 * y) % 7 == 1 ? Blocks.STONE : Blocks.AIR;
            case "edges" -> y < 0 && x + z < 3 ? Blocks.STONE : y == 1 && x > 0 ? Blocks.ANDESITE : Blocks.AIR;
            default -> throw new AssertionError(ground);
        }).defaultBlockState();
    }

    private void run(BufferedWriter out) throws Exception {
        var feature = new SculkPatchFeature(10, 32, 64, 0, 1);
        for (String name : List.of("solid", "void", "ore", "floor", "wet", "wall", "vein", "sculk", "rough", "edges")) {
            ground = name;
            for (int i = 0; i < 16; ++i) {
                long seed = 12345L ^ (0x9e3779b97f4a7c15L * i);
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                writes.clear();
                sinks.clear();
                trace.setLength(0);
                out.write("start " + name + " " + seed + "\n");
                boolean ok = feature.place(world, null, random, origin);
                out.append(trace);
                out.write("end " + ok + " " + random.getCount() + " " + random.nextLong() + "\n");
            }
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            var probe = new SculkVectors();
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                if (state.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) {
                    out.write("full " + Block.getId(state) + "\n");
                }
            }
            probe.run(out);
        }
    }
}
