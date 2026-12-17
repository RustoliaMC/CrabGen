// Unmodified Java Edition 26.4 monument placement into a controlled level.
// Usage: MonumentBlockVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.List;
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
import net.minecraft.world.entity.monster.ElderGuardian;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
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
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.structures.OceanMonumentPieces.MonumentBuilding;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;

class MonumentBlockVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "monument-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Construct an actual ServerLevel for elder guardian creation. No game
            // tests run and this process never enters the server tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var rows = new ListTag();
            sample(server, rows, 12345L, List.of(new ChunkPos(1037, 1014), new ChunkPos(1036, 1037)));
            sample(server, rows, 0L, List.of(
                    new ChunkPos(365, -375), new ChunkPos(406, -360), new ChunkPos(371, -339),
                    new ChunkPos(396, -331), new ChunkPos(-183, -298), new ChunkPos(367, -310),
                    new ChunkPos(-199, -277), new ChunkPos(-156, -271), new ChunkPos(-380, -113)));
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static void sample(GameTestServer server, ListTag rows, long seed, List<ChunkPos> owners) throws Exception {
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
        var key = ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse("minecraft:ocean_monuments"));
        var set = sets.getOrThrow(key).value();
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var children = MonumentBuilding.class.getDeclaredField("childPieces");
        children.setAccessible(true);
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        int count = 0;
        for (var owner : owners) {
            if (!set.placement().isStructureChunk(context, owner.x(), owner.z())) throw new AssertionError(owner);
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            var generated = set.tryGenerateStartInChunk(generator, registry, context, owner, height,
                    templates, Level.OVERWORLD, climate);
            if (generated == null) throw new AssertionError(owner);
            var original = generated.createTag(serialization, owner);
            var start = StructureStart.load(serialization, original, seed, generated.getStructure());
            var building = (MonumentBuilding) start.getPieces().getFirst();
            int direction = building.getOrientation().get2DDataValue();
            var box = start.getBoundingBox();
            var rooms = new ListTag();
            for (var child : (List<?>) children.get(building)) {
                rooms.add(((StructurePiece) child).createTag(serialization));
            }
            int index = 0;
            for (var structure : structures) {
                if (structure == start.getStructure()) break;
                if (structure.step() == start.getStructure().step()) ++index;
            }
            int step = start.getStructure().step().ordinal();
            String mode = seed == 0 ? List.of("stone", "ocean", "ice", "void").get(count % 4) : "terrain";
            System.out.printf("%d %s %s O=%d rooms=%d%n", seed, owner, mode, direction, rooms.size());
            var targets = new ListTag();
            var network = new CompoundTag();
            network.putLong("seed", seed);
            network.putString("mode", mode);
            network.putInt("x", owner.x());
            network.putInt("z", owner.z());
            network.putInt("direction", direction);
            network.put("rooms", rooms);
            network.put("targets", targets);
            rows.add(network);
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var capture = new Capture(server, pos, height, palettes, mode);
                    if (mode.equals("terrain")) {
                        var terrain = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
                        TerrainVectors.materialize(state, generator, create, terrain, true);
                        capture.terrain(terrain);
                    }
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, step);
                    int before = random.getCount();
                    var clip = (BoundingBox) writable.invoke(null, capture);
                    start.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = capture.result;
                    target.putInt("x", x);
                    target.putInt("z", z);
                    target.putInt("draws", random.getCount() - before);
                    target.putLong("next", random.nextLong());
                    target.putIntArray("events", capture.events.toIntArray());
                    targets.add(target);
                }
            }
            ++count;
        }
    }

    private static final class Capture extends ProtoChunk {
        final IntArrayList events = new IntArrayList();
        final CompoundTag result = new CompoundTag();
        final WorldGenLevel level;
        final BlockState[] blocks = new BlockState[129 * 256];

        Capture(GameTestServer server, ChunkPos target, LevelHeightAccessor height,
                PalettedContainerFactory palettes, String mode) {
            super(target, UpgradeData.EMPTY, height, palettes, null);
            var ice = List.of(Blocks.WATER, Blocks.ICE, Blocks.PACKED_ICE, Blocks.BLUE_ICE, Blocks.LAVA,
                    Blocks.SEAGRASS, Blocks.TALL_SEAGRASS, Blocks.GLOW_LICHEN, Blocks.STONE);
            for (int i = 0; i < blocks.length; ++i) {
                int y = (i >> 8) - 64;
                blocks[i] = switch (mode) {
                    case "ice" -> ice.get(i % ice.size()).defaultBlockState();
                    case "void" -> Blocks.AIR.defaultBlockState();
                    case "ocean" -> (y <= 28 ? Blocks.STONE : y < 63 ? Blocks.WATER : Blocks.AIR).defaultBlockState();
                    default -> Blocks.STONE.defaultBlockState();
                };
            }
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getSeaLevel" -> 63;
                        case "getChunk" -> this;
                        case "getLevel" -> server.overworld();
                        case "getRandom" -> server.overworld().getRandom();
                        case "getCurrentDifficultyAt" -> server.overworld().getCurrentDifficultyAt((BlockPos) args[0]);
                        case "addFreshEntityWithPassengers" -> {
                            var elder = (ElderGuardian) args[0];
                            var p = elder.blockPosition();
                            if (elder.getX() != p.getX() + 0.5 || elder.getY() != p.getY() ||
                                    elder.getZ() != p.getZ() + 0.5 || elder.getHealth() != elder.getMaxHealth()) {
                                throw new AssertionError("Unexpected elder guardian");
                            }
                            event(65535, p);
                            yield null;
                        }
                        case "getBlockState" -> blocks[index((BlockPos) args[0])];
                        case "getFluidState" -> blocks[index((BlockPos) args[0])].getFluidState();
                        case "setBlock" -> {
                            var p = (BlockPos) args[0];
                            var state = (BlockState) args[1];
                            if ((int) args[2] != 2) throw new AssertionError("Unexpected block flags");
                            blocks[index(p)] = state;
                            event(Block.getId(state), p);
                            yield true;
                        }
                        case "scheduleTick" -> {
                            if (args[1] != Fluids.WATER || (int) args[2] != 0) throw new AssertionError("Unexpected tick");
                            event(65534, (BlockPos) args[0]);
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        void terrain(ProtoChunk source) {
            int[] ids = new int[blocks.length];
            for (int i = 0; i < blocks.length; ++i) {
                var pos = new BlockPos(getPos().getBlockX(i & 15), (i >> 8) - 64, getPos().getBlockZ((i >> 4) & 15));
                blocks[i] = source.getBlockState(pos);
                ids[i] = Block.getId(blocks[i]);
            }
            result.putIntArray("blocks", ids);
        }

        private int index(BlockPos p) {
            if (p.getX() >> 4 != getPos().x() || p.getZ() >> 4 != getPos().z()) throw new AssertionError(p);
            return (p.getY() + 64) * 256 + (p.getZ() & 15) * 16 + (p.getX() & 15);
        }

        private void event(int code, BlockPos p) {
            // Upper 16 bits identify a block or effect, lower 16 hold a
            // local index in the target's Y -64 through 64 slice.
            events.add((code << 16) | index(p));
        }

        @Override public void markPosForPostProcessing(BlockPos p) { throw new AssertionError(p); }
    }
}
