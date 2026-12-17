// Immutable placement predicates from the stock 26.4 registries.
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.List;
import java.util.stream.Collectors;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.server.Bootstrap;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.resources.Identifier;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.NaturalSpawner;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.pathfinder.PathComputationType;

class PopulationRuleVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var access = BranchVectors.loadRegistries();
        var view = EmptyBlockGetter.INSTANCE;
        var at = BlockPos.ZERO;
        var types = List.of("armadillo", "camel", "chicken", "cow", "donkey", "fox", "frog",
                "goat", "horse", "llama", "mooshroom", "panda", "parrot", "pig", "polar_bear",
                "rabbit", "sheep", "turtle", "wolf").stream()
                .map(name -> BuiltInRegistries.ENTITY_TYPE.getOptional(Identifier.withDefaultNamespace(name)).orElseThrow())
                .toList();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (var key : List.of(Registries.PIG_SOUND_VARIANT, Registries.CHICKEN_SOUND_VARIANT,
                    Registries.COW_SOUND_VARIANT, Registries.WOLF_SOUND_VARIANT)) {
                var values = access.lookupOrThrow(key).listElements()
                        .map(item -> item.key().identifier().toString()).collect(Collectors.joining(" "));
                out.write(key.identifier() + " " + values + "\n");
            }
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                int flags = 0, ground = 0, empty = 0;
                if (state.isPathfindable(PathComputationType.LAND)) flags |= 1;
                if (state.getCollisionShape(view, at).isEmpty()) flags |= 2;
                if (state.isCollisionShapeFullBlock(view, at)) flags |= 4;
                if (state.liquid()) flags |= 8;
                for (int i = 0; i < types.size(); i++) {
                    var type = types.get(i);
                    if (state.isValidSpawn(view, at, type)) ground |= 1 << i;
                    if (NaturalSpawner.isValidEmptySpawnBlock(view, at, state, state.getFluidState(), type)) {
                        empty |= 1 << i;
                    }
                }
                out.write(Block.getId(state) + " " + flags + " " + ground + " " + empty + "\n");
            }
        }
    }
}
