// Fresh 26.4 igloo and marine entities. Run only in a new private test directory.
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.List;
import java.util.Optional;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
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
import net.minecraft.util.SpecialDates;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntitySpawnRequest;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.level.ServerLevelAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BrushableBlockEntity;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructurePlaceSettings;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.TagValueOutput;
import net.minecraft.world.level.storage.loot.BuiltInLootTables;

final class TemplateEntityVectors {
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
        if (SpecialDates.isHalloween()) {
            throw new IllegalStateException("These controls require non-seasonal spawn rules");
        }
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
            root.put("igloo", igloo(server));
            root.put("containers", containers(server));
            root.put("drowned", drowned(server));
            NbtIo.write(root, out);
        }
    }

    private static CompoundTag save(GameTestServer server, Entity entity) {
        var output = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, server.registryAccess());
        if (!entity.save(output)) throw new AssertionError("Entity could not save");
        return output.buildResult();
    }

    private static ListTag igloo(GameTestServer server) {
        var output = new ListTag();
        var bed = BuiltInRegistries.BLOCK.getValue(Identifier.withDefaultNamespace("red_bed"));
        if (bed == Blocks.AIR || bed.defaultBlockState().hasBlockEntity()) {
            throw new AssertionError("unexpected red bed block entity");
        }
        for (var rotation : Rotation.values()) {
            var mobs = new ListTag();
            var entities = new HashMap<BlockPos, BlockEntity>();
            var blocks = new HashMap<BlockPos, BlockState>();
            var air = Blocks.AIR.defaultBlockState();
            var random = new XoroshiroRandomSource(0);
            var level = (WorldGenLevel) Proxy.newProxyInstance(TemplateEntityVectors.class.getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getLevel" -> server.overworld();
                        case "getServer" -> server;
                        case "isClientSide" -> false;
                        case "getRandom" -> random;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        case "getBlockState" -> blocks.getOrDefault(args[0], air);
                        case "getFluidState" -> blocks.getOrDefault(args[0], air).getFluidState();
                        case "getBlockEntity" -> entities.get(args[0]);
                        case "setBlock" -> {
                            var pos = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            blocks.put(pos, state);
                            entities.remove(pos);
                            if (state.getBlock() instanceof EntityBlock block && block != Blocks.STRUCTURE_BLOCK) {
                                var entity = block.newBlockEntity(pos, state);
                                if (entity != null) entities.put(pos, entity);
                            }
                            yield true;
                        }
                        case "addFreshEntityWithPassengers" -> {
                            mobs.add(save(server, (Entity) args[0]));
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
            var origin = new BlockPos(-24, 36, 67);
            for (String name : List.of("igloo/bottom", "igloo/top")) {
                var piece = server.getStructureTemplateManager().getOrEmpty(Identifier.withDefaultNamespace(name));
                var settings = new StructurePlaceSettings().setKnownShape(true).setRotation(rotation);
                if (settings.shouldFinalizeEntities()) throw new AssertionError("unexpected finalization");
                if (!piece.placeInWorld(level, origin, origin, settings, random, 2)) {
                    throw new AssertionError("empty template " + name);
                }
                origin = origin.above(15);
            }
            var row = new CompoundTag();
            var saved = new ListTag();
            for (var entry : entities.entrySet()) {
                var data = new CompoundTag();
                data.putInt("state", Block.getId(blocks.get(entry.getKey())));
                data.put("saved", entry.getValue().saveWithFullMetadata(server.registryAccess()));
                saved.add(data);
            }
            row.putString("rotation", rotation.name());
            row.put("blocks", saved);
            row.put("mobs", mobs);
            output.add(row);
        }
        return output;
    }

    private static ListTag containers(GameTestServer server) {
        var output = new ListTag();
        var pos = new BlockPos(-17, 19, 128);
        for (long seed : new long[]{0, -1, Long.MIN_VALUE, Long.MAX_VALUE}) {
            for (var block : List.of(Blocks.CHEST, Blocks.SUSPICIOUS_GRAVEL)) {
                var state = block.defaultBlockState();
                var entity = ((EntityBlock) block).newBlockEntity(pos, state);
                var data = new CompoundTag();
                data.putInt("state", Block.getId(state));
                data.putLong("seed", seed);
                var input = new CompoundTag();
                input.putLong("LootTableSeed", seed);
                if (entity instanceof BrushableBlockEntity) {
                    input.putString("LootTable", "minecraft:archaeology/ocean_ruin_cold");
                } else {
                    input.put("Items", new ListTag());
                }
                entity.loadWithComponents(TagValueInput.create(ProblemReporter.DISCARDING, server.registryAccess(), input));
                data.put("input", input);
                data.put("saved", entity.saveWithFullMetadata(server.registryAccess()));
                if (entity instanceof ChestBlockEntity chest) {
                    chest.setLootTable(BuiltInLootTables.IGLOO_CHEST, seed);
                    data.put("loot", chest.saveWithFullMetadata(server.registryAccess()));
                }
                output.add(data);
            }
        }
        return output;
    }

    private static ListTag drowned(GameTestServer server) {
        var output = new ListTag();
        var biome = server.registryAccess().lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.DEEP_OCEAN);
        var difficulty = new DifficultyInstance(Difficulty.NORMAL, 0, 0, 0);
        if (difficulty.getSpecialMultiplier() != 0) throw new AssertionError("unexpected difficulty");
        for (long i = 0; i < 256; ++i) {
            var random = new XoroshiroRandomSource(i);
            var level = (ServerLevelAccessor) Proxy.newProxyInstance(TemplateEntityVectors.class.getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getRandom" -> random;
                        case "getLevel" -> server.overworld();
                        case "getServer" -> server;
                        case "getBiome" -> biome;
                        case "getEntities" -> List.of();
                        case "addFreshEntity" -> true;
                        case "registryAccess" -> server.registryAccess();
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
            var reason = EntitySpawnReason.STRUCTURE;
            var mob = EntityTypes.DROWNED.create(server.overworld(), reason);
            mob.setPersistenceRequired();
            mob.snapTo(-3.5, 26, 11.5, 0, 0);
            // Separate the entity's independently seeded stream from the region.
            mob.getRandom().setSeed(~i);
            mob.finalizeSpawn(level, difficulty, reason, null);
            var row = new CompoundTag();
            row.putLong("seed", i);
            row.putLong("next", random.nextLong());
            row.putLong("private_next", mob.getRandom().nextLong());
            if (mob.isPassenger()) row.put("vehicle", save(server, mob.getVehicle()));
            else {
                var original = save(server, mob);
                var input = TagValueInput.create(ProblemReporter.DISCARDING, server.registryAccess(), original);
                var restored = EntityType.create(input, server.overworld(),
                        new EntitySpawnRequest(EntitySpawnReason.LOAD, false)).orElseThrow();
                row.put("mob", save(server, restored));
            }
            output.add(row);
        }
        return output;
    }
}
