// Unmodified 26.4 placement of outposts, trail ruins and ancient cities.
// Compile with SettlementBlockVectors and TrialBlockVectors.
import java.util.List;
import net.minecraft.world.level.ChunkPos;

final class RelicBlockVectors {
    public static void main(String[] args) {
        SettlementBlockVectors.launch(args, (server, rows) -> {
            SettlementBlockVectors.sample(server, rows, 12345L, "pillager_outposts",
                    List.of(new ChunkPos(-1554704, 809517)));
            SettlementBlockVectors.sample(server, rows, 0L, "pillager_outposts", List.of(
                    new ChunkPos(243880, 398674), new ChunkPos(787562, -804982),
                    new ChunkPos(282990, -1480864), new ChunkPos(-379893, -1116562),
                    new ChunkPos(251952, -495601), new ChunkPos(1105441, 403408),
                    new ChunkPos(1499296, 442720), new ChunkPos(-945716, 575382),
                    new ChunkPos(-864651, -199197)));
            SettlementBlockVectors.sample(server, rows, 0L, "trail_ruins", List.of(
                    new ChunkPos(241026, 647603), new ChunkPos(-1052349, -1452885),
                    new ChunkPos(-381778, -1374344)));
            // This city includes both multi-template camps and the ice box list.
            SettlementBlockVectors.sample(server, rows, 0L, "ancient_cities",
                    List.of(new ChunkPos(-1405957, 186440)));
            SettlementBlockVectors.sample(server, rows, 12345L, "ancient_cities",
                    List.of(new ChunkPos(382850, -457023)));
        });
    }
}
