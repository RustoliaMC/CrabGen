// Stock Java Edition 26.3 structures and pre-decoration Overworld terrain.
// Usage: LiveStructures INPUT.txt OUTPUT_PREFIX. Each input has one world seed.
import java.io.BufferedOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.stream.Stream;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.chunk.storage.SerializableChunkData;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;

final class LiveStructures {
    private final Map<ChunkPos, ProtoChunk> chunks = new LinkedHashMap<>();
    private final Set<ChunkPos> links = new LinkedHashSet<>();
    private final LiveTerrain terrain;
    private final RandomState state;
    private final StructureManager manager;
    private final StructurePieceSerializationContext serialization;

    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected INPUT.txt OUTPUT_PREFIX");
        LiveStatus.bootstrap();
        var requests = LiveTerrain.requests(Path.of(args[0]));
        var name = Path.of(args[1]).toAbsolutePath();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "templates-"));
        try (var access = storage.createAccess("probe");
             var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                     List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var worldgen = RegistryDataLoader.load(resources, TagLoader.buildUpdatedLookups(builtin, tags),
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(pending -> pending.apply());
            var registry = new RegistryAccess.ImmutableRegistryAccess(
                    Stream.concat(builtin.registries(), worldgen.registries())).freeze();
            var templates = new StructureTemplateManager(resources, access,
                    DataFixers.getDataFixer(), builtin.lookupOrThrow(Registries.BLOCK));
            var context = new StructurePieceSerializationContext(resources, registry, templates);
            var probe = new LiveStructures(name.getParent(), requests, context);
            probe.dump(name, requests);
            probe.terrain.write(name, requests, probe::build, true);
        }
    }

    private LiveStructures(Path directory, List<LiveTerrain.Request> requests,
                           StructurePieceSerializationContext serialization) throws IOException {
        this.serialization = serialization;
        var registry = serialization.registryAccess();
        terrain = new LiveTerrain(directory, registry);
        long seed = requests.getFirst().seed();
        state = terrain.states.apply(seed);
        var world = (WorldGenLevel) Proxy.newProxyInstance(LiveStructures.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getChunk" -> {
                        var at = new ChunkPos((int) args[0], (int) args[1]);
                        var value = chunk(at);
                        if (args.length >= 3 && args[2] instanceof ChunkStatus status
                                && !value.getPersistedStatus().isOrAfter(status)) {
                            throw new IllegalStateException("Missing " + status + " at " + at);
                        }
                        yield value;
                    }
                    case "registryAccess" -> registry;
                    default -> throw new UnsupportedOperationException(method.toString());
                });
        manager = new StructureManager(world, new WorldOptions(seed, true, false), null);
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0),
                terrain.generator.getBiomeSource(), registry.lookupOrThrow(Registries.STRUCTURE_SET));
        var targets = new LinkedHashSet<ChunkPos>();
        for (var request : requests) {
            if (request.seed() != seed || !targets.add(request.pos())) {
                throw new IllegalArgumentException("Expected one seed and unique targets");
            }
            addNeighborhood(request.pos());
        }
        for (var chunk : chunks.values()) {
            terrain.generator.createStructures(registry, context, manager, chunk,
                    serialization.structureTemplateManager(), Level.OVERWORLD);
            chunk.setPersistedStatus(ChunkStatus.STRUCTURE_STARTS);
        }
        for (var pos : links) {
            var chunk = chunk(pos);
            terrain.generator.createReferences(world, manager, chunk);
            chunk.setPersistedStatus(ChunkStatus.STRUCTURE_REFERENCES);
        }
    }

    private ProtoChunk chunk(ChunkPos pos) {
        var chunk = chunks.get(pos);
        if (chunk == null) throw new IllegalStateException("Outside structure halo " + pos);
        return chunk;
    }

    private void addNeighborhood(ChunkPos center) {
        // Terrain needs nine biome chunks. Each needs starts within eight chunks.
        for (int z = -9; z <= 9; ++z) {
            for (int x = -9; x <= 9; ++x) {
                var pos = new ChunkPos(center.x() + x, center.z() + z);
                chunks.computeIfAbsent(pos, at ->
                        new ProtoChunk(at, UpgradeData.EMPTY, terrain.height, terrain.palettes, null));
                if (Math.abs(x) <= 1 && Math.abs(z) <= 1) links.add(pos);
            }
        }
    }

    private LiveTerrain.Sample build(LiveTerrain.Request request) {
        return terrain.build(request, state, manager, this::chunk);
    }

    static CompoundTag position(ChunkPos pos) {
        var item = new CompoundTag();
        item.putInt("x", pos.x());
        item.putInt("z", pos.z());
        return item;
    }

    static int[] bounds(BoundingBox box) {
        return new int[]{box.minX(), box.minY(), box.minZ(), box.maxX(), box.maxY(), box.maxZ()};
    }

    private ListTag owners() throws ReflectiveOperationException {
        var pack = SerializableChunkData.class.getDeclaredMethod("packStructureData",
                StructurePieceSerializationContext.class, ChunkPos.class, Map.class, Map.class);
        pack.setAccessible(true);
        var registry = serialization.registryAccess().lookupOrThrow(Registries.STRUCTURE);
        var result = new ListTag();
        for (var chunk : chunks.values()) {
            var pos = chunk.getPos();
            var item = position(pos);
            var packed = (CompoundTag) pack.invoke(null, serialization, pos,
                    chunk.getAllStarts(), chunk.getAllReferences());
            item.put("structures", packed);
            var boxes = new CompoundTag();
            for (var start : chunk.getAllStarts().values()) {
                var id = registry.getKey(start.getStructure()).toString();
                boxes.putIntArray(id, bounds(start.getBoundingBox()));
            }
            item.put("bounds", boxes);
            if (links.contains(pos)) {
                var traversal = new ListTag();
                for (var start : manager.startsForStructure(pos.x(), pos.z(), structure -> true)) {
                    var link = position(start.getChunkPos());
                    link.putString("id", registry.getKey(start.getStructure()).toString());
                    traversal.add(link);
                }
                item.put("traversal", traversal);
            }
            result.add(item);
        }
        return result;
    }

    private static DataOutputStream open(String file) throws IOException {
        return new DataOutputStream(new BufferedOutputStream(
                Files.newOutputStream(Path.of(file), StandardOpenOption.CREATE_NEW)));
    }

    private void dump(Path name, List<LiveTerrain.Request> requests) throws Exception {
        var root = new CompoundTag();
        root.putInt("DataVersion", 5023);
        root.putLong("seed", state.seed());
        root.put("owners", owners());
        var targets = new ListTag();
        try (var raw = open(name + ".beard.bin")) {
            for (var request : requests) {
                targets.add(LiveStructureDensity.sample(manager, request, raw));
            }
        }
        root.put("targets", targets);
        try (var out = open(name + ".structures.nbt")) {
            NbtIo.write(root, out);
        }
    }
}
