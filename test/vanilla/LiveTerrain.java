// Fresh normal Overworld terrain on Java Edition 26.3. No level or server.
import java.io.BufferedOutputStream;
import java.io.BufferedWriter;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.function.Function;
import java.util.function.Predicate;
import java.util.stream.Collectors;
import it.unimi.dsi.fastutil.objects.ObjectOpenHashSet;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.HolderLookup;
import net.minecraft.core.IdMapper;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.BlockTags;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.Strategy;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructureStart;

final class LiveTerrain {
    record Request(long seed, ChunkPos pos) {}
    record Sample(ProtoChunk chunk, BiomeManager lookup) {}

    // No structure starts or references. Fail on accidental dependencies
    // through the inherited level and structure check, both deliberately absent.
    private static final class EmptyStarts extends StructureManager {
        EmptyStarts(long seed) {
            super(null, new WorldOptions(seed, false, false), null);
        }

        @Override
        public List<StructureStart> startsForStructure(int x, int z, Predicate<Structure> condition) {
            return List.of();
        }
    }

    private final IdMapper<Holder<Biome>> ids = new IdMapper<>();
    final PalettedContainerFactory palettes;
    final NoiseBasedChunkGenerator generator;
    final LevelHeightAccessor height;
    final java.util.function.LongFunction<RandomState> states;
    private RandomState state;
    private EmptyStarts structures;

    private static HolderLookup.Provider defaults() throws IOException {
        var access = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            TagLoader.loadTagsForExistingRegistries(packs, access).forEach(tags -> tags.apply());
        }
        return VanillaRegistries.createWorldLookup();
    }

    LiveTerrain(Path directory, HolderLookup.Provider registry) throws IOException {
        if (!Blocks.BEDROCK.defaultBlockState().is(BlockTags.UNCARVABLE)
                || !Blocks.DIRT.defaultBlockState().is(BlockTags.DIRT)) {
            throw new IllegalStateException("Missing block tags");
        }
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        states = seed -> RandomState.create(noises, seed, settings.value());
        var shape = settings.value().noiseSettings();
        if (shape.minY() != -64 || shape.height() != 384) throw new IllegalStateException("Vertical range");
        height = LevelHeightAccessor.create(shape.minY(), shape.height());
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), settings);
        var biomes = registry.lookupOrThrow(Registries.BIOME);
        var names = new StringBuilder();
        biomes.listElements().sorted(Comparator.comparing(h -> h.key().identifier().toString())).forEach(holder -> {
            ids.add(holder);
            names.append(ids.getId(holder)).append('\t').append(holder.key().identifier()).append('\n');
        });
        dictionary(directory.resolve("biomes.tsv"), names.toString());
        dictionary(directory.resolve("blocks.tsv"), blocks());
        palettes = new PalettedContainerFactory(
                Strategy.createForBlockStates(Block.BLOCK_STATE_REGISTRY), Blocks.AIR.defaultBlockState(), null,
                Strategy.createForBiomes(ids), biomes.getOrThrow(Biomes.PLAINS), null);
    }

    private static void dictionary(Path file, String text) throws IOException {
        if (!Files.exists(file)) Files.writeString(file, text, StandardOpenOption.CREATE_NEW);
        if (!text.equals(Files.readString(file))) throw new IOException("Different dictionary " + file);
    }

    private static String blocks() {
        var table = new StringBuilder();
        for (var block : Block.BLOCK_STATE_REGISTRY) {
            var id = Block.BLOCK_STATE_REGISTRY.getId(block);
            var properties = block.getValues().map(Object::toString).sorted().collect(Collectors.joining(","));
            table.append(id).append('\t').append(BuiltInRegistries.BLOCK.getKey(block.getBlock()))
                    .append('\t').append(properties).append('\n');
        }
        return table.toString();
    }

    private Sample build(Request request) {
        if (state == null || state.seed() != request.seed()) {
            state = states.apply(request.seed());
            structures = new EmptyStarts(request.seed());
        }
        return build(request, state, structures, at -> {
            var chunk = new ProtoChunk(at, UpgradeData.EMPTY, height, palettes, null);
            chunk.setPersistedStatus(ChunkStatus.STRUCTURE_REFERENCES);
            return chunk;
        });
    }

    Sample build(Request request, RandomState state, StructureManager structures,
                 Function<ChunkPos, ProtoChunk> source) {
        var pos = request.pos();
        var chunks = new ProtoChunk[3][3];
        var possible = new ObjectOpenHashSet<Holder<Biome>>();
        for (int z = -1; z <= 1; ++z) {
            for (int x = -1; x <= 1; ++x) {
                var at = new ChunkPos(pos.x() + x, pos.z() + z);
                var chunk = source.apply(at);
                if (!chunk.getPersistedStatus().isOrAfter(ChunkStatus.BIOMES)) {
                    generator.createBiomes(state, Blender.empty(), structures, chunk).join();
                    chunk.setPersistedStatus(ChunkStatus.BIOMES);
                }
                chunk.collectBiomesInPalette(possible);
                chunks[z + 1][x + 1] = chunk;
            }
        }
        var manager = new BiomeManager((x, y, z) ->
                chunks[(z >> 2) - pos.z() + 1][(x >> 2) - pos.x() + 1].getNoiseBiome(x, y, z),
                BiomeManager.obfuscateSeed(request.seed()));
        var center = chunks[1][1];
        // A null region selects the generator's uncached carver biome lookup.
        generator.buildTerrain(center, Blender.empty(), state, structures, manager, null, possible).join();
        Heightmap.primeHeightmaps(center, ChunkStatus.TERRAIN.heightmapsAfter());
        center.setPersistedStatus(ChunkStatus.TERRAIN);
        return new Sample(center, manager);
    }

    private static void noUnexpectedWork(ProtoChunk chunk, boolean capturesStructures) {
        var ticks = chunk.getTicksForSerialization(0L);
        if (!ticks.blocks().isEmpty() || !ticks.fluids().isEmpty()
                || !chunk.getEntities().isEmpty() || !chunk.getBlockEntitiesPos().isEmpty()
                || (!capturesStructures && (!chunk.getAllStarts().isEmpty() || !chunk.getAllReferences().isEmpty()))) {
            throw new IllegalStateException("Uncaptured effects at " + chunk.getPos());
        }
    }

    private static void heights(DataOutputStream out, ProtoChunk chunk, Heightmap.Types... types) throws IOException {
        for (var type : types) {
            if (!chunk.hasPrimedHeightmap(type)) throw new IllegalStateException("Unprimed " + type);
            for (int z = 0; z < 16; z++) {
                for (int x = 0; x < 16; x++) out.writeShort(chunk.getHeight(type, x, z) + 1);
            }
        }
    }

    private static int index(int x, int y, int z) {
        return (x & 15) + 16 * (z & 15) + 256 * (y + 64);
    }

    private static void id(DataOutputStream out, int value) throws IOException {
        if (value < 0 || value > 65535) throw new IllegalStateException("Out-of-range id " + value);
        out.writeShort(value);
    }

    private void emit(Request request, Sample sample, DataOutputStream raw, DataOutputStream zoom,
                      DataOutputStream live, BufferedWriter diagnostics) throws IOException {
        var chunk = sample.chunk();
        var pos = chunk.getPos();
        raw.writeLong(request.seed());
        raw.writeInt(pos.x());
        raw.writeInt(pos.z());
        var point = new BlockPos.MutableBlockPos();
        for (int y = -64; y < 320; y++) {
            for (int z = pos.getMinBlockZ(); z < pos.getMinBlockZ() + 16; z++) {
                for (int x = pos.getMinBlockX(); x < pos.getMinBlockX() + 16; x++) {
                    id(raw, Block.BLOCK_STATE_REGISTRY.getId(chunk.getBlockState(point.set(x, y, z))));
                    id(zoom, ids.getId(sample.lookup().getBiome(x, y, z)));
                }
            }
        }
        for (int y = -16; y < 80; y++) {
            for (int z = pos.z() * 4; z < pos.z() * 4 + 4; z++) {
                for (int x = pos.x() * 4; x < pos.x() * 4 + 4; x++) {
                    id(raw, ids.getId(chunk.getNoiseBiome(x, y, z)));
                }
            }
        }
        byte[] marked = new byte[98304];
        int requests = 0, unique = 0;
        var pending = chunk.getPostProcessing();
        if (pending.length != 24) throw new IllegalStateException("Wrong section count");
        for (int section = 0; section < pending.length; section++) {
            if (pending[section] == null) continue;
            for (short value : pending[section]) {
                var p = ProtoChunk.unpackOffsetCoordinates(value, section - 4, pos);
                int i = index(p.getX(), p.getY(), p.getZ());
                ++requests;
                if (marked[i] == 0) ++unique;
                marked[i] = 1;
            }
        }
        raw.write(marked);
        heights(raw, chunk, Heightmap.Types.WORLD_SURFACE_WG, Heightmap.Types.OCEAN_FLOOR_WG);
        heights(live, chunk, Heightmap.Types.WORLD_SURFACE, Heightmap.Types.OCEAN_FLOOR,
                Heightmap.Types.MOTION_BLOCKING, Heightmap.Types.MOTION_BLOCKING_NO_LEAVES);
        for (var values : pending) {
            raw.writeInt(values == null ? 0 : values.size());
            if (values != null) for (short value : values) raw.writeShort(value);
        }
        diagnostics.write(request.seed() + "\t" + pos.x() + "\t" + pos.z() + "\t" + requests + "\t" + unique + "\n");
    }

    private static DataOutputStream stream(Path file) throws IOException {
        return new DataOutputStream(new BufferedOutputStream(Files.newOutputStream(file, StandardOpenOption.CREATE_NEW)));
    }

    static List<Request> requests(Path file) throws IOException {
        var result = new ArrayList<Request>();
        for (String row : Files.readAllLines(file)) {
            if (row.isBlank() || row.stripLeading().startsWith("#")) continue;
            String[] fields = row.strip().split("\\s+");
            if (fields.length != 3) throw new IOException("Expected SEED X Z");
            int x = Integer.parseInt(fields[1]), z = Integer.parseInt(fields[2]);
            if (x < -1875000 || x >= 1875000 || z < -1875000 || z >= 1875000) throw new IOException("Coordinates");
            result.add(new Request(Long.parseLong(fields[0]), new ChunkPos(x, z)));
        }
        if (result.isEmpty()) throw new IOException("Empty input");
        return result;
    }

    public static void main(String[] args) throws IOException {
        if (args.length != 2) throw new IllegalArgumentException("Expected INPUT.txt OUTPUT_PREFIX");
        LiveStatus.bootstrap();
        var name = Path.of(args[1]).toAbsolutePath();
        var requests = requests(Path.of(args[0]));
        var probe = new LiveTerrain(name.getParent(), defaults());
        probe.write(name, requests, probe::build, false);
    }

    void write(Path name, List<Request> requests, Function<Request, Sample> build,
               boolean capturesStructures) throws IOException {
        try (var raw = stream(Path.of(name + ".bin"));
             var zoom = stream(Path.of(name + ".zoom.bin"));
             var live = stream(Path.of(name + ".live.bin"));
             var diagnostics = Files.newBufferedWriter(Path.of(name + ".tsv"), StandardOpenOption.CREATE_NEW)) {
            raw.writeBytes("CG263TER");
            raw.writeInt(5023);
            raw.writeInt(requests.size());
            diagnostics.write("seed\tx\tz\tmarks\tunique\n");
            for (int i = 0; i < requests.size(); ++i) {
                var request = requests.get(i);
                var sample = build.apply(request);
                noUnexpectedWork(sample.chunk(), capturesStructures);
                emit(request, sample, raw, zoom, live, diagnostics);
                if ((i + 1) % 64 == 0 || i + 1 == requests.size()) {
                    System.out.println("Captured " + (i + 1) + "/" + requests.size() + " last=" + request);
                }
            }
        }
    }
}
