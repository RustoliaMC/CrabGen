// Stock 26.4 top-layer freeze/snow over synthetic columns and real carved terrain.
// Compile alongside DecorationVectors.java and TerrainVectors.java.
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.feature.SnowAndFreezeFeature;

class FreezeVectors {
    private record Column(int height, Holder<Biome> biome, BlockState[] states, int[] lights) {
        int layer(BlockPos at) {
            return at.getY() - height + 1;
        }
    }

    private final Column[] columns = new Column[256];
    private final ArrayList<String> writes = new ArrayList<>();
    private final WorldGenLevel world;
    private final BufferedWriter out;
    private int x0, z0;

    FreezeVectors(BufferedWriter out) {
        this.out = out;
        world = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[] {WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getSeaLevel" -> 63;
                    case "getHeight" -> {
                        if (args == null) yield 384;
                        if (args[0] != Heightmap.Types.MOTION_BLOCKING) throw new AssertionError(args[0]);
                        yield column((int)args[1], (int)args[2]).height;
                    }
                    case "getBiome" -> {
                        var pos = (BlockPos)args[0];
                        var col = column(pos);
                        if (pos.getY() != col.height) throw new AssertionError(pos);
                        yield col.biome;
                    }
                    case "getBrightness" -> {
                        if (args[0] != LightLayer.BLOCK) throw new AssertionError(args[0]);
                        var pos = (BlockPos)args[1];
                        var col = column(pos);
                        yield col.lights[col.layer(pos)];
                    }
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "getBlockEntity" -> null;
                    case "setBlock" -> {
                        var pos = (BlockPos)args[0];
                        var value = (BlockState)args[1];
                        if ((int)args[2] != 2) throw new AssertionError("Unexpected write flags");
                        var col = column(pos);
                        col.states[col.layer(pos)] = value;
                        writes.add(pos.getX() + " " + pos.getY() + " " + pos.getZ() + " " + Block.getId(value));
                        yield true;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private Column column(int x, int z) {
        if (x < x0 || x > x0 + 15 || z < z0 || z > z0 + 15) throw new AssertionError("Outside test square");
        return columns[(x - x0) * 16 + (z - z0)];
    }

    private Column column(BlockPos at) {
        return column(at.getX(), at.getZ());
    }

    private BlockState read(BlockPos at) {
        var col = column(at);
        return col.states[col.layer(at)];
    }

    private void run(String name, int x, int z) throws IOException {
        x0 = x;
        z0 = z;
        writes.clear();
        out.write(name + " " + x + " " + z + "\n");
        for (var col : columns) {
            out.write(col.height + " " + col.biome.unwrapKey().orElseThrow().identifier()
                    + " " + Block.getId(col.states[0]) + " " + Block.getId(col.states[1])
                    + " " + col.lights[0] + " " + col.lights[1] + "\n");
        }
        if (!new SnowAndFreezeFeature().place(world, null, null, new BlockPos(x, -64, z))) {
            throw new AssertionError("Unexpected feature failure");
        }
        out.write(writes.size() + "\n");
        for (var write : writes) out.write(write + "\n");
    }

    private void synthetic(RegistryAccess.Frozen registry) throws IOException {
        var biomes = registry.lookupOrThrow(Registries.BIOME);
        var cold = biomes.getOrThrow(Biomes.SNOWY_PLAINS);
        var air = Blocks.AIR.defaultBlockState();
        var grass = Blocks.GRASS_BLOCK.defaultBlockState();
        int size = Block.BLOCK_STATE_REGISTRY.size();
        for (int start = 0; start < size; start += 256) {
            for (int i = 0; i < 256; ++i) {
                var state = start + i < size ? Block.stateById(start + i) : air;
                columns[i] = new Column(63, cold, new BlockState[]{state, air}, new int[]{0, 0});
            }
            run("floor-" + start, -16, 32);
            for (int i = 0; i < 256; ++i) {
                var state = start + i < size ? Block.stateById(start + i) : air;
                columns[i] = new Column(63, cold, new BlockState[]{grass, state}, new int[]{0, 0});
            }
            run("surface-" + start, -16, 32);
        }
        // Light cutoff, build limits and altitude-dependent temperatures.
        for (var key : java.util.List.of(Biomes.SNOWY_PLAINS, Biomes.FROZEN_OCEAN, Biomes.TAIGA,
                Biomes.WINDSWEPT_HILLS, Biomes.DESERT)) {
            var biome = biomes.getOrThrow(key);
            int[] heights = {-64, -63, 63, 80, 81, 119, 120, 121, 155, 159, 160, 161, 199, 280, 319, 320};
            for (int i = 0; i < 256; ++i) {
                int y = heights[i / 16];
                var floor = y == -64 ? Blocks.VOID_AIR.defaultBlockState()
                        : (i % 2 == 0 ? grass : Blocks.WATER.defaultBlockState());
                int light = new int[]{0, 9, 10, 15}[(i / 2) % 4];
                columns[i] = new Column(y, biome, new BlockState[]{floor, air}, new int[]{light, light});
            }
            run("limits-" + key.identifier(), -1136, -8);
        }
    }

    private void terrain(RegistryAccess.Frozen registry) throws Exception {
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var height = LevelHeightAccessor.create(-64, 384);
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        for (int[] sample : new int[][] {
                {172, 7, -8}, {225, 2, -4}, {12345, 1024, 1024}, {0, -2, 0},
                {12345, 4449, 7185}, {12345, -7028, -10897}, {12345, 11348, -7881},
                {12345, -11305, 4147}, {12345, 534, 1638}, {12345, 10786, 7296},
                {12345, 11072, 3705}, {12345, 1693, 3635}, {12345, -8972, 1849},
                {12345, -12144, 10823}, {12345, -672, 8183}, {12345, -4065, 1227},
                {12345, 456, -10294}, {12345, -2544, -4951}, {12345, 8913, -12040},
                {12345, -4119, -6503}, {12345, -7653, -7876}
        }) {
            var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), sample[0], profile.value());
            var pos = new ChunkPos(sample[1], sample[2]);
            var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
            TerrainVectors.materialize(state, generator, create, chunk, true);
            Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
            for (int i = 0; i < 256; ++i) {
                int x = pos.getMinBlockX() + i / 16;
                int z = pos.getMinBlockZ() + i % 16;
                int y = 1 + chunk.getHeight(Heightmap.Types.MOTION_BLOCKING, x, z);
                var top = new BlockPos(x, y, z);
                columns[i] = new Column(y, chunk.getBiome(x, y, z),
                        new BlockState[]{chunk.getBlockState(top.below()), chunk.getBlockState(top)}, new int[]{0, 0});
            }
            run("terrain-" + sample[0], pos.getMinBlockX(), pos.getMinBlockZ());
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        var registry = DecorationVectors.loadRegistries();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            var probe = new FreezeVectors(out);
            probe.synthetic(registry);
            probe.terrain(registry);
        }
    }
}
