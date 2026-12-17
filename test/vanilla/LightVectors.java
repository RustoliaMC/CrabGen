// Development-only 26.4 light properties, in numeric block state order.
// The file contains dampening, emission, air and six projected 16x16 masks.
import java.io.BufferedOutputStream;
import java.io.ByteArrayInputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.zip.InflaterInputStream;

import net.minecraft.SharedConstants;
import net.minecraft.core.Direction;
import net.minecraft.core.Holder;
import net.minecraft.core.IdMapper;
import net.minecraft.core.SectionPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtOps;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.BlockGetter;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.LevelHeightAccessor;
import net.minecraft.world.level.LightLayer;
import net.minecraft.world.level.biome.Biome;
import net.minecraft.world.level.biome.Biomes;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.LevelChunkSection;
import net.minecraft.world.level.chunk.LightChunk;
import net.minecraft.world.level.chunk.LightChunkGetter;
import net.minecraft.world.level.chunk.PalettedContainer;
import net.minecraft.world.level.chunk.PalettedContainerFactory;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.chunk.Strategy;
import net.minecraft.world.level.chunk.UpgradeData;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.lighting.LightEngine;
import net.minecraft.world.phys.AABB;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;

class LightVectors {
    private record Face(VoxelShape shape, int[] mask) {}

    private static int pixel(double value) {
        int result = (int) (value * 16);
        if (result < 0 || result > 16 || result != value * 16) {
            throw new IllegalArgumentException("Unexpected face edge " + value);
        }
        return result;
    }

    private static Face project(VoxelShape shape, Direction dir) {
        int[] mask = new int[16];
        for (var box : shape.toAabbs()) {
            boolean westEast = dir.getAxis() == Direction.Axis.X;
            boolean vertical = dir.getAxis() == Direction.Axis.Y;
            int x0 = pixel(westEast ? box.minZ : box.minX);
            int x1 = pixel(westEast ? box.maxZ : box.maxX);
            int y0 = pixel(vertical ? box.minZ : box.minY);
            int y1 = pixel(vertical ? box.maxZ : box.maxY);
            for (int row = y0; row < y1; ++row) {
                for (int bit = x0; bit < x1; ++bit) mask[row] |= 1 << bit;
            }
        }
        return new Face(shape, mask);
    }

    private static boolean closes(Face a, Face b) {
        for (int i = 0; i < 16; ++i) {
            if ((a.mask[i] | b.mask[i]) != 65535) return false;
        }
        return true;
    }

    public static void main(String[] args) throws Exception {
        boolean end = args.length == 3 && "--end".equals(args[2]);
        if (args.length < 1 || (args.length > 2 && !end)) {
            throw new IllegalArgumentException("Expected OUTPUT or WORLD OUTPUT [--end]");
        }
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        if (args.length >= 2) {
            relight(Path.of(args[0]), Path.of(args[1]), end, (chunk, palettes, height) -> {
                chunk.initializeLightSources();
                return chunk;
            });
            return;
        }
        var directions = List.of(Direction.DOWN, Direction.UP, Direction.NORTH,
                Direction.SOUTH, Direction.WEST, Direction.EAST);
        var masks = new EnumMap<Direction, Map<List<AABB>, Face>>(Direction.class);
        for (var dir : directions) masks.put(dir, new HashMap<>());
        int count = 0;
        try (var out = new DataOutputStream(new BufferedOutputStream(
                Files.newOutputStream(Path.of(args[0]), StandardOpenOption.CREATE_NEW)))) {
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                if (Block.getId(state) != count++) throw new IllegalStateException("State order changed");
                out.writeByte(state.getLightDampening());
                out.writeByte(state.getLightEmission());
                out.writeBoolean(state.isAir());
                for (var dir : directions) {
                    var shape = LightEngine.getOcclusionShape(state, dir);
                    var face = masks.get(dir).computeIfAbsent(shape.toAabbs(), key -> project(shape, dir));
                    for (int bits : face.mask) out.writeShort(bits);
                }
            }
        }
        int pairs = 0;
        for (var dir : directions) {
            for (var left : masks.get(dir).values()) {
                for (var right : masks.get(dir.getOpposite()).values()) {
                    if (closes(left, right) != Shapes.faceShapeOccludes(left.shape, right.shape)) {
                        throw new IllegalStateException("Mask mismatch for " + dir);
                    }
                    ++pairs;
                }
            }
        }
        System.out.println("Checked " + count + " states and " + pairs + " opposing face pairs");
    }

    static CompoundTag read(Path folder, int x, int z) throws IOException {
        Path path = folder.resolve("r." + (x >> 5) + "." + (z >> 5) + ".mca");
        try (var file = new RandomAccessFile(path.toFile(), "r")) {
            file.seek(4L * ((x & 31) + (z & 31) * 32));
            int slot = file.readInt();
            if ((slot >>> 8) < 2) throw new IOException("Missing slot in " + path);
            file.seek(4096L * (slot >>> 8));
            int length = file.readInt();
            if (length < 2 || length > (slot & 255) * 4096 - 4 || file.readUnsignedByte() != 2) {
                throw new IOException("Expected an inline zlib chunk in " + path);
            }
            byte[] body = new byte[length - 1];
            file.readFully(body);
            try (var stream = new DataInputStream(new InflaterInputStream(new ByteArrayInputStream(body)))) {
                var root = NbtIo.read(stream, NbtAccounter.create(16L << 20));
                if (root.getInt("xPos").orElseThrow() != x || root.getInt("zPos").orElseThrow() != z
                        || root.getInt("DataVersion").orElseThrow() != 5136
                        || !"minecraft:full".equals(root.getString("status").orElseThrow())) {
                    throw new IOException("Unexpected record in " + path);
                }
                return root;
            }
        }
    }

    private static final class Region implements LightChunkGetter {
        final int first;
        final int last;
        final ProtoChunk[][] chunks;

        Region(int first, int last) {
            this.first = first;
            this.last = last;
            chunks = new ProtoChunk[last - first + 1][last - first + 1];
        }

        public LightChunk getChunkForLighting(int x, int z) {
            return x < first || x > last || z < first || z > last ? null : chunks[z - first][x - first];
        }

        public BlockGetter getLevel() {
            // The engine asks this object only for the common build bounds.
            return chunks[0][0];
        }
    }

    @FunctionalInterface
    interface Initializer {
        ProtoChunk initialize(ProtoChunk target, PalettedContainerFactory palettes,
                              LevelHeightAccessor height) throws Exception;
    }

    // Decode the saved states using the game codec. Ignore both saved light layers.
    static void relight(Path world, Path output, boolean end, Initializer sources) throws Exception {
        Path folder = world.resolve(end ? "dimensions/minecraft/the_end/region" : "dimensions/minecraft/overworld/region");
        var biomes = VanillaRegistries.createWorldLookup().lookupOrThrow(Registries.BIOME);
        var ids = new IdMapper<Holder<Biome>>();
        biomes.listElements().forEach(ids::add);
        var blocks = Strategy.createForBlockStates(Block.BLOCK_STATE_REGISTRY);
        var air = Blocks.AIR.defaultBlockState();
        var codec = PalettedContainer.codecRW(BlockState.CODEC, blocks, air);
        var palettes = new PalettedContainerFactory(blocks, air, codec, biomes.getOrThrow(Biomes.PLAINS),
                Strategy.createForNoiseBiomes(ids), null, Strategy.createForBiomes(ids), null);
        int bottom = end ? 0 : -4;
        int count = end ? 16 : 24;
        var height = LevelHeightAccessor.create(bottom * 16, count * 16);
        var region = end ? new Region(-4, 3) : new Region(1007, 1040);
        for (int z = region.first; z <= region.last; ++z) {
            for (int x = region.first; x <= region.last; ++x) {
                var chunk = new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, height, palettes, null);
                var sections = read(folder, x, z).getList("sections").orElseThrow();
                int seen = 0;
                for (int i = 0; i < sections.size(); ++i) {
                    var section = sections.getCompound(i).orElseThrow();
                    int index = section.getByte("Y").orElseThrow() - bottom;
                    if (index < 0 || index >= count) continue;
                    var states = codec.parse(NbtOps.INSTANCE, section.getCompound("block_states").orElseThrow()).getOrThrow();
                    chunk.getSections()[index] = new LevelChunkSection(states, chunk.getSection(index).getBiomes());
                    seen |= 1 << index;
                }
                if (seen != (1 << count) - 1) throw new IOException("Missing materialized sections");
                region.chunks[z - region.first][x - region.first] = sources.initialize(chunk, palettes, height);
            }
        }
        var engine = new LevelLightEngine(region, true, true);
        for (var row : region.chunks) {
            for (var chunk : row) {
                for (int i = 0; i < count; ++i) {
                    if (!chunk.getSection(i).hasOnlyAir()) {
                        engine.updateSectionStatus(SectionPos.of(chunk.getPos(), i + bottom), false);
                    }
                }
            }
        }
        for (var row : region.chunks) {
            for (var chunk : row) engine.propagateLightSources(chunk.getPos());
            engine.runLightUpdates();
        }
        while (engine.hasLightWork()) engine.runLightUpdates();
        try (var out = new DataOutputStream(new BufferedOutputStream(
                Files.newOutputStream(output, StandardOpenOption.CREATE_NEW)))) {
            for (int z = region.first + 1; z < region.last; ++z) {
                for (int x = region.first + 1; x < region.last; ++x) {
                    for (int y = bottom - 1; y <= bottom + count; ++y) {
                        for (var kind : List.of(LightLayer.SKY, LightLayer.BLOCK)) {
                            var layer = engine.getLayerListener(kind).getDataLayerData(SectionPos.of(x, y, z));
                            boolean present = layer != null && !layer.isEmpty();
                            out.writeBoolean(present);
                            if (present) out.write(layer.getData());
                        }
                    }
                }
            }
        }
    }
}
