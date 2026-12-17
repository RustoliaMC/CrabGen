// All 26.4 POI memberships, fresh tickets and ordered packed sections.
// Usage: PoiVectors NEW_TEXT_PATH NEW_NBT_PATH
import java.io.DataOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import net.minecraft.SharedConstants;
import net.minecraft.core.RegistryAccess;
import net.minecraft.core.SectionPos;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.nbt.NbtOps;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.entity.ai.village.poi.PoiSection;
import net.minecraft.world.entity.ai.village.poi.PoiTypes;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;

class PoiVectors {
    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected new text and NBT output paths");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) throw new AssertionError("Wrong version");
        Bootstrap.bootStrap();
        var registry = RegistryAccess.fromRegistryOfRegistries(BuiltInRegistries.REGISTRY);
        var ops = registry.createSerializationContext(NbtOps.INSTANCE);
        var candidates = new ArrayList<BlockState>();
        var sections = new CompoundTag();
        try (var out = Files.newBufferedWriter(Path.of(args[0]), StandardOpenOption.CREATE_NEW)) {
            for (var state : Block.BLOCK_STATE_REGISTRY) {
                var type = PoiTypes.forState(state);
                if (type.isPresent() != PoiTypes.hasPoi(state)) throw new AssertionError(state);
                if (type.isPresent()) candidates.add(state);
                var name = type.map(t -> t.getRegisteredName() + " " + t.value().maxTickets()).orElse("-");
                out.write(Block.getId(state) + " " + name + "\n");
            }
            // Exercise the zero key and both sides of the section map's growth thresholds.
            int[] sizes = {1, 2, 8, 16, 23, 24, 25, 32, 47, 48, 49, 64,
                    95, 96, 97, 192, 193, 384, 385, 768, 769, 1537, 3073, 4096};
            for (int y = -4; y < 20; ++y) {
                var pos = SectionPos.of(-17, y, 32);
                var section = new PoiSection(() -> {});
                for (var it = pos.blocksInside().iterator(); it.hasNext();) {
                    var at = it.next();
                    int rank = (SectionPos.sectionRelativePos(at) * 721 + ((y & 1) * 1607)) & 4095;
                    if (rank >= sizes[y + 4]) continue;
                    var state = candidates.get((rank * 37 + 11) % candidates.size());
                    section.add(at.immutable(), PoiTypes.forState(state).orElseThrow());
                    out.write(at.getX() + " " + at.getY() + " " + at.getZ() + " " + Block.getId(state) + "\n");
                }
                var packed = section.pack();
                if (!packed.isValid() || packed.records().size() != sizes[y + 4]) throw new AssertionError(y);
                sections.put(Integer.toString(y), PoiSection.Packed.CODEC.encodeStart(ops, packed).getOrThrow());
            }
        }
        var root = new CompoundTag();
        root.put("Sections", sections);
        root.putInt("DataVersion", SharedConstants.getCurrentVersion().dataVersion().version());
        try (var out = new DataOutputStream(Files.newOutputStream(Path.of(args[1]), StandardOpenOption.CREATE_NEW))) {
            NbtIo.write(root, out);
        }
    }
}
