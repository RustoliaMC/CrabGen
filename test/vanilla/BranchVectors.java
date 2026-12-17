// Java Edition 26.4 nested placement and selector traversal with recording leaves.
// Usage: BranchVectors NEW_OUTPUT_FILE [settlements]
import com.mojang.serialization.MapCodec;
import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.TreeSet;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderSet;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.RandomSource;
import net.minecraft.util.random.WeightedList;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.feature.*;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.levelgen.placement.PlacedFeature;
import net.minecraft.world.level.levelgen.structure.pools.FeaturePoolElement;
import net.minecraft.world.level.levelgen.structure.pools.ListPoolElement;
import net.minecraft.world.level.levelgen.structure.pools.StructurePoolElement;

class BranchVectors {
    static RegistryAccess.Frozen loadRegistries() {
        var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var lookups = TagLoader.buildUpdatedLookups(builtin, tags);
            var registries = RegistryDataLoader.load(resources, lookups,
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(pending -> pending.apply());
            return registries;
        }
    }

    private final Map<String, Feature> nodes = new TreeMap<>();
    private final Map<String, Feature> originals = new TreeMap<>();
    private final Map<String, Holder<PlacedFeature>> children = new TreeMap<>();
    private final Map<BlockPos, BlockState> changed = new HashMap<>();
    private final StringBuilder trace = new StringBuilder();
    private int profile;
    private BlockPos origin;

    private BlockState read(BlockPos pos) {
        var found = changed.get(pos);
        if (found != null) return found;
        if (pos.getY() < -64 || pos.getY() > 319) return Blocks.VOID_AIR.defaultBlockState();
        int dy = pos.getY() - origin.getY();
        return (switch (profile) {
            case 0 -> dy < 0 ? Blocks.GRASS_BLOCK : Blocks.AIR;
            case 1 -> dy < 0 ? Blocks.STONE : Blocks.WATER;
            case 2 -> dy < -2 || dy > 3 ? Blocks.STONE : Blocks.CAVE_AIR;
            case 3 -> dy <= 0 ? Blocks.POWDER_SNOW : Blocks.AIR;
            case 4 -> dy < 0 ? Blocks.CLAY : Blocks.AIR;
            case 5 -> dy < 0 ? Blocks.PODZOL : Blocks.AIR;
            case 6 -> dy == 0 ? Blocks.TUBE_CORAL : Blocks.WATER;
            case 8 -> dy < 0 ? Blocks.SAND : Blocks.AIR;
            case 9 -> dy == 0 ? Blocks.SNOW : dy < 0 ? Blocks.GRASS_BLOCK : Blocks.AIR;
            default -> Blocks.STONE;
        }).defaultBlockState();
    }

    private final WorldGenLevel world = (WorldGenLevel) Proxy.newProxyInstance(
            BranchVectors.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) ->
            switch (method.getName()) {
                case "getMinY" -> -64;
                case "getHeight" -> args == null ? 384 : 64;
                case "getBlockState" -> read((BlockPos) args[0]);
                case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                default -> InvocationHandler.invokeDefault(proxy, method, args);
            });

    // A leaf produces one counted draw and a deterministic state change on
    // success. Later modifiers in the same trial see those changes.
    private final class Recorder implements Feature {
        final String id;
        Recorder(String id) { this.id = id; }
        public MapCodec<? extends Feature> codec() { throw new UnsupportedOperationException(); }
        public boolean place(WorldGenLevel world, ChunkGenerator generator, RandomSource rng, BlockPos pos) {
            int draw = rng.nextInt();
            trace.append("call ").append(id).append(' ').append(pos.getX()).append(' ').append(pos.getY())
                 .append(' ').append(pos.getZ()).append(' ').append(Block.getId(read(pos))).append(' ')
                 .append(draw).append('\n');
            if (draw < 0) changed.put(pos.immutable(), Blocks.STONE.defaultBlockState());
            return draw < 0;
        }
    }

    private static String inline(String parent, String field) {
        return parent + (parent.contains("#") ? "/" : "#/") + field;
    }

    private Holder<PlacedFeature> child(Holder<PlacedFeature> original, String parent, String field) {
        String id = original.unwrapKey().map(key -> key.identifier().toString()).orElseGet(() -> inline(parent, field));
        if (children.containsKey(id)) return children.get(id);
        var placed = original.value();
        var leaf = node(placed.feature(), inline(id, "feature"));
        var probe = Holder.direct(new PlacedFeature(Holder.direct(leaf), placed.placement()));
        children.put(id, probe);
        return probe;
    }

    private HolderSet<PlacedFeature> list(HolderSet<PlacedFeature> entries, String id) {
        var output = new ArrayList<Holder<PlacedFeature>>();
        for (var item : entries) output.add(child(item, id, "features/" + output.size()));
        return HolderSet.direct(output);
    }

    @SuppressWarnings("deprecation") // The stock 26.4 registry still uses RandomSelectorFeature.
    private Feature node(Holder<Feature> original, String fallback) {
        String id = original.unwrapKey().map(key -> key.identifier().toString()).orElse(fallback);
        if (nodes.containsKey(id)) return nodes.get(id);
        // Keep the stock implementations for all six dispatchers and their
        // placements. Only terminal algorithms are replaced by the recorder.
        Feature probe = switch (original.value()) {
            case RandomSelectorFeature chance -> {
                var choices = new ArrayList<WeightedPlacedFeature>();
                for (var entry : chance.features()) {
                    var next = child(entry.feature(), id, "features/" + choices.size() + "/feature");
                    choices.add(new WeightedPlacedFeature(next, entry.chance()));
                }
                yield new RandomSelectorFeature(choices, child(chance.defaultFeature(), id, "default"));
            }
            case RandomBooleanSelectorFeature coin -> new RandomBooleanSelectorFeature(
                    child(coin.featureTrue(), id, "feature_true"), child(coin.featureFalse(), id, "feature_false"));
            case SimpleRandomSelectorFeature uniform -> new SimpleRandomSelectorFeature(list(uniform.features(), id));
            case WeightedRandomSelectorFeature weighted -> {
                var choices = WeightedList.<Holder<PlacedFeature>>builder();
                int index = 0;
                for (var item : weighted.features().unwrap()) {
                    var next = child(item.value(), id, "features/" + index++ + "/data");
                    choices.add(next, item.weight());
                }
                yield new WeightedRandomSelectorFeature(choices.build());
            }
            case SequenceFeature sequence -> new SequenceFeature(list(sequence.features(), id));
            case OverlayFeature overlay -> new OverlayFeature(list(overlay.features(), id));
            default -> {
                // Inventory independently callable children of context-sensitive
                // features. Their parent algorithms remain delegated terminals.
                switch (original.value()) {
                    case RootSystemFeature root -> child(root.treeFeature(), id, "feature");
                    case CoralTreeFeature tree -> child(tree.feature(), id, "feature");
                    case CoralClawFeature claw -> child(claw.feature(), id, "feature");
                    case VegetationPatchFeature patch -> child(vegetation(patch), id, "vegetation_feature");
                    default -> {}
                }
                yield new Recorder(id);
            }
        };
        nodes.put(id, probe);
        originals.put(id, original.value());
        return probe;
    }

    @SuppressWarnings("unchecked")
    private static Holder<PlacedFeature> vegetation(VegetationPatchFeature patch) {
        try {
            var field = VegetationPatchFeature.class.getDeclaredField("vegetationFeature");
            field.setAccessible(true);
            return (Holder<PlacedFeature>) field.get(patch);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    private void sample(BufferedWriter out, NoiseBasedChunkGenerator generator) throws IOException {
        var placer = new FeaturePlacer(world, generator);
        int trial = 0;
        for (boolean configured : new boolean[]{true, false}) {
            for (var id : configured ? nodes.keySet() : children.keySet()) {
                int count = configured ? nodes.get(id) instanceof Recorder ? 1 : 64 : 8;
                for (int i = 0; i < count; ++i) {
                    profile = i % 8;
                    origin = new BlockPos(i % 2 == 0 ? -17 : 16, 64, i % 3 == 0 ? -1 : 29999967);
                    long seed = 12345L ^ (0x9e3779b97f4a7c15L * trial++);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                    changed.clear();
                    trace.setLength(0);
                    boolean result = configured ? nodes.get(id).place(world, generator, random, origin)
                            : placer.place(children.get(id).value(), random, origin);
                    out.write((configured ? "node " : "placed ") + id + " " + profile + " " + seed
                            + " " + origin.getX() + " " + origin.getY() + " " + origin.getZ() + "\n");
                    out.append(trace);
                    out.write("end " + result + " " + random.getCount() + " " + random.nextLong() + "\n");
                }
            }
        }
    }

    static BranchVectors collect(MultiNoiseBiomeSource source) {
        var graph = new BranchVectors();
        var order = List.copyOf(source.possibleBiomes());
        var table = FeatureSorter.buildFeaturesPerStep(order,
                biome -> biome.value().getGenerationSettings().features(), true);
        for (var group : table) {
            for (var slot : group.features()) graph.node(slot.feature(), "unregistered-root");
        }
        return graph;
    }

    Map<String, Feature> originals() {
        return java.util.Collections.unmodifiableMap(originals);
    }

    // Resolve through the runtime pool registry rather than the Rust data cache.
    TreeSet<String> settlements(RegistryAccess.Frozen registry) throws ReflectiveOperationException {
        var ids = new TreeSet<String>();
        var field = FeaturePoolElement.class.getDeclaredField("feature");
        field.setAccessible(true);
        for (var pool : registry.lookupOrThrow(Registries.TEMPLATE_POOL).listElements().toList()) {
            String path = pool.key().identifier().getPath();
            if (!path.startsWith("village/") && !path.startsWith("abandoned_camp/")) continue;
            var todo = new ArrayList<StructurePoolElement>();
            for (var pair : pool.value().getTemplates()) todo.add(pair.getFirst());
            while (!todo.isEmpty()) {
                var element = todo.removeLast();
                if (element instanceof ListPoolElement list) todo.addAll(list.getElements());
                if (!(element instanceof FeaturePoolElement)) continue;
                @SuppressWarnings("unchecked")
                var placed = (Holder<PlacedFeature>)field.get(element);
                ids.add(placed.unwrapKey().orElseThrow().identifier().toString());
                child(placed, path, "feature");
            }
        }
        return ids;
    }

    private void sampleSettlements(BufferedWriter out, NoiseBasedChunkGenerator generator,
                                   TreeSet<String> ids) throws IOException {
        int trial = 0;
        for (String id : ids) {
            for (int i = 0; i < 40; i++) {
                profile = i % 10;
                origin = new BlockPos(i % 2 == 0 ? -17 : 16, 64, i % 3 == 0 ? -1 : 29999967);
                long seed = 12345L ^ (0x9e3779b97f4a7c15L * trial);
                int prior = trial++ % 23;
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                for (int n = 0; n < prior; n++) random.nextInt();
                changed.clear();
                trace.setLength(0);
                boolean result = children.get(id).value().place(world, generator, random, origin);
                out.write("placed " + id + " " + profile + " " + seed + " " + prior + " "
                        + origin.getX() + " " + origin.getY() + " " + origin.getZ() + "\n");
                out.append(trace);
                out.write("end " + result + " " + random.getCount() + " " + random.nextLong() + "\n");
            }
        }
    }

    public static void main(String[] args) throws Exception {
        boolean settlements = args.length == 2 && args[1].equals("settlements");
        if (args.length != 1 && !settlements) throw new IllegalArgumentException("Expected a new output path [settlements]");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = loadRegistries();
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(source, profile);
        var graph = collect(source);
        var extra = settlements ? graph.settlements(registry) : null;
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            out.write("inventory " + graph.nodes.size() + " " + graph.children.size() + "\n");
            if (settlements) graph.sampleSettlements(out, generator, extra);
            else graph.sample(out, generator);
        }
    }
}
