// Structure placement for the 26.4 neighborhood replay. No server tick loop.
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

import it.unimi.dsi.fastutil.longs.LongOpenHashSet;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.entity.vehicle.minecart.MinecartChest;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.storage.LevelStorageSource;

final class NeighborhoodStructures {
    private record Cart(BlockPos at, long loot) {}
    private record Slot(int step, int index, String id) {}

    final GameTestServer server;
    private final List<Slot> slots = new ArrayList<>();
    private final Map<ChunkPos, List<Cart>> carts = new HashMap<>();
    private final Map<String,Map<Long,StructureStart>> starts = new HashMap<>();
    private final Map<ChunkPos,List<BlockPos>> guardians = new HashMap<>();
    private final boolean monuments;
    private final NoiseBasedChunkGenerator generator;
    private final java.lang.reflect.Method writable;

    static void run(Path output, NeighborhoodVectors.Pass pass, boolean zero) {
        try {
            var storage = LevelStorageSource.createDefault(
                    Files.createTempDirectory(Path.of("."), "structure-replay-"));
            try (var access = storage.createAccess("probe");
                 var server = GameTestServer.create(Thread.currentThread(), access,
                         ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
                var init = GameTestServer.class.getDeclaredMethod("initServer");
                init.setAccessible(true);
                init.invoke(server);
                NeighborhoodVectors.square(output, server, pass, zero);
            }
        } catch (Exception | AssertionError error) {
            error.printStackTrace();
            System.exit(1);
        }
        // GameTestServer leaves non-daemon threads after shutdown.
        System.exit(0);
    }

    NeighborhoodStructures(GameTestServer server, NoiseBasedChunkGenerator generator, RandomState state,
            LevelHeightAccessor height, long seed, int first, int side, boolean monuments) throws Exception {
        this.monuments = monuments;
        this.server = server;
        this.generator = generator;
        writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var registry = server.registryAccess();
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var indexes = new HashMap<Integer,Integer>();
        for (var structure : structures) {
            int step = structure.step().ordinal();
            int index = indexes.merge(step, 1, Integer::sum) - 1;
            String id = structures.getKey(structure).toString();
            if (id.equals("minecraft:mineshaft") || id.equals("minecraft:mineshaft_mesa")
                    || monuments && id.equals("minecraft:monument")) {
                slots.add(new Slot(step, index, id));
                starts.put(id, new HashMap<>());
            }
        }
        if (slots.size() != (monuments ? 3 : 2)) throw new AssertionError(slots);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var selected = monuments ? List.of("mineshafts", "ocean_monuments") : List.of("mineshafts");
        var source = generator.getBiomeSource();
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), source, sets);
        for (int x = first - 8; x < first + side + 8; ++x) {
            for (int z = first - 8; z < first + side + 8; ++z) {
                for (String family : selected) {
                    var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET,
                            Identifier.withDefaultNamespace(family))).value();
                    if (!set.placement().isStructureChunk(context, x, z)) continue;
                    var owner = new ChunkPos(x, z);
                    var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
                    var start = set.tryGenerateStartInChunk(generator, registry, context, owner, height,
                            server.getStructureTemplateManager(), Level.OVERWORLD, climate);
                    if (start != null && !start.getPieces().isEmpty()) {
                        starts.get(structures.getKey(start.getStructure()).toString()).put(owner.pack(), start);
                    }
                }
            }
        }
    }

    void guardian(Object entity) {
        var elder = (net.minecraft.world.entity.monster.ElderGuardian)entity;
        var pos = elder.blockPosition();
        if (elder.getX() != pos.getX() + 0.5 || elder.getY() != pos.getY()
                || elder.getZ() != pos.getZ() + 0.5 || elder.getHealth() != elder.getMaxHealth()) {
            throw new AssertionError("Unexpected guardian");
        }
        guardians.computeIfAbsent(ChunkPos.containing(pos), k -> new ArrayList<>()).add(pos);
    }

    boolean capture(Object entity) {
        var cart = (MinecartChest)entity;
        var pos = cart.blockPosition();
        if (cart.getX() != pos.getX() + 0.5 || cart.getY() != pos.getY() + 0.5
                || cart.getZ() != pos.getZ() + 0.5
                || !cart.getContainerLootTable().identifier().toString().equals("minecraft:chests/abandoned_mineshaft")) {
            throw new AssertionError("Unexpected cart");
        }
        var owner = new ChunkPos(pos.getX() >> 4, pos.getZ() >> 4);
        carts.computeIfAbsent(owner, k -> new ArrayList<>()).add(new Cart(pos, cart.getContainerLootTableSeed()));
        return true;
    }

    void dump(DataOutputStream out, ChunkPos chunk) throws IOException {
        var records = carts.getOrDefault(chunk, List.of());
        out.writeInt(records.size());
        for (var entry : records) {
            out.writeInt(entry.at().getX());
            out.writeInt(entry.at().getY());
            out.writeInt(entry.at().getZ());
            out.writeLong(entry.loot());
        }
        if (monuments) {
            var elders = guardians.getOrDefault(chunk, List.of());
            out.writeInt(elders.size());
            for (var pos : elders) {
                out.writeInt(pos.getX());
                out.writeInt(pos.getY());
                out.writeInt(pos.getZ());
            }
        }
    }

    void place(DataOutputStream out, WorldGenLevel level, ChunkAccess chunk, int step,
            long decoration, WorldgenRandom random) throws Exception {
        var registry = server.registryAccess().lookupOrThrow(Registries.STRUCTURE);
        var pos = chunk.getPos();
        for (var slot : slots) {
            if (slot.step() != step) continue;
            var clip = (BoundingBox)writable.invoke(null, chunk);
            var sources = new LongOpenHashSet();
            for (int x = pos.x() - 8; x <= pos.x() + 8; ++x) {
                for (int z = pos.z() - 8; z <= pos.z() + 8; ++z) {
                    long key = new ChunkPos(x, z).pack();
                    var start = starts.get(slot.id()).get(key);
                    if (start != null && registry.getKey(start.getStructure()).toString().equals(slot.id())
                            && start.getBoundingBox().intersects(clip.minX(),clip.minZ(),clip.maxX(),clip.maxZ())) {
                        sources.add(key);
                    }
                }
            }
            random.setFeatureSeed(decoration, slot.index(), step);
            int before = random.getCount();
            for (long key : sources) {
                starts.get(slot.id()).get(key).placeInChunk(level, null, generator, random, clip, pos);
            }
            out.writeByte(128 | step);
            out.writeShort(slot.index());
            out.writeBoolean(!sources.isEmpty());
            out.writeInt(random.getCount() - before);
        }
    }
}
