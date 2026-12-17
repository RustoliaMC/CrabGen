// 26.4 global Overworld spawn origins and upward collision faces, without a server.
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.EmptyBlockGetter;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.MultiNoiseBiomeSource;
import net.minecraft.world.level.biome.MultiNoiseBiomeSourceParameterLists;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.NoiseSpawnFinder;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;

class SpawnVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected new output file");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var lookup = VanillaRegistries.createWorldLookup();
        var noises = lookup.lookupOrThrow(Registries.NOISE);
        var profile = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD);
        var preset = lookup.lookupOrThrow(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST)
                .getOrThrow(MultiNoiseBiomeSourceParameterLists.OVERWORLD);
        var generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), profile);
        if (generator.getSpawnHeight(LevelHeightAccessor.create(-64, 384)) != 64) {
            throw new IllegalStateException("Unexpected fallback height");
        }
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (int i = -32; i < 68; ++i) {
                long seed = switch (i) {
                    case 64 -> 12345L;
                    case 65 -> Long.MIN_VALUE;
                    case 66 -> Long.MAX_VALUE;
                    case 67 -> -987654321098765432L;
                    default -> i;
                };
                var state = RandomState.createForTesting(noises, seed, profile.value());
                var samplers = state.samplersWithContext(SamplerContext.builder().enableCaches().build());
                var at = NoiseSpawnFinder.findSpawnPosition(profile.value().spawnTarget(), samplers);
                var chunk = generator.getOrigin(state);
                if (!chunk.equals(ChunkPos.containing(at))) {
                    throw new IllegalStateException("Unexpected origin for " + seed);
                }
                out.write(seed + " " + at.getX() + " " + at.getZ() + " " + chunk.x() + " " + chunk.z() + "\n");
            }
            faces(out);
        }
    }

    private static void faces(BufferedWriter out) throws IOException {
        for (var state : Block.BLOCK_STATE_REGISTRY) {
            var shape = state.getCollisionShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO);
            boolean full = Block.isFaceFull(shape, Direction.UP);
            out.write(Block.getId(state) + " " + (full ? 1 : 0) + "\n");
        }
    }
}
