// Unmodified Java Edition 26.4 End city placement, terrain gates and piece layout.
// Usage: EndCityVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.Optional;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.PiecesContainer;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.levelgen.structure.structures.EndCityPieces;
import net.minecraft.world.level.storage.LevelStorageSource;

class EndCityVectors {
    public static void main(String[] args) {
        // The stock game test runtime leaves non-daemon worker threads.
        // Close all local resources before ending this standalone JVM.
        try {
            run(args);
        } catch (Exception | AssertionError failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    private static void run(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "city-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Bootstrap the server's structure manager without entering its tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            for (long seed : new long[]{0L, 12345L, -91121234L, 0x123456789abcdefL}) {
                sample(server, rows, seed);
            }
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    static void sample(GameTestServer server, ListTag rows, long seed) {
        var registry = server.registryAccess();
        var templates = server.getStructureTemplateManager();
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.END);
        var height = LevelHeightAccessor.create(0, 256);
        var source = TheEndBiomeSource.create(registry.lookupOrThrow(Registries.BIOME));
        var generator = new NoiseBasedChunkGenerator(source, profile);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET,
                Identifier.withDefaultNamespace("end_cities"))).value();
        var placement = (RandomSpreadStructurePlacement) set.placement();
        var state = RandomState.createForTesting(noises, seed, profile.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), source, sets);
        var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
        var queries = new ArrayList<ChunkPos>();
        for (int i = -7; i < 7; ++i) {
            for (int j = -7; j < 7; ++j) queries.add(new ChunkPos(20 * i + 2, 20 * j + 1));
        }
        for (int i = 0; i < 16; ++i) {
            queries.add(new ChunkPos(1874960 - i * 27183, -1874959 + i * 13728));
        }
        for (var query : queries) {
            var owner = placement.getPotentialStructureChunk(seed, query.x(), query.z());
            if (!placement.isStructureChunk(context, owner.x(), owner.z())) throw new AssertionError(owner);
            var random = new WorldgenRandom(new LegacyRandomSource(0L));
            random.setLargeFeatureSeed(seed, owner.x(), owner.z());
            var rotation = Rotation.getRandom(random);
            int x = owner.getBlockX(7), z = owner.getBlockZ(7);
            int dx = rotation == Rotation.CLOCKWISE_90 || rotation == Rotation.CLOCKWISE_180 ? -5 : 5;
            int dz = rotation == Rotation.COUNTERCLOCKWISE_90 || rotation == Rotation.CLOCKWISE_180 ? -5 : 5;
            int[] ys = new int[4];
            int lowest = 256;
            for (int i = 0; i < ys.length; ++i) {
                ys[i] = generator.getFirstOccupiedHeight(x + (i / 2) * dx, z + (i % 2) * dz,
                        Heightmap.Types.WORLD_SURFACE_WG, height, state);
                lowest = Math.min(lowest, ys[i]);
            }
            var row = new CompoundTag();
            row.putLong("seed", seed);
            row.putIntArray("query", new int[]{query.x(), query.z()});
            row.putIntArray("owner", new int[]{owner.x(), owner.z()});
            row.putInt("rotation", rotation.ordinal());
            row.putIntArray("heights", ys);
            var result = set.tryGenerateStartInChunk(generator, registry, context, owner,
                    height, templates, Level.END, climate);
            if (result != null) {
                if (lowest < 60) throw new AssertionError(owner);
                var pieces = new ArrayList<StructurePiece>();
                EndCityPieces.startHouseTower(templates, new BlockPos(x, lowest, z), rotation, pieces, random);
                var replay = new StructureStart(result.getStructure(), owner, 0, new PiecesContainer(pieces));
                var saved = result.createTag(serialization, owner);
                if (!replay.createTag(serialization, owner).equals(saved)) throw new AssertionError(owner);
                row.put("start", saved);
                row.putInt("draws", random.getCount());
                row.putLong("next", random.nextLong());
                var bounds = result.getBoundingBox();
                row.putIntArray("bounds", new int[]{bounds.minX(), bounds.minY(), bounds.minZ(),
                        bounds.maxX(), bounds.maxY(), bounds.maxZ()});
                var targets = new ArrayList<Integer>();
                for (int cx = owner.x() - 8; cx <= owner.x() + 8; ++cx) {
                    for (int cz = owner.z() - 8; cz <= owner.z() + 8; ++cz) {
                        if (bounds.intersects(cx * 16, cz * 16, cx * 16 + 15, cz * 16 + 15)) {
                            targets.add(cx);
                            targets.add(cz);
                        }
                    }
                }
                row.putIntArray("targets", targets.stream().mapToInt(Integer::intValue).toArray());
            }
            rows.add(row);
        }
    }
}
