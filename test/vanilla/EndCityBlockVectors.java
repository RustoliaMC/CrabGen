// Stock 26.4 End city placement on generated End terrain.
// Usage: EndCityBlockVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.HashSet;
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
import net.minecraft.util.ProblemReporter;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntitySpawnRequest;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.TagValueOutput;

class EndCityBlockVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "city-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Bootstrap the server's structure manager without entering its tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            sample(server, rows, 0L);
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    static void sample(GameTestServer server, ListTag rows, long seed) throws Exception {
        var registry = server.registryAccess();
        var templates = server.getStructureTemplateManager();
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.END);
        var height = LevelHeightAccessor.create(0, 256);
        var source = TheEndBiomeSource.create(registry.lookupOrThrow(Registries.BIOME));
        var generator = new NoiseBasedChunkGenerator(source, profile);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET,
                Identifier.withDefaultNamespace("end_cities"))).value();
        var state = RandomState.createForTesting(noises, seed, profile.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), source, sets);
        var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var structure = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE,
                Identifier.withDefaultNamespace("end_city")));
        for (var owner : new ChunkPos[]{new ChunkPos(26, -120), new ChunkPos(-77, -139),
                new ChunkPos(106, 127), new ChunkPos(-136, -16)}) {
            if (!set.placement().isStructureChunk(context, owner.x(), owner.z())) throw new AssertionError(owner);
            var start = set.tryGenerateStartInChunk(generator, registry, context, owner,
                    height, templates, Level.END, climate);
            if (start == null || start.getStructure() != structure.value()) throw new AssertionError(owner);
            int index = 0;
            for (var other : structures) {
                if (other == structure.value()) break;
                if (other.step() == structure.value().step()) ++index;
            }
            var capture = new Capture(server, seed, pos -> {
                try {
                    var terrain = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                    var settings = profile.value();
                    var volume = new DensityVolume(16, settings.noiseSettings().height(), 16,
                            pos.getMinBlockX(), 0, pos.getMinBlockZ());
                    try (var noise = (NoiseChunk) create.invoke(generator, state, volume, ContextMap.EMPTY)) {
                        var builder = new ChunkTerrainBuilder(state, noise.cachingSamplers(), noise.volumeWithBlocks(),
                                settings.materialRule().value(), terrain, terrain.collectBiomesInPalette(new HashSet<>()));
                        builder.fillChunk(terrain, noise, null);
                    }
                    return terrain;
                } catch (Exception failure) {
                    throw new IllegalStateException(failure);
                }
            });
            var item = new CompoundTag();
            item.putLong("seed", seed);
            item.putInt("index", index);
            item.putInt("step", structure.value().step().ordinal());
            item.putInt("x", owner.x());
            item.putInt("z", owner.z());
            item.put("before", start.createTag(serialization, owner));
            var targets = new ListTag();
            var box = start.getBoundingBox();
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    if (Math.abs(x - owner.x()) > 8 || Math.abs(z - owner.z()) > 8) continue;
                    var pos = new ChunkPos(x, z);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null) {
                        @Override public void markPosForPostProcessing(BlockPos at) {
                            Capture.event(capture.events, -4, at);
                        }
                    };
                    capture.current = chunk;
                    capture.startTarget(pos);
                    var clip = (BoundingBox) writable.invoke(null, chunk);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, structure.value().step().ordinal());
                    int before = random.getCount();
                    start.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = capture.finish(random, before);
                    target.putInt("x", x);
                    target.putInt("z", z);
                    if (!start.createTag(serialization, owner).equals(item.get("before"))) throw new AssertionError(owner);
                    targets.add(target);
                }
            }
            item.put("targets", targets);
            item.putIntArray("initial", capture.initial.toIntArray());
            rows.add(item);
        }
    }

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final IntArrayList initial = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final Map<BlockPos, BlockEntity> entities = new HashMap<>();
        final Map<ChunkPos, ProtoChunk> terrain = new HashMap<>();
        final WorldGenLevel level;
        final GameTestServer server;
        ProtoChunk current;
        XoroshiroRandomSource region;
        long initialSeed;
        ListTag residents = new ListTag();
        final java.util.function.Function<ChunkPos, ProtoChunk> generator;

        Capture(GameTestServer server, long seed,
                java.util.function.Function<ChunkPos, ProtoChunk> generator) {
            this.server = server;
            this.generator = generator;
            var biome = server.registryAccess().lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.END_HIGHLANDS);
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> 0;
                        case "getMaxY" -> 255;
                        case "getSeaLevel" -> 0;
                        case "getSeed" -> seed;
                        case "getLevel" -> server.getLevel(Level.END);
                        case "getBiome" -> biome;
                        case "getServer" -> server;
                        case "environmentAttributes" -> server.getLevel(Level.END).environmentAttributes();
                        case "isClientSide" -> false;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> server.getLevel(Level.END).enabledFeatures();
                        case "getChunk" -> current;
                        case "getRandom" -> region;
                        case "getHeight" -> 256;
                        case "updateNeighborsAt" -> {
                            event(events, -2, (BlockPos) args[0]);
                            yield null;
                        }
                        case "addFreshEntity" -> {
                            var entity = (Entity) args[0];
                            var saved = save(entity);
                            var input = TagValueInput.create(ProblemReporter.DISCARDING, server.registryAccess(), saved);
                            var loaded = EntityType.create(input, server.getLevel(Level.END),
                                    new EntitySpawnRequest(EntitySpawnReason.LOAD, false)).orElseThrow();
                            var pair = new CompoundTag();
                            pair.put("placed", saved);
                            pair.put("saved", save(loaded));
                            residents.add(pair);
                            event(events, entity.getType() == net.minecraft.world.entity.EntityTypes.SHULKER ? -5 : -6,
                                    entity.blockPosition());
                            yield true;
                        }
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock", "setBlockAndUpdate" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(events, Block.getId(state), p);
                            var old = blocks.put(p, state);
                            if (old == null || !old.is(state.getBlock())) {
                                entities.remove(p);
                                if (state.getBlock() instanceof EntityBlock block) {
                                    var entity = block.newBlockEntity(p, state);
                                    if (entity != null) entities.put(p, entity);
                                }
                            }
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            event(events, -3, p);
                            var entity = entities.get(p);
                            if (args.length == 2) {
                                yield Optional.ofNullable(entity).filter(e -> e.getType() == args[1]);
                            }
                            yield entity;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        void startTarget(ChunkPos pos) {
            initialSeed = (long) pos.x() * 31L + pos.z();
            region = new XoroshiroRandomSource(initialSeed);
        }

        private CompoundTag save(Entity mob) {
            var out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, server.registryAccess());
            if (!mob.save(out)) throw new AssertionError("resident did not save");
            return out.buildResult();
        }

        private BlockState read(BlockPos p) {
            var state = blocks.get(p);
            if (state != null) return state;
            state = terrain.computeIfAbsent(new ChunkPos(p.getX() >> 4, p.getZ() >> 4), generator).getBlockState(p);
            blocks.put(p.immutable(), state);
            event(initial, Block.getId(state), p);
            return state;
        }

        private static void event(IntArrayList dst, int code, BlockPos p) {
            dst.add(code);
            dst.add(p.getX());
            dst.add(p.getY());
            dst.add(p.getZ());
        }

        CompoundTag finish(WorldgenRandom random, int before) {
            var result = new CompoundTag();
            var loot = new ListTag();
            for (var entity : entities.values()) {
                var p = entity.getBlockPos();
                if (current.getPos().equals(new ChunkPos(p.getX() >> 4, p.getZ() >> 4))) {
                    loot.add(entity.saveWithFullMetadata(server.registryAccess()));
                }
            }
            result.put("loot", loot);
            result.put("residents", residents);
            residents = new ListTag();
            result.putLong("region_seed", initialSeed);
            result.putLong("region_next", region.nextLong());
            result.putInt("draws", random.getCount() - before);
            result.putLong("next", random.nextLong());
            result.putIntArray("events", events.toIntArray());
            events.clear();
            return result;
        }
    }
}
