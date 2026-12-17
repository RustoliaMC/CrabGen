// Controlled Java Edition 26.4 tree trials. Compile with BranchVectors.java.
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
import java.util.Optional;
import java.util.function.Predicate;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BeehiveBlockEntity;
import net.minecraft.world.level.block.entity.CreakingHeartBlockEntity;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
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
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;

class TreeVectors {
    private static final List<String> SLOTS = List.of("trees_snowy", "trees_taiga", "trees_water",
            "trees_birch", "trees_birch_and_oak_leaf_litter", "trees_plains", "trees_savanna");
    private static final List<String> CORE = List.of("spruce", "pine", "oak");
    private static final List<String> PALE = List.of("pale_oak", "pale_oak_creaking");
    private static final List<String> MANGROVE = List.of("mangrove", "tall_mangrove");
    private static final List<String> STALKS = List.of("bamboo_no_podzol", "bamboo_some_podzol");
    private static final List<String> DARK = List.of("dark_oak_leaf_litter",
            "huge_brown_mushroom", "huge_red_mushroom");
    private static final List<String> TROPICAL = List.of("swamp_oak", "jungle_tree", "jungle_bush");
    private static final List<String> WET = List.of("trees_swamp", "trees_sparse_jungle");
    private static final List<String> GIANT = List.of("mega_jungle_tree", "mega_pine", "mega_spruce");
    private static final List<String> POPLAR = List.of("red_poplar_leaf_litter", "orange_poplar_leaf_litter",
            "yellow_poplar_leaf_litter", "fallen_poplar_tree");
    private static final List<String> TALL = List.of("trees_jungle", "trees_old_growth_pine_taiga",
            "trees_old_growth_spruce_taiga");
    private static final List<String> FOREST = List.of("dark_forest_vegetation",
            "mushroom_island_vegetation", "birch_tall", "trees_badlands",
            "trees_flower_forest", "trees_grove", "trees_meadow", "trees_windswept_forest",
            "trees_windswept_hills", "trees_windswept_savanna");
    private static final List<String> RELATED = List.of("birch_bees_002", "birch_leaf_litter",
            "fallen_jungle_tree", "fallen_super_birch_tree", "fancy_oak_bees", "fancy_oak_bees_002",
            "fancy_oak_leaf_litter", "oak_bees_002", "oak_leaf_litter", "super_birch_bees", "super_birch_bees_0002");
    private static final List<String> PILOT = List.of("acacia", "birch_bees_0002", "birch_bees_0002_leaf_litter",
            "fancy_oak", "fancy_oak_bees_0002_leaf_litter", "fancy_oak_bees_005",
            "oak_bees_0002_leaf_litter", "oak_bees_005",
            "fallen_birch_tree", "fallen_oak_tree", "fallen_spruce_tree");

    private final StringBuilder trace = new StringBuilder();
    private final Map<BlockPos, BlockState> overlay = new HashMap<>();
    private final Map<ChunkPos, ProtoChunk> chunks = new HashMap<>();
    private final PalettedContainerFactory palettes;
    private final WorldGenLevel world;
    private boolean checkedHeart;
    private RandomSource region;
    private Holder<Biome> biome;
    private BlockPos origin;
    private int profile;

    private void event(String event, BlockPos at) {
        trace.append(event).append(' ').append(at.getX()).append(' ').append(at.getY())
             .append(' ').append(at.getZ());
    }

    private ProtoChunk chunk(ChunkPos key) {
        return new ProtoChunk(key, UpgradeData.EMPTY, LevelHeightAccessor.create(-64,384), palettes, null) {
            @Override public void markPosForPostProcessing(BlockPos at) {
                event("mark",at);
                trace.append('\n');
            }
        };
    }

    private BeehiveBlockEntity hive(BlockPos at) {
        return new BeehiveBlockEntity(at, read(at)) {
            @Override public void storeBee(BeehiveBlockEntity.Occupant bee) {
                if (bee.minTicksInHive() != 600) throw new AssertionError(bee);
                event("bee",at);
                trace.append(' ').append(bee.ticksInHive()).append('\n');
            }
        };
    }

    private BlockState read(BlockPos at) {
        var state = overlay.get(at);
        if (state != null) return state;
        if (at.getY() < -64 || at.getY() > 319) return Blocks.VOID_AIR.defaultBlockState();
        int x = at.getX() - origin.getX(), y = at.getY() - origin.getY(), z = at.getZ() - origin.getZ();
        if (y < 0) {
            if (profile == 20) return Blocks.GRAVEL.defaultBlockState();
            if (profile == 21) return Blocks.SAND.defaultBlockState();
            if (profile == 14 && y > -3) return Blocks.MUD.defaultBlockState();
            if (profile == 15 && y >= -10) return Blocks.WATER.defaultBlockState();
            if (profile == 16 && y > -4) return Blocks.MUDDY_MANGROVE_ROOTS.defaultBlockState();
            if (profile == 17 && y >= -20) return Blocks.AIR.defaultBlockState();
            if (profile == 2) return Blocks.STONE.defaultBlockState();
            if (profile == 9 && y >= -2 && Math.abs(x) + Math.abs(z) > 2) return Blocks.AIR.defaultBlockState();
            if (profile == 10) return Blocks.PODZOL.defaultBlockState();
            return Blocks.GRASS_BLOCK.defaultBlockState();
        }
        int r = Math.max(Math.abs(x), Math.abs(z));
        if (profile == 13 && y == 4 && r < 3) {
            return Blocks.OAK_LEAVES.defaultBlockState().setValue(BlockStateProperties.PERSISTENT, true);
        }
        return (switch (profile) {
            case 1 -> y == 0 ? Blocks.SHORT_GRASS : Blocks.AIR;
            case 3 -> y == 2 && r == 0 ? Blocks.STONE : Blocks.AIR;
            case 4 -> y == 0 ? Blocks.WATER : Blocks.AIR;
            case 5 -> y == 8 && r <= 2 ? Blocks.STONE : Blocks.AIR;
            case 6 -> y == 4 && x == 1 && z == 0 ? Blocks.OAK_LOG : Blocks.AIR;
            case 7 -> y == 4 && r < 3 ? Blocks.OAK_LEAVES : Blocks.AIR;
            case 8 -> y == 1 && r == 1 ? Blocks.STONE : Blocks.AIR;
            case 11 -> y == 4 && x == 1 && z == 0 ? Blocks.WATER : Blocks.AIR;
            case 12 -> y == 2 && r == 0 ? Blocks.VINE : Blocks.AIR;
            case 14, 16 -> y <= 1 ? Blocks.WATER : Blocks.AIR;
            case 15 -> y == 0 ? Blocks.MANGROVE_ROOTS : Blocks.AIR;
            case 18 -> y == 0 && r < 2 ? Blocks.MOSS_CARPET : Blocks.AIR;
            case 19 -> y == 3 ? Blocks.STONE : Blocks.AIR;
            default -> Blocks.AIR;
        }).defaultBlockState();
    }

    @SuppressWarnings("unchecked")
    private TreeVectors(PalettedContainerFactory palettes, GameTestServer server) {
        this.palettes = palettes;
        world = (WorldGenLevel)Proxy.newProxyInstance(TreeVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy,method,args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "registryAccess" -> server.registryAccess();
                    case "getLevel" -> server.overworld();
                    case "getHeight" -> args == null ? 384 : origin.getY();
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getBiome" -> biome;
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "isStateAtPosition" -> ((Predicate<BlockState>)args[1]).test(read((BlockPos)args[0]));
                    case "isFluidAtPosition" -> ((Predicate<FluidState>)args[1]).test(read((BlockPos)args[0]).getFluidState());
                    case "getRandom" -> region;
                    case "getChunk" -> chunks.computeIfAbsent(ChunkPos.containing((BlockPos)args[0]), this::chunk);
                    case "setBlock", "setBlockAndUpdate" -> {
                        var pos = (BlockPos)args[0];
                        var value = (BlockState)args[1];
                        if (!checkedHeart && value.is(Blocks.CREAKING_HEART)) {
                            var heart = new CreakingHeartBlockEntity(pos, value);
                            System.out.println("Fresh heart " + heart.saveWithFullMetadata(server.registryAccess()));
                            checkedHeart = true;
                        }
                        int flags = args.length == 2 ? 3 : (int)args[2];
                        event("write",pos);
                        trace.append(' ').append(Block.getId(value)).append(' ').append(flags).append('\n');
                        yield overlay.put(pos.immutable(),value) != value;
                    }
                    case "getBlockEntity" -> {
                        var pos = (BlockPos)args[0];
                        var result = read(pos).is(Blocks.BEE_NEST) ? hive(pos) : null;
                        yield args.length == 1 ? result : Optional.ofNullable(result);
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

    private void direct(BufferedWriter out, NoiseBasedChunkGenerator generator, Feature tree, String id)
            throws IOException {
        boolean azalea = id.equals("minecraft:azalea_tree");
        String name = id.substring("minecraft:".length());
        boolean extensive = DARK.contains(name) || TROPICAL.contains(name) || GIANT.contains(name)
                || POPLAR.contains(name) || PALE.contains(name);
        boolean mangrove = MANGROVE.contains(name);
        boolean stalk = STALKS.contains(name);
        int count = mangrove ? 192 : extensive ? 128 : azalea ? 64 : id.endsWith("_005") ? 192 : 36;
        if (stalk) count = 256;
        for (int i=0; i<count; i++) {
            profile = i >= 36 ? 0 : i % 12;
            if (azalea && i >= 36) profile = 12 + i % 2;
            if (extensive && i >= 36) profile = i % 14;
            if (mangrove && i >= 36) profile = i % 19;
            if (stalk && i >= 36) profile = i % 22;
            int x = i%2 == 0 ? -17 : 16, z = i%3 == 0 ? 29999967 : -1;
            int y = switch (i) {
                case 12 -> -64;
                case 13 -> -63;
                case 14 -> 318;
                case 15 -> 319;
                case 16 -> -12;
                default -> 64;
            };
            origin = new BlockPos(x,y,z);
            long seed = id.hashCode() ^ (0x9e3779b97f4a7c15L * i);
            var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
            region = new XoroshiroRandomSource(~seed);
            trace.setLength(0);
            overlay.clear();
            out.write("attempt " + id + " " + profile + " " + seed + " " + x + " " + y + " " + z + "\n");
            boolean result = tree.place(world,generator,random,origin);
            out.append(trace);
            out.write("end " + result + " " + random.getCount() + " " + random.nextLong()
                    + " " + region.nextLong() + "\n");
        }
    }

    private void chains(BufferedWriter out, RegistryAccess.Frozen registry, NoiseBasedChunkGenerator generator,
                        List<String> slots)
            throws IOException {
        var order = List.copyOf(generator.getBiomeSource().possibleBiomes());
        var table = FeatureSorter.buildFeaturesPerStep(order,
                b -> b.value().getGenerationSettings().features(), true);
        var placed = registry.lookupOrThrow(Registries.PLACED_FEATURE);
        var placer = new FeaturePlacer(world,generator);
        for (int i = -16; i < 16; ++i) {
            for (long seed : new long[]{12345L, 0L}) {
                int cx = i, cz = -i-1;
                origin = new BlockPos(cx*16,64,cz*16);
                profile = Math.floorMod(i,2);
                region = new XoroshiroRandomSource(~seed);
                var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                long decoration = random.setDecorationSeed(seed,origin.getX(),origin.getZ());
                overlay.clear();
                out.write("chunk " + seed + " " + cx + " " + cz + " " + profile + "\n");
                for (int step = 0; step < table.size(); ++step) {
                    var group = table.get(step);
                    for (var slot : group.features()) {
                        var key = placed.getKey(slot);
                        if (!slots.contains(key.getPath())) continue;
                        biome = order.stream().filter(b -> b.value().getGenerationSettings()
                                .hasFeature(slot)).findFirst().orElseThrow();
                        out.write("slot " + key + " " + biome.unwrapKey().orElseThrow().identifier() + "\n");
                        random.setFeatureSeed(decoration,group.indexMapping().applyAsInt(slot),step);
                        trace.setLength(0);
                        int start = random.getCount();
                        boolean success = placer.placeWithBiomeCheck(slot,random,new BlockPos(cx*16,-64,cz*16));
                        out.append(trace);
                        out.write("end " + success + " " + (random.getCount()-start) + " " + random.nextLong()
                                + " " + region.nextLong() + "\n");
                    }
                }
            }
        }
    }

    public static void main(String[] args) {
        // GameTestServer leaves non-daemon workers. Release the world and
        // file handles before terminating this standalone process.
        try {
            run(args);
        } catch (Exception | AssertionError failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    private static void run(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected NEW_OUTPUT_FILE GROUP, see docs/project/trees.md");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        if (args[1].equals("pale") || args[1].equals("garden")) {
            // The moss decorator requests a generator through a ServerLevel.
            // Use its registry and generator without entering the tick loop.
            var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "tree-probe-"));
            try (var access = storage.createAccess("probe");
                 var server = GameTestServer.create(Thread.currentThread(), access,
                         ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
                var init = GameTestServer.class.getDeclaredMethod("initServer");
                init.setAccessible(true);
                init.invoke(server);
                run(args, server.registryAccess(), server);
            }
        } else {
            run(args, BranchVectors.loadRegistries(), null);
        }
    }

    private static void run(String[] args, RegistryAccess.Frozen registry, GameTestServer server) throws Exception {
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(source,settings);
        var probe = new TreeVectors(PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME)), server);
        var graph = BranchVectors.collect(source);
        if (args[1].equals("birch") || args[1].equals("settlement")) graph.settlements(registry);
        var nodes = graph.originals();
        var slots = switch(args[1]) {
            case "chains" -> SLOTS;
            case "forest" -> FOREST;
            case "wet" -> WET;
            case "tall" -> TALL;
            case "bamboo" -> List.of("bamboo_vegetation");
            case "grove" -> List.of("trees_cherry");
            case "dappled" -> List.of("trees_dappled_forest");
            case "garden" -> List.of("pale_garden_vegetation");
            case "swamp" -> List.of("trees_mangrove");
            case "thicket" -> List.of("bamboo", "bamboo_light");
            default -> List.<String>of();
        };
        var ids = slots.isEmpty() ? switch(args[1]) {
            case "core" -> CORE;
            case "pilot" -> PILOT;
            case "related" -> RELATED;
            case "azalea" -> List.of("azalea_tree");
            case "birch" -> List.of("birch");
            case "settlement" -> List.of("cherry", "orange_poplar", "red_poplar", "yellow_poplar");
            case "dark" -> DARK;
            case "tropical" -> TROPICAL;
            case "giant" -> GIANT;
            case "cherry" -> List.of("cherry_bees_005");
            case "poplar" -> POPLAR;
            case "pale" -> PALE;
            case "mangrove" -> MANGROVE;
            case "stalks" -> STALKS;
            default -> throw new IllegalArgumentException("Unknown group");
        } : List.<String>of();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            if (!slots.isEmpty()) probe.chains(out,registry,generator,slots);
            for (String id : ids) {
                String key = "minecraft:" + id;
                probe.direct(out,generator,nodes.get(key),key);
            }
        }
    }
}
