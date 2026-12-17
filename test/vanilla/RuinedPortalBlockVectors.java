// Unmodified Java Edition 26.4 ruined portal placement on a controlled level.
// Usage: RuinedPortalBlockVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

import it.unimi.dsi.fastutil.ints.IntArrayList;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.ticks.BlackholeTickAccess;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.storage.LevelStorageSource;

class RuinedPortalBlockVectors {
    public static void main(String[] args) {
        // The stock game test runtime leaves non-daemon worker threads.
        // Close all local resources before ending this standalone JVM.
        try {
            run(args);
        } catch (Exception | AssertionError failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    private static void run(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "portal-blocks-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Construct an actual ServerLevel for block entity creation. No game
            // tests run and this process never enters the server tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var registry = server.registryAccess();
            var templates = server.getStructureTemplateManager();
            var rows = new ListTag();
            PortalVectors.sample(registry, templates, rows, 12345L, 1000);
            PortalVectors.sample(registry, templates, rows, 0L, -24);
            var serialization = new StructurePieceSerializationContext(registry, templates);
            var generator = server.overworld().getChunkSource().getGenerator();
            var height = LevelHeightAccessor.create(-64, 384);
            var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
            var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
            writable.setAccessible(true);
            var structures = registry.lookupOrThrow(Registries.STRUCTURE);
            for (var record : rows) {
                var row = (CompoundTag) record;
                if (!row.contains("winner")) continue;
                var name = Identifier.parse(row.getStringOr("winner", ""));
                var structure = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE, name)).value();
                var saved = row.getCompoundOrEmpty("tag");
                var owner = new ChunkPos(row.getIntOr("x", 0), row.getIntOr("z", 0));
                long seed = row.getLongOr("seed", 0);
                var start = StructureStart.load(serialization, saved, seed, structure);
                if (start == null || !saved.equals(start.createTag(serialization, owner))) {
                    throw new AssertionError("load changed start");
                }
                var box = start.getBoundingBox();
                int index = 0;
                for (var other : structures) {
                    if (other == structure) break;
                    if (other.step() == structure.step()) ++index;
                }
                var targets = new ListTag();
                row.put("targets", targets);
                var capture = new Capture(server, box.minY());
                for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                    for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                        var pos = new ChunkPos(x, z);
                        var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                        var clip = (BoundingBox) writable.invoke(null, chunk);
                        var random = new CountedRandom();
                        long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                        random.setFeatureSeed(decoration, index, structure.step().ordinal());
                        random.draws.clear();
                        capture.random = random;
                        start.placeInChunk(capture.level, null, generator, random, clip, pos);
                        var target = capture.finish();
                        target.putInt("x", x);
                        target.putInt("z", z);
                        targets.add(target);
                    }
                }
                if (!saved.equals(start.createTag(serialization, owner))) throw new AssertionError("changed start");
            }
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static class CountedRandom extends WorldgenRandom {
        final IntArrayList draws = new IntArrayList();

        CountedRandom() {
            super(new XoroshiroRandomSource(0L));
        }

        @Override public int next(int bits) {
            int value = super.next(bits);
            draws.add(bits);
            draws.add(value);
            return value;
        }
    }

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final WorldGenLevel level;
        final int base;
        ListTag entities = new ListTag();
        CountedRandom random;

        Capture(GameTestServer server, int base) {
            this.base = base;
            var registry = server.registryAccess();
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getSeaLevel" -> 63;
                        case "getLevel" -> server.overworld();
                        case "getRandom" -> server.overworld().getRandom();
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "dimensionType" -> server.overworld().dimensionType();
                        case "isClientSide" -> false;
                        case "registryAccess" -> registry;
                        case "enabledFeatures" -> FeatureFlags.DEFAULT_FLAGS;
                        case "getBlockTicks", "getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getHeight" -> {
                            if (args == null) yield 384;
                            int x = (int) args[1];
                            int z = (int) args[2];
                            boolean ocean = args[0] == Heightmap.Types.OCEAN_FLOOR_WG;
                            if (!ocean && args[0] != Heightmap.Types.WORLD_SURFACE_WG) throw new AssertionError(args[0]);
                            int y = surface(x, z) + (ocean ? 0 : 1);
                            event(new BlockPos(x, y, z), ocean ? -7 : -8, 0);
                            yield y;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock", "setBlockAndUpdate" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(p, Block.getId(state), args.length == 2 ? 3 : (int) args[2]);
                            blocks.put(p, state);
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            var state = read(p);
                            event(p, -4, Block.getId(state));
                            if (!(state.getBlock() instanceof EntityBlock block)) yield null;
                            var actual = block.newBlockEntity(p, state);
                            yield TrialBlockVectors.recorder(registry, entities, actual);
                        }
                        case "updateNeighborsAt" -> {
                            var p = (BlockPos) args[0];
                            event(p, -6, Block.getId(read(p)));
                            yield null;
                        }
                        case "scheduleTick" -> {
                            int code;
                            if (args[1] == Fluids.WATER) code = -1;
                            else if (args[1] == Fluids.LAVA) code = -2;
                            else if (args[1] instanceof Block block) code = -10 - Block.getId(block.defaultBlockState());
                            else throw new AssertionError(args[1]);
                            event((BlockPos) args[0], code, (int) args[2]);
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        int surface(int x, int z) {
            return base + Math.floorMod(3 * x + 5 * z, 9) - 3;
        }

        private BlockState read(BlockPos p) {
            var written = blocks.get(p);
            if (written != null) return written;
            int x = p.getX(), y = p.getY(), z = p.getZ();
            if (y > base + 4) return Blocks.AIR.defaultBlockState();
            return switch (Math.floorMod(7 * x + 11 * y + 13 * z, 37)) {
                case 0 -> Blocks.BEDROCK.defaultBlockState();
                case 1 -> Blocks.OBSIDIAN.defaultBlockState();
                case 2 -> Blocks.CAVE_AIR.defaultBlockState();
                case 3, 4 -> Blocks.WATER.defaultBlockState();
                case 5, 6 -> Blocks.LAVA.defaultBlockState();
                case 7 -> Blocks.SAND.defaultBlockState();
                default -> (y < surface(x, z) ? Blocks.STONE : Blocks.AIR).defaultBlockState();
            };
        }

        private void event(BlockPos p, int code, int argument) {
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
            events.add(code);
            events.add(argument);
            events.add(random.draws.size() / 2);
        }

        CompoundTag finish() {
            var result = new CompoundTag();
            result.putIntArray("events", events.toIntArray());
            events.clear();
            result.put("entities", entities);
            entities = new ListTag();
            result.putIntArray("draws", random.draws.toIntArray());
            result.putLong("next", random.nextLong());
            return result;
        }
    }
}
