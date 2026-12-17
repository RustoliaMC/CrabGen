// Java Edition 26.4 block-column placement trials. Compile with BranchVectors.java.
import java.io.BufferedWriter;
import java.io.IOException;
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
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.BlockColumnFeature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;

class ColumnVectors {
    private final Map<BlockPos,BlockState> overlay = new HashMap<>();
    private final StringBuilder trace = new StringBuilder();
    private Holder<Biome> biome;
    private BlockPos origin;
    private int profile;

    private int height(Heightmap.Types type, int x, int z) {
        return type == Heightmap.Types.OCEAN_FLOOR && wet(x,z) ? 52 : 64;
    }

    private static boolean wet(int x, int z) {
        return Math.floorMod(x + 2*z, 8) < 3;
    }

    private Block mixed(BlockPos at) {
        int y = at.getY();
        if (y >= 64) return Blocks.AIR;
        if (wet(at.getX(),at.getZ()) && y >= 52) return Blocks.WATER;
        if (y >= 51) return Blocks.SAND;
        return Math.floorMod(y, 14) == 0 ? Blocks.STONE : Blocks.CAVE_AIR;
    }

    private BlockState read(BlockPos at) {
        var found = overlay.get(at);
        if (found != null) return found;
        if (at.getY() < -64 || at.getY() > 319) return Blocks.VOID_AIR.defaultBlockState();
        int d = Math.abs(at.getY() - origin.getY());
        return (switch(profile) {
            case -1 -> mixed(at);
            case 0 -> Blocks.AIR;
            case 1 -> Blocks.CAVE_AIR;
            case 2 -> Blocks.WATER;
            case 3 -> Blocks.STONE;
            case 4 -> d == 0 ? Blocks.STONE : Blocks.AIR;
            case 5 -> d == 0 ? Blocks.KELP : Blocks.WATER;
            case 6 -> d < 2 ? Blocks.AIR : Blocks.LAVA;
            case 7 -> d < 3 ? Blocks.AIR : Blocks.STONE;
            case 8 -> d < 5 ? Blocks.AIR : Blocks.WATER;
            case 9 -> d < 7 ? Blocks.CAVE_AIR : Blocks.DIRT;
            case 10 -> d < 2 ? Blocks.WATER : Blocks.AIR;
            case 11 -> d < 3 ? Blocks.WATER : Blocks.AIR;
            case 12 -> d < 4 ? Blocks.WATER : Blocks.AIR;
            case 13 -> d < 6 ? Blocks.WATER : Blocks.KELP_PLANT;
            case 14 -> d < 9 ? Blocks.WATER : Blocks.AIR;
            case 15 -> d == 1 ? Blocks.TALL_GRASS : Blocks.AIR;
            default -> throw new AssertionError(profile);
        }).defaultBlockState();
    }

    private final WorldGenLevel world = (WorldGenLevel)Proxy.newProxyInstance(ColumnVectors.class.getClassLoader(),
            new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                case "getMinY" -> -64;
                case "getHeight" -> args == null ? 384 : height((Heightmap.Types)args[0], (int)args[1], (int)args[2]);
                case "getBlockState" -> read((BlockPos)args[0]);
                case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                case "getBiome" -> biome;
                case "setBlock" -> {
                    var pos = (BlockPos)args[0];
                    var value = (BlockState)args[1];
                    if ((int)args[2] != 2) throw new AssertionError("Unexpected update flags");
                    trace.append("write ").append(pos.getX()).append(' ').append(pos.getY()).append(' ')
                         .append(pos.getZ()).append(' ').append(Block.getId(value)).append('\n');
                    yield overlay.put(pos.immutable(), value) != value;
                }
                default -> InvocationHandler.invokeDefault(proxy, method, args);
            });

    private void finish(BufferedWriter out, WorldgenRandom random, int start, boolean success) throws IOException {
        out.append(trace);
        out.write("end " + success + " " + (random.getCount() - start) + " " + random.nextLong() + "\n");
        trace.setLength(0);
    }

    private void direct(BufferedWriter out, NoiseBasedChunkGenerator generator, BranchVectors graph) throws IOException {
        int trial = 0;
        for (var entry : graph.originals().entrySet()) {
            if (!(entry.getValue() instanceof BlockColumnFeature feature)) continue;
            for (int i = 0; i < 48*16; ++i) {
                long seed = 233L ^ (0x9e3779b97f4a7c15L * trial++);
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                int x = i%2 == 0 ? -17 : 16, z = i%5 == 0 ? 29999967 : -1;
                int y = switch (i / 16) {
                    case 0 -> -64;
                    case 1 -> -63;
                    case 2 -> 318;
                    case 3 -> 319;
                    default -> 64;
                };
                profile = i % 16;
                origin = new BlockPos(x,y,z);
                overlay.clear();
                out.write("attempt " + entry.getKey() + " " + profile + " " + seed
                        + " " + x + " " + y + " " + z + "\n");
                finish(out,random,0,feature.place(world,generator,random,origin));
            }
        }
    }

    private void chains(BufferedWriter out, RegistryAccess.Frozen registry, NoiseBasedChunkGenerator generator)
            throws IOException {
        var order = List.copyOf(generator.getBiomeSource().possibleBiomes());
        var table = FeatureSorter.buildFeaturesPerStep(order,
                b -> b.value().getGenerationSettings().features(), true);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var placer = new FeaturePlacer(world, generator);
        profile = -1;
        for (int i = 0; i < 64; i++) {
            int cx = i - 32, cz = 31 - i;
            long seed = i * 0x9e3779b97f4a7c15L;
            var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
            origin = new BlockPos(cx * 16, -64, cz * 16);
            long decoration = random.setDecorationSeed(seed, origin.getX(), origin.getZ());
            overlay.clear();
            out.write("chunk " + seed + " " + cx + " " + cz + "\n");
            for (int step = 0; step < table.size(); ++step) {
                var group = table.get(step);
                for (var slot : group.features()) {
                    if (!(slot.feature().value() instanceof BlockColumnFeature)) continue;
                    biome = order.stream().filter(b -> b.value().getGenerationSettings()
                            .hasFeature(slot)).findFirst().orElseThrow();
                    out.write("slot " + placed.getKey(slot) + " " + biome.unwrapKey().orElseThrow().identifier() + "\n");
                    random.setFeatureSeed(decoration, group.indexMapping().applyAsInt(slot), step);
                    int start = random.getCount();
                    finish(out,random,start,placer.placeWithBiomeCheck(slot,random,origin));
                }
            }
        }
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
        var generator = new NoiseBasedChunkGenerator(source,settings);
        var probe = new ColumnVectors();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            probe.direct(out,generator,BranchVectors.collect(source));
            probe.chains(out,registry,generator);
        }
    }
}
