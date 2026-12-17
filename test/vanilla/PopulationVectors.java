// Controlled natural generation attempts on a Java Edition 26.4 GameTest level.
// Usage: PopulationVectors NEW_OUTPUT_FILE [borders]
import java.io.BufferedWriter;
import java.io.StringWriter;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.Optional;
import java.util.TreeMap;
import java.util.TreeSet;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Holder;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.resources.Identifier;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.util.RandomSource;
import net.minecraft.util.random.WeightedList;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.attribute.EnvironmentAttribute;
import net.minecraft.world.attribute.EnvironmentAttributeReader;
import net.minecraft.world.attribute.EnvironmentAttributes;
import net.minecraft.world.attribute.SpatialAttributeInterpolator;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.MobCategory;
import net.minecraft.world.entity.SpawnPlacementTypes;
import net.minecraft.world.entity.SpawnPlacements;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.NaturalSpawner;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.MobSpawnSettings;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.border.WorldBorder;
import net.minecraft.world.level.gamerules.GameRules;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.LegacyRandomSource;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.PositionalRandomFactory;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.pathfinder.PathComputationType;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.Vec3;

class PopulationVectors {
    private static final class Attempt {
        final StringBuilder row = new StringBuilder();
        final int x, z;
        final int y;
        AABB bounds;
        int yaw = -1;
        Entity added;
        Attempt(int x, int z, int y, Heightmap.Types map, int draws) {
            this.x = x;
            this.z = z;
            this.y = y;
            row.append("try ").append(x).append(' ').append(z).append(' ').append(y).append(' ')
               .append(map.name()).append(' ').append(draws);
        }

        String finish() {
            if (bounds == null) return row.append(" blocked\n").toString();
            row.append(yaw < 0 ? " retry" : " ready");
            for (double v : new double[]{bounds.minX,bounds.minY,bounds.minZ,bounds.maxX,bounds.maxY,bounds.maxZ}) {
                row.append(' ').append(Double.doubleToRawLongBits(v));
            }
            if (yaw >= 0) {
                row.append(' ').append(yaw);
                if (added == null) row.append(" rejected");
                else {
                    row.append(' ').append(key(added.getType()));
                    for (double v : new double[]{added.getX(),added.getY(),added.getZ()}) {
                        row.append(' ').append(Double.doubleToRawLongBits(v));
                    }
                }
            }
            return row.append('\n').toString();
        }
    }

    private static String key(EntityType<?> type) {
        return BuiltInRegistries.ENTITY_TYPE.getKey(type).toString();
    }

    private final class Attributes implements EnvironmentAttributeReader {
        public <V> V getDimensionValue(EnvironmentAttribute<V> attribute) { return attribute.defaultValue(); }
        public <V> V getValue(EnvironmentAttribute<V> attribute, Vec3 pos, SpatialAttributeInterpolator blend) {
            return biome.value().getAttributes().applyModifier(attribute,attribute.defaultValue());
        }
    }

    // Record original bounded draws. The replay only labels an observed
    // group by applying the stock weighted list and count provider again.
    private record Draw(int bound, int value) {}
    private final class TraceRandom extends WorldgenRandom {
        final ArrayList<Draw> prefix = new ArrayList<>();
        boolean collecting;
        boolean creating;
        TraceRandom() { super(new LegacyRandomSource(0L)); }
        @Override public int nextInt(int bound) {
            int value = super.nextInt(bound);
            if (collecting) prefix.add(new Draw(bound,value));
            return value;
        }
        @Override public float nextFloat() {
            float value = super.nextFloat();
            if (creating) {
                active.yaw = Float.floatToRawIntBits(value * 360.0f);
                creating = false;
            } else {
                prefix.clear();
                collecting = true;
            }
            return value;
        }
        void group(int x, int z) {
            if (!collecting) return;
            collecting = false;
            var it = prefix.iterator();
            var replay = new LegacyRandomSource(0L) {
                @Override public int nextInt(int bound) {
                    var item = it.next();
                    if (item.bound() != bound) throw new AssertionError(item);
                    return item.value();
                }
            };
            var info = creatures().getRandomOrThrow(replay);
            ground = SpawnPlacements.getPlacementType(info.type()) == SpawnPlacementTypes.ON_GROUND;
            int count = info.count().sample(replay);
            if (chunk.getMinBlockX()+replay.nextInt(16) != x || chunk.getMinBlockZ()+replay.nextInt(16) != z
                    || it.hasNext()) throw new AssertionError(prefix);
            trace.append("group ").append(key(info.type())).append(' ').append(count)
                 .append(' ').append(x).append(' ').append(z).append('\n');
        }
    }

    private final Attributes attributes = new Attributes();
    private final StringBuilder trace = new StringBuilder();
    private final WorldGenLevel world;
    private final TreeMap<Long,PositionalRandomFactory> regions = new TreeMap<>();
    private final MessageDigest uuids;
    private Holder<Biome> biome;
    private ChunkPos chunk;
    private int profile;
    private Difficulty difficulty = Difficulty.NORMAL;
    private WorldBorder border;
    private TraceRandom random;
    private RandomSource region;
    private int regionCalls;
    private Attempt active;

    private WeightedList<MobSpawnSettings.SpawnerData> creatures() {
        return attributes.getValue(EnvironmentAttributes.NATURAL_MOB_SPAWNS,BlockPos.ZERO)
                .getMobsToSpawn(MobCategory.CREATURE);
    }

    private float probability() {
        return attributes.getValue(EnvironmentAttributes.CREATURE_WORLD_GEN_SPAWN_PROBABILITY,BlockPos.ZERO);
    }

    private BlockState read(BlockPos at) {
        int y = at.getY();
        if (y >= 64) return Blocks.AIR.defaultBlockState();
        if (y < 62) return Blocks.STONE.defaultBlockState();
        return (switch (profile) {
            case 2 -> Blocks.WATER;
            case 3 -> y == 63 ? Blocks.SHORT_GRASS : Blocks.GRASS_BLOCK;
            case 6 -> Blocks.SNOW_BLOCK;
            case 7 -> Blocks.SAND;
            case 9 -> Blocks.MYCELIUM;
            case 10 -> Blocks.ICE;
            default -> Blocks.GRASS_BLOCK;
        }).defaultBlockState();
    }

    private void previous() {
        if (active != null) trace.append(active.finish());
        active = null;
    }

    private boolean ground;
    private int height(Heightmap.Types map, int x, int z) {
        previous();
        random.group(x,z);
        BlockPos below = new BlockPos(x,63,z);
        int y = ground && read(below).isPathfindable(PathComputationType.LAND) ? 63 : 64;
        active = new Attempt(x,z,y,map,random.getCount());
        return 64;
    }

    private boolean collision(Object[] args) {
        if (active.bounds == null) {
            active.bounds = (AABB)args[args.length-1];
            if (active.bounds.minY != active.y) throw new AssertionError(active.bounds);
            return profile != 1 && (profile != 5 || active.x % 2 == 0);
        }
        return profile != 4;
    }

    private PopulationVectors(GameTestServer server) throws Exception {
        uuids = MessageDigest.getInstance("SHA-256");
        var level = server.overworld();
        level.getGameRules().set(GameRules.SPAWN_MOBS,true,server);
        world = (WorldGenLevel)Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy,method,args) -> switch (method.getName()) {
                    case "getLevel" -> {
                        if (active != null && active.bounds != null && active.yaw < 0) random.creating = true;
                        yield level;
                    }
                    case "getServer" -> server;
                    case "isClientSide" -> false;
                    case "enabledFeatures" -> level.enabledFeatures();
                    case "registryAccess" -> server.registryAccess();
                    case "getMinY" -> -64;
                    case "getMaxY" -> 319;
                    case "getSeaLevel" -> 63;
                    case "getHeight" -> args == null ? 384 : height((Heightmap.Types)args[0],(int)args[1],(int)args[2]);
                    case "getBiome" -> biome;
                    case "dimensionType" -> level.dimensionType();
                    case "environmentAttributes" -> attributes;
                    case "getWorldBorder" -> border == null ? level.getWorldBorder() : border;
                    case "getBlockState" -> read((BlockPos)args[0]);
                    case "getFluidState" -> read((BlockPos)args[0]).getFluidState();
                    case "getRawBrightness", "getBrightness", "getMaxLocalRawBrightness" -> profile == 5 ? 0 : 15;
                    case "getRandom" -> region;
                    case "noCollision" -> collision(args);
                    case "checkNoEntityCollision", "isUnobstructed" -> profile != 4;
                    case "getEntities", "getEntitiesOfClass" -> List.of();
                    case "containsAnyLiquid" -> false;
                    case "getCurrentDifficultyAt" -> new DifficultyInstance(difficulty,0L,0L,0f);
                    case "getDifficulty" -> difficulty;
                    case "addFreshEntityWithPassengers" -> {
                        active.added = (Entity)args[0];
                        uuids.update(active.added.getUUID().toString().getBytes(StandardCharsets.US_ASCII));
                        yield null;
                    }
                    default -> InvocationHandler.invokeDefault(proxy,method,args);
                });
    }

    private void trial(BufferedWriter out, long seed, int x, int z, int mode) throws Exception {
        chunk = new ChunkPos(x,z);
        profile = mode;
        random = new TraceRandom();
        regionCalls = 0;
        var original = regions.get(seed).at(chunk.getWorldPosition());
        region = (RandomSource)Proxy.newProxyInstance(getClass().getClassLoader(),
            new Class<?>[]{RandomSource.class}, (proxy,method,args) -> {
                regionCalls++;
                return method.invoke(original,args);
            });
        random.setDecorationSeed(seed,x*16,z*16);
        trace.setLength(0);
        var at = new BlockPos(x*16,319,z*16);
        out.write("chunk " + seed + " " + x + " " + z + " " + profile + "\n");
        NaturalSpawner.spawnMobsForChunkGeneration(world,at,chunk,random);
        previous();
        out.append(trace);
        out.write("end " + random.getCount() + " " + random.nextLong() + " " + regionCalls
                + " " + original.nextLong() + "\n");
    }

    private void sample(GameTestServer server, BufferedWriter out, boolean borders) throws Exception {
        var registry = server.registryAccess();
        var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        for (long seed : new long[]{0L,12345L,-12345678910111213L,-1L}) {
            var state = RandomState.createForTesting(registry.lookupOrThrow(Registries.NOISE),seed,settings.value());
            regions.put(seed,state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random")));
        }
        var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var source = MultiNoiseBiomeSource.createFromPreset(preset);
        var biomes = new TreeMap<String,Holder<Biome>>();
        for (var entry : source.possibleBiomes()) {
            biomes.put(entry.unwrapKey().orElseThrow().identifier().toString(),entry);
        }
        if (borders) {
            sampleBorders(server,biomes,out);
            return;
        }
        var species = new TreeSet<String>();
        int index = 0;
        for (var entry : biomes.entrySet()) {
            biome = entry.getValue();
            var list = creatures();
            out.write("biome " + entry.getKey() + " " + probability() + " " + list.unwrap().size() + "\n");
            for (var creature : list.unwrap()) {
                var type = creature.value().type();
                var box = type.getSpawnAABB(0,0,0);
                if (!type.canSummon() || (SpawnPlacements.getPlacementType(type) != SpawnPlacementTypes.ON_GROUND &&
                        SpawnPlacements.getPlacementType(type) != SpawnPlacementTypes.NO_RESTRICTIONS)) {
                    throw new AssertionError(type);
                }
                out.write("species " + key(type) + " " + creature.weight() + " " + type.getWidth()
                        + " " + (float)box.maxX + " " + (float)box.maxY + " " + SpawnPlacements.getHeightmapType(type).name()
                        + " " + (SpawnPlacements.getPlacementType(type) == SpawnPlacementTypes.ON_GROUND) + "\n");
            }
            for (int i = 0; i < 128; ++i) {
                trial(out, i%2 == 0 ? 0L : 12345L, i-64, 63-i+7*index, (i+index)%8);
            }
            ++index;
            for (var creature : list.unwrap()) {
                String name = key(creature.value().type());
                if (species.add(name)) targeted(out, name);
            }
        }
        if (species.size() != 19) throw new AssertionError(species);
        server.overworld().getGameRules().set(GameRules.SPAWN_MOBS,false,server);
        trial(out, -1L, 0, 0, 8);
        System.out.println("UUID digest " + HexFormat.of().formatHex(uuids.digest()));
    }

    // Repeat identical controlled grassland trials across difficulty values.
    // Compare entire transcripts, including both random streams after placement.
    private void sampleBorders(GameTestServer server, TreeMap<String,Holder<Biome>> biomes, BufferedWriter out)
            throws Exception {
        border = new WorldBorder();
        var search = new WorldgenRandom(new LegacyRandomSource(0L));
        for (String name : List.of("plains","taiga","bamboo_jungle")) {
            biome = biomes.get("minecraft:" + name);
            for (int i = 0, hits = 0; hits < 32; ++i) {
                int x = i - 156, z = 117 - 2*i;
                search.setDecorationSeed(0L,x*16,z*16);
                if (search.nextFloat() >= probability()) continue;
                ++hits;
                for (double[] area : new double[][]{{8,8,16},{8,8,8},{7.75,8.25,9},{-8,24,8}}) {
                    border.setCenter(x*16+area[0],z*16+area[1]);
                    border.setSize(area[2]);
                    String first = null;
                    for (Difficulty level : Difficulty.values()) {
                        difficulty = level;
                        server.getWorldData().setDifficulty(level);
                        if (server.overworld().getDifficulty() != level) throw new AssertionError(level);
                        var buffer = new StringWriter();
                        try (var writer = new BufferedWriter(buffer)) {
                            trial(writer,0L,x,z,0);
                        }
                        if (first != null && !first.equals(buffer.toString())) {
                            throw new AssertionError(first + " differs at " + level + ": " + buffer);
                        }
                        first = buffer.toString();
                    }
                    out.write("border minecraft:" + name + " " + x + " " + z + " "
                            + border.getMinX() + " " + border.getMaxX() + " "
                            + border.getMinZ() + " " + border.getMaxZ() + "\n");
                    out.write(first);
                }
            }
        }
    }

    private void targeted(BufferedWriter out, String name) throws Exception {
        // Guarantee a clear and an obstructed first attempt for each
        // species. Replay the complete stock loop from the original seed.
        long seed = -12345678910111213L;
        var search = new WorldgenRandom(new LegacyRandomSource(0L));
        for (int i = 0; i < 100000; i++) {
            int x = 1700000 + i, z = -1600000 - i;
            search.setDecorationSeed(seed,x*16,z*16);
            if (search.nextFloat() >= probability()) continue;
            if (!key(creatures().getRandomOrThrow(search).type()).equals(name)) continue;
            int mode = switch (name) {
                case "minecraft:goat" -> 6;
                case "minecraft:turtle", "minecraft:camel" -> 7;
                case "minecraft:mooshroom" -> 9;
                case "minecraft:polar_bear" -> 10;
                default -> 0;
            };
            trial(out,seed,x,z,mode);
            trial(out,seed,x,z,2);
            return;
        }
        throw new AssertionError(name);
    }

    public static void main(String[] args) {
        try {
            run(args);
        } catch (Exception | AssertionError failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    private static void run(String[] args) throws Exception {
        if (args.length != 1 && !(args.length == 2 && "borders".equals(args[1]))) {
            throw new IllegalArgumentException("Expected new output path and optional borders");
        }
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "population-"));
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW);
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            new PopulationVectors(server).sample(server,out,args.length == 2);
        }
    }
}
