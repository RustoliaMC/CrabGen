// Java Edition 26.4 simple_block feature vectors. Compile with BranchVectors.java.
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.Map;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.MultifaceBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.PositionalRandomFactory;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.SimpleBlockFeature;

class SimpleBlockVectors {
    private final Map<BlockPos, BlockState> changed = new HashMap<>();
    private final StringBuilder trace = new StringBuilder();
    private BlockPos origin;
    private RandomSource region;
    private int profile;
    private BlockState uniform;

    private BlockState read(BlockPos pos) {
        if (uniform != null) return uniform;
        var found = changed.get(pos);
        if (found != null) return found;
        if (pos.getY() < -64 || pos.getY() > 319) return Blocks.VOID_AIR.defaultBlockState();
        if (pos.getY() < origin.getY()) {
            return (switch (profile) {
                case 0, 1, 2, 3, 4 -> Blocks.GRASS_BLOCK;
                case 5, 6, 7 -> Blocks.CLAY;
                case 8 -> Blocks.WATER;
                case 9 -> Blocks.ICE;
                case 10 -> Blocks.AIR;
                case 11 -> Blocks.SAND;
                case 12 -> Blocks.DIRT;
                case 13 -> Blocks.MAGMA_BLOCK;
                case 14 -> Blocks.OAK_LEAVES;
                case 15 -> Blocks.MOSS_BLOCK;
                default -> Blocks.STONE;
            }).defaultBlockState();
        }
        if (pos.getX() != origin.getX() || pos.getZ() != origin.getZ()) {
            if (profile == 1 || profile == 16 || profile == 22 && pos.getZ() == origin.getZ()) {
                return Blocks.STONE.defaultBlockState();
            }
            if (profile == 7 || profile == 17) return Blocks.TUBE_CORAL_BLOCK.defaultBlockState();
        }
        boolean at = pos.equals(origin);
        return (switch (profile) {
            case 2, 12 -> at ? Blocks.AIR : Blocks.SHORT_GRASS;
            case 3, 18 -> at ? Blocks.AIR : Blocks.STONE;
            case 4, 6, 19 -> at ? Blocks.WATER : Blocks.AIR;
            case 7, 13, 17, 20 -> Blocks.WATER;
            case 10 -> Blocks.CAVE_AIR;
            case 21 -> Blocks.LAVA;
            case 23 -> Blocks.POWDER_SNOW;
            default -> Blocks.AIR;
        }).defaultBlockState();
    }

    private void event(String kind, BlockPos pos) {
        trace.append(kind).append(' ').append(pos.getX()).append(' ').append(pos.getY())
             .append(' ').append(pos.getZ());
    }

    private final WorldGenLevel world = (WorldGenLevel)Proxy.newProxyInstance(
            SimpleBlockVectors.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) ->
            switch (method.getName()) {
                case "getMinY" -> -64;
                case "getHeight" -> args == null ? 384 : 64;
                case "getBlockState" -> read((BlockPos) args[0]);
                case "getBlockEntity" -> null;
                case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                case "getRandom" -> region;
                case "setBlock" -> {
                    var pos = (BlockPos) args[0];
                    var state = (BlockState) args[1];
                    if ((int)args[2] != 2) throw new AssertionError("Unexpected update flags");
                    event("write", pos);
                    trace.append(' ').append(Block.getId(state)).append('\n');
                    yield changed.put(pos.immutable(),state) != state;
                }
                case "scheduleTick" -> {
                    event("tick", (BlockPos) args[0]);
                    trace.append(' ').append(Block.getId(((Block)args[1]).defaultBlockState()))
                         .append(' ').append((int)args[2]).append('\n');
                    yield null;
                }
                default -> InvocationHandler.invokeDefault(proxy, method, args);
            });

    private void support(BufferedWriter out) throws IOException {
        var at = BlockPos.ZERO;
        for (var state : Block.BLOCK_STATE_REGISTRY) {
            uniform = state;
            int flags = Block.canSupportCenter(world, at, Direction.UP) ? 1 : 0;
            if (Block.canSupportCenter(world, at, Direction.DOWN)) flags |= 2;
            if (Blocks.SEA_PICKLE.defaultBlockState().canSurvive(world, at)) flags |= 4;
            if (Blocks.SNOW.defaultBlockState().canSurvive(world, at)) flags |= 8;
            int i = 0;
            for (var face : Direction.Plane.HORIZONTAL) {
                if (state.isFaceSturdy(world, at, face)) flags |= 16 << i;
                if (MultifaceBlock.canAttachTo(world, face.getOpposite(), at, state)) flags |= 256 << i;
                ++i;
            }
            out.write("support " + Block.getId(state) + " " + flags + "\n");
        }
        uniform = null;
    }

    private void trial(BufferedWriter out, NoiseBasedChunkGenerator generator, PositionalRandomFactory factory,
                       String id, SimpleBlockFeature feature, int index) throws IOException {
        long seed = 1799L ^ (0x9e3779b97f4a7c15L * index);
        var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
        int x = (int) Math.floorMod(seed, 59999840L) - 29999920;
        int z = (int) Math.floorMod(Long.rotateRight(seed, 31), 59999840L) - 29999920;
        int y = switch (index / 24 % 12) {
            case 0 -> -64;
            case 1 -> 319;
            case 2 -> 318;
            case 3 -> -63;
            default -> 64;
        };
        if (index / 24 % 12 >= 8) {
            x = Math.floorMod(x, 1024) - 512;
            z = Math.floorMod(z, 1024) - 512;
        }
        origin = new BlockPos(x, y, z);
        profile = index % 24;
        region = factory.at(ChunkPos.containing(origin).getWorldPosition());
        changed.clear();
        trace.setLength(0);
        boolean result = feature.place(world, generator, random, origin);
        out.write("attempt " + id + " " + profile + " " + seed + " " + x + " " + y + " " + z + "\n");
        out.append(trace);
        out.write("end " + result + " " + random.getCount() + " " + random.nextLong()
                + " " + region.nextLong() + "\n");
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = BranchVectors.loadRegistries();
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(source, settings);
        var random = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), 42L, settings.value());
        var factory = random.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random"));
        var graph = BranchVectors.collect(source);
        var probe = new SimpleBlockVectors();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            probe.support(out);
            int trial = 0;
            for (var entry : graph.originals().entrySet()) {
                if (!(entry.getValue() instanceof SimpleBlockFeature feature)) continue;
                for (int i = 0; i < 24 * 12; i++) {
                    probe.trial(out, generator, factory, entry.getKey(), feature, trial++);
                }
            }
        }
    }
}
