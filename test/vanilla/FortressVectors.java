// Unmodified Java Edition 26.4 fortress room placement with synthetic block inputs.
// Usage: FortressVectors NEW_OUTPUT_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.RegistryDataLoader;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.ChestBlockEntity;
import net.minecraft.world.level.block.entity.SpawnerBlockEntity;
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
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.StructureSet;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplateManager;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;

class FortressVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var builtin = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "fortress-probe-"));
        try (var access = storage.createAccess("probe");
             var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                     List.of(ServerPacksSource.createVanillaPackSource().fullResources()));
             var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW))) {
            var tags = TagLoader.loadTagsForExistingRegistries(resources, builtin);
            var lookups = TagLoader.buildUpdatedLookups(builtin, tags);
            var worldgen = RegistryDataLoader.load(resources, lookups,
                    RegistryDataLoader.WORLD_REGISTRIES, Runnable::run).join();
            tags.forEach(pending -> pending.apply());
            var registry = new RegistryAccess.ImmutableRegistryAccess(
                    Stream.concat(builtin.registries(), worldgen.registries())).freeze();
            var templates = new StructureTemplateManager(resources, access,
                    DataFixers.getDataFixer(), builtin.lookupOrThrow(Registries.BLOCK));
            var rows = new ListTag();
            sample(registry, templates, rows, 12345L);
            sample(registry, templates, rows, 0L);
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    private static void sample(RegistryAccess.Frozen registry, StructureTemplateManager templates,
                               ListTag rows, long seed) throws Exception {
        var noises = registry.lookupOrThrow(Registries.NOISE);
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS)
                .getOrThrow(NoiseGeneratorSettings.NETHER);
        var height = LevelHeightAccessor.create(0, 256);
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.NETHER);
        var biomes = MultiNoiseBiomeSource.createFromPreset(preset);
        var generator = new NoiseBasedChunkGenerator(biomes, settings);
        var sets = registry.lookupOrThrow(Registries.STRUCTURE_SET);
        var state = RandomState.createForTesting(noises, seed, settings.value());
        var context = ChunkGeneratorStructureState.createForNormal(state, seed, new ChunkPos(0, 0), biomes, sets);
        var serialization = new StructurePieceSerializationContext(registry, templates);
        var key = ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse("minecraft:nether_complexes"));
        var set = sets.getOrThrow(key).value();
        var spread = (RandomSpreadStructurePlacement) set.placement();
        var owners = new ArrayList<ChunkPos>();
        for (int x = -4; x < 4; ++x) for (int z = -4; z < 4; ++z) {
            owners.add(spread.getPotentialStructureChunk(seed, x * 27, z * 27));
        }
        var structures = registry.lookupOrThrow(Registries.STRUCTURE);
        var sources = new HashMap<ChunkPos, ProtoChunk>();
        var references = new java.util.LinkedHashMap<ChunkPos, ListTag>();
        int remaining = 6;
        var palettes = PalettedContainerFactory.create(registry.lookupOrThrow(Registries.BIOME));
        var writable = ChunkGenerator.class.getDeclaredMethod("getWritableArea", ChunkAccess.class);
        writable.setAccessible(true);
        for (var owner : owners) {
            if (!set.placement().isStructureChunk(context, owner.x(), owner.z())) throw new AssertionError(owner);
            var climate = state.createClimateSampler(SamplerContext.builder().enableCaches().build());
            var start = set.tryGenerateStartInChunk(generator, registry, context, owner, height,
                    templates, Level.NETHER, climate);
            var network = new CompoundTag();
            network.putLong("seed", seed);
            var name = structures.getKey(start.getStructure()).toString();
            network.putString("name", name);
            network.putInt("x", owner.x());
            network.putInt("z", owner.z());
            rows.add(network);
            if (!name.equals("minecraft:fortress")) continue;
            var source = new ProtoChunk(owner, UpgradeData.EMPTY, height, palettes, null);
            source.setStartForStructure(start.getStructure(), start);
            sources.put(owner, source);
            var refs = new ListTag();
            network.put("references", refs);
            references.put(owner, refs);
            var box = start.getBoundingBox();
            var original = start.createTag(serialization, owner);
            network.put("tag", original);
            network.putIntArray("bounds", new int[]{box.minX(), box.minY(), box.minZ(), box.maxX(), box.maxY(), box.maxZ()});
            if (remaining-- <= 0) continue;
            int index = 0;
            for (var structure : structures) {
                if (structure == start.getStructure()) break;
                if (structure.step() == start.getStructure().step()) ++index;
            }
            int step = start.getStructure().step().ordinal();
            var targets = new ListTag();
            network.put("targets", targets);
            // Retain the chest and spawner flags of earlier targets in each traversal.
            var current = StructureStart.load(serialization, original.copy(), seed, start.getStructure());
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var capture = new Capture(pos, height, palettes);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, step);
                    int before = random.getCount();
                    var target = capture.result;
                    target.putInt("x", x);
                    target.putInt("z", z);
                    var clip = (BoundingBox) writable.invoke(null, capture);
                    current.placeInChunk(capture.level, null, generator, random, clip, pos);
                    target.putLongArray("loot", capture.loot.stream().mapToLong(Long::longValue).toArray());
                    target.putInt("draws", random.getCount() - before);
                    target.putLong("next", random.nextLong());
                    target.putIntArray("events", capture.events.stream().mapToInt(Integer::intValue).toArray());
                    var flags = new ArrayList<Integer>();
                    int childIndex = 0;
                    for (var child : current.getPieces()) {
                        var tag = child.createTag(serialization);
                        if (tag.getBooleanOr("Chest", false)) flags.add(childIndex);
                        if (tag.getBooleanOr("Mob", false)) flags.add(~childIndex);
                        ++childIndex;
                    }
                    target.putIntArray("flags", flags.stream().mapToInt(Integer::intValue).toArray());
                    targets.add(target);
                }
            }
        }
        // Only the sampled fortress winners contribute to this reference pass.
        var empty = new ProtoChunk(ChunkPos.ZERO, UpgradeData.EMPTY, height, palettes, null);
        var world = (WorldGenLevel) Proxy.newProxyInstance(FortressVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getChunk" -> sources.getOrDefault(new ChunkPos((int)args[0], (int)args[1]), empty);
                    case "registryAccess" -> registry;
                    default -> throw new UnsupportedOperationException(method.toString());
                });
        var manager = new StructureManager(world, null, null);
        var fort = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE, Identifier.parse("minecraft:fortress")));
        for (var record : references.entrySet()) {
            for (int dx = -8; dx <= 8; dx += 4) for (int dz = -8; dz <= 8; dz += 4) {
                var pos = new ChunkPos(record.getKey().x() + dx, record.getKey().z() + dz);
                var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                generator.createReferences(world, manager, chunk);
                var ref = new CompoundTag();
                ref.putInt("x", pos.x());
                ref.putInt("z", pos.z());
                ref.putLongArray("owners", chunk.getReferencesForStructure(fort.value()).toLongArray());
                record.getValue().add(ref);
            }
        }
    }

    private static final class Capture extends ProtoChunk {
        final Map<BlockPos, BlockState> changes = new HashMap<>();
        final List<Integer> events = new ArrayList<>();
        final List<Long> loot = new ArrayList<>();
        final CompoundTag result = new CompoundTag();
        final WorldGenLevel level;

        Capture(ChunkPos target, LevelHeightAccessor height, PalettedContainerFactory palettes) {
            super(target, UpgradeData.EMPTY, height, palettes, null);
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getChunk" -> this;
                        case "getMinY" -> 0;
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            if ((int) args[2] != 2) throw new AssertionError("Unexpected block flags");
                            changes.put(p, state);
                            event(Block.getId(state), p);
                            yield true;
                        }
                        case "getBlockEntity" -> entity(((BlockPos) args[0]).immutable());
                        case "scheduleTick" -> {
                            if ((int) args[2] != 0) throw new AssertionError("Unexpected delay");
                            if (args[1] == Fluids.WATER) event(-3, (BlockPos) args[0]);
                            else if (args[1] == Fluids.LAVA) event(-4, (BlockPos) args[0]);
                            else throw new AssertionError(args[1]);
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        private Object entity(BlockPos p) {
            var state = read(p);
            if (state.is(Blocks.SPAWNER)) return new SpawnerBlockEntity(p, state) {
                @Override public void setEntityId(net.minecraft.world.entity.EntityType<?> type,
                        net.minecraft.util.RandomSource random) {
                    if (type != EntityTypes.BLAZE) throw new AssertionError(type);
                    super.setEntityId(type, random);
                    event(-2, p);
                }
            };
            if (!state.is(Blocks.CHEST)) throw new AssertionError(state);
            return new ChestBlockEntity(p, state) {
                @Override public void setLootTableSeed(long seed) {
                    super.setLootTableSeed(seed);
                    loot.add(seed);
                    event(switch (getLootTable().identifier().toString()) {
                        case "minecraft:chests/nether_bridge" -> -5;
                        default -> throw new AssertionError(getLootTable());
                    }, p);
                }
            };
        }

        private BlockState read(BlockPos p) {
            var state = changes.get(p);
            if (state != null) return state;
            int column = Math.floorMod(p.getX() + 3 * p.getZ(), 11);
            if (column > 0 && p.getY() <= 35 + column * 2) return Blocks.NETHERRACK.defaultBlockState();
            if (p.getY() < 48 && column <= 4) return Blocks.LAVA.defaultBlockState();
            if (p.getY() == 48 && column == 3) return Blocks.GLOW_LICHEN.defaultBlockState();
            return Blocks.AIR.defaultBlockState();
        }

        private void event(int code, BlockPos p) {
            if (p.getX() >> 4 != getPos().x() || p.getZ() >> 4 != getPos().z()) throw new AssertionError(p);
            events.add(code);
            events.add((p.getY() << 8) | ((p.getZ() & 15) << 4) | (p.getX() & 15));
        }

        @Override public void markPosForPostProcessing(BlockPos p) { event(-1, p); }
    }
}
