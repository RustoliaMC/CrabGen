// Java Edition 26.4 End sentry constructor probe.
// Compile alongside the settlement helpers. Usage: ShulkerVectors CITY_BLOCKS NEW_OUTPUT
import java.io.BufferedInputStream;
import java.io.DataInputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HashSet;
import java.util.UUID;

import net.minecraft.core.BlockPos;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.NbtIo;
import net.minecraft.network.syncher.SynchedEntityData;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityProcessor;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntitySpawnRequest;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.monster.Shulker;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.storage.TagValueOutput;

class ShulkerVectors {
    private record Inputs(UUID id, long seed) {}
    private static final ThreadLocal<Inputs> pending = new ThreadLocal<>();

    // Entity calls this hook after creating its UUID. LivingEntity still
    // performs all rotation draws, including the initial yaw, itself.
    private static final class Controlled extends Shulker {
        Controlled(ServerLevel level) {
            super(EntityTypes.SHULKER, level);
        }

        @Override
        protected void defineSynchedData(SynchedEntityData.Builder builder) {
            super.defineSynchedData(builder);
            var input = pending.get();
            setUUID(input.id());
            getRandom().setSeed(input.seed());
        }
    }

    private static Inputs inputs(long seed, BlockPos at) throws Exception {
        // Independently encode CrabGen's deterministic fresh identity.
        var digest = MessageDigest.getInstance("SHA-256");
        byte[] dim = "minecraft:the_end".getBytes(StandardCharsets.US_ASCII);
        byte[] type = "minecraft:shulker".getBytes(StandardCharsets.US_ASCII);
        digest.update("CrabGen/entity/v1\0".getBytes(StandardCharsets.US_ASCII));
        digest.update(ByteBuffer.allocate(16).putLong(seed).putLong(dim.length).array());
        digest.update(dim);
        digest.update(ByteBuffer.allocate(20).putInt(at.getX()).putInt(at.getY())
                .putInt(at.getZ()).putLong(type.length).array());
        digest.update(type);
        byte[] id = digest.digest(new byte[4]); // ordinal zero
        id[6] = (byte)(0x80 | (id[6] & 15));
        id[8] = (byte)(0x80 | (id[8] & 63));
        var words = ByteBuffer.wrap(id);
        var uuid = new UUID(words.getLong(), words.getLong());
        digest.update("CrabGen/shulker/v1\0".getBytes(StandardCharsets.US_ASCII));
        digest.update(id, 0, 16);
        return new Inputs(uuid, ByteBuffer.wrap(digest.digest()).getLong());
    }

    public static void main(String[] args) {
        if (args.length != 2) throw new IllegalArgumentException("Expected city blocks and new output");
        SettlementBlockVectors.launch(new String[]{args[1]},
                (server, rows) -> sample(server, rows, Path.of(args[0])));
    }

    private static void sample(GameTestServer server, ListTag rows, Path path) throws Exception {
        var level = server.getLevel(Level.END);
        var positions = new HashSet<BlockPos>();
        CompoundTag fixture;
        try (var file = new DataInputStream(new BufferedInputStream(Files.newInputStream(path)))) {
            fixture = NbtIo.read(file, NbtAccounter.create(64L << 20));
        }
        for (var city : fixture.getListOrEmpty("rows")) {
            var item = (CompoundTag)city;
            long seed = item.getLong("seed").orElseThrow();
            for (var target : item.getListOrEmpty("targets")) {
                var events = ((CompoundTag)target).getIntArray("events").orElseThrow();
                for (int i = 0; i < events.length; i += 4) {
                    if (events[i] != -5) continue;
                    var at = new BlockPos(events[i+1], events[i+2], events[i+3]);
                    if (!positions.add(at)) throw new AssertionError("Duplicate marker " + at);
                    rows.add(record(level, seed, at));
                }
            }
        }
        if (positions.size() != 104) throw new AssertionError("Unexpected markers " + positions.size());
    }

    private static CompoundTag record(ServerLevel level, long seed, BlockPos at) throws Exception {
        var row = new CompoundTag();
        row.putLong("seed", seed);
        row.putIntArray("at", new int[]{at.getX(), at.getY(), at.getZ()});
        for (String key : new String[]{"first", "second"}) {
            var nativeMob = EntityTypes.SHULKER.create(level, EntitySpawnReason.STRUCTURE);
            row.put(key, place(level, at, nativeMob));
        }
        pending.set(inputs(seed, at));
        try {
            var placed = place(level, at, new Controlled(level));
            var request = new EntitySpawnRequest(EntitySpawnReason.LOAD, false);
            var loaded = EntityType.loadEntityRecursive(placed, level, request, EntityProcessor.NOP);
            row.put("placed", placed);
            row.put("saved", save(level, loaded));
        } finally {
            pending.remove();
        }
        return row;
    }

    private static CompoundTag place(ServerLevel level, BlockPos at, Shulker mob) {
        mob.setPos(at.getX() + 0.5, at.getY(), at.getZ() + 0.5);
        return save(level, mob);
    }

    private static CompoundTag save(ServerLevel level, Entity entity) {
        var out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, level.registryAccess());
        if (!entity.save(out)) throw new AssertionError("Expected root entity");
        return out.buildResult();
    }
}
