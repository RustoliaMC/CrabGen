// Fresh 26.4 settlement entities. Run only in a new private test directory.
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
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.structure.templatesystem.BlockIgnoreProcessor;
import net.minecraft.world.level.levelgen.structure.templatesystem.LiquidSettings;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructurePlaceSettings;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.TagValueOutput;

final class SettlementEntityVectors {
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
            var rows = new ListTag();
            var manager = server.getStructureTemplateManager();
            var names = manager.listTemplates().filter(id -> id.getPath().startsWith("village/")
                    || id.getPath().startsWith("abandoned_camp/")).sorted().toList();
            if (names.size() != 780) throw new AssertionError(names.size());
            int index = 0;
            for (var id : names) {
                rows.add(capture(server, id, Rotation.NONE, index++));
                if (id.getPath().startsWith("abandoned_camp/")) {
                    for (var rotation : Rotation.values()) {
                        if (rotation != Rotation.NONE) rows.add(capture(server, id, rotation, index++));
                    }
                }
            }
            root.put("rows", rows);
            var controls = new ListTag();
            var zombie = Identifier.withDefaultNamespace("village/snowy/zombie/villagers/unemployed");
            for (long seed : new long[]{0, 8, 191, 264, 688, 817, 1767}) {
                controls.add(capture(server, zombie, Rotation.NONE, seed));
            }
            var cat = Identifier.withDefaultNamespace("village/common/animals/cat_black");
            for (long seed = 0; seed < 64; seed++) {
                controls.add(capture(server, cat, Rotation.NONE, seed));
            }
            root.put("controls", controls);
            var outposts = new ListTag();
            for (String cage : List.of("feature_cage1", "feature_cage_with_allays")) {
                var id = Identifier.withDefaultNamespace("pillager_outpost/" + cage);
                for (long seed : new long[]{0, 4, 101}) {
                    outposts.add(capture(server, id, Rotation.NONE, seed));
                }
            }
            root.put("outposts", outposts);
            NbtIo.write(root, out);
        }
    }

    private static CompoundTag save(GameTestServer server, Entity entity) {
        var output = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, server.registryAccess());
        if (!entity.save(output)) throw new AssertionError("Entity could not save");
        return output.buildResult();
    }

    private static CompoundTag capture(GameTestServer server, Identifier id, Rotation rotation, long seed) {
        var registry = server.registryAccess();
        var mobs = new ListTag();
        var extras = new ListTag();
        var loads = new ListTag();
        var defaults = new ListTag();
        var entities = new HashMap<BlockPos, BlockEntity>();
        var blocks = new HashMap<BlockPos, BlockState>();
        var air = Blocks.AIR.defaultBlockState();
        var region = new XoroshiroRandomSource(seed);
        var biome = registry.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.SNOWY_PLAINS);
        var difficulty = new DifficultyInstance(Difficulty.NORMAL, 0, 0, 0);
        var world = (WorldGenLevel) Proxy.newProxyInstance(SettlementEntityVectors.class.getClassLoader(),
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
                    case "playSound", "gameEvent" -> null;
                    case "getBiome" -> biome;
                    case "getCurrentDifficultyAt" -> difficulty;
                    case "getEntities" -> List.of();
                    case "getBlockState" -> blocks.getOrDefault(args[0], air);
                    case "getFluidState" -> blocks.getOrDefault(args[0], air).getFluidState();
                    case "getBlockEntity" -> entities.get(args[0]);
                    case "setBlock" -> {
                        var pos = ((BlockPos) args[0]).immutable();
                        var state = (BlockState) args[1];
                        blocks.put(pos, state);
                        entities.remove(pos);
                        if (state.getBlock() instanceof EntityBlock block) {
                            var actual = block.newBlockEntity(pos, state);
                            if (actual != null) {
                                var tag = new CompoundTag();
                                tag.putInt("state", Block.getId(state));
                                tag.putIntArray("at", new int[]{pos.getX(), pos.getY(), pos.getZ()});
                                tag.put("saved", actual.saveWithFullMetadata(registry));
                                defaults.add(tag);
                                entities.put(pos, TrialBlockVectors.recorder(registry, loads, actual));
                            }
                        }
                        yield true;
                    }
                    case "addFreshEntity" -> {
                        extras.add(save(server, (Entity) args[0]));
                        yield true;
                    }
                    case "addFreshEntityWithPassengers" -> {
                        var placed = (Entity) args[0];
                        if (placed.isPassenger()) {
                            var record = new CompoundTag();
                            record.putString("vehicle", BuiltInRegistries.ENTITY_TYPE
                                    .getKey(placed.getVehicle().getType()).toString());
                            mobs.add(record);
                            yield null;
                        }
                        var original = save(server, placed);
                        var input = TagValueInput.create(ProblemReporter.DISCARDING, registry, original);
                        var restored = EntityType.create(input, server.overworld(),
                                new EntitySpawnRequest(EntitySpawnReason.LOAD, false)).orElseThrow();
                        var record = new CompoundTag();
                        record.put("placed", original);
                        record.put("saved", save(server, restored));
                        mobs.add(record);
                        yield null;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
        var origin = new BlockPos(-24, 36, 67);
        var template = server.getStructureTemplateManager().getOrEmpty(id);
        var settings = new StructurePlaceSettings().setKnownShape(true).setRotation(rotation)
                .setLiquidSettings(LiquidSettings.IGNORE_WATERLOGGING).setFinalizeEntities(true)
                .addProcessor(new BlockIgnoreProcessor(List.of(Blocks.JIGSAW, Blocks.STRUCTURE_BLOCK)));
        template.placeInWorld(world, origin, origin, settings, new XoroshiroRandomSource(0), 2);
        var row = new CompoundTag();
        row.putString("name", id.toString());
        row.putString("rotation", rotation.name());
        row.putLong("seed", seed);
        row.putLong("next", region.nextLong());
        row.put("entities", loads);
        row.put("defaults", defaults);
        row.put("mobs", mobs);
        row.put("extras", extras);
        return row;
    }
}
