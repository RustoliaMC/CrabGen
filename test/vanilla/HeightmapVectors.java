// Development-only probe of all state predicates in the local vanilla 26.4 JAR.
// Write a new text file with numeric state ID, heightmap bit mask and fluid bit.
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.levelgen.Heightmap.Types;

class HeightmapVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            throw new IllegalArgumentException("Expected a new output path");
        }
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var access = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            for (var tags : TagLoader.loadTagsForExistingRegistries(packs, access)) {
                tags.apply();
            }
        }
        if (!Types.OCEAN_FLOOR.isOpaque().test(Blocks.STONE.defaultBlockState())) {
            throw new IllegalStateException("Missing vanilla block tags");
        }

        var types = List.of(Types.WORLD_SURFACE, Types.OCEAN_FLOOR,
                Types.MOTION_BLOCKING, Types.MOTION_BLOCKING_NO_LEAVES);
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                int id = Block.getId(state);
                int mask = 0;
                for (int i = 0; i < types.size(); i++) {
                    if (types.get(i).isOpaque().test(state)) mask |= 1 << i;
                }
                if (Types.WORLD_SURFACE_WG.isOpaque().test(state) != ((mask & 1) != 0)
                        || Types.OCEAN_FLOOR_WG.isOpaque().test(state) != ((mask & 2) != 0)) {
                    throw new IllegalStateException("Unexpected worldgen predicate at " + id);
                }
                int fluid = state.getFluidState().isEmpty() ? 0 : 1;
                out.write(id + " " + mask + " " + fluid + "\n");
            }
        }
    }
}
