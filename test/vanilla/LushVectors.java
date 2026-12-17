// Java Edition 26.4 controlled vegetation patches and root systems.
// Compile with BranchVectors.java, then pass a new transcript filename.
import com.mojang.serialization.MapCodec;
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.function.Predicate;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.Feature;
import net.minecraft.world.level.levelgen.feature.RootSystemFeature;
import net.minecraft.world.level.levelgen.placement.PlacedFeature;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;

class LushVectors {
    private static final List<String> IDS = List.of("moss_patch", "moss_patch_ceiling", "pale_moss_patch",
            "clay_with_dripleaves", "clay_pool_with_dripleaves", "rooted_azalea_tree", "rooted_sulfur_spring");
    private final StringBuilder trace = new StringBuilder();
    private final Map<BlockPos, BlockState> overlay = new HashMap<>();
    private final WorldGenLevel world;
    private RandomSource region;
    private BlockPos origin;
    private int profile;
    private boolean ceiling;
    private boolean root;

    private int cap() {
        return switch (profile) {
            case 7 -> 101;
            case 8 -> 185;
            case 9 -> 2;
            default -> 7;
        };
    }

    private Block roots(int x, int y, int z) {
        int r = Math.max(Math.abs(x),Math.abs(z));
        if (y <= 0) return profile == 1 ? Blocks.WATER : Blocks.CAVE_AIR;
        if (profile == 2 && y == 1) return Blocks.CAVE_AIR;
        if (profile == 4 && r >= 8) return Blocks.AIR;
        if (profile == 5 && y == 3 && r == 1) return Blocks.AIR;
        if (profile == 6 && y == 2) return Blocks.BEDROCK;
        int cap = cap();
        if (y < cap) return Blocks.STONE;
        if (y == cap) return switch (profile) {
            case 3 -> Blocks.LAVA;
            case 10 -> Blocks.STONE;
            case 11 -> Blocks.POWDER_SNOW;
            default -> Blocks.GRASS_BLOCK;
        };
        if (profile == 12 && y == cap+1) return Blocks.WATER;
        if (profile == 13 && y == cap+2) return Blocks.WATER;
        if (profile == 14 && y == cap+5 && r == 1) return Blocks.STONE;
        if (profile == 15 && r >= 8) return Blocks.STONE;
        return Blocks.AIR;
    }

    private Block ground(int x, int y, int z) {
        int r = Math.max(Math.abs(x),Math.abs(z));
        int edge = switch (profile) {
            case 1 -> Math.floorMod(x+2*z, 5)-2;
            case 2 -> Math.min(5, r);
            case 3 -> -4;
            case 4 -> 4;
            case 5 -> Math.floorMod(x-z, 7) == 0 ? -6 : 0;
            case 6 -> -7;
            default -> 0;
        };
        if (y >= edge) {
            if (profile == 7 && y == 0) return Blocks.WATER;
            if (profile == 8 && y == 1) return Blocks.STONE;
            return profile == 9 ? Blocks.CAVE_AIR : Blocks.AIR;
        }
        return switch (profile) {
            case 9 -> Blocks.GRAVEL;
            case 10 -> r <= 2 ? Blocks.CLAY : Blocks.DIRT;
            case 11 -> r < 4 ? Blocks.MOSS_BLOCK : Blocks.SAND;
            case 12 -> y == -1 ? Blocks.STONE : Blocks.BEDROCK;
            case 13 -> (x+z)%2 == 0 ? Blocks.STONE : Blocks.OAK_LEAVES;
            case 14 -> (x+z)%3 == 0 ? Blocks.STONE : Blocks.GLASS;
            case 15 -> (x-z)%3 == 0 ? Blocks.DEEPSLATE : Blocks.COBBLESTONE_STAIRS;
            default -> Blocks.STONE;
        };
    }

    private BlockState read(BlockPos pos) {
        var changed = overlay.get(pos);
        if (changed != null) return changed;
        if (pos.getY() < -64 || pos.getY() > 319) return Blocks.VOID_AIR.defaultBlockState();
        int x = pos.getX()-origin.getX(), y = pos.getY()-origin.getY(), z = pos.getZ()-origin.getZ();
        return (root ? roots(x,y,z) : ground(x,ceiling ? -y : y,z)).defaultBlockState();
    }

    private void event(String kind, BlockPos pos) {
        trace.append(kind).append(' ').append(pos.getX()).append(' ').append(pos.getY())
                .append(' ').append(pos.getZ());
    }

    @SuppressWarnings("unchecked")
    private LushVectors() {
        world = (WorldGenLevel)Proxy.newProxyInstance(LushVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy,method,args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> {
                        if (args == null) yield 384;
                        if (args[0] != Heightmap.Types.WORLD_SURFACE) throw new AssertionError(args[0]);
                        yield origin.getY() + cap() + (profile >= 12 ? 6 : 1);
                    }
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "isStateAtPosition" -> ((Predicate<BlockState>)args[1]).test(read((BlockPos)args[0]));
                    case "isFluidAtPosition" -> ((Predicate<FluidState>)args[1]).test(read((BlockPos)args[0]).getFluidState());
                    case "getRandom" -> region;
                    case "setBlock" -> {
                        var pos = (BlockPos)args[0];
                        var value = (BlockState)args[1];
                        event("write",pos);
                        trace.append(' ').append(Block.getId(value)).append(' ').append((int)args[2]).append('\n');
                        yield overlay.put(pos.immutable(),value) != value;
                    }
                    case "scheduleTick" -> {
                        var pos = (BlockPos)args[0];
                        if (args[1] instanceof Block block) {
                            event("block",pos);
                            trace.append(' ').append(Block.getId(block.defaultBlockState()));
                        } else if (args[1] == Fluids.WATER) event("water",pos);
                        else throw new AssertionError(args[1]);
                        trace.append(' ').append((int)args[2]).append('\n');
                        yield null;
                    }
                    default -> InvocationHandler.invokeDefault(proxy,method,args);
                });
    }

    // The sulfur child needs structure templates. Exercise its parent with
    // one controlled draw and return value, keeping all root logic stock.
    private Feature sulfur(RootSystemFeature f) {
        Feature child = new Feature() {
            public MapCodec<? extends Feature> codec() { throw new UnsupportedOperationException(); }
            public boolean place(WorldGenLevel w, ChunkGenerator g, RandomSource rng, BlockPos at) {
                int value = rng.nextInt();
                event("sulfur",at);
                trace.append(' ').append(value).append('\n');
                return value < 0;
            }
        };
        var placed = Holder.direct(new PlacedFeature(Holder.direct(child), List.of()));
        return new RootSystemFeature(placed, f.requiredVerticalSpaceForTree(), f.levelTestDistance(),
                f.maxLevelDeviation(), f.rootRadius(), f.rootReplaceable(), f.rootStateProvider(),
                f.rootPlacementAttempts(), f.rootColumnMaxHeight(), f.hangingRootRadius(),
                f.hangingRootsVerticalSpan(), f.hangingRootStateProvider(), f.hangingRootPlacementAttempts(),
                f.allowedVerticalWaterForTree(), f.allowedTreePosition());
    }

    private void run(BufferedWriter out, NoiseBasedChunkGenerator generator, Feature feature, String id)
            throws IOException {
        ceiling = id.endsWith("ceiling");
        root = feature instanceof RootSystemFeature;
        if (id.endsWith("sulfur_spring")) feature = sulfur((RootSystemFeature)feature);
        for (int i=0; i<128; ++i) {
            profile = i%16;
            int x = switch (i/16) {
                case 0 -> -17;
                case 1 -> 16;
                case 2 -> 0;
                case 3 -> -29999967;
                default -> i*235711;
            };
            int y = switch (i/16) {
                case 4 -> -63;
                case 5 -> 318;
                default -> 64;
            };
            int z = i%3 == 0 ? 29999967 : i%3 == 1 ? -1 : i*179;
            origin = new BlockPos(x,y,z);
            long seed = id.hashCode() ^ (0x9e3779b97f4a7c15L * i);
            var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
            region = new XoroshiroRandomSource(~seed);
            trace.setLength(0);
            overlay.clear();
            out.write("attempt " + id + " " + profile + " " + seed + " " + x + " " + y + " " + z + "\n");
            boolean success = feature.place(world,generator,random,origin);
            out.append(trace);
            out.write("end " + success + " " + random.getCount() + " " + random.nextLong()
                    + " " + region.nextLong() + "\n");
        }
    }

    // x and z change together, forcing repeated collisions at capacity 64.
    private static void checkOrder() {
        int[] pattern = {4,16,8,12,3,15,5,14,7,10,0,1,6,2,9,13,11};
        var expected = List.of(
                List.of(3,0,1,2,4,5,6,7,8,9,10,11,12,13,14,15,16),
                List.of(13,16,15,14,12,11,10,9,8,7,6,5,4,3,2,1,0),
                List.of(8,4,16,12,3,2,15,5,14,13,7,6,10,11,9,0,1),
                List.of(5,3,15,13,7,11,9,1,8,4,16,12,2,14,6,10,0));
        for (int trial = 0; trial < expected.size(); trial++) {
            var set = new HashSet<BlockPos>();
            for (int j = 0; j < pattern.length; j++) {
                int x = trial == 0 ? j : trial == 1 ? 16-j : pattern[j];
                set.add(new BlockPos(x,63,300-x));
            }
            if (trial == 3) {
                for (int i = 0; i < 33; i++) set.add(new BlockPos(90+i,0,318+i));
            }
            var order = set.stream().filter(p -> p.getY() == 63).map(BlockPos::getX).toList();
            if (!order.equals(expected.get(trial))) throw new AssertionError(order);
        }
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected NEW_OUTPUT_FILE");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        checkOrder();
        var registry = BranchVectors.loadRegistries();
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(source,settings);
        var probe = new LushVectors();
        var nodes = BranchVectors.collect(source).originals();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (String name : IDS) {
                String key = "minecraft:" + name;
                probe.run(out,generator,nodes.get(key),key);
            }
        }
    }
}
