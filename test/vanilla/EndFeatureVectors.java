// Stock 26.4 End row replay. Compile together with TerrainVectors.java.
// Usage: EndFeatureVectors NEW_OUTPUT_FILE
import it.unimi.dsi.fastutil.ints.IntArrayList;
import it.unimi.dsi.fastutil.longs.LongOpenHashSet;
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Optional;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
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
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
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
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.level.storage.TagValueOutput;

class EndFeatureVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "end-features-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Bootstrap the server's structure manager without entering its tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            for (long seed : new long[]{0L, 12345L}) {
                var replay = new EndFeatureVectors(server, seed);
                rows.add(replay.square(-3, -3, 7, false));
                rows.add(replay.square(5, -1, 3, false));
                rows.add(replay.rare("end_gateway_return", 4, 700, Biomes.END_HIGHLANDS));
                rows.add(replay.rare("end_island_decorated", 0, 14, Biomes.SMALL_END_ISLANDS));
                if (seed == 0L) {
                    rows.add(replay.square(24, -122, 5, true));
                    rows.add(replay.square(24, -129, 5, true));
                }
            }
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }


    private final GameTestServer server;
    private final long seed;
    private final NoiseBasedChunkGenerator generator;
    private final RandomState state;
    private final NoiseBiomeResolver resolver;
    private final List<FeatureSorter.StepFeatureData> table;
    private final WorldGenLevel level;
    private final Map<ChunkPos, ProtoChunk> chunks = new HashMap<>();
    private final Map<BlockPos, BlockEntity> payloads = new HashMap<>();
    private final Map<ChunkPos, ListTag> residents = new HashMap<>();
    private final Map<ChunkPos, StructureStart> starts = new HashMap<>();
    private XoroshiroRandomSource region;

    private EndFeatureVectors(GameTestServer server, long seed) {
        this.server = server;
        this.seed = seed;
        var registry = server.registryAccess();
        var end = java.util.Objects.requireNonNull(server.getLevel(Level.END));
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.END);
        var source = TheEndBiomeSource.create(registry.lookupOrThrow(Registries.BIOME));
        generator = new NoiseBasedChunkGenerator(source, profile);
        state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed, profile.value());
        resolver = source.createResolver(state.createClimateSampler(SamplerContext.builder().enableCaches().build()));
        table = FeatureSorter.buildFeaturesPerStep(List.copyOf(source.possibleBiomes()),
                b -> b.value().getGenerationSettings().features(), true);
        level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getMinY", "getSeaLevel" -> 0;
                    case "getMaxY" -> 255;
                    case "getSeed" -> seed;
                    case "getLevel" -> end;
                    case "getServer" -> server;
                    case "isClientSide" -> false;
                    case "registryAccess" -> registry;
                    case "enabledFeatures" -> end.enabledFeatures();
                    case "getRandom" -> region;
                    case "getHeight" -> args == null ? 256 : 1 + chunk((int)args[1] >> 4,
                            (int)args[2] >> 4).getHeight((Heightmap.Types)args[0], (int)args[1], (int)args[2]);
                    case "getChunk" -> args[0] instanceof BlockPos pos ? at(pos) : chunk((int)args[0], (int)args[1]);
                    case "getFluidState" -> at((BlockPos)args[0]).getFluidState((BlockPos)args[0]);
                    case "getBlockState" -> at((BlockPos)args[0]).getBlockState((BlockPos)args[0]);
                    case "getBiome" -> {
                        var p = (BlockPos)args[0];
                        yield at(p).getBiome(p.getX(), p.getY(), p.getZ());
                    }
                    case "updateNeighborsAt" -> null;
                    case "ensureCanWrite" -> true;
                    case "setBlock", "setBlockAndUpdate" -> {
                        set(((BlockPos)args[0]).immutable(), (BlockState)args[1], args.length == 2 ? 3 : (int)args[2]);
                        yield true;
                    }
                    case "getBlockEntity" -> {
                        var entity = payloads.get((BlockPos)args[0]);
                        if (args.length == 2) yield Optional.ofNullable(entity).filter(e -> e.getType() == args[1]);
                        yield entity;
                    }
                    case "addFreshEntity" -> {
                        var entity = (Entity)args[0];
                        var out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING, registry);
                        if (!entity.save(out)) throw new AssertionError("Could not save End entity");
                        residents.computeIfAbsent(at(entity.blockPosition()).getPos(), p -> new ListTag()).add(out.buildResult());
                        yield true;
                    }
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private ProtoChunk chunk(int x, int z) {
        var pos = new ChunkPos(x,z);
        var chunk = chunks.get(pos);
        if (chunk == null) throw new AssertionError("Outside End halo " + pos);
        return chunk;
    }

    private ProtoChunk at(BlockPos p) {
        return chunk(p.getX() >> 4, p.getZ() >> 4);
    }

    private void set(BlockPos p, BlockState state, int flags) {
        var target = at(p);
        if (target.isOutsideBuildHeight(p)) return;
        var old = target.getBlockState(p);
        target.setBlockState(p, state, flags);
        if (!old.is(state.getBlock())) {
            payloads.remove(p);
            if (state.getBlock() instanceof EntityBlock block) {
                var entity = block.newBlockEntity(p, state);
                if (entity != null) payloads.put(p, entity);
            }
        }
        if ((flags & 16) == 0 && state.getPostProcessPos(level, p) != null) {
            throw new AssertionError("Unexpected postprocess " + p);
        }
    }

    private CompoundTag rare(String id, int step, int chance, ResourceKey<Biome> biome) throws Exception {
        var features = server.registryAccess().lookupOrThrow(Registries.PLACED_FEATURE);
        var feature = features.getOrThrow(ResourceKey.create(Registries.PLACED_FEATURE,
                Identifier.withDefaultNamespace(id))).value();
        int index = table.get(step).indexMapping().applyAsInt(feature);
        var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        for (int x = 96; x < 512; ++x) {
            for (int z = -192; z < 192; ++z) {
                long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                random.setFeatureSeed(decoration, index, step);
                if (random.nextFloat() >= 1f / chance) continue;
                if (resolver.getNoiseBiome(4*x, 0, 4*z).is(biome)) {
                    return square(x - 1, z - 1, 3, false);
                }
            }
        }
        throw new AssertionError("No " + id);
    }

    private CompoundTag square(int cx, int cz, int side, boolean structures) throws Exception {
        chunks.clear();
        payloads.clear();
        residents.clear();
        starts.clear();
        var row = new CompoundTag();
        row.putLong("seed", seed);
        row.putIntArray("corner", new int[]{cx,cz});
        row.putInt("side", side);
        row.putBoolean("structures", structures);
        var registry = server.registryAccess();
        var height = LevelHeightAccessor.create(0, 256);
        if (structures) {
            var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
            var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET,
                    Identifier.withDefaultNamespace("end_cities"))).value();
            var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0,0),
                    generator.getBiomeSource(), sets);
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            for (int x = cx - 8; x < cx + side + 8; ++x) {
                for (int z = cz - 8; z < cz + side + 8; ++z) {
                    if (!set.placement().isStructureChunk(context,x,z)) continue;
                    var owner = new ChunkPos(x,z);
                    var start = set.tryGenerateStartInChunk(generator, registry, context, owner,
                            height, server.getStructureTemplateManager(), Level.END, climate);
                    if (start != null) starts.put(owner, start);
                }
            }
        }
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var profile = generator.generatorSettings().value();
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        for (int z = cz - 1; z <= cz + side; ++z) {
            for (int x = cx - 1; x <= cx + side; ++x) {
                var pos = new ChunkPos(x,z);
                var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                var volume = new DensityVolume(16, profile.noiseSettings().height(), 16, x * 16, 0, z * 16);
                try (var noise = (NoiseChunk)create.invoke(generator,state,volume,ContextMap.EMPTY)) {
                    var builder = new ChunkTerrainBuilder(state, noise.cachingSamplers(), noise.volumeWithBlocks(),
                            profile.materialRule().value(), chunk, chunk.collectBiomesInPalette(new HashSet<>()));
                    builder.fillChunk(chunk,noise,null);
                }
                Heightmap.primeHeightmaps(chunk, ChunkStatus.FINAL_HEIGHTMAPS);
                chunk.setPersistedStatus(ChunkStatus.TERRAIN);
                chunks.put(pos,chunk);
            }
        }
        var centers = new ListTag();
        for (int z = cz; z < cz + side; ++z) {
            for (int x = cx; x < cx + side; ++x) centers.add(decorate(x,z,structures));
        }
        row.put("centers", centers);
        var results = new ListTag();
        for (int z = cz - 1; z <= cz + side; ++z) {
            for (int x = cx - 1; x <= cx + side; ++x) results.add(result(chunk(x,z)));
        }
        row.put("chunks", results);
        return row;
    }

    private CompoundTag decorate(int x, int z, boolean structures) throws Exception {
        var registry = server.registryAccess();
        var origin = new BlockPos(x * 16, 0, z * 16);
        var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long decoration = random.setDecorationSeed(seed, origin.getX(), origin.getZ());
        var placer = new FeaturePlacer(level, generator);
        var biomes = new HashSet<Holder<Biome>>();
        for (int dz = -1; dz <= 1; ++dz) {
            for (int dx = -1; dx <= 1; ++dx) chunk(x + dx, z + dz).collectBiomesInPalette(biomes);
        }
        var center = new CompoundTag();
        var slots = new ListTag();
        region = new XoroshiroRandomSource(42L);
        for (int step = 0; step < table.size(); ++step) {
            if (structures && step == 4) {
                var owner = new ChunkPos(x,z);
                var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
                writable.setAccessible(true);
                var clip = (BoundingBox)writable.invoke(null, chunk(x,z));
                var refs = new LongOpenHashSet();
                for (int i = x - 8; i <= x + 8; ++i) {
                    for (int j = z - 8; j <= z + 8; ++j) {
                        var start = starts.get(new ChunkPos(i,j));
                        if (start != null && start.getBoundingBox().intersects(clip)) refs.add(ChunkPos.pack(i,j));
                    }
                }
                var tag = new CompoundTag();
                var local = new CompoundTag();
                var links = new CompoundTag();
                if (!refs.isEmpty()) links.putLongArray("minecraft:end_city", refs.toLongArray());
                if (starts.containsKey(owner)) {
                    var context = new StructurePieceSerializationContext(registry, server.getStructureTemplateManager());
                    local.put("minecraft:end_city", starts.get(owner).createTag(context, owner));
                }
                tag.put("starts", local);
                tag.put("References", links);
                center.put("structures", tag);
                random.setFeatureSeed(decoration, 20, step);
                int before = random.getCount();
                for (long packed : refs.toLongArray()) {
                    var start = starts.get(new ChunkPos((int)packed,(int)(packed >> 32)));
                    start.placeInChunk(level,null,generator,random,clip,owner);
                }
                slots.add(slot(step,20,"minecraft:end_city",!refs.isEmpty(),before,random));
            }
            var group = table.get(step);
            for (var feature : group.features()) {
                if (biomes.stream().noneMatch(b -> b.value().getGenerationSettings().hasFeature(feature))) continue;
                int index = group.indexMapping().applyAsInt(feature);
                random.setFeatureSeed(decoration,index,step);
                int before = random.getCount();
                boolean success = placer.placeWithBiomeCheck(feature,random,origin);
                String id = feature.feature().unwrapKey().orElseThrow().identifier().toString();
                slots.add(slot(step,index,id,success,before,random));
            }
        }
        if (region.nextLong() != new XoroshiroRandomSource(42L).nextLong()) throw new AssertionError("Region draw");
        center.put("slots",slots);
        return center;
    }

    private CompoundTag slot(int step, int index, String id, boolean success, int before, WorldgenRandom random) {
        var slot = new CompoundTag();
        slot.putInt("step", step);
        slot.putInt("index", index);
        slot.putString("id", id);
        slot.putBoolean("success", success);
        slot.putInt("draws", random.getCount() - before);
        slot.putLong("next", random.nextLong());
        return slot;
    }

    private CompoundTag result(ProtoChunk chunk) {
        var out = new CompoundTag();
        var pos = chunk.getPos();
        var p = new BlockPos.MutableBlockPos();
        var values = new IntArrayList();
        int previous = -1, length = 0;
        for (int i = 0; i < 65536; ++i) {
            p.set(pos.getMinBlockX() + (i & 15), i >> 8, pos.getMinBlockZ() + ((i >> 4) & 15));
            int state = Block.getId(chunk.getBlockState(p));
            if (state != previous) {
                if (length > 0) values.add(((length - 1) << 16) | previous);
                previous = state;
                length = 0;
            }
            ++length;
        }
        values.add(((length - 1) << 16) | previous);
        out.putIntArray("runs", values.toIntArray());
        for (var kind : ChunkStatus.FINAL_HEIGHTMAPS) {
            out.putLongArray(kind.name(), chunk.getHeightmap(kind).getRawData());
        }
        var ticks = chunk.getTicksForSerialization(0L);
        if (!ticks.blocks().isEmpty() || !ticks.fluids().isEmpty()) throw new AssertionError("Unexpected ticks");
        var entities = new ListTag();
        payloads.forEach((position,entity) -> {
            if (at(position) == chunk) entities.add(entity.saveWithFullMetadata(server.registryAccess()));
        });
        out.put("payloads",entities);
        out.put("residents", residents.getOrDefault(pos, new ListTag()));
        for (var section : chunk.getPostProcessing()) {
            if (section != null && !section.isEmpty()) throw new AssertionError("unexpected postprocessing");
        }
        return out;
    }
}
