// Fresh 26.4 initial creature groups. Run only in a new private test directory.
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.List;
import java.util.Optional;

import net.minecraft.SharedConstants;
import net.minecraft.core.registries.BuiltInRegistries;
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
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.SpawnGroupData;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntitySpawnRequest;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.TagValueOutput;

final class CreatureVectors {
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
            var root = new CompoundTag();
            var rows = new ListTag();
            for (var id : List.of("camel", "horse", "donkey", "llama", "frog", "goat",
                    "mooshroom", "panda", "parrot", "turtle")) {
                for (int i = 0; i < 64; ++i) rows.add(group(server, id, i));
            }
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static CompoundTag save(GameTestServer server, Entity entity) {
        var output = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, server.registryAccess());
        if (!entity.save(output)) throw new AssertionError("Entity could not save");
        return output.buildResult();
    }

    private static CompoundTag group(GameTestServer server, String id, int seed) {
        var registry = server.registryAccess();
        var type = BuiltInRegistries.ENTITY_TYPE.getValue(Identifier.withDefaultNamespace(id));
        var region = new XoroshiroRandomSource(seed);
        var key = switch (seed % 3) {
            case 0 -> Biomes.SNOWY_PLAINS;
            case 1 -> Biomes.PLAINS;
            default -> Biomes.DESERT;
        };
        var biome = registry.lookupOrThrow(Registries.BIOME).getOrThrow(key);
        var difficulty = new DifficultyInstance(Difficulty.NORMAL, 0, 0, 0);
        var world = (WorldGenLevel) Proxy.newProxyInstance(CreatureVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY" -> -64;
                    case "getMaxY" -> 319;
                    case "getLevel" -> server.overworld();
                    case "getServer" -> server;
                    case "isClientSide" -> false;
                    case "getRandom" -> region;
                    case "registryAccess" -> registry;
                    case "enabledFeatures" -> server.overworld().enabledFeatures();
                    case "environmentAttributes" -> server.overworld().environmentAttributes();
                    case "getBiome" -> biome;
                    case "getCurrentDifficultyAt" -> difficulty;
                    case "getEntities" -> List.of();
                    case "playSound", "gameEvent" -> null;
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
        var members = new ListTag();
        var reason = EntitySpawnReason.CHUNK_GENERATION;
        SpawnGroupData group = null;
        for (int i = 0; i < 4; ++i) {
            var mob = (Mob) type.create(server.overworld(), reason);
            mob.snapTo(-3.5, 64.0, 11.5, 27.0f, 0.0f);
            mob.getRandom().setSeed(~(4L * seed + i));
            group = mob.finalizeSpawn(world, difficulty, reason, group);
            var entry = new CompoundTag();
            entry.putLong("private_next", mob.getRandom().nextLong());
            var placed = save(server, mob);
            var input = TagValueInput.create(ProblemReporter.DISCARDING, registry, placed);
            var restored = EntityType.create(input, server.overworld(),
                    new EntitySpawnRequest(EntitySpawnReason.LOAD, false)).orElseThrow();
            entry.put("saved", save(server, restored));
            members.add(entry);
        }
        var row = new CompoundTag();
        row.putString("type", "minecraft:" + id);
        row.putString("biome", key.identifier().toString());
        row.putLong("seed", seed);
        row.putLong("next", region.nextLong());
        row.put("members", members);
        return row;
    }
}
