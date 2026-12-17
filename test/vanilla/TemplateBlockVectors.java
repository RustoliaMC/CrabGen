// Unmodified Java Edition 26.4 template placement into a controlled level.
// Usage: TemplateBlockVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

import it.unimi.dsi.fastutil.ints.IntArrayList;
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
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.entity.Entity;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructurePlaceSettings;
import net.minecraft.world.ticks.BlackholeTickAccess;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;

class TemplateBlockVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "template-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Construct an actual ServerLevel for template entity creation. No game
            // tests run and this process never enters the server tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            igloos(server, rows, 12345L, List.of(new ChunkPos(1010, 1004), new ChunkPos(1011, 1029)));
            var forced = new java.util.ArrayList<ChunkPos>();
            for (int x = -2; x <= 2; ++x) {
                for (int z = -2; z <= 2; ++z) forced.add(new ChunkPos(x, z));
            }
            igloos(server, rows, 0L, forced);
            var springs = new ListTag();
            springs(server, springs);
            var root = new CompoundTag();
            root.put("igloos", rows);
            root.put("springs", springs);
            var solids = new IntArrayList();
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                if (!state.getBlock().hasDynamicShape() &&
                        state.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)) {
                    solids.add(Block.getId(state));
                }
            }
            root.putIntArray("solid", solids.toIntArray());
            NbtIo.write(root, out);
        }
    }

    private static void igloos(GameTestServer server, ListTag rows, long seed, List<ChunkPos> owners) throws Exception {
        var registry = server.registryAccess();
        var templates = server.getStructureTemplateManager();
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var noise = settings.value().noiseSettings();
        var height = LevelHeightAccessor.create(noise.minY(), noise.height());
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var biomes = MultiNoiseBiomeSource.createFromPreset(preset);
        var generator = new NoiseBasedChunkGenerator(biomes, settings);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var state = RandomState.createForTesting(noises, seed, settings.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), biomes, sets);
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var key = ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse("minecraft:igloos"));
        var set = sets.getOrThrow(key).value();
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var igloo = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE, Identifier.parse("minecraft:igloo")));
        int index = 0;
        for (var structure : structures) {
            if (structure == igloo.value()) break;
            if (structure.step() == igloo.value().step()) ++index;
        }
        for (var owner : owners) {
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            if (seed != 0 && !set.placement().isStructureChunk(context, owner.x(), owner.z())) {
                throw new AssertionError(owner);
            }
            var start = seed == 0 ? igloo.value().generate(igloo, Level.OVERWORLD, registry, generator,
                    biomes, climate, state, templates, seed, owner, height, ignored -> true)
                    : set.tryGenerateStartInChunk(generator, registry, context, owner, height, templates, Level.OVERWORLD, climate);
            if (start == null) throw new AssertionError(owner);
            var box = start.getBoundingBox();
            var item = new CompoundTag();
            item.putLong("seed", seed);
            item.putInt("x", owner.x());
            item.putInt("z", owner.z());
            var targets = new ListTag();
            item.put("targets", targets);
            rows.add(item);
            var capture = new Capture(server, seed == 0 ? "stone" : "terrain");
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                    var clip = (BoundingBox) writable.invoke(null, chunk);
                    if (seed != 0) {
                        var terrain = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                        TerrainVectors.materialize(state, generator, create, terrain, true);
                        capture.terrain(terrain);
                    }
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, igloo.value().step().ordinal());
                    int before = random.getCount();
                    start.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = capture.finish(random, before);
                    target.putInt("x", x);
                    target.putInt("z", z);
                    target.put("saved", start.createTag(serialization, owner));
                    targets.add(target);
                }
            }
        }
    }

    private static void springs(GameTestServer server, ListTag rows) {
        var templates = server.getStructureTemplateManager();
        var names = List.of("small_1", "small_2", "small_3", "small_4", "medium_1", "medium_2",
                "medium_3", "large_1", "large_2", "extra_large_1");
        for (String name : names) {
            String id = "minecraft:spring/sulfur_spring_" + name;
            var template = templates.getOrEmpty(Identifier.parse(id));
            for (var rotation : Rotation.values()) {
                String mode = List.of("stone", "water", "air", "pattern").get(rotation.ordinal());
                var capture = new Capture(server, mode);
                var random = new WorldgenRandom(new XoroshiroRandomSource(-5189L));
                var settings = new StructurePlaceSettings().setRandom(random).setRotation(rotation);
                var origin = new BlockPos(-37, 20, 9);
                if (!template.placeInWorld(capture.level, origin, origin, settings, random, 3)) {
                    throw new AssertionError(id);
                }
                var result = capture.finish(random, 0);
                result.putString("id", id);
                result.putInt("rotation", rotation.ordinal());
                result.putString("mode", mode);
                rows.add(result);
            }
        }
    }

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final Map<BlockPos, BlockEntity> entities = new HashMap<>();
        final WorldGenLevel level;
        final String mode;
        CompoundTag result = new CompoundTag();
        ListTag spawns = new ListTag();

        Capture(GameTestServer server, String mode) {
            this.mode = mode;
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getSeaLevel" -> 63;
                        case "getLevel" -> server.overworld();
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "getRandom" -> server.overworld().getRandom();
                        case "getServer" -> server;
                        case "isClientSide" -> false;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        case "getBlockTicks", "getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getHeight" -> {
                            if (args == null) yield 384;
                            if (args[0] != Heightmap.Types.WORLD_SURFACE_WG) throw new AssertionError(args[0]);
                            int x = (int) args[1];
                            int z = (int) args[2];
                            int height = 68 + Math.floorMod(x + 3 * z, 5);
                            if (mode.equals("terrain")) {
                                for (int y = 319; y >= -64; --y) {
                                    if (!read(new BlockPos(x, y, z)).isAir()) {
                                        height = y + 1;
                                        break;
                                    }
                                }
                            }
                            event(-7, new BlockPos(x, height, z), 0);
                            yield height;
                        }
                        case "addFreshEntityWithPassengers" -> {
                            var entity = (Entity) args[0];
                            var tag = new CompoundTag();
                            tag.putString("id", BuiltInRegistries.ENTITY_TYPE.getKey(entity.getType()).toString());
                            tag.putDouble("x", entity.getX());
                            tag.putDouble("y", entity.getY());
                            tag.putDouble("z", entity.getZ());
                            tag.putFloat("yaw", entity.getYRot());
                            event(-3, entity.blockPosition(), spawns.size());
                            spawns.add(tag);
                            yield null;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock", "setBlockAndUpdate" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(Block.getId(state), p, args.length == 2 ? 3 : (int) args[2]);
                            blocks.put(p, state);
                            entities.remove(p);
                            if (state.getBlock() instanceof EntityBlock block) {
                                var entity = block.newBlockEntity(p, state);
                                if (entity != null) entities.put(p, entity);
                            }
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            event(-4, p, Block.getId(read(p)));
                            yield entities.get(p);
                        }
                        case "scheduleTick" -> {
                            int code;
                            if (args[1] == Fluids.WATER) code = -1;
                            else if (args[1] == Fluids.LAVA) code = -8;
                            else if (args[1] == Blocks.SULFUR_SPIKE) code = -2;
                            else throw new AssertionError(args[1]);
                            event(code, (BlockPos) args[0], (int) args[2]);
                            yield null;
                        }
                        case "updateNeighborsAt" -> {
                            var p = (BlockPos) args[0];
                            event(-6, p, Block.getId(read(p)));
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        void terrain(ProtoChunk source) {
            int[] ids = new int[384 * 256];
            for (int i = 0; i < ids.length; ++i) {
                var pos = new BlockPos(source.getPos().getBlockX(i & 15), (i >> 8) - 64,
                        source.getPos().getBlockZ((i >> 4) & 15));
                var state = source.getBlockState(pos);
                blocks.put(pos, state);
                ids[i] = Block.getId(state);
            }
            result.putIntArray("blocks", ids);
        }

        private BlockState read(BlockPos p) {
            var state = blocks.get(p);
            if (state != null) return state;
            return switch (mode) {
                case "air" -> Blocks.AIR.defaultBlockState();
                case "water" -> Blocks.WATER.defaultBlockState();
                case "pattern" -> List.of(Blocks.WATER, Blocks.LAVA, Blocks.STONE, Blocks.AIR)
                        .get(Math.floorMod(p.getX() + p.getY() + p.getZ(), 4)).defaultBlockState();
                default -> Blocks.STONE.defaultBlockState();
            };
        }

        private void event(int code, BlockPos p, int arg) {
            events.add(code);
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
            events.add(arg);
        }

        CompoundTag finish(WorldgenRandom random, int before) {
            for (var entity : entities.values()) {
                if (entity instanceof ChestBlockEntity chest && chest.getLootTable() != null) {
                    if (!chest.getLootTable().identifier().toString().equals("minecraft:chests/igloo_chest")) {
                        throw new AssertionError("unexpected chest loot table");
                    }
                    result.putLong("loot", chest.getLootTableSeed());
                }
            }
            result.put("spawns", spawns);
            result.putInt("draws", random.getCount() - before);
            result.putLong("next", random.nextLong());
            result.putIntArray("events", events.toIntArray());
            var finished = result;
            events.clear();
            result = new CompoundTag();
            spawns = new ListTag();
            return finished;
        }
    }
}
