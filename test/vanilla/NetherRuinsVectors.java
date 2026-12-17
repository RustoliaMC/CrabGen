// Stock 26.4 Nether fossils and ruined portals. Compile with TerrainVectors.java.
// Usage: NetherRuinsVectors NEW_OUTPUT_FILE
import it.unimi.dsi.fastutil.ints.IntArrayList;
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
import java.util.Set;
import java.util.function.Function;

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
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.CarvingMask;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.Beardifier;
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
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.TerrainAdjustment;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.ticks.BlackholeTickAccess;

class NetherRuinsVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "nether-ruins-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Bootstrap the server's structure manager without entering its tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            for (long seed : new long[]{0L, 12345L}) sample(server, rows, seed, new HashSet<>());
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }


    private static void sample(GameTestServer server, ListTag rows, long seed, Set<String> seen) throws Exception {
        var registry = server.registryAccess();
        var templates = server.getStructureTemplateManager();
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.NETHER);
        var profile = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.NETHER);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var generator = new NoiseBasedChunkGenerator(source, profile);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE), seed, profile.value());
        var context = ChunkGeneratorStructureState.createForNormal(state,seed,new ChunkPos(0,0),source,sets);
        var height = LevelHeightAccessor.create(0,256);
        var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        for (String key : List.of("nether_fossils","ruined_portals")) {
            boolean fossil = key.equals("nether_fossils");
            var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET,
                    Identifier.withDefaultNamespace(key))).value();
            var spread = (RandomSpreadStructurePlacement)set.placement();
            int stride = fossil ? 17 : spread.spacing();
            for (int i = -12; i < 12; ++i) {
                for (int j = -12; j < 12; ++j) {
                    int cx = i * stride, cz = j * stride;
                    var owner = spread.getPotentialStructureChunk(seed, cx, cz);
                    if (!set.placement().isStructureChunk(context,owner.x(),owner.z())) throw new AssertionError(owner);
                    var row = new CompoundTag();
                    rows.add(row);
                    row.putBoolean("fossil",fossil);
                    row.putLong("seed",seed);
                    row.putIntArray("query",new int[]{cx,cz});
                    row.putIntArray("owner",new int[]{owner.x(),owner.z()});
                    var start = set.tryGenerateStartInChunk(generator,registry,context,owner,height,templates,Level.NETHER,climate);
                    if (start == null) continue;
                    var tag = start.createTag(serialization,owner);
                    row.put("start", tag);
                    var box = start.getBoundingBox();
                    row.putIntArray("box",new int[]{box.minX(),box.minY(),box.minZ(),box.maxX(),box.maxY(),box.maxZ()});
                    var child = tag.getListOrEmpty("Children").getCompoundOrEmpty(0);
                    String name = child.getStringOr("Template","");
                    if (!seen.add(name)) continue;
                    int index = 0;
                    for (var structure : structures) {
                        if (structure == start.getStructure()) break;
                        if (structure.step() == start.getStructure().step()) ++index;
                    }
                    row.putInt("index",index);
                    place(server,seed,state,generator,start,fossil,index,row);
                    if (!tag.equals(start.createTag(serialization,owner))) throw new AssertionError("start changed");
                }
            }
        }
    }

    private static void place(GameTestServer server,long seed,RandomState state,NoiseBasedChunkGenerator generator,
            StructureStart start,boolean fossil,int index,CompoundTag row) throws Exception {
        var height = LevelHeightAccessor.create(0,256);
        var palettes = PalettedContainerFactory.create(server.registryAccess().lookupOrThrow(Registries.BIOME));
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class,DensityVolume.class,ContextMap.class);
        create.setAccessible(true);
        var generate = TerrainVectors.class.getDeclaredMethod("generateMask", RandomState.class,
                NoiseBasedChunkGenerator.class,ProtoChunk.class,NoiseChunk.class);
        generate.setAccessible(true);
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var profile = generator.generatorSettings().value();
        var capture = new Capture(server,seed,pos -> {
            try {
                var terrain = TerrainVectors.prepareBiomes(state,generator,height,palettes,pos);
                var volume = new DensityVolume(16,profile.noiseSettings().height(),16,pos.getMinBlockX(),0,pos.getMinBlockZ());
                var fields = ContextMap.EMPTY;
                if (fossil) {
                    var bounds = start.getPieces().getFirst().getBoundingBox();
                    var piece = new Beardifier.Rigid(bounds,TerrainAdjustment.BEARD_THIN,0);
                    var beard = new Beardifier(List.of(piece),List.of(),bounds.inflatedBy(24));
                    fields = ContextMap.builder().set(Beardifier.CONTEXT_KEY,beard).build();
                }
                try (var noise = (NoiseChunk)create.invoke(generator,state,volume,fields)) {
                    var mask = (CarvingMask)generate.invoke(null,state,generator,terrain,noise);
                    var builder = new ChunkTerrainBuilder(state,noise.cachingSamplers(),noise.volumeWithBlocks(),
                            profile.materialRule().value(),terrain,terrain.collectBiomesInPalette(new HashSet<>()));
                    builder.fillChunk(terrain,noise,mask);
                }
                Heightmap.primeHeightmaps(terrain,ChunkStatus.FINAL_HEIGHTMAPS);
                return terrain;
            } catch (Exception failure) {
                throw new IllegalStateException(failure);
            }
        });
        var targets = new ListTag();
        var box = start.getBoundingBox();
        int step = start.getStructure().step().ordinal();
        row.putInt("step",step);
        for (int cx = box.minX() >> 4; cx <= box.maxX() >> 4; ++cx) {
            for (int cz = box.minZ() >> 4; cz <= box.maxZ() >> 4; ++cz) {
                var pos = new ChunkPos(cx,cz);
                var chunk = new ProtoChunk(pos,UpgradeData.EMPTY,height,palettes,null);
                var clip = (BoundingBox)writable.invoke(null,chunk);
                var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                long decoration = random.setDecorationSeed(seed,cx*16,cz*16);
                random.setFeatureSeed(decoration,index,step);
                int before = random.getCount();
                start.placeInChunk(capture.level,null,generator,random,clip,pos);
                var target = new CompoundTag();
                target.putIntArray("pos",new int[]{cx,cz});
                target.putInt("draws",random.getCount()-before);
                target.putLong("next",random.nextLong());
                target.putIntArray("events",capture.events.toIntArray());
                capture.events.clear();
                targets.add(target);
            }
        }
        row.put("targets",targets);
        row.putIntArray("initial",capture.initial.toIntArray());
        var loot = new ListTag();
        for (var entity : capture.entities.values()) loot.add(entity.saveWithFullMetadata(server.registryAccess()));
        row.put("loot",loot);
    }

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final IntArrayList initial = new IntArrayList();
        final Map<BlockPos,BlockState> blocks = new HashMap<>();
        final Map<BlockPos,BlockEntity> entities = new HashMap<>();
        final Map<ChunkPos,ProtoChunk> terrain = new HashMap<>();
        final WorldGenLevel level;
        final Function<ChunkPos,ProtoChunk> generator;

        Capture(GameTestServer server,long seed,Function<ChunkPos,ProtoChunk> generator) {
            this.generator = generator;
            var nether = server.getLevel(Level.NETHER);
            level = (WorldGenLevel)Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy,method,args) -> switch (method.getName()) {
                        case "getMinY" -> 0;
                        case "getMaxY" -> 255;
                        case "getSeaLevel" -> 32;
                        case "getSeed" -> seed;
                        case "getLevel" -> nether;
                        case "getServer" -> server;
                        case "isClientSide" -> false;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> nether.enabledFeatures();
                        case "dimensionType" -> nether.dimensionType();
                        case "environmentAttributes" -> nether.environmentAttributes();
                        case "getBlockTicks","getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getRandom" -> nether.getRandom();
                        case "getHeight" -> {
                            if (args == null) yield 256;
                            if (args[0] != Heightmap.Types.WORLD_SURFACE_WG) throw new AssertionError(args[0]);
                            int x = (int)args[1], z = (int)args[2];
                            int y = 1 + terrain.computeIfAbsent(new ChunkPos(x >> 4,z >> 4),generator)
                                    .getHeight(Heightmap.Types.WORLD_SURFACE,x,z);
                            if (y != 128) throw new AssertionError(y);
                            yield y;
                        }
                        case "getBlockState" -> read((BlockPos)args[0]);
                        case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                        case "setBlock", "setBlockAndUpdate" -> {
                            var p = ((BlockPos)args[0]).immutable();
                            var state = (BlockState)args[1];
                            event(events,Block.getId(state),p);
                            var old = blocks.put(p,state);
                            if (old == null || !old.is(state.getBlock())) {
                                entities.remove(p);
                                if (state.getBlock() instanceof EntityBlock block) {
                                    var entity = block.newBlockEntity(p,state);
                                    if (entity != null) entities.put(p,entity);
                                }
                            }
                            int flags = args.length == 2 ? 3 : (int)args[2];
                            if ((flags & 16) == 0) {
                                var mark = state.getPostProcessPos((WorldGenLevel)proxy,p);
                                if (mark != null) event(events,-1,mark);
                            }
                            yield true;
                        }
                        case "getBlockEntity" -> entities.get((BlockPos)args[0]);
                        case "updateNeighborsAt" -> {
                            event(events,-2,(BlockPos)args[0]);
                            yield null;
                        }
                        case "scheduleTick" -> {
                            int code;
                            if (args[1] == Fluids.LAVA) code = -3;
                            else if (args[1] instanceof Block block) code = -10 - Block.getId(block.defaultBlockState());
                            else throw new AssertionError(args[1]);
                            int delay = (int)args[2];
                            if (delay != (code == -3 ? 10 : 2)) throw new AssertionError(delay);
                            event(events,code,(BlockPos)args[0]);
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy,method,args);
                    });
        }

        private BlockState read(BlockPos p) {
            var state = blocks.get(p);
            if (state != null) return state;
            state = terrain.computeIfAbsent(new ChunkPos(p.getX() >> 4,p.getZ() >> 4),generator).getBlockState(p);
            blocks.put(p.immutable(),state);
            event(initial,Block.getId(state),p);
            return state;
        }

        private static void event(IntArrayList dst,int code,BlockPos p) {
            dst.add(code);
            dst.add(p.getX());
            dst.add(p.getY());
            dst.add(p.getZ());
        }
    }
}
