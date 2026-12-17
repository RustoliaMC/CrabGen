// Java Edition 26.4 structure jockeys. Compile alongside the settlement helpers.
// Usage: RiderVectors NEW_OUTPUT_FILE
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.util.List;

import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.resources.Identifier;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityProcessor;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntitySpawnRequest;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.structure.templatesystem.BlockIgnoreProcessor;
import net.minecraft.world.level.levelgen.structure.templatesystem.LiquidSettings;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructurePlaceSettings;
import net.minecraft.world.level.storage.TagValueOutput;

class RiderVectors {
    private static final String VILLAGER = "minecraft:village/snowy/zombie/villagers/unemployed";

    public static void main(String[] args) {
        SettlementBlockVectors.launch(args, RiderVectors::sample);
    }

    private static void sample(GameTestServer server, ListTag rows) {
        var registry = server.registryAccess();
        var level = server.overworld();
        var biomes = registry.lookupOrThrow(Registries.BIOME);
        var palettes = PalettedContainerFactory.create(biomes);
        var template = server.getStructureTemplateManager().getOrEmpty(Identifier.parse(VILLAGER));
        for (var difficulty : List.of(Difficulty.NORMAL,Difficulty.HARD)) {
            server.getWorldData().setDifficulty(difficulty);
            var local = new DifficultyInstance(difficulty,0L,0L,0f);
            for (var key : List.of(Biomes.DEEP_OCEAN,Biomes.WARM_OCEAN,Biomes.RIVER,
                    Biomes.FROZEN_RIVER,Biomes.SNOWY_PLAINS,Biomes.PLAINS)) {
                var chunk = new ProtoChunk(new ChunkPos(-1,0),UpgradeData.EMPTY,level,palettes,null);
                var region = new XoroshiroRandomSource(0L);
                var world = (WorldGenLevel)Proxy.newProxyInstance(RiderVectors.class.getClassLoader(),
                        new Class<?>[]{WorldGenLevel.class}, (proxy,method,params) -> switch (method.getName()) {
                            case "getLevel" -> level;
                            case "getServer" -> server;
                            case "registryAccess" -> registry;
                            case "getRandom" -> region;
                            case "getBiome" -> biomes.getOrThrow(key);
                            case "getCurrentDifficultyAt" -> local;
                            case "getEntities", "getEntitiesOfClass" -> List.of();
                            case "getMinY" -> -64;
                            case "getMaxY" -> 319;
                            case "environmentAttributes" -> level.environmentAttributes();
                            case "enabledFeatures" -> level.enabledFeatures();
                            case "isClientSide" -> false;
                            case "getBlockState" -> Blocks.AIR.defaultBlockState();
                            case "getFluidState" -> Blocks.AIR.defaultBlockState().getFluidState();
                            case "getBlockEntity" -> null;
                            case "setBlock" -> true;
                            case "playSound", "gameEvent" -> null;
                            case "addFreshEntity" -> {
                                chunk.addEntity((Entity)params[0]);
                                yield true;
                            }
                            case "addFreshEntityWithPassengers" -> {
                                ((Entity)params[0]).getSelfAndPassengers().forEach(chunk::addEntity);
                                yield null;
                            }
                            default -> InvocationHandler.invokeDefault(proxy,method,params);
                        });
                for (long seed : new long[]{155,191,220,235,237,239,282,333,508,521,533,563,581,588,633,658,664,679,717}) {
                    int count = chunk.getEntities().size();
                    region.setSeed(seed);
                    var mob = EntityTypes.DROWNED.create(level,EntitySpawnReason.STRUCTURE);
                    mob.setPersistenceRequired();
                    mob.snapTo(-3.5,26,11.5,0,0);
                    mob.getRandom().setSeed(~seed);
                    mob.finalizeSpawn(world,local,EntitySpawnReason.STRUCTURE,null);
                    world.addFreshEntityWithPassengers(mob);
                    record(server,rows,chunk,count,seed,region.nextLong(),key.identifier().toString(),
                            difficulty,"minecraft:drowned");
                }
                for (long seed : new long[]{191,237,239}) {
                    for (var rotation : Rotation.values()) {
                        int count = chunk.getEntities().size();
                        var settings = new StructurePlaceSettings().setKnownShape(true).setRotation(rotation)
                                .setLiquidSettings(LiquidSettings.IGNORE_WATERLOGGING).setFinalizeEntities(true)
                                .addProcessor(new BlockIgnoreProcessor(List.of(Blocks.JIGSAW,Blocks.STRUCTURE_BLOCK)));
                        var origin = new BlockPos(-8,36,8);
                        region.setSeed(seed);
                        template.placeInWorld(world,origin,origin,settings,new XoroshiroRandomSource(0),2);
                        record(server,rows,chunk,count,seed,region.nextLong(),key.identifier().toString(),
                                difficulty,VILLAGER);
                    }
                }
            }
        }
    }

    private static void record(GameTestServer server, ListTag rows, ProtoChunk chunk, int offset,
                               long seed, long after, String biome, Difficulty difficulty, String source) {
        if (chunk.getEntities().size() != offset+1) throw new AssertionError("Unexpected entities "+seed);
        var placed = chunk.getEntities().get(offset);
        var request = new EntitySpawnRequest(EntitySpawnReason.LOAD,false);
        var restored = EntityType.loadEntityRecursive(placed,server.overworld(),request,EntityProcessor.NOP);
        var out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING,server.registryAccess());
        if (!restored.save(out)) throw new AssertionError("Unexpected passenger root");
        var row = new CompoundTag();
        row.putString("source",source);
        row.putString("biome",biome);
        row.putLong("seed",seed);
        row.putLong("after",after);
        row.putBoolean("hard",difficulty==Difficulty.HARD);
        row.put("placed",placed);
        row.put("saved",out.buildResult());
        rows.add(row);
    }
}
