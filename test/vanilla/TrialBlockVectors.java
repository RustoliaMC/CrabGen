// Unmodified Java Edition 26.4 trial chamber placement on a controlled level.
// Usage: TrialBlockVectors NEW_OUTPUT_FILE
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
import net.minecraft.core.RegistryAccess;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.RandomizableContainer;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ChunkAccess;
import net.minecraft.world.level.chunk.ChunkGenerator;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.storage.TagValueInput;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.chunk.ChunkGeneratorStructureState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.storage.LevelStorageSource;

class TrialBlockVectors {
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
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "trial-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            // Construct an actual ServerLevel for block entity creation. No game
            // tests run and this process never enters the server tick loop.
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var registry = server.registryAccess();
            var templates = server.getStructureTemplateManager();
            var rows = new ListTag();
            sample(registry, templates, rows, 12345L, List.of(new ChunkPos(1004, 1036),
                    new ChunkPos(1022, 1029), new ChunkPos(438413, -1485440)));
            sample(registry, templates, rows, 0L, List.of(new ChunkPos(-22, -20),
                    new ChunkPos(14, 5), new ChunkPos(20, -18)));
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static void sample(RegistryAccess.Frozen registry, StructureTemplateManager templates,
                               ListTag rows, long seed, List<ChunkPos> owners) throws Exception {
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
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var name = Identifier.parse("minecraft:trial_chambers");
        var set = sets.getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET, name)).value();
        var trial = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE, name)).value();
        int index = 0;
        for (var other : structures) {
            if (other == trial) break;
            if (other.step() == trial.step()) ++index;
        }
        for (var owner : owners) {
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            if (!set.placement().isStructureChunk(context, owner.x(), owner.z())) throw new AssertionError(owner);
            var start = set.tryGenerateStartInChunk(generator, registry, context, owner, height, templates,
                    Level.OVERWORLD, climate);
            if (start == null || start.getStructure() != trial) throw new AssertionError(owner);
            var box = start.getBoundingBox();
            var item = new CompoundTag();
            item.putLong("seed", seed);
            item.putInt("x", owner.x());
            item.putInt("z", owner.z());
            var saved = start.createTag(serialization, owner);
            item.put("saved", saved);
            var targets = new ListTag();
            item.put("targets", targets);
            rows.add(item);
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                    var clip = (BoundingBox) writable.invoke(null, chunk);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, trial.step().ordinal());
                    int before = random.getCount();
                    var capture = new Capture(registry, clip);
                    start.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = new CompoundTag();
                    target.putInt("x", x);
                    target.putInt("z", z);
                    target.putInt("draws", random.getCount() - before);
                    target.putLong("next", random.nextLong());
                    target.putIntArray("events", capture.events.toIntArray());
                    target.put("entities", capture.entities);
                    targets.add(target);
                }
            }
            if (!saved.equals(start.createTag(serialization, owner))) throw new AssertionError("changed start");
        }
    }

    private static final class Capture {
        final IntArrayList events = new IntArrayList();
        final ListTag entities = new ListTag();
        final RegistryAccess registry;
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final WorldGenLevel level;
        final BoundingBox clip;

        Capture(RegistryAccess registry, BoundingBox clip) {
            this.clip = clip;
            this.registry = registry;
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getHeight" -> {
                            if (args != null) throw new AssertionError(method);
                            yield 384;
                        }
                        case "registryAccess" -> registry;
                        case "enabledFeatures" -> FeatureFlags.DEFAULT_FLAGS;
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "setBlock" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            if ((int) args[2] != (state.is(Blocks.BARRIER) ? 820 : 18)) {
                                throw new AssertionError("unexpected flags");
                            }
                            event(p, Block.getId(state));
                            blocks.put(p, state);
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            var state = read(p);
                            event(p, -1 - Block.getId(state));
                            var actual = ((EntityBlock) state.getBlock()).newBlockEntity(p, state);
                            yield recorder(registry, entities, actual);
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        private BlockState read(BlockPos p) {
            var written = blocks.get(p);
            if (written != null) return written;
            // Include protected and unprotected blocks at every height.
            return switch (Math.floorMod(3 * p.getX() + 7 * p.getY() + 11 * p.getZ(), 211)) {
                case 0 -> Blocks.BEDROCK.defaultBlockState();
                case 1 -> Blocks.CHEST.defaultBlockState();
                case 2 -> Blocks.SPAWNER.defaultBlockState();
                case 3 -> Blocks.END_PORTAL_FRAME.defaultBlockState();
                case 4 -> Blocks.REINFORCED_DEEPSLATE.defaultBlockState();
                case 5 -> Blocks.TRIAL_SPAWNER.defaultBlockState();
                case 6 -> Blocks.VAULT.defaultBlockState();
                case 7 -> Blocks.WATER.defaultBlockState();
                default -> Blocks.DEEPSLATE.defaultBlockState();
            };
        }

        private void event(BlockPos p, int value) {
            if (!clip.isInside(p)) throw new AssertionError(p);
            events.add((p.getY() + 64) << 8 | (p.getZ() & 15) << 4 | (p.getX() & 15));
            events.add(value);
        }

    }

    // Capture the original load input, before entity-specific codecs
    // normalize it. Preserve the actual RandomizableContainer predicate
    // used by StructureTemplate when assigning the loot seed.
    static BlockEntity recorder(RegistryAccess registry, ListTag entities, BlockEntity actual) {
        var pos = actual.getBlockPos();
        var state = actual.getBlockState();
        if (actual instanceof RandomizableContainer) {
            return new ChestBlockEntity(pos, Blocks.CHEST.defaultBlockState()) {
                @Override protected void loadAdditional(ValueInput input) { recordInput(registry, entities, input, actual); }
            };
        }
        return new BlockEntity(actual.getType(), pos, state) {
            @Override protected void loadAdditional(ValueInput input) { recordInput(registry, entities, input, actual); }
        };
    }

    private static void recordInput(RegistryAccess registry, ListTag entities, ValueInput input, BlockEntity actual) {
        try {
            var field = TagValueInput.class.getDeclaredField("input");
            field.setAccessible(true);
            var raw = ((CompoundTag) field.get(input)).copy();
            var pos = actual.getBlockPos();
            var entity = new CompoundTag();
            entity.putInt("state", Block.getId(actual.getBlockState()));
            entity.putIntArray("at", new int[]{pos.getX(), pos.getY(), pos.getZ()});
            entity.put("input", raw);
            actual.loadWithComponents(input);
            entity.put("saved", actual.saveWithFullMetadata(registry));
            entities.add(entity);
        } catch (ReflectiveOperationException failure) {
            throw new AssertionError(failure);
        }
    }
}
