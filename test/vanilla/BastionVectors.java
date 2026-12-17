// Unmodified Java Edition 26.4 bastion layout, references and template placement.
// Usage: BastionVectors NEW_OUTPUT_FILE
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.HashMap;
import net.minecraft.core.registries.Registries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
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
import net.minecraft.world.level.levelgen.structure.pieces.StructurePieceSerializationContext;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.gametest.framework.GameTestServer;

class BastionVectors {
    public static void main(String[] args) {
        SettlementBlockVectors.launch(args, (server, rows) -> {
            sample(server, rows, 12345L);
            sample(server, rows, 0L);
        });
    }

    private static void sample(GameTestServer server, ListTag rows, long seed) throws Exception {
        var registry = server.registryAccess();
        var templates = server.getStructureTemplateManager();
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
        var families = new java.util.HashSet<String>();
        var randomFactory = state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random"));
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
            if (!name.equals("minecraft:bastion_remnant")) continue;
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
            String family = original.getListOrEmpty("Children").getCompoundOrEmpty(0)
                    .getCompoundOrEmpty("pool_element").getStringOr("location", "").split("/")[1];
            if (!families.add(family)) continue;
            int index = 0;
            for (var other : structures) {
                if (other == start.getStructure()) break;
                if (other.step() == start.getStructure().step()) ++index;
            }
            var capture = new SettlementBlockVectors.Capture(server, false, true);
            var targets = new ListTag();
            network.put("targets", targets);
            for (int x = box.minX() >> 4; x <= box.maxX() >> 4; ++x) {
                for (int z = box.minZ() >> 4; z <= box.maxZ() >> 4; ++z) {
                    var pos = new ChunkPos(x, z);
                    var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                    var clip = (BoundingBox) writable.invoke(null, chunk);
                    var random = new WorldgenRandom(new XoroshiroRandomSource(0L));
                    long decoration = random.setDecorationSeed(seed, x * 16, z * 16);
                    random.setFeatureSeed(decoration, index, start.getStructure().step().ordinal());
                    int before = random.getCount();
                    capture.clip = clip;
                    capture.region = randomFactory.at(x * 16, 0, z * 16);
                    start.placeInChunk(capture.level, null, generator, random, clip, pos);
                    var target = capture.finish(random, before);
                    target.putInt("x", x);
                    target.putInt("z", z);
                    targets.add(target);
                }
            }
            if (!original.equals(start.createTag(serialization, owner))) throw new AssertionError("changed start");
        }
        if (families.size() != 4) throw new AssertionError(families);
        // Only the sampled bastion winners contribute to this reference pass.
        var empty = new ProtoChunk(ChunkPos.ZERO, UpgradeData.EMPTY, height, palettes, null);
        var world = (WorldGenLevel) Proxy.newProxyInstance(BastionVectors.class.getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getChunk" -> sources.getOrDefault(new ChunkPos((int)args[0], (int)args[1]), empty);
                    case "registryAccess" -> registry;
                    default -> throw new UnsupportedOperationException(method.toString());
                });
        var manager = new StructureManager(world, null, null);
        var bastion = structures.getOrThrow(ResourceKey.create(Registries.STRUCTURE, Identifier.parse("minecraft:bastion_remnant")));
        for (var record : references.entrySet()) {
            for (int dx = -8; dx <= 8; dx += 4) for (int dz = -8; dz <= 8; dz += 4) {
                var pos = new ChunkPos(record.getKey().x() + dx, record.getKey().z() + dz);
                var chunk = new ProtoChunk(pos, UpgradeData.EMPTY, height, palettes, null);
                generator.createReferences(world, manager, chunk);
                var ref = new CompoundTag();
                ref.putInt("x", pos.x());
                ref.putInt("z", pos.z());
                ref.putLongArray("owners", chunk.getReferencesForStructure(bastion.value()).toLongArray());
                record.getValue().add(ref);
            }
        }
    }
}
