// Stock Java Edition 26.3 status dependencies, with no world or server.
import java.util.stream.Collectors;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.level.ChunkLevel;
import net.minecraft.server.level.ChunkMap;
import net.minecraft.world.level.chunk.status.ChunkDependencies;
import net.minecraft.world.level.chunk.status.ChunkPyramid;
import net.minecraft.world.level.chunk.status.ChunkStatus;

final class LiveStatus {
    static void bootstrap() {
        SharedConstants.tryDetectVersion();
        var version = SharedConstants.getCurrentVersion();
        if (!"26.3".equals(version.id()) || version.dataVersion().version() != 5023) {
            throw new IllegalStateException("Expected 26.3 / 5023, got " + version);
        }
        Bootstrap.bootStrap();
    }

    private static String layers(ChunkDependencies dependencies) {
        return dependencies.asList().stream().map(ChunkStatus::getName).collect(Collectors.joining(","));
    }

    public static void main(String[] args) {
        var out = System.out;
        bootstrap();
        out.println("pyramid\tstatus\twrite_radius\tdirect\taccumulated\theights");
        for (var pyramid : new ChunkPyramid[]{ChunkPyramid.GENERATION_PYRAMID, ChunkPyramid.LOADING_PYRAMID}) {
            for (var status : ChunkStatus.getStatusList()) {
                var step = pyramid.getStepTo(status);
                out.println(String.join("\t",
                        pyramid == ChunkPyramid.GENERATION_PYRAMID ? "generate" : "load",
                        status.getName(), Integer.toString(step.blockStateWriteRadius()),
                        layers(step.directDependencies()), layers(step.accumulatedDependencies()),
                        status.heightmapsAfter().toString()));
            }
        }
        out.println("ticket\tlevel\tavailability\tstatus");
        for (int level = ChunkMap.FORCED_TICKET_LEVEL; level <= ChunkLevel.MAX_LEVEL; level++) {
            out.println("ticket\t" + level + "\t" + ChunkLevel.fullStatus(level)
                    + "\t" + ChunkLevel.generationStatus(level).getName());
        }
    }
}
