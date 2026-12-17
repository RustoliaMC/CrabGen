// Java Edition 26.4 chunk dependency and single-FULL-request probe.
// Compile alongside NetherFeatureVectors and TerrainVectors.
// Usage: ChunkStatusVectors [NEW_DIRECTORY [--terrain]]
import java.nio.file.Files;
import java.nio.file.Path;
import net.minecraft.SharedConstants;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ChunkLevel;
import net.minecraft.server.level.ChunkMap;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.chunk.status.ChunkPyramid;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.WorldOptions;
import net.minecraft.world.level.storage.LevelStorageSource;

class ChunkStatusVectors {
    public static void main(String[] args) {
        try {
            SharedConstants.tryDetectVersion();
            if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
            Bootstrap.bootStrap();
            boolean terrain = args.length == 2 && args[1].equals("--terrain");
            if (args.length > 1 && !terrain) throw new IllegalArgumentException("Expected [NEW_DIRECTORY [--terrain]]");
            report();
            if (args.length > 0) probe(Path.of(args[0]), terrain);
        } catch (Exception | AssertionError failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0); // The stock game test runtime leaves non-daemon workers.
    }

    private static void report() {
        var generate = ChunkPyramid.GENERATION_PYRAMID;
        var fresh = generate.getStepTo(ChunkStatus.FULL);
        var loaded = ChunkPyramid.LOADING_PYRAMID.getStepTo(ChunkStatus.FULL);
        for (var status : ChunkStatus.getStatusList()) {
            var step = generate.getStepTo(status);
            System.out.println(status.getName() + " fresh=" + fresh.getAccumulatedRadiusOf(status)
                    + " load=" + loaded.getAccumulatedRadiusOf(status)
                    + " write=" + step.blockStateWriteRadius() + " direct=" + step.directDependencies().asList());
        }
        int forced = ChunkMap.FORCED_TICKET_LEVEL;
        for (int level = forced; level <= ChunkLevel.MAX_LEVEL; ++level) {
            var status = ChunkLevel.generationStatus(level);
            System.out.println("forced distance=" + (level - forced) + " ticket=" + level
                    + " availability=" + ChunkLevel.fullStatus(level) + " status=" + status.getName());
        }
    }

    private static void probe(Path out, boolean terrain) throws Exception {
        var storage = LevelStorageSource.createDefault(Files.createDirectory(out));
        try (var access = storage.createAccess("probe");
             var server = NetherFeatureVectors.server(access, ServerPacksSource.createPackRepository(access),
                     new WorldOptions(12345L, true, false))) {
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            // Each sample has a known structure start three chunks to its east.
            request(server.overworld(), 1004, 1045, terrain);
            request(server.getLevel(Level.NETHER), -97, 5, terrain);
            request(server.getLevel(Level.END), -120, -78, terrain);
        }
    }

    private static void request(ServerLevel level, int x, int z, boolean terrain) {
        var goal = terrain ? ChunkStatus.TERRAIN : ChunkStatus.FULL;
        int radius = terrain ? 2 : 0;
        for (int dx = -radius; dx <= radius; ++dx) {
            for (int dz = -radius; dz <= radius; ++dz) {
                var chunk = level.getChunk(x + dx, z + dz, goal, true);
                if (chunk == null || chunk.getPersistedStatus() != goal) throw new AssertionError(goal);
            }
        }
        System.out.println(goal.getName() + " " + level.dimension().identifier() + " " + x + " " + z);
    }
}
