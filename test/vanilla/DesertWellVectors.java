// Java Edition 26.4 configured desert_well. Usage: DesertWellVectors NEW_FILE
import java.io.DataOutputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Proxy;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.HashMap;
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
import net.minecraft.world.level.WorldGenLevel;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.EntityBlock;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.WorldgenRandom;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.ticks.BlackholeTickAccess;

class DesertWellVectors {
    public static void main(String[] args) {
        try {
            run(args);
        } catch (Exception | AssertionError e) {
            e.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    static void run(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var storage = LevelStorageSource.createDefault(Files.createTempDirectory(Path.of("."), "well-probe-"));
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW));
             var access = storage.createAccess("probe");
             var server = GameTestServer.create(Thread.currentThread(), access,
                     ServerPacksSource.createPackRepository(access), Optional.empty(), false, 1)) {
            var init = GameTestServer.class.getDeclaredMethod("initServer");
            init.setAccessible(true);
            init.invoke(server);
            var registry = server.registryAccess();
            var preset = registry.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                    .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
            var source = MultiNoiseBiomeSource.createFromPreset(preset);
            var settings = registry.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
            var generator = new NoiseBasedChunkGenerator(source, settings);
            var feature = registry.lookupOrThrow(Registries.FEATURE).getOrThrow(
                    ResourceKey.create(Registries.FEATURE, Identifier.withDefaultNamespace("desert_well"))).value();
            var rows = new ListTag();
            for (int i = 0; i < 64; ++i) {
                long seed = i * 0x9e3779b97f4a7c15L;
                var random = new WorldgenRandom(new XoroshiroRandomSource(seed));
                var at = new BlockPos(i % 2 == 0 ? 0 : -i, 65 + i, i % 3 == 0 ? -1 : i * 16);
                var capture = new Capture(server, at, i % 4 == 3);
                var result = new CompoundTag();
                result.putLong("seed", seed);
                result.putIntArray("at", new int[]{at.getX(), at.getY(), at.getZ()});
                result.putBoolean("wet", capture.wet);
                result.putBoolean("success", feature.place(capture.level, generator, random, at));
                result.putInt("draws", random.getCount());
                result.putLong("next", random.nextLong());
                result.putIntArray("events", capture.events.toIntArray());
                var entities = new ListTag();
                for (var entity : capture.entities.values()) entities.add(entity.saveWithFullMetadata(registry));
                result.put("entities", entities);
                rows.add(result);
            }
            var root = new CompoundTag();
            root.put("rows", rows);
            NbtIo.write(root, out);
        }
    }

    static final class Capture {
        final IntArrayList events = new IntArrayList();
        final Map<BlockPos, BlockState> blocks = new HashMap<>();
        final Map<BlockPos, BlockEntity> entities = new HashMap<>();
        final WorldGenLevel level;
        final BlockPos at;
        final boolean wet;

        Capture(GameTestServer server, BlockPos at, boolean wet) {
            this.at = at;
            this.wet = wet;
            level = (WorldGenLevel) Proxy.newProxyInstance(getClass().getClassLoader(),
                    new Class<?>[]{WorldGenLevel.class}, (proxy, method, args) -> switch (method.getName()) {
                        case "getMinY" -> -64;
                        case "getMaxY" -> 319;
                        case "getHeight" -> 384;
                        case "getSeaLevel" -> 63;
                        case "getLevel" -> server.overworld();
                        case "environmentAttributes" -> server.overworld().environmentAttributes();
                        case "getRandom" -> server.overworld().getRandom();
                        case "getServer" -> server;
                        case "isClientSide" -> false;
                        case "registryAccess" -> server.registryAccess();
                        case "enabledFeatures" -> server.overworld().enabledFeatures();
                        case "getBlockTicks", "getFluidTicks" -> BlackholeTickAccess.emptyLevelList();
                        case "getBlockState" -> read((BlockPos) args[0]);
                        case "getFluidState" -> read((BlockPos) args[0]).getFluidState();
                        case "setBlock" -> {
                            var p = ((BlockPos) args[0]).immutable();
                            var state = (BlockState) args[1];
                            event(Block.getId(state), p, 0);
                            blocks.put(p, state);
                            entities.remove(p);
                            if (state.getBlock() instanceof EntityBlock b) {
                                var entity = b.newBlockEntity(p, state);
                                if (entity != null) entities.put(p, entity);
                            }
                            yield true;
                        }
                        case "getBlockEntity" -> {
                            var p = (BlockPos) args[0];
                            event(-1, p, 0);
                            yield entities.get(p);
                        }
                        case "scheduleTick" -> {
                            int code;
                            if (args[1] == Fluids.WATER) code = -2;
                            else if (args[1] == Blocks.SAND) code = -4;
                            else if (args[1] == Blocks.SUSPICIOUS_SAND) code = -5;
                            else throw new AssertionError(args[1]);
                            event(code, (BlockPos) args[0], (int) args[2]);
                            yield null;
                        }
                        case "updateNeighborsAt" -> {
                            var p = (BlockPos) args[0];
                            event(-3, p, Block.getId(read(p)));
                            yield null;
                        }
                        default -> InvocationHandler.invokeDefault(proxy, method, args);
                    });
        }

        private BlockState read(BlockPos p) {
            var fill = p.getY() <= at.getY() ? Blocks.SAND : wet ? Blocks.WATER : Blocks.AIR;
            return blocks.getOrDefault(p, fill.defaultBlockState());
        }

        private void event(int code, BlockPos p, int value) {
            events.add(code);
            events.add(p.getX());
            events.add(p.getY());
            events.add(p.getZ());
            events.add(value);
        }
    }
}
