// Independent traces of stock warm-ocean features and complete placement slots.
// Compile beside BranchVectors.java and run CoralVectors NEW_OUTPUT_FILE.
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
import java.util.function.Predicate;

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
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.material.FluidState;

class CoralVectors {
    private static final String ROOT = "minecraft:warm_ocean_vegetation";
    private final Map<BlockPos,BlockState> changed = new HashMap<>();
    private final StringBuilder writes = new StringBuilder();
    private final WorldGenLevel level;
    private Holder<Biome> biome;
    private int profile;
    private BlockPos origin;
    private XoroshiroRandomSource region;

    private BlockState read(BlockPos pos) {
        var state = changed.get(pos);
        if (state != null) return state;
        int dx = pos.getX() - origin.getX(), dy = pos.getY() - 48, dz = pos.getZ() - origin.getZ();
        int radius = Math.max(Math.abs(dx), Math.abs(dz));
        if (dy < 0) return Blocks.SAND.defaultBlockState();
        return (switch(profile) {
            case 1 -> dy > 1 ? Blocks.AIR : Blocks.WATER;
            case 2 -> dy == 0 ? Blocks.TUBE_CORAL : Blocks.WATER;
            case 3 -> dy == 0 ? Blocks.STONE : Blocks.WATER;
            case 4 -> dy == 3 || radius == 3 ? Blocks.STONE : Blocks.WATER;
            case 5 -> dy > 0 ? Blocks.AIR : Blocks.WATER;
            case 6 -> dy == 0 && radius == 1 ? Blocks.SEA_PICKLE : Blocks.WATER;
            case 7 -> dy == 2 && ((dx+dz)&1)==0 ? Blocks.BRAIN_CORAL_BLOCK : Blocks.WATER;
            default -> Blocks.WATER;
        }).defaultBlockState();
    }

    @SuppressWarnings("unchecked")
    private CoralVectors() {
        level = (WorldGenLevel)Proxy.newProxyInstance(CoralVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy,method,args) -> switch(method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> {
                        if (args == null) yield 384;
                        if (args[0] != Heightmap.Types.OCEAN_FLOOR_WG) throw new AssertionError(args[0]);
                        yield 48;
                    }
                    case "getBiome" -> biome;
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "isStateAtPosition" -> ((Predicate<BlockState>)args[1]).test(read((BlockPos)args[0]));
                    case "isFluidAtPosition" -> ((Predicate<FluidState>)args[1]).test(read((BlockPos)args[0]).getFluidState());
                    case "getRandom" -> region;
                    case "setBlock" -> {
                        if ((int)args[2] != 2) throw new AssertionError(args[2]);
                        var pos = (BlockPos)args[0];
                        var state = (BlockState)args[1];
                        writes.append("write ").append(pos.getX()).append(' ').append(pos.getY()).append(' ')
                            .append(pos.getZ()).append(' ').append(Block.getId(state)).append('\n');
                        yield changed.put(pos.immutable(),state) != state;
                    }
                    default -> InvocationHandler.invokeDefault(proxy,method,args);
                });
    }

    private WorldgenRandom begin(long seed) {
        changed.clear();
        writes.setLength(0);
        region = new XoroshiroRandomSource(~seed);
        return new WorldgenRandom(new XoroshiroRandomSource(seed));
    }

    private void finish(BufferedWriter out, WorldgenRandom random, int start, boolean success) throws IOException {
        out.append(writes);
        out.write("end " + success + " " + (random.getCount()-start) + " " + random.nextLong()
            + " " + region.nextLong() + "\n");
    }

    private void direct(BufferedWriter out, MultiNoiseBiomeSource source, NoiseBasedChunkGenerator gen) throws IOException {
        for (var entry : BranchVectors.collect(source).originals().entrySet()) {
            String id = entry.getKey();
            if (!id.equals(ROOT) && !id.startsWith(ROOT+"#/features/")) continue;
            int limit = id.equals(ROOT) ? 640 : 160;
            for (int i=0; i<limit; i++) {
                origin = new BlockPos(i%2 == 0 ? -17 : 16, 48, i%3 == 0 ? 29999967 : -1);
                profile = i % 8;
                long seed = id.hashCode() ^ (0x9e3779b97f4a7c15L*i);
                var random = begin(seed);
                out.write("direct " + id + " " + profile + " " + seed + " " + origin.getX() + " " + origin.getZ() + "\n");
                finish(out,random,0,entry.getValue().place(level,gen,random,origin));
            }
        }
    }

    private void slots(BufferedWriter out, RegistryAccess.Frozen registry, NoiseBasedChunkGenerator gen) throws IOException {
        var order = List.copyOf(gen.getBiomeSource().possibleBiomes());
        var steps = FeatureSorter.buildFeaturesPerStep(order,b -> b.value().getGenerationSettings().features(),true);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var placer = new FeaturePlacer(level,gen);
        for (int step=0; step<steps.size(); step++) {
            var group = steps.get(step);
            for (var slot : group.features()) {
                if (!ROOT.equals(placed.getKey(slot).toString())) continue;
                biome = order.stream().filter(b -> b.value().getGenerationSettings().hasFeature(slot)).findFirst().orElseThrow();
                for (int i=-128; i<128; ++i) {
                    int cx = i, cz = -i-1;
                    origin = new BlockPos(cx*16,48,cz*16);
                    profile = Math.floorMod(i,8);
                    long seed = i<0 ? 12345L : 0L;
                    var random = begin(seed);
                    long decoration = random.setDecorationSeed(seed,origin.getX(),origin.getZ());
                    random.setFeatureSeed(decoration,group.indexMapping().applyAsInt(slot),step);
                    out.write("slot " + biome.unwrapKey().orElseThrow().identifier() + " " + profile
                            + " " + seed + " " + cx + " " + cz + "\n");
                    int start = random.getCount();
                    finish(out,random,start,placer.placeWithBiomeCheck(slot,random,new BlockPos(cx*16,-64,cz*16)));
                }
                return;
            }
        }
        throw new AssertionError(ROOT);
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected NEW_OUTPUT_FILE");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new IllegalArgumentException("Expected 26.4");
        Bootstrap.bootStrap();
        var registry = BranchVectors.loadRegistries();
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var gen = new NoiseBasedChunkGenerator(source,settings);
        var probe = new CoralVectors();
        try (var out = Files.newBufferedWriter(Path.of(args[0]),StandardOpenOption.CREATE_NEW)) {
            probe.direct(out,source,gen);
            probe.slots(out,registry,gen);
        }
    }
}
