// Local Java Edition 26.4 template and block state checks. Keep output under test/runs.
// Usage: TemplateVectors NEW_OUTPUT_FILE
import java.io.BufferedWriter;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.List;

import net.minecraft.SharedConstants;
import net.minecraft.core.BlockPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CollectionTag;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.DoubleTag;
import net.minecraft.nbt.FloatTag;
import net.minecraft.nbt.ListTag;
import net.minecraft.nbt.NbtAccounter;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtUtils;
import net.minecraft.nbt.NumericTag;
import net.minecraft.nbt.StringTag;
import net.minecraft.nbt.Tag;
import net.minecraft.server.Bootstrap;
import net.minecraft.server.packs.PackType;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.Rotation;
import net.minecraft.world.level.levelgen.structure.templatesystem.StructureTemplate;
import net.minecraft.world.phys.Vec3;

class TemplateVectors {
    private static final Mirror[] MIRRORS = {Mirror.NONE, Mirror.LEFT_RIGHT, Mirror.FRONT_BACK};
    private static final Rotation[] ROTATIONS = {
        Rotation.NONE, Rotation.CLOCKWISE_90, Rotation.CLOCKWISE_180, Rotation.COUNTERCLOCKWISE_90
    };
    private static final BlockPos ORIGIN = new BlockPos(-117, 64, 231);
    private static final BlockPos PIVOT = new BlockPos(3, 7, -11);

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected a new output path");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW);
             var resources = new MultiPackResourceManager(PackType.SERVER_DATA,
                     List.of(ServerPacksSource.createVanillaPackSource().fullResources()))) {
            positions(out);
            states(out);
            var templates = resources.listResources("structure", id -> id.getPath().endsWith(".nbt"));
            for (var id : templates.keySet().stream().sorted().toList()) {
                try (var stream = templates.get(id).open()) {
                    var root = NbtIo.readCompressed(stream, NbtAccounter.create(64L << 20));
                    template(out, id.getPath(), root);
                }
            }
        }
    }

    private static void positions(BufferedWriter out) throws IOException {
        for (var mirror : MIRRORS) {
            for (var rotation : ROTATIONS) {
                var block = StructureTemplate.transform(new BlockPos(5, -4, 9), mirror, rotation, PIVOT).offset(ORIGIN);
                var point = StructureTemplate.transform(new Vec3(5.75, -4.25, 9.125), mirror, rotation, PIVOT)
                        .add(ORIGIN.getX(), ORIGIN.getY(), ORIGIN.getZ());
                out.write("point " + block.getX() + " " + block.getY() + " " + block.getZ()
                        + " " + point.x + " " + point.y + " " + point.z + "\n");
            }
        }
    }

    private static void states(BufferedWriter out) throws IOException {
        for (int id = 0; id < Block.BLOCK_STATE_REGISTRY.size(); ++id) {
            var state = Block.stateById(id);
            out.write("state " + id);
            for (var mirror : MIRRORS) {
                for (var rotation : ROTATIONS) {
                    out.write(" " + Block.getId(state.mirror(mirror).rotate(rotation)));
                }
            }
            out.write("\n");
        }
    }

    // Compare parsed values in wire order with a rolling checksum. This is
    // only a compact local regression check, never an authenticity check.
    private static final class Check {
        private long value;
        void add(long n) { value = value * 1000003 + n; }
        void triple(ListTag pos) {
            for (int i = 0; i < 3; ++i) add(pos.getIntOr(i, Integer.MIN_VALUE));
        }
        void palette(ListTag entries) {
            add(entries.size());
            for (int i = 0; i < entries.size(); ++i) {
                var state = NbtUtils.readBlockState(BuiltInRegistries.BLOCK, entries.getCompoundOrEmpty(i));
                add(Block.getId(state));
            }
        }
        void text(String value) {
            add(value.length());
            for (int i = 0; i < value.length(); ++i) add(value.charAt(i));
        }
        void metadata(Tag tag) {
            if (tag == null) {
                add(0);
                return;
            }
            add(tag.getId());
            switch (tag) {
                case CompoundTag object -> {
                    add(object.size());
                    for (String key : object.keySet().stream().sorted().toList()) {
                        text(key);
                        metadata(object.get(key));
                    }
                }
                case CollectionTag items -> {
                    add(items.size());
                    for (Tag item : items) metadata(item);
                }
                case StringTag string -> text(string.value());
                case FloatTag single -> add(Float.floatToRawIntBits(single.floatValue()));
                case DoubleTag number -> add(Double.doubleToRawLongBits(number.doubleValue()));
                case NumericTag number -> add(number.longValue());
                default -> throw new IllegalArgumentException("Unsupported metadata tag");
            }
        }
    }

    private static void template(BufferedWriter out, String path, CompoundTag root) throws IOException {
        var loaded = StructureTemplate.load(BuiltInRegistries.BLOCK, root);
        var size = loaded.getSize();
        var check = new Check();
        var palettes = root.getListOrEmpty("palettes");
        if (palettes.isEmpty()) check.palette(root.getListOrEmpty("palette"));
        for (int i = 0; i < palettes.size(); ++i) check.palette(palettes.getListOrEmpty(i));
        var blocks = root.getListOrEmpty("blocks");
        for (int i = 0; i < blocks.size(); ++i) {
            var block = blocks.getCompoundOrEmpty(i);
            check.triple(block.getListOrEmpty("pos"));
            check.add(block.getIntOr("state", -1));
            check.metadata(block.get("nbt"));
        }
        var entities = root.getListOrEmpty("entities");
        for (int i = 0; i < entities.size(); ++i) {
            var entity = entities.getCompoundOrEmpty(i);
            check.triple(entity.getListOrEmpty("blockPos"));
            var point = entity.getListOrEmpty("pos");
            for (int j = 0; j < 3; ++j) check.add(Double.doubleToLongBits(point.getDoubleOr(j, Double.NaN)));
            check.metadata(entity.get("nbt"));
        }
        for (var mirror : MIRRORS) {
            for (var rotation : ROTATIONS) {
                var bounds = loaded.getBoundingBox(ORIGIN, rotation, PIVOT, mirror);
                check.add(bounds.minX());
                check.add(bounds.minY());
                check.add(bounds.minZ());
                check.add(bounds.maxX());
                check.add(bounds.maxY());
                check.add(bounds.maxZ());
            }
        }
        out.write("template " + path + " " + size.getX() + " " + size.getY() + " " + size.getZ()
                + " " + blocks.size() + " " + entities.size() + " " + check.value + "\n");
    }
}
