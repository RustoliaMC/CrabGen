// Java 26.4 sulfur lake, sequence and complete placed feature checks.
// Compile with BranchVectors.java. Supply one new output filename.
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
import java.util.Set;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.LiquidBlock;
import net.minecraft.world.level.block.PotentSulfurBlock;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.Feature;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;

class SulfurPoolVectors {
    private final RegistryAccess.Frozen registry;
    private final NoiseBasedChunkGenerator generator;
    private final PalettedContainerFactory palettes;
    private final Holder<Biome> cold;
    private final Holder<Biome> warm;
    private final Map<BlockPos,BlockState> overlay = new HashMap<>();
    private final Map<ChunkPos,ProtoChunk> chunks = new HashMap<>();
    private final StringBuilder trace = new StringBuilder();
    private final WorldGenLevel world;
    private BlockPos origin;
    private int profile;
    private int light;

    private void event(String kind, BlockPos pos) {
        trace.append(kind).append(' ').append(pos.getX()).append(' ').append(pos.getY())
             .append(' ').append(pos.getZ());
    }

    private ProtoChunk chunk(ChunkPos key) {
        return new ProtoChunk(key, UpgradeData.EMPTY, LevelHeightAccessor.create(-64,384), palettes, null) {
            @Override public void markPosForPostProcessing(BlockPos at) {
                event("mark",at);
                trace.append('\n');
            }
        };
    }

    private BlockState read(BlockPos at) {
        var changed = overlay.get(at);
        if (changed != null) return changed;
        if (at.getY() < -64 || at.getY() > 319) return Blocks.VOID_AIR.defaultBlockState();
        int x = at.getX()-origin.getX(), y = at.getY()-origin.getY(), z = at.getZ()-origin.getZ();
        if (profile == 5 && y < 0) {
            return Blocks.WATER.defaultBlockState().setValue(LiquidBlock.LEVEL, 1);
        }
        if (profile >= 8 && profile <= 11 && y == 0 && x == -8 && z == -8) {
            return Blocks.WATER.defaultBlockState();
        }
        Block flat = y <= 0 ? Blocks.SULFUR : Blocks.AIR;
        return (switch (profile) {
            case 1 -> Blocks.DEEPSLATE;
            case 2 -> y == 0 ? Blocks.SULFUR_SPIKE : flat;
            case 3 -> y == 0 && x == 1 && z == 2 ? Blocks.SULFUR_SPIKE : flat;
            case 4 -> y < 0 ? Blocks.WATER : flat;
            case 6 -> y == 1 ? Blocks.WATER : flat;
            case 7 -> switch (Math.floorMod(x + 3*z, 5)) {
                case 0 -> Blocks.BEDROCK;
                case 1 -> Blocks.OAK_LOG;
                case 2 -> Blocks.CHEST;
                case 3 -> y < 0 ? Blocks.DIRT : Blocks.OAK_LEAVES;
                default -> Blocks.STONE;
            };
            case 12 -> (x-z)%7 == 0 && y == 0 ? Blocks.SULFUR_SPIKE : flat;
            case 13 -> y == 0 && (x+z)%5 == 0 ? Blocks.POTENT_SULFUR : flat;
            case 14 -> y < 0 ? Blocks.LAVA : flat;
            case 15 -> y < 0 ? Blocks.AIR : flat;
            default -> flat;
        }).defaultBlockState();
    }

    private SulfurPoolVectors(RegistryAccess.Frozen registry, NoiseBasedChunkGenerator generator) {
        this.registry = registry;
        this.generator = generator;
        var biomes = registry.lookupOrThrow(Registries.BIOME);
        palettes = PalettedContainerFactory.create(biomes);
        cold = biomes.getOrThrow(Biomes.SNOWY_PLAINS);
        warm = biomes.getOrThrow(Biomes.SULFUR_CAVES);
        world = (WorldGenLevel)Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy,method,args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getHeight" -> 384;
                    case "getSeaLevel" -> 63;
                    case "getBiome" -> profile >= 8 && profile <= 10 ? cold : warm;
                    case "getBrightness" -> {
                        if (args[0] != LightLayer.BLOCK) throw new AssertionError(args[0]);
                        yield light;
                    }
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "getChunk" -> chunks.computeIfAbsent(ChunkPos.containing((BlockPos)args[0]), this::chunk);
                    case "setBlock" -> write((BlockPos)args[0],(BlockState)args[1],(int)args[2]);
                    case "scheduleTick" -> {
                        if (args[1] != Blocks.CAVE_AIR || (int)args[2] != 0) throw new AssertionError(args[1]);
                        event("tick",(BlockPos)args[0]);
                        trace.append(' ').append(Block.getId(Blocks.CAVE_AIR.defaultBlockState())).append(" 0\n");
                        yield null;
                    }
                    default -> InvocationHandler.invokeDefault(proxy,method,args);
                });
    }

    private boolean write(BlockPos at, BlockState value, int flags) {
        if (flags != 2) throw new AssertionError(flags);
        if (at.getY() < -64 || at.getY() > 319) return false;
        event("write",at);
        trace.append(' ').append(Block.getId(value)).append('\n');
        return overlay.put(at.immutable(),value) != value;
    }

    private void entities(BufferedWriter out) throws IOException {
        var block = (PotentSulfurBlock)Blocks.POTENT_SULFUR;
        var pos = new BlockPos(-17,27,511);
        for (var state : block.getStateDefinition().getPossibleStates()) {
            var tag = block.newBlockEntity(pos,state).saveWithFullMetadata(registry);
            if (!tag.keySet().equals(Set.of("id","x","y","z","components","countdown")) ||
                    !tag.getCompoundOrEmpty("components").isEmpty()) throw new AssertionError(tag);
            out.write("entity " + Block.getId(state) + " " + tag.getStringOr("id","") + " "
                    + tag.getIntOr("x",0) + " " + tag.getIntOr("y",0) + " " + tag.getIntOr("z",0)
                    + " " + tag.getIntOr("countdown",0) + "\n");
        }
    }

    private void start(int mode, BlockPos at) {
        profile = mode;
        origin = at;
        light = mode == 9 || mode == 10 ? mode : 0;
        trace.setLength(0);
        overlay.clear();
    }

    private void finish(BufferedWriter out, WorldgenRandom rng, boolean success) throws IOException {
        out.append(trace);
        out.write("end " + success + " " + rng.getCount() + " " + rng.nextLong() + "\n");
    }

    private void direct(BufferedWriter out, String kind, Feature feature) throws IOException {
        int index = 0;
        for (int mode = 0; mode < 16; ++mode) {
            for (int y : new int[]{-64,-60,-59,-1,0,63,104,318,319,320}) {
                int x = index%2 == 0 ? -17 : 16, z = index%3 == 0 ? 511 : -1;
                long seed = 12345L ^ (0x9e3779b97f4a7c15L * index++);
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                start(mode,new BlockPos(x,y,z));
                out.write(kind + " " + mode + " " + seed + " " + x + " " + y + " " + z + "\n");
                finish(out,random,feature.place(world,generator,random,origin));
            }
        }
    }

    private void placed(BufferedWriter out) throws IOException {
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var order = List.copyOf(generator.getBiomeSource().possibleBiomes());
        var table = FeatureSorter.buildFeaturesPerStep(order, b -> b.value().getGenerationSettings().features(),true);
        var placer = new FeaturePlacer(world,generator);
        for (int step = 0; step < table.size(); ++step) {
            var group = table.get(step);
            for (var slot : group.features()) {
                if (!placed.getKey(slot).getPath().equals("sulfur_pool")) continue;
                int index = group.indexMapping().applyAsInt(slot);
                for (int cx = -8; cx < 8; ++cx) {
                    int cz = -cx-1;
                    long seed = cx%2 == 0 ? 12345L : 0L;
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0));
                    var at = new BlockPos(cx*16,-64,cz*16);
                    start(cx%3 == 0 ? 12 : 0,at.above(64));
                    long decoration = random.setDecorationSeed(seed, at.getX(), at.getZ());
                    random.setFeatureSeed(decoration,index,step);
                    out.write("placed " + profile + " " + seed + " " + cx + " " + cz + "\n");
                    finish(out,random,placer.placeWithBiomeCheck(slot,random,at));
                }
                return;
            }
        }
        throw new AssertionError("sulfur_pool placement missing");
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected NEW_OUTPUT_FILE");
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
        var probe = new SulfurPoolVectors(registry,new NoiseBasedChunkGenerator(source,settings));
        var nodes = BranchVectors.collect(source).originals();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            probe.entities(out);
            probe.direct(out,"direct",nodes.get("minecraft:sulfur_pool#/features/0/feature"));
            probe.direct(out,"sequence",nodes.get("minecraft:sulfur_pool"));
            probe.placed(out);
        }
    }
}
