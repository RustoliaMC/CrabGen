// Java Edition 26.4 bonus chest placement using a controlled level stream.
// Usage: BonusVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.feature.BonusChestFeature;

class BonusVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output file");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            for (var tags : TagLoader.loadTagsForExistingRegistries(packs, registry)) tags.apply();
        }
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW))) {
            var result = new CompoundTag();
            var bits = new byte[Block.BLOCK_STATE_REGISTRY.size()];
            var level = new Capture(0);
            var empty = EmptyBlockGetter.INSTANCE;
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                boolean available = state.isAir() || state.getCollisionShape(empty, BlockPos.ZERO).isEmpty();
                level.blocks.put(BlockPos.ZERO, state);
                boolean supports = Blocks.TORCH.defaultBlockState().canSurvive(level.world, BlockPos.ZERO.above());
                boolean full = state.isFaceSturdy(empty, BlockPos.ZERO, Direction.UP);
                bits[Block.getId(state)] = (byte)((available ? 1 : 0) | (supports ? 2 : 0) | (full ? 4 : 0));
            }
            result.putByteArray("flags", bits);
            var rows = new ListTag();
            for (int mode = 0; mode < 6; ++mode) {
                for (int i = 0; i < 64; ++i) {
                    long seed = switch (i) {
                        case 60 -> Long.MIN_VALUE;
                        case 61 -> Long.MAX_VALUE;
                        case 62 -> 12345L;
                        case 63 -> 0L;
                        default -> i * 275729L - 8392244L;
                    };
                    rows.add(new Capture(mode).place(seed, new BlockPos(i * 13 - 364, 82, 397 - i * 19)));
                }
            }
            result.put("rows", rows);
            NbtIo.write(result, out);
        }
    }

    private static final class Capture {
        final int mode;
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final List<Integer> columns = new ArrayList<>();
        final List<Integer> writes = new ArrayList<>();
        final WorldGenLevel world;
        ChestBlockEntity chest;

        Capture(int mode) {
            this.mode = mode;
            world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getHeightmapPos" -> {
                            if (args[0] != Heightmap.Types.MOTION_BLOCKING_NO_LEAVES) throw new AssertionError(args[0]);
                            var p = (BlockPos)args[1];
                            columns.add((p.getX() & 15) + 16 * (p.getZ() & 15));
                            yield new BlockPos(p.getX(), height(), p.getZ());
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "isEmptyBlock" -> read((BlockPos) args[0]).isAir();
                        case "getBlockEntity" -> chest;
                        case "setBlock" -> {
                            if ((int)args[2] != 2) throw new AssertionError("unexpected update flags");
                            var p = ((BlockPos)args[0]).immutable();
                            var state = (BlockState)args[1];
                            if (p.getY() < -64 || p.getY() >= 320) yield false;
                            writes.add(p.getX());
                            writes.add(p.getY());
                            writes.add(p.getZ());
                            writes.add(Block.getId(state));
                            blocks.put(p, state);
                            if (state.is(Blocks.CHEST)) chest = new ChestBlockEntity(p, state);
                            else if (!state.is(Blocks.TORCH)) throw new AssertionError(state);
                            yield true;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        int height() {
            return switch (mode) {
                case 4 -> -60;
                case 5 -> 320;
                default -> 79;
            };
        }

        private BlockState read(BlockPos p) {
            var prior = blocks.get(p);
            if (prior != null) return prior;
            int x = p.getX();
            int z = p.getZ();
            if (p.getY() == height() - 1) {
                if (mode == 0 || mode == 4) return Blocks.GRASS_BLOCK.defaultBlockState();
                return switch (Math.floorMod(x * 3 + z, 7)) {
                    case 0 -> Blocks.AIR.defaultBlockState();
                    case 1 -> Blocks.OAK_FENCE.defaultBlockState();
                    case 2 -> Blocks.IRON_BARS.defaultBlockState();
                    case 3 -> Blocks.OAK_LEAVES.defaultBlockState();
                    case 4 -> Blocks.STONE_SLAB.defaultBlockState();
                    case 5 -> Blocks.WATER.defaultBlockState();
                    default -> Blocks.STONE.defaultBlockState();
                };
            }
            if (mode == 1 && p.getY() == height()) {
                return switch (Math.floorMod(x + z * 5, 7)) {
                    case 0 -> Blocks.DANDELION.defaultBlockState();
                    case 1 -> Blocks.SNOW.defaultBlockState();
                    case 2 -> Blocks.SHORT_GRASS.defaultBlockState();
                    default -> Blocks.SPRUCE_LEAVES.defaultBlockState();
                };
            }
            if (mode == 2 && (x & 15) + 16 * (z & 15) != 15 || mode == 3) {
                return Blocks.OAK_LEAVES.defaultBlockState();
            }
            return Blocks.AIR.defaultBlockState();
        }

        CompoundTag place(long seed, BlockPos spawn) {
            var random = RandomSource.create(seed);
            boolean accepted = new BonusChestFeature().place(world, null, random, spawn);
            var row = new CompoundTag();
            row.putLong("seed", seed);
            row.putInt("mode", mode);
            row.putIntArray("spawn", new int[]{spawn.getX(), spawn.getY(), spawn.getZ()});
            row.putBoolean("accepted", accepted);
            row.putIntArray("columns", columns.stream().mapToInt(Integer::intValue).toArray());
            row.putIntArray("writes", writes.stream().mapToInt(Integer::intValue).toArray());
            if (chest != null) {
                row.putString("table", chest.getLootTable().identifier().toString());
                row.putLong("loot", chest.getLootTableSeed());
            }
            row.putLong("next", random.nextLong());
            return row;
        }
    }
}
