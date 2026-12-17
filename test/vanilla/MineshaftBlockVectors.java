// Unmodified Java Edition 26.4 mineshaft placement into a controlled level.
// Usage: MineshaftBlockVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.List;
import java.util.Optional;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.tags.BlockTags;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.entity.vehicle.minecart.MinecartChest;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.FallingBlock;
import net.minecraft.world.level.block.SupportType;
import net.minecraft.world.level.block.entity.SpawnerBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.storage.LevelStorageSource;

class MineshaftBlockVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "mine-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Construct an actual ServerLevel for stock cart creation. No game
            // tests run and this process never enters the server tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            sample(server, rows, 12345L, List.of(new ChunkPos(1016, 1014), new ChunkPos(-375823, 1611193)));
            sample(server, rows, 0L, List.of(new ChunkPos(12, -13), new ChunkPos(54935, 1561164)));
            var root = new CompoundTag();
            root.put("rows", rows);
            root.putIntArray("predicates", predicates());
            NbtIo.write(root, out);
        }
    }

    private static void sample(GameTestServer server, ListTag rows, long seed, List<ChunkPos> owners) throws Exception {
        var registry = server.registryAccess();
        var templates = server.getStructureTemplateManager();
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var noise = settings.value().noiseSettings();
        var height = LevelHeightAccessor.create(noise.minY(), noise.height());
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var biomes = MultiNoiseBiomeSource.createFromPreset(preset);
        var generator = new NoiseBasedChunkGenerator(biomes, settings);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var state = RandomState.createForTesting(noises, seed, settings.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), biomes, sets);
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var key = ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse("minecraft:mineshafts"));
        var set = sets.getOrThrow(key).value();
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        for (var owner : owners) {
            if (!set.placement().isStructureChunk(context, owner.x(), owner.z())) throw new AssertionError(owner);
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            var start = set.tryGenerateStartInChunk(generator, registry, context, owner, height,
                    templates, Level.OVERWORLD, climate);
            var box = start.getBoundingBox();
            var original = start.createTag(serialization, owner);
            var structures = registry.lookupOrThrow(Registries.STRUCTURE);
            int index = 0;
            for (var structure : structures) {
                if (structure == start.getStructure()) break;
                if (structure.step() == start.getStructure().step()) ++index;
            }
            int step = start.getStructure().step().ordinal();
            for (String mode : List.of("stone", "caves", "flood", "blocked", "terrain")) {
                var targets = new ListTag();
                var network = new CompoundTag();
                network.putLong("seed", seed);
                network.putString("mode", mode);
                network.putString("name", structures.getKey(start.getStructure()).toString());
                network.putInt("x", owner.x());
                network.putInt("z", owner.z());
                network.put("targets", targets);
                rows.add(network);
                // Retain the spawner flags of earlier targets in each traversal.
                var current = StructureStart.load(serialization, original.copy(), seed, start.getStructure());
                for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                    for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                        var pos = new ChunkPos(x, z);
                        if (!mode.equals("stone") && !mode.equals("caves") && !pos.equals(owner)) continue;
                        var capture = new Capture(server, pos, height, palettes, mode);
                        if (mode.equals("terrain")) {
                            var terrain = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                            TerrainVectors.materialize(state, generator, create, terrain, true);
                            Heightmap.primeHeightmaps(terrain, ChunkStatus.FINAL_HEIGHTMAPS);
                            capture.terrain(terrain);
                        }
                        var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                        long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                        random.setFeatureSeed(decoration, index, step);
                        int before = random.getCount();
                        var target = capture.result;
                        target.putInt("x", x);
                        target.putInt("z", z);
                        var clip = (BoundingBox) writable.invoke(null, capture);
                        current.placeInChunk(capture.level, null, generator, random, clip, pos);
                        target.putLongArray("loot", capture.loot.stream().mapToLong(Long::longValue).toArray());
                        target.putInt("draws", random.getCount() - before);
                        target.putLong("next", random.nextLong());
                        target.putIntArray("events", capture.events.stream().mapToInt(Integer::intValue).toArray());
                        var flags = new ArrayList<Integer>();
                        int childIndex = 0;
                        for (var child : current.getPieces()) {
                            if (child.createTag(serialization).getBooleanOr("hps", false)) flags.add(childIndex);
                            ++childIndex;
                        }
                        target.putIntArray("spiders", flags.stream().mapToInt(Integer::intValue).toArray());
                        targets.add(target);
                    }
                }
            }
        }
    }

    private static int[] predicates() {
        int[] flags = new int[Block.BLOCK_STATE_REGISTRY.size()];
        var empty = EmptyBlockGetter.INSTANCE;
        var origin = BlockPos.ZERO;
        var faces = new Direction[]{Direction.DOWN, Direction.UP, Direction.NORTH,
                Direction.EAST, Direction.SOUTH, Direction.WEST};
        for (var state : Block.BLOCK_STATE_REGISTRY) {
            int mask = 0;
            if (state.isSolidRender()) mask |= 1;
            if (state.getBlock() instanceof FallingBlock) mask |= 2;
            if (!state.is(BlockTags.UNSTABLE_BOTTOM_CENTER) &&
                    state.isFaceSturdy(empty, origin, Direction.DOWN, SupportType.CENTER)) mask |= 4;
            for (int i = 0; i < faces.length; ++i) {
                if (state.isFaceSturdy(empty, origin, faces[i])) mask |= 8 << i;
            }
            if (state.liquid()) mask |= 512;
            if (state.isAir()) mask |= 1024;
            flags[Block.getId(state)] = mask;
        }
        return flags;
    }

    private static final class Capture extends ProtoChunk {
        final List<Integer> events = new ArrayList<>();
        final List<Long> loot = new ArrayList<>();
        final CompoundTag result = new CompoundTag();
        final WorldGenLevel level;
        final BlockState[] blocks = new BlockState[384 * 256];
        final int[] heights = new int[256];
        ProtoChunk terrain;

        Capture(GameTestServer server, ChunkPos target, LevelHeightAccessor height,
                PalettedContainerFactory palettes, String mode) {
            super(target, UpgradeData.EMPTY, height, palettes, null);
            var biomes = server.registryAccess().lookupOrThrow(Registries.BIOME);
            var biome = biomes.getOrThrow(mode.equals("blocked") ? Biomes.DEEP_DARK : Biomes.PLAINS);
            for (int y = -64; y < 320; ++y) for (int z = 0; z < 16; ++z) for (int x = 0; x < 16; ++x) {
                var block = Blocks.STONE;
                if (mode.equals("caves") && Math.floorMod(y + 3 * x + z, 13) < 6) block = Blocks.AIR;
                if (mode.equals("flood")) block = Blocks.WATER;
                blocks[(y + 64) * 256 + z * 16 + x] = block.defaultBlockState();
            }
            java.util.Arrays.fill(heights, 320);
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getHeight" -> args == null ? 384 : heights[((int) args[2] & 15) * 16 + ((int) args[1] & 15)];
                        case "getChunk" -> this;
                        case "getLevel" -> server.overworld();
                        case "addFreshEntity" -> {
                            var cart = (MinecartChest) args[0];
                            var pos = cart.blockPosition();
                            if (cart.getX() != pos.getX() + 0.5 || cart.getY() != pos.getY() + 0.5 ||
                                    cart.getZ() != pos.getZ() + 0.5 ||
                                    !cart.getContainerLootTable().identifier().toString().equals("minecraft:chests/abandoned_mineshaft")) {
                                throw new AssertionError("Unexpected chest minecart");
                            }
                            event(-4, pos);
                            loot.add(cart.getContainerLootTableSeed());
                            yield true;
                        }
                        case "getBiome" -> {
                            var p = (BlockPos) args[0];
                            var actual = terrain == null ? biome : terrain.getBiome(p.getX(), p.getY(), p.getZ());
                            if (terrain != null) result.putString("biome" + index(p), actual.unwrapKey().orElseThrow().identifier().toString());
                            yield actual;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock" -> {
                            var p = (BlockPos) args[0];
                            var state = (BlockState) args[1];
                            if ((int) args[2] != 2) throw new AssertionError("Unexpected block flags");
                            blocks[index(p)] = state;
                            event(Block.getId(state), p);
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            if (!read(p).is(Blocks.SPAWNER)) throw new AssertionError(p);
                            event(-2, p);
                            yield new SpawnerBlockEntity(p.immutable(), read(p));
                        }
                        case "scheduleTick" -> {
                            event(-3, (BlockPos) args[0]);
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        void terrain(ProtoChunk source) {
            terrain = source;
            int[] ids = new int[blocks.length];
            for (int y = -64; y < 320; ++y) for (int z = 0; z < 16; ++z) for (int x = 0; x < 16; ++x) {
                var p = new BlockPos(getPos().getBlockX(x), y, getPos().getBlockZ(z));
                int i = index(p);
                blocks[i]=source.getBlockState(p);
                ids[i]=Block.getId(blocks[i]);
                if (y == -64) heights[z * 16 + x]=1 + source.getHeight(Heightmap.Types.OCEAN_FLOOR, x, z);
            }
            result.putIntArray("blocks", ids);
            result.putIntArray("heights", heights);
        }

        private int index(BlockPos p) {
            if (p.getX() >> 4 != getPos().x() || p.getZ() >> 4 != getPos().z()) throw new AssertionError(p);
            return (p.getY() + 64) * 256 + (p.getZ() & 15) * 16 + (p.getX() & 15);
        }

        private BlockState read(BlockPos p) {
            if (p.getY() < -64 || p.getY() >= 320) return Blocks.VOID_AIR.defaultBlockState();
            return blocks[index(p)];
        }

        private void event(int code, BlockPos p) {
            events.add(code);
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
        }

        @Override public void markPosForPostProcessing(BlockPos p) { event(-1, p); }
    }
}
