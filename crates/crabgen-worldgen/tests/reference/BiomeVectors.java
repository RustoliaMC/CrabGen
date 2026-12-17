// Test-only vectors from the unmodified Java Edition 26.4 server.
import java.io.PrintWriter;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.util.HexFormat;

import net.minecraft.SharedConstants;
import net.minecraft.core.Holder;
import net.minecraft.core.IdMapper;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.BiomeGenerationSettings;
import net.minecraft.world.level.biome.BiomeManager;
import net.minecraft.world.level.biome.BiomeSpecialEffects;
import net.minecraft.world.level.biome.CachedChunkBiomeResolver;
import net.minecraft.world.level.biome.MobSpawnSettings;
import net.minecraft.world.level.biome.NoiseBiomeResolver;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.Strategy;
import net.minecraft.world.level.chunk.UpgradeData;

class BiomeVectors {
    public static void main(String[] args) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        // Each of 6^3 samples has a unique identity. Only the selected indices
        // matter here, so these placeholders need no registered world data.
        var ids = new IdMapper<Holder<Biome>>();
        for (int i = 0; i < 216; i++) {
            ids.add(Holder.direct(new Biome.BiomeBuilder()
                    .temperature(0).downfall(0)
                    .generationSettings(BiomeGenerationSettings.EMPTY)
                    .mobSpawnSettings(MobSpawnSettings.EMPTY)
                    .specialEffects(new BiomeSpecialEffects.Builder().waterColor(i).build())
                    .build()));
        }
        var factory = new PalettedContainerFactory(
                Strategy.createForBlockStates(Block.BLOCK_STATE_REGISTRY), Blocks.AIR.defaultBlockState(),
                null, ids.byId(0), Strategy.createForNoiseBiomes(ids), null, Strategy.createForBiomes(ids), null);

        try (var output = new PrintWriter(Path.of(args[0]).toFile())) {
            for (long[] row : new long[][] {
                {0, 0, 0, 0},
                {1, -1, -4, -1},
                {-1, 0, 19, -1},
                {Long.MIN_VALUE, -1874999, 8, 1874998},
                {Long.MAX_VALUE, 1874998, -2, -1874999},
                {0x123456789abcdef0L, 21, 1, -105},
                {0, 10164, 3, 1},
                {0, 10785, 3, 18},
            }) {
                long seed = row[0];
                int cx = (int)row[1], sy = (int)row[2], cz = (int)row[3];
                var chunk = new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY,
                        LevelHeightAccessor.create(sy * 16, 16), factory, null);
                NoiseBiomeResolver source = (x, y, z) -> ids.byId(
                        (x - cx * 4 + 1) * 36 + (y - sy * 4 + 1) * 6 + (z - cz * 4 + 1));
                long obfuscated = BiomeManager.obfuscateSeed(seed);
                var resolver = new CachedChunkBiomeResolver(chunk, source, obfuscated);
                if (cx == 10164 && resolver.getBiome(162633, 53, 25) != source.getNoiseBiome(40657, 13, 6)) {
                    throw new AssertionError("first candidate lost the exact tie");
                }
                if (cx == 10785) {
                    var direct = new BiomeManager(source, obfuscated);
                    if (resolver.getBiome(172568, 52, 292) != source.getNoiseBiome(43142, 12, 73)
                            || direct.getBiome(172568, 52, 292) != source.getNoiseBiome(43141, 13, 73)) {
                        throw new AssertionError("cached and direct rounding case changed");
                    }
                }
                chunk.fillBiomes(resolver);
                var digest = MessageDigest.getInstance("SHA-256");
                var section = chunk.getSection(0);
                for (int y = 0; y < 16; y++) {
                    for (int z = 0; z < 16; z++) {
                        for (int x = 0; x < 16; x++) {
                            var selected = section.getBiome(x, y, z);
                            if (selected != resolver.getBiome(cx * 16 + x, sy * 16 + y, cz * 16 + z)) {
                                throw new AssertionError("section lookup disagrees with point lookup");
                            }
                            digest.update((byte)ids.getId(selected));
                        }
                    }
                }
                output.printf("%d %d %d %d %s%n", seed, cx, sy, cz, HexFormat.of().formatHex(digest.digest()));
            }
        }
    }
}
