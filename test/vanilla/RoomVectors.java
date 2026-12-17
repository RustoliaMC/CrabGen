// Stock Java Edition 26.4 monster rooms. See docs/project/rooms.md.
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.MonsterRoomFeature;

class RoomVectors {
    private final Map<BlockPos, BlockState> writes = new HashMap<>();
    private final Map<BlockPos, BlockEntity> entities = new LinkedHashMap<>();
    private final ArrayList<Integer> events = new ArrayList<>();
    private final BlockPos center;
    private final int mode;

    private RoomVectors(int mode, int y) {
        this.mode = mode;
        center = new BlockPos(-16, y, 15);
    }

    private Block material(BlockPos pos) {
        if (pos.getY() < -64 || pos.getY() >= 320) return Blocks.VOID_AIR;
        int x = pos.getX() - center.getX();
        int y = pos.getY() - center.getY();
        int z = pos.getZ() - center.getZ();
        if (mode == 0) return Blocks.STONE;
        if (mode == 1 && (y == 0 || y == 1)) return Blocks.CAVE_AIR;
        if (mode == 2 && x == 0 && z == 0 && y == 4) return Blocks.AIR;
        if (mode == 3 && x == -1 && z == 0 && y == -1) return Blocks.WATER;
        if (mode == 4 && y == -2 && x < 0) return Blocks.LAVA;
        if (mode == 5 && x == 0 && z == 0 && y == 0) return Blocks.BEDROCK;
        if (mode == 6 && x == 1 && z == 0 && y == 0) return Blocks.CHEST;
        if (mode == 7 && (x == 1 || x == 0) && z == 0 && y == 0) return Blocks.SPAWNER;
        if (mode == 8 && z < 0 && x < 0 && y >= -1) return Blocks.REINFORCED_DEEPSLATE;
        if (mode == 9 && x < 0 && y == 0) return Blocks.GLASS;
        if (mode == 10 && z == -1 && y == -1) return Blocks.BEDROCK;
        if (mode == 11 && y == 0 && x > 0 && z != 0) return Blocks.WATER;
        if (mode == 12 && y == 0 && z == 1 && x == 1) return Blocks.TRIAL_SPAWNER;
        if (x >= 3 && (y == 0 || y == 1) && z == 0) return Blocks.CAVE_AIR;
        if (mode == 13 && z >= 3 && y >= 0 && y <= 1 && Math.abs(x) < 3) return Blocks.AIR;
        if (mode == 14 && x <= -3 && y >= 0 && y <= 1 && Math.abs(z) < 2) return Blocks.AIR;
        return Blocks.STONE;
    }

    private BlockState read(BlockPos pos) {
        return writes.getOrDefault(pos, material(pos).defaultBlockState());
    }

    private BlockEntity entity(BlockPos pos) {
        var state = read(pos);
        if (!(state.getBlock() instanceof EntityBlock block)) return null;
        return entities.computeIfAbsent(pos.immutable(), key -> block.newBlockEntity(key, state));
    }

    private WorldGenLevel world() {
        return (WorldGenLevel)Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getBlockEntity" -> entity((BlockPos)args[0]);
                    case "setBlock" -> {
                        var pos = ((BlockPos)args[0]).immutable();
                        var state = (BlockState)args[1];
                        if ((int)args[2] != 2) throw new AssertionError("Expected flag 2");
                        writes.put(pos, state);
                        entities.remove(pos);
                        events.add(pos.getX());
                        events.add(pos.getY());
                        events.add(pos.getZ());
                        events.add(Block.getId(state));
                        yield true;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private CompoundTag attempt(RegistryAccess.Frozen registry, long seed) {
        var rng = new WorldgenRandom(new XoroshiroRandomSource(seed));
        var trial = new CompoundTag();
        trial.putLong("seed", seed);
        trial.putInt("mode", mode);
        trial.putInt("y", center.getY());
        trial.putBoolean("success", new MonsterRoomFeature().place(world(), null, rng, center));
        trial.putInt("draws", rng.getCount());
        trial.putLong("next", rng.nextLong());
        trial.putIntArray("events", events.stream().mapToInt(Integer::intValue).toArray());
        var tags = new ListTag();
        for (var be : entities.values()) tags.add(be.saveWithFullMetadata(registry));
        trial.put("entities", tags);
        return trial;
    }

    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        var registry = DecorationVectors.loadRegistries();
        var trials = new ListTag();
        for (int mode = 0; mode < 16; ++mode) {
            for (long seed = -32; seed < 32; ++seed) {
                int y = switch ((int)seed) {
                    case -32 -> -64;
                    case -31 -> -63;
                    case -30 -> 315;
                    case -29 -> 316;
                    default -> -17;
                };
                trials.add(new RoomVectors(mode, y).attempt(registry, seed));
            }
        }
        var root = new CompoundTag();
        root.put("trials", trials);
        try (var out = new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(
                Path.of(args[0]), StandardOpenOption.CREATE_NEW)))) {
            NbtIo.write(root, out);
        }
    }
}
