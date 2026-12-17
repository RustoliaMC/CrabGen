// Java Edition 26.4 configured coal and diamond fossils. Usage: FossilVectors NEW_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.Map;
import java.util.Optional;

import it.unimi.dsi.fastutil.ints.IntArrayList;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.ticks.BlackholeTickAccess;

class FossilVectors {
    public static void main(String[] args) {
        try {
            run(args);
        } catch (Exception | AssertionError e) {
            e.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    static void run(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "fossil-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var registry = server.registryAccess();
            var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                    .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
            var source = MultiNoiseBiomeSource.createFromPreset(preset);
            var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
            var generator = new NoiseBasedChunkGenerator(source, settings);
            var noises = registry.lookupOrThrow(Registries.NOISE);
            var noise = settings.value().noiseSettings();
            var height = LevelHeightAccessor.create(noise.minY(), noise.height());
            var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
            var state = RandomState.createForTesting(noises, 12345L, settings.value());
            var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                    RandomState.class, DensityVolume.class, ContextMap.class);
            create.setAccessible(true);
            var terrain = new HashMap<ChunkPos, ProtoChunk>();
            java.util.function.Function<ChunkPos, ProtoChunk> materialize = pos -> {
                try {
                    var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                    TerrainVectors.materialize(state, generator, create, chunk, true);
                    Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
                    return chunk;
                } catch (Exception e) {
                    throw new IllegalStateException(e);
                }
            };
            var rows = new ListTag();
            for (var name : new String[]{"fossil_coal", "fossil_diamonds"}) {
                var feature = registry.lookupOrThrow(Registries.FEATURE).getOrThrow(
                        ResourceKey.create(Registries.FEATURE, Identifier.withDefaultNamespace(name))).value();
                for (int i = 0; i < 256; ++i) {
                    long seed = i * 0x9e3779b97f4a7c15L;
                    var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                    int mode = i < 32 ? -1 : i % 8;
                    int y = name.equals("fossil_coal") ? i % 4 == 0 ? 319 : i % 111 : -64 + i % 57;
                    var at = mode == -1 ? new BlockPos(-1184976 * 16 + i, y, 970253 * 16 + i % 16)
                            : new BlockPos(i % 2 == 0 ? 0 : -i, y, i % 3 == 0 ? -1 : i * 16);
                    var capture = new Capture(server, mode, pos -> terrain.computeIfAbsent(pos, materialize));
                    var result = new CompoundTag();
                    result.putString("id", "minecraft:" + name);
                    result.putLong("seed", seed);
                    result.putInt("mode", mode);
                    result.putIntArray("at", new int[]{at.getX(), at.getY(), at.getZ()});
                    result.putBoolean("success", feature.place(capture.level, generator, random, at));
                    result.putInt("draws", random.getCount());
                    result.putLong("next", random.nextLong());
                    result.putIntArray("initial", capture.initial.toIntArray());
                    result.putIntArray("events", capture.events.toIntArray());
                    rows.add(result);
                }
            }
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    static final class Capture {
        final IntArrayList initial = new IntArrayList();
        final IntArrayList events = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final WorldGenLevel level;
        final int mode;
        final java.util.function.Function<ChunkPos, ProtoChunk> terrain;

        Capture(GameTestServer server, int mode, java.util.function.Function<ChunkPos, ProtoChunk> terrain) {
            this.mode = mode;
            this.terrain = terrain;
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getHeight" -> {
                            if (args == null) yield 384;
                            if (args[0] != Heightmap.Types.OCEAN_FLOOR_WG) throw new AssertionError(args[0]);
                            int x = (int) args[1], z = (int) args[2];
                            var chunk = mode == -1 ? terrain.apply(new ChunkPos(x >> 4, z >> 4)) : null;
                            int value = chunk != null ? 1 + chunk.getHeight(Heightmap.Types.OCEAN_FLOOR, x & 15, z & 15)
                                    : 54 + Math.floorMod(x + 3 * z, 23);
                            event(-1, new BlockPos(x, value, z), 0);
                            yield value;
                        }
                        case "getSeaLevel" -> 63;
                        case "getLevel" -> server.overworld();
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "getRandom" -> server.overworld().getRandom();
                        case "getServer" -> server;
                        case "isClientSide" -> false;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        case "getBlockTicks", "getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(Block.getId(state), p, 0);
                            blocks.put(p, state);
                            yield true;
                        }
                        case "scheduleTick" -> {
                            int code;
                            if (args[1] == Fluids.WATER) code = -2;
                            else if (args[1] == Fluids.LAVA) code = -4;
                            else if (args[1] instanceof Block block) code = -5 - Block.getId(block.defaultBlockState());
                            else throw new AssertionError(args[1]);
                            event(code, (BlockPos) args[0], (int) args[2]);
                            yield null;
                        }
                        case "updateNeighborsAt" -> {
                            var p = (BlockPos) args[0];
                            event(-3, p, Block.getId(read(p)));
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        private BlockState read(BlockPos p) {
            var state = blocks.get(p);
            if (state != null) return state;
            int h = p.getX() * 13 + p.getY() + p.getZ() * 11;
            Block fill = switch (mode) {
                case -1 -> null;
                case 0 -> Blocks.STONE;
                case 1 -> Blocks.AIR;
                case 2 -> Blocks.WATER;
                case 3 -> Blocks.LAVA;
                case 4 -> Blocks.BEDROCK;
                case 5 -> (h & 1) == 0 ? Blocks.CAVE_AIR : Blocks.SAND;
                case 6 -> (h & 3) == 0 ? Blocks.SPAWNER : Blocks.GRAVEL;
                default -> (h & 1) == 0 ? Blocks.DEEPSLATE : Blocks.WATER;
            };
            state = fill != null ? fill.defaultBlockState()
                    : terrain.apply(ChunkPos.containing(p)).getBlockState(p);
            blocks.put(p.immutable(), state);
            initial.add(Block.getId(state));
            initial.add(p.getX());
            initial.add(p.getY());
            initial.add(p.getZ());
            return state;
        }

        private void event(int code, BlockPos p, int value) {
            events.add(code);
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
            events.add(value);
        }
    }
}
