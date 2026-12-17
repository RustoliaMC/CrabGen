// Stock Java Edition 26.4 predicate flags in an empty block view.
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.material.Fluids;

class PredicateVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var access = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        try (var packs = new MultiPackResourceManager(PackType.SERVER_DATA,
                List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            for (var tags : TagLoader.loadTagsForExistingRegistries(packs, access)) tags.apply();
        }
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                var fluid = state.getFluidState();
                int flags = 0;
                if (state.isSolid()) flags |= 1;
                if (state.canBeReplaced()) flags |= 2;
                if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.UP)) flags |= 4;
                if (state.isFaceSturdy(EmptyBlockGetter.INSTANCE, BlockPos.ZERO, Direction.DOWN)) flags |= 8;
                if (state.liquid()) flags |= 16;
                if (fluid.isEmpty()) flags |= 32;
                if (fluid.is(Fluids.WATER)) flags |= 64;
                if (fluid.is(Fluids.WATER) && fluid.isSource()) flags |= 128;
                if (fluid.is(Fluids.LAVA)) flags |= 256;
                out.write(Block.getId(state) + " " + flags + "\n");
            }
        }
    }
}
