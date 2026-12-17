// Independent readback of the package consumer's two synthetic regions.
// Compile against the lz4-java jar only. No game classes are used.
import java.io.ByteArrayInputStream;
import java.io.RandomAccessFile;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.zip.GZIPInputStream;
import java.util.zip.InflaterInputStream;
import net.jpountz.lz4.LZ4BlockInputStream;
import net.jpountz.lz4.LZ4Factory;
import net.jpountz.xxhash.XXHashFactory;

class CodecCheck {
    private static byte[] expected(int slot) {
        if (slot < 4) {
            byte[] result = new byte[130001];
            Arrays.fill(result, (byte) slot);
            return result;
        }
        int n = 137 + slot;
        byte[] result = new byte[1100001];
        for (int i = 0; i < result.length; ++i) {
            n ^= n << 13;
            n ^= n >>> 17;
            n ^= n << 5;
            result[i] = (byte) n;
        }
        return result;
    }

    private static void check(Path root, boolean copy) throws Exception {
        try (var file = new RandomAccessFile(root.resolve("r.-1.1.mca").toFile(), "r")) {
            for (int slot = 0; slot < 8; ++slot) {
                file.seek(4096L + 4L * slot);
                if (file.readInt() != slot) throw new AssertionError("timestamp " + slot);
                file.seek(4L * slot);
                int location = file.readInt();
                file.seek((location >>> 8) * 4096L);
                int size = file.readInt();
                int code = file.readUnsignedByte();
                boolean external = (code & 128) != 0;
                if (external != (slot >= 4) || (code & 127) != slot % 4 + 1
                        || size < 1 || size + 4L > (location & 255) * 4096L) {
                    throw new AssertionError("record header " + slot);
                }
                byte[] body;
                if (external) {
                    if (size != 1) throw new AssertionError("stub " + slot);
                    body = Files.readAllBytes(root.resolve("c." + (slot - 32) + ".32.mcc"));
                } else {
                    body = new byte[size - 1];
                    file.readFully(body);
                }
                var input = new ByteArrayInputStream(body);
                try (var decoder = switch (code & 127) {
                    case 1 -> new GZIPInputStream(input);
                    case 2 -> new InflaterInputStream(input);
                    case 3 -> input;
                    case 4 -> LZ4BlockInputStream.newBuilder()
                            .withDecompressor(LZ4Factory.safeInstance().safeDecompressor())
                            .withChecksum(XXHashFactory.safeInstance().newStreamingHash32(0x9747b28c).asChecksum())
                            .build(input);
                    default -> throw new AssertionError(code);
                }) {
                    if (!Arrays.equals(decoder.readNBytes(1100002), expected(slot))) {
                        throw new AssertionError("payload " + slot);
                    }
                }
            }
            file.seek(32);
            if ((file.readInt() == 0) != copy || file.readInt() != 0) throw new AssertionError("deletion");
        }
    }

    public static void main(String[] args) throws Exception {
        check(Path.of(args[0]), false);
        check(Path.of(args[1]), true);
        System.out.println("Verified 16 raw and compressed streams including eight external payloads");
    }
}
