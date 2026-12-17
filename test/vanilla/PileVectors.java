// Stock Java Edition 26.4 block-pile placements on mutable village-like ground.
// Compile with BranchVectors.java for the shared vanilla registry bootstrap.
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
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;

class PileVectors {
    private final Map<BlockPos, BlockState> changed = new HashMap<>();
    private final StringBuilder trace = new StringBuilder();
    private final WorldGenLevel world;
    private final BlockPos origin;
    private final String ground;

    PileVectors(BlockPos origin, String ground) {
        this.origin = origin;
        this.ground = ground;
        world = (WorldGenLevel) Proxy.newProxyInstance(PileVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
            case "getMinY" -> -64;
            case "getHeight" -> 384;
            case "getBlockState" -> read((BlockPos) args[0]);
            case "setBlock" -> {
                if ((int) args[2] != 260) throw new AssertionError("unexpected pile flags");
                var pos = ((BlockPos) args[0]).immutable();
                var state = (BlockState) args[1];
                if (pos.getY() < -64 || pos.getY() > 319) yield false;
                record("write", pos, state);
                yield changed.put(pos, state) != state;
            }
            default -> InvocationHandler.invokeDefault(proxy, method, args);
        });
    }

    private void record(String event, BlockPos pos, BlockState state) {
        trace.append(event).append(' ').append(pos.getX()).append(' ').append(pos.getY())
             .append(' ').append(pos.getZ()).append(' ').append(Block.getId(state)).append('\n');
    }

    private BlockState read(BlockPos pos) {
        BlockState state = changed.get(pos);
        if (state == null) state = initial(pos).defaultBlockState();
        record("read", pos, state);
        return state;
    }

    private Block initial(BlockPos pos) {
        if (pos.getY() < -64 || pos.getY() > 319) return Blocks.VOID_AIR;
        int band = Math.floorMod(pos.getX() + 3 * pos.getZ(), 8);
        int dy = pos.getY() - origin.getY();
        if (dy >= 0) {
            if (ground.equals("blocked")) return Blocks.PACKED_ICE;
            if (ground.equals("mixed") && dy == 0) {
                return switch (band) {
                    case 0 -> Blocks.WATER;
                    case 1 -> Blocks.FERN;
                    case 2 -> Blocks.SNOW;
                    case 3 -> Blocks.CAVE_AIR;
                    case 4 -> Blocks.DIRT_PATH;
                    default -> Blocks.AIR;
                };
            }
            return Blocks.AIR;
        }
        return switch (ground) {
            case "path" -> Blocks.DIRT_PATH;
            case "powder" -> Blocks.POWDER_SNOW;
            case "leaves" -> Blocks.SPRUCE_LEAVES;
            case "mixed" -> band < 4 ? Blocks.DIRT_PATH : Blocks.GRASS_BLOCK;
            case "gaps" -> band < 3 ? Blocks.AIR : Blocks.SNOW_BLOCK;
            default -> Blocks.STONE;
        };
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var access = BranchVectors.loadRegistries();
        var preset = access.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var profile = access.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        var registry = access.lookupOrThrow(Registries.PLACED_FEATURE);
        int index = 0;
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (String id : List.of("pile_hay", "pile_ice", "pile_melon", "pile_pumpkin", "pile_snow")) {
                var feature = registry.listElements()
                        .filter(e -> e.key().identifier().toString().equals("minecraft:" + id))
                        .findFirst().orElseThrow().value();
                for (String mode : List.of("stone", "path", "powder", "leaves", "blocked", "mixed", "gaps")) {
                    for (int y : new int[]{-64, -60, -59, -1, 64, 115, 318, 319}) {
                        for (int n = 0; n < 12; n++) {
                            long seed = 12345L ^ (0x9e3779b97f4a7c15L * index);
                            int prior = index++ % 17;
                            int x = n % 2 == 0 ? 16384 + n : -n;
                            int z = n % 3 == 0 ? -17 : 29999967 - n;
                            var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                            for (int i = 0; i < prior; i++) random.nextInt();
                            var region = new PileVectors(new BlockPos(x, y, z), mode);
                            out.write("attempt minecraft:" + id + " " + mode + " " + seed + " "
                                    + prior + " " + x + " " + y + " " + z + "\n");
                            boolean result = feature.place(region.world, generator, random, region.origin);
                            out.write(region.trace.toString());
                            out.write("end " + result + " " + random.getCount() + " " + random.nextLong() + "\n");
                        }
                    }
                }
            }
        }
    }
}
