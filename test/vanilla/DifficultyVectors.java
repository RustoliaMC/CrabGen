// Structure-resident rolls on a Java Edition 26.4 GameTest level.
// Usage: DifficultyVectors NEW_OUTPUT_FILE [--aged]
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.util.ArrayList;
import java.util.List;

import net.minecraft.core.component.DataComponents;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.gametest.framework.GameTestServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.tags.EnchantmentTags;
import net.minecraft.util.ProblemReporter;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.entity.EntitySpawnReason;
import net.minecraft.world.entity.EntityTypes;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.enchantment.EnchantmentHelper;
import net.minecraft.world.item.enchantment.providers.VanillaEnchantmentProviders;
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.gamerules.GameRules;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.storage.TagValueOutput;

class DifficultyVectors {
    public static void main(String[] args) {
        boolean aged = args.length == 2 && args[1].equals("--aged");
        SettlementBlockVectors.launch(aged ? new String[]{args[0]} : args, (server, rows) -> {
            var fixture = new DifficultyVectors(server);
            if (aged) {
                // Nonzero normal with a zero cost span, then saturated age on a full moon.
                fixture.sample(rows, Difficulty.NORMAL, 816000L, 0.5f);
                fixture.sample(rows, Difficulty.NORMAL, 1536000L, 1f);
                fixture.sample(rows, Difficulty.HARD, 1536000L, 1f);
            } else {
                fixture.peaceful(rows);
                fixture.equipment(rows, new DifficultyInstance(Difficulty.HARD,0L,0L,0f), 23);
                for (var difficulty : Difficulty.values()) {
                    fixture.residents(rows, difficulty, new DifficultyInstance(difficulty,0L,0L,0f),
                            difficulty == Difficulty.HARD ? 768 : 32);
                }
            }
        });
    }

    private final GameTestServer server;
    private final WorldGenLevel world;
    private final XoroshiroRandomSource region = new XoroshiroRandomSource(0L);
    private DifficultyInstance local;
    private boolean vehicle;

    private DifficultyVectors(GameTestServer server) {
        this.server = server;
        var level = server.overworld();
        var registry = server.registryAccess();
        var biome = registry.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.PLAINS);
        level.getGameRules().set(GameRules.SPAWN_MOBS,false,server);
        world = (WorldGenLevel)Proxy.newProxyInstance(getClass().getClassLoader(),
                new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                    case "getServer" -> server;
                    case "getLevel" -> level;
                    case "registryAccess" -> registry;
                    case "getCurrentDifficultyAt" -> local;
                    case "getDifficulty" -> level.getDifficulty();
                    case "getBiome" -> biome;
                    case "getRandom" -> region;
                    case "getEntities", "getEntitiesOfClass" -> List.of();
                    case "addFreshEntity" -> { vehicle = true; yield true; }
                    case "environmentAttributes" -> level.environmentAttributes();
                    case "enabledFeatures" -> level.enabledFeatures();
                    case "isClientSide" -> false;
                    default -> InvocationHandler.invokeDefault(proxy, method, args);
                });
    }

    private void peaceful(ListTag rows) {
        server.getWorldData().setDifficulty(Difficulty.PEACEFUL);
        var result = new CompoundTag();
        var allowed = new CompoundTag();
        for (var type : BuiltInRegistries.ENTITY_TYPE) {
            allowed.putBoolean(BuiltInRegistries.ENTITY_TYPE.getKey(type).toString(),type.canSpawn(server.overworld()));
        }
        result.put("peaceful",allowed);
        rows.add(result);
    }

    private void sample(ListTag rows, Difficulty difficulty, long ticks, float moon) {
        var instance = new DifficultyInstance(difficulty, ticks, 0L, moon);
        equipment(rows, instance, 37);
        residents(rows, difficulty, instance, 384);
    }

    private void equipment(ListTag rows, DifficultyInstance instance, int maxCost) {
        var items = new ArrayList<>(List.of(Items.GOLDEN_SWORD, Items.CROSSBOW, Items.IRON_AXE,
                Items.IRON_SWORD, Items.IRON_SPEAR, Items.IRON_SHOVEL, Items.TRIDENT, Items.FISHING_ROD));
        for (var slot : List.of(EquipmentSlot.HEAD,EquipmentSlot.CHEST,EquipmentSlot.LEGS,EquipmentSlot.FEET)) {
            for (int i = 0; i < 6; ++i) items.add(Mob.getEquipmentForSlot(slot,i));
        }
        local = instance;
        for (Item item : items) {
            var row = new CompoundTag();
            row.putString("item",BuiltInRegistries.ITEM.getKey(item).toString());
            row.putInt("value",new ItemStack(item).get(DataComponents.ENCHANTABLE).value());
            row.put("choices",choices(item, maxCost));
            row.putFloat("multiplier", local.getSpecialMultiplier());
            var rolls = new ListTag();
            for (int i = 0; i < 192; ++i) {
                region.setSeed(i);
                var stack = new ItemStack(item);
                EnchantmentHelper.enchantItemFromProvider(stack,server.registryAccess(),
                        VanillaEnchantmentProviders.MOB_SPAWN_EQUIPMENT,local,region);
                var levels = new CompoundTag();
                for (var entry : stack.getEnchantments().entrySet()) {
                    levels.putInt(entry.getKey().unwrapKey().orElseThrow().identifier().toString(),entry.getIntValue());
                }
                var result = new CompoundTag();
                result.putLong("after",region.nextLong());
                result.put("levels",levels);
                rolls.add(result);
            }
            row.put("rolls",rolls);
            rows.add(row);
        }
    }

    private ListTag choices(Item item, int maxCost) {
        var choices = new ListTag();
        var stock = server.registryAccess().lookupOrThrow(Registries.ENCHANTMENT)
                .getOrThrow(EnchantmentTags.ON_MOB_SPAWN_EQUIPMENT);
        for (int cost = 1; cost <= maxCost; ++cost) {
            var at = new ListTag();
            for (var instance : EnchantmentHelper.getAvailableEnchantmentResults(cost,new ItemStack(item),stock.stream())) {
                var tag = new CompoundTag();
                tag.putString("name",instance.enchantment().unwrapKey().orElseThrow().identifier().toString());
                tag.putInt("weight",instance.enchantment().value().getWeight());
                tag.putInt("level",instance.level());
                at.add(tag);
            }
            choices.add(at);
        }
        return choices;
    }

    private void residents(ListTag rows, Difficulty difficulty, DifficultyInstance instance, int count) {
        server.getWorldData().setDifficulty(difficulty);
        local = instance;
        for (String id : List.of("piglin_sword","piglin_bow","vindicator","drowned","zombie_villager")) {
            for (long seed = 0; seed < count; ++seed) {
                var row = new CompoundTag();
                row.putString("mob",id);
                row.putString("difficulty",difficulty.name());
                row.putFloat("multiplier",local.getSpecialMultiplier());
                row.putLong("seed",seed);
                var mob = create(id);
                if (mob == null) {
                    if (difficulty != Difficulty.PEACEFUL) throw new AssertionError(id);
                    row.putBoolean("blocked",true);
                    rows.add(row);
                    continue;
                }
                mob.setPersistenceRequired();
                mob.snapTo(0.5,64,0.5,0f,0f);
                mob.getRandom().setSeed(seed);
                vehicle = false;
                region.setSeed(seed);
                mob.finalizeSpawn(world,local,EntitySpawnReason.STRUCTURE,null);
                row.putLong("after",region.nextLong());
                row.putBoolean("vehicle",vehicle);
                if (!vehicle) {
                    var out = TagValueOutput.createWithContext(ProblemReporter.DISCARDING,server.registryAccess());
                    if (!mob.save(out)) throw new AssertionError(id);
                    var tag = out.buildResult();
                    tag.remove("UUID");
                    row.put("saved",tag);
                }
                rows.add(row);
            }
        }
    }

    private Mob create(String id) {
        var type = switch (id) {
            case "piglin_sword", "piglin_bow" -> EntityTypes.PIGLIN;
            case "vindicator" -> EntityTypes.VINDICATOR;
            case "zombie_villager" -> EntityTypes.ZOMBIE_VILLAGER;
            case "drowned" -> EntityTypes.DROWNED;
            default -> throw new IllegalArgumentException(id);
        };
        Mob mob = type.create(server.overworld(),EntitySpawnReason.STRUCTURE);
        if (mob != null && id.startsWith("piglin")) {
            var item = id.equals("piglin_sword") ? Items.GOLDEN_SWORD : Items.CROSSBOW;
            mob.setItemSlot(EquipmentSlot.MAINHAND,new ItemStack(item));
        }
        return mob;
    }
}
