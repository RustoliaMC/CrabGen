// Test-only stock Beardifier oracle for the stopped 26.4 pilot's partial terrain ring.
// Read geometry from the world without opening it in a server or placing templates.
import com.mojang.serialization.Dynamic;
import java.io.*;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.TreeSet;
import java.util.function.Predicate;
import java.util.zip.InflaterInputStream;
import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.Registries;
import net.minecraft.data.registries.VanillaRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtOps;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.ChunkPos;
import net.minecraft.world.level.StructureManager;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.levelgen.Beardifier;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.structure.BoundingBox;
import net.minecraft.world.level.levelgen.structure.PoolElementStructurePiece;
import net.minecraft.world.level.levelgen.structure.Structure;
import net.minecraft.world.level.levelgen.structure.StructurePiece;
import net.minecraft.world.level.levelgen.structure.StructureStart;
import net.minecraft.world.level.levelgen.structure.TerrainAdjustment;
import net.minecraft.world.level.levelgen.structure.pieces.PiecesContainer;
import net.minecraft.world.level.levelgen.structure.pools.JigsawJunction;
import net.minecraft.world.level.levelgen.structure.pools.StructurePoolElement;
import net.minecraft.world.level.levelgen.structure.pools.StructureTemplatePool.Projection;
import net.minecraft.world.level.levelgen.structure.templatesystem.LiquidSettings;

class StructureInputs {
    // This is the only method the stock selection code calls on its structure manager.
    private static final class Starts extends StructureManager {
        private final List<StructureStart> starts;

        Starts(List<StructureStart> starts) {
            super(null, null, null);
            this.starts = starts;
        }

        @Override
        public List<StructureStart> startsForStructure(int x, int z, Predicate<Structure> filter) {
            return starts.stream().filter(s -> filter.test(s.getStructure())).toList();
        }
    }

    private static CompoundTag read(Path folder, int x, int z) throws IOException {
        Path path = folder.resolve("r." + (x >> 5) + "." + (z >> 5) + ".mca");
        try (var file = new RandomAccessFile(path.toFile(), "r")) {
            file.seek(4L * ((x & 31) + (z & 31) * 32));
            int slot = file.readInt();
            if ((slot >>> 8) < 2) throw new IOException("Invalid or absent chunk in " + path);
            file.seek(4096L * (slot >>> 8));
            int length = file.readInt();
            if (length < 2 || length > (slot & 255) * 4096 - 4 || file.readUnsignedByte() != 2) {
                throw new IOException("Expected an inline zlib chunk in " + path);
            }
            byte[] body = new byte[length - 1];
            file.readFully(body);
            try (var input = new DataInputStream(new InflaterInputStream(new ByteArrayInputStream(body)))) {
                var root = NbtIo.read(input, NbtAccounter.create(16L << 20));
                if (root.getInt("xPos").orElseThrow() != x || root.getInt("zPos").orElseThrow() != z
                        || root.getInt("DataVersion").orElseThrow() != 5136) {
                    throw new IOException("Unexpected record in " + path);
                }
                return root;
            }
        }
    }

    private static StructureStart start(Structure structure, ChunkPos pos, CompoundTag tag) {
        var pieces = new ArrayList<StructurePiece>();
        var children = tag.getList("Children").orElseThrow();
        for (int i = 0; i < children.size(); ++i) {
            var child = children.getCompound(i).orElseThrow();
            if (!"minecraft:jigsaw".equals(child.getString("id").orElseThrow())) {
                throw new IllegalArgumentException("Expected pilot jigsaw pieces");
            }
            int[] b = child.getIntArray("BB").orElseThrow();
            var bounds = new BoundingBox(b[0], b[1], b[2], b[3], b[4], b[5]);
            var projection = child.getCompound("pool_element").orElseThrow().getString("projection").orElseThrow();
            // Only projection, bounds, ground delta and junctions participate in density.
            var element = StructurePoolElement.single("minecraft:empty")
                    .apply(Projection.valueOf(projection.toUpperCase(Locale.ROOT)));
            var piece = new PoolElementStructurePiece(null, element, BlockPos.ZERO,
                    child.getInt("ground_level_delta").orElseThrow(), Rotation.NONE, bounds,
                    LiquidSettings.IGNORE_WATERLOGGING);
            for (var junction : child.getList("junctions").orElseThrow()) {
                piece.addJunction(JigsawJunction.deserialize(new Dynamic<>(NbtOps.INSTANCE, junction)));
            }
            pieces.add(piece);
        }
        return new StructureStart(structure, pos, 0, new PiecesContainer(pieces));
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected WORLD OUTPUT");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var registry = VanillaRegistries.createWorldLookup().lookupOrThrow(Registries.STRUCTURE);
        Path folder = Path.of(args[0]).resolve("dimensions/minecraft/overworld/region");
        try (var out = new DataOutputStream(new BufferedOutputStream(
                Files.newOutputStream(Path.of(args[1]), StandardOpenOption.CREATE_NEW)))) {
            for (int x = 1004; x <= 1043; ++x) {
                for (int z = 1004; z <= 1043; ++z) {
                    if (x != 1004 && x != 1043 && z != 1004 && z != 1043) continue;
                    var root = read(folder, x, z);
                    if (!"minecraft:terrain".equals(root.getString("status").orElseThrow())) {
                        throw new IOException("Expected the frozen pilot terrain ring");
                    }
                    var refs = root.getCompound("structures").orElseThrow().getCompound("References").orElseThrow();
                    var starts = new ArrayList<StructureStart>();
                    for (var id : new TreeSet<>(refs.keySet())) {
                        var key = ResourceKey.create(Registries.STRUCTURE, Identifier.parse(id));
                        var structure = registry.getOrThrow(key).value();
                        if (structure.terrainAdaptation() == TerrainAdjustment.NONE) continue;
                        for (long packed : refs.getLongArray(id).orElseThrow()) {
                            var pos = new ChunkPos((int) packed, (int) (packed >>> 32));
                            var origin = read(folder, pos.x(), pos.z()).getCompound("structures").orElseThrow();
                            var saved = origin.getCompound("starts").orElseThrow().getCompound(id).orElseThrow();
                            starts.add(start(structure, pos, saved));
                        }
                    }
                    if (starts.isEmpty()) continue;
                    var beard = Beardifier.forStructuresInChunk(new Starts(starts), new ChunkPos(x, z));
                    out.writeInt(x);
                    out.writeInt(z);
                    for (int y = -64; y <= 319; ++y) {
                        for (int dz = 0; dz < 16; ++dz) {
                            for (int dx = 0; dx < 16; ++dx) {
                                float value = beard.sampleValue(SamplerContext.EMPTY_UNCACHED,
                                        x * 16 + dx, y, z * 16 + dz);
                                out.writeInt(Float.floatToRawIntBits(value));
                            }
                        }
                    }
                }
            }
        }
    }
}
