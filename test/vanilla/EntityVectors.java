// Fresh 26.4 structure entities. Run only in a new private test directory.
import java.io.DataOutputStream;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.Optional;

import net.minecraft.SharedConstants;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.ServerLevelAccessor;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.TagValueOutput;
import net.minecraft.world.level.storage.loot.BuiltInLootTables;

final class EntityVectors {
    public static void main(String[] args) {
        // GameTestServer leaves background threads after shutdown.
        try {
            run(args);
        } catch (Exception | AssertionError error) {
            error.printStackTrace();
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "entities-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            // Entity constructors require a ServerLevel. No server tick loop.
            var rows = new ListTag();
            for (long seed : new long[]{12345, 0, Long.MIN_VALUE, -1}) {
                sample(server, seed, rows);
            }
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static CompoundTag save(GameTestServer server, Entity entity) {
        var output = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, server.registryAccess());
        if (!entity.save(output)) throw new AssertionError("Entity could not save");
        return output.buildResult();
    }

    private static void sample(GameTestServer server, long seed, ListTag rows) {
        var registry = server.registryAccess();
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.OVERWORLD).value();
        var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed, settings);
        var factory = state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random"));
        var reason = EntitySpawnReason.STRUCTURE;
        var difficulty = new DifficultyInstance(Difficulty.NORMAL, 0, 0, 0);
        for (int i = 0; i < 32; i++) {
            int x = i * 17 - 149, y = i - 5, z = 277 - i * 15;
            long loot = switch (i) {
                case 0 -> 0;
                case 1 -> Long.MIN_VALUE;
                case 2 -> Long.MAX_VALUE;
                default -> seed ^ i;
            };
            var cart = EntityTypes.CHEST_MINECART.create(server.overworld(), reason);
            cart.snapTo(x + 0.5, y + 0.5, z + 0.5, 0, 0);
            cart.setContainerLootTable(BuiltInLootTables.ABANDONED_MINESHAFT);
            cart.setContainerLootTableSeed(loot);

            var source = factory.at(new ChunkPos(x >> 4, z >> 4).getWorldPosition());
            int preceding = i % 5;
            for (int k = 0; k < preceding; k++) source.nextLong();
            var region = (ServerLevelAccessor) Proxy.newProxyInstance(EntityVectors.class.getClassLoader(),
                    new Class<?>[]{ServerLevelAccessor.class}, (proxy, method, args) -> {
                        if (method.getName().equals("getRandom")) return source;
                        throw new AssertionError(method.getName());
                    });
            var elder = EntityTypes.ELDER_GUARDIAN.create(server.overworld(), reason);
            elder.heal(elder.getMaxHealth());
            elder.snapTo(x + 0.5, y, z + 0.5, 0, 0);
            elder.finalizeSpawn(region, difficulty, reason, null);

            var row = new CompoundTag();
            row.putLong("seed", seed);
            row.putIntArray("block", new int[]{x, y, z});
            row.putLong("loot", loot);
            row.putInt("preceding", preceding);
            row.putLong("next", source.nextLong());
            row.put("cart", save(server, cart));
            row.put("elder", save(server, elder));
            rows.add(row);
        }
    }
}
