// Development-only timing experiment for the 26.4 seed 12345 End origin pilot.
// Only the final verification reads the recorded light layers.
import java.io.BufferedInputStream;
import java.io.DataInputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.HashSet;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.server.Bootstrap;
import net.minecraft.util.context.ContextMap;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.biome.TheEndBiomeSource;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.ChunkTerrainBuilder;
import net.minecraft.world.level.levelgen.NoiseBasedChunkGenerator;
import net.minecraft.world.level.levelgen.NoiseChunk;
import net.minecraft.world.level.levelgen.NoiseGeneratorSettings;
import net.minecraft.world.level.levelgen.RandomState;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;

class LightHistory {
    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected WORLD NEW_OUTPUT");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var world = Path.of(args[0]);
        var output = Path.of(args[1]);
        LightVectors.relight(world, output, true, LightHistory::prepare);
        verify(world.resolve("dimensions/minecraft/the_end/region"), output);
    }

    private static ProtoChunk prepare(ProtoChunk target, PalettedContainerFactory palettes,
                                      LevelHeightAccessor height) throws Exception {
        var pos = target.getPos();
        if (pos.x() != 1 || pos.z() != -2) {
            target.initializeLightSources();
            return target;
        }

        // Regenerate the undecorated neighbor of the spike at chunk (2, -2).
        var lookup = VanillaRegistries.createWorldLookup();
        var profile = lookup.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.END);
        var generator = new NoiseBasedChunkGenerator(
                TheEndBiomeSource.create(lookup.lookupOrThrow(Registries.BIOME)), profile);
        var state = RandomState.createForTesting(lookup.lookupOrThrow(Registries.NOISE), 12345L, profile.value());
        var chunk = TerrainVectors.prepareBiomes(state, generator, height, palettes, pos);
        var settings = profile.value();
        var shape = settings.noiseSettings();
        var volume = new DensityVolume(16, shape.height(), 16, pos.getMinBlockX(), shape.minY(), pos.getMinBlockZ());
        var create = NoiseBasedChunkGenerator.class.getDeclaredMethod("createNoiseChunk",
                RandomState.class, DensityVolume.class, ContextMap.class);
        create.setAccessible(true);
        try (var noise = (NoiseChunk) create.invoke(generator, state, volume, ContextMap.EMPTY)) {
            var terrain = new ChunkTerrainBuilder(state, noise.cachingSamplers(), noise.volumeWithBlocks(),
                    settings.materialRule().value(), chunk, chunk.collectBiomesInPalette(new HashSet<>()));
            terrain.fillChunk(chunk, noise, null);
        }

        // The proposed window is after initializeLightSources, before the
        // protochunk's status advances. Apply every block difference, regardless of Y.
        chunk.setPersistedStatus(ChunkStatus.FEATURES);
        chunk.initializeLightSources();
        int changes = 0;
        for (int y = 0; y < chunk.getHeight(); ++y) {
            for (int z = 0; z < 16; ++z) {
                for (int x = 0; x < 16; ++x) {
                    var at = new BlockPos(pos.getMinBlockX() + x, y, pos.getMinBlockZ() + z);
                    var block = target.getBlockState(at);
                    if (chunk.getBlockState(at) == block) continue;
                    if (!block.is(Blocks.OBSIDIAN) && !block.is(Blocks.IRON_BARS)) {
                        throw new IllegalStateException("Unexpected feature at " + at);
                    }
                    if (y == 0) {
                        System.out.println(at + " original sky source " + chunk.getSkyLightSources().getLowestSourceY(x, z));
                    }
                    chunk.setBlockState(at, block, 3);
                    if (chunk.getBlockState(at) != block) throw new IllegalStateException("Write failed at " + at);
                    ++changes;
                }
            }
        }
        System.out.println("Replayed " + changes + " spike blocks after source initialization");
        chunk.setPersistedStatus(ChunkStatus.INITIALIZE_LIGHT);
        return chunk;
    }

    private static void verify(Path folder, Path output) throws Exception {
        try (var input = new DataInputStream(new BufferedInputStream(Files.newInputStream(output)))) {
            for (int z = -3; z <= 2; ++z) {
                for (int x = -3; x <= 2; ++x) {
                    var sections = LightVectors.read(folder, x, z).getList("sections").orElseThrow();
                    var byY = new CompoundTag[18];
                    for (int i = 0; i < sections.size(); ++i) {
                        var section = sections.getCompound(i).orElseThrow();
                        byY[section.getByte("Y").orElseThrow() + 1] = section;
                    }
                    for (int y = -1; y <= 16; ++y) {
                        var section = byY[y + 1];
                        for (var key : List.of("SkyLight", "BlockLight")) {
                            var saved = section == null ? null : section.getByteArray(key).orElse(null);
                            var got = input.readBoolean() ? input.readNBytes(2048) : null;
                            if (!Arrays.equals(saved, got)) {
                                throw new IllegalStateException(key + " differs at " + x + "," + y + "," + z);
                            }
                        }
                    }
                }
            }
            if (input.read() != -1) throw new IllegalStateException("Trailing light data");
        }
        System.out.println("Both light channels matched the saved data in 36 chunks");
    }
}
