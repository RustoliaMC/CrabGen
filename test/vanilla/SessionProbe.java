// Standalone byte-range locking probe. Only operate on the private test fixture.
// The channel case needs a JDK 11+ and no Minecraft artifacts. The stock case
// additionally needs the supplied Java 26.4 class path and compatible JDK.
import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.lang.reflect.InvocationTargetException;
import java.nio.channels.FileChannel;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;

class SessionProbe {
    public static void main(String[] args) throws Exception {
        if (args.length != 2) throw new IllegalArgumentException("Expected private fixture and mode");
        var root = Path.of(args[0]);
        if (!Files.isRegularFile(root.resolve(".crabgen-session-probe"))) {
            throw new IllegalArgumentException("Expected a private test fixture");
        }
        var input = new BufferedReader(new InputStreamReader(System.in));
        AutoCloseable guard = null;
        try {
            for (String line; (line = input.readLine()) != null;) {
                if (line.equals("claim") && guard == null) {
                    if (args[1].equals("stock")) guard = stock(root);
                    else if (args[1].equals("channel")) guard = channel(root);
                    else throw new AssertionError(args[1]);
                    System.out.println(guard == null ? "SESSION:busy" : "SESSION:owned");
                } else if (line.equals("release") && guard != null) {
                    guard.close();
                    guard = null;
                    System.out.println("SESSION:released");
                } else throw new IllegalStateException(line);
            }
        } finally {
            if (guard != null) guard.close();
        }
    }

    private static AutoCloseable channel(Path root) throws IOException {
        var channel = FileChannel.open(root.resolve("session.lock"), StandardOpenOption.WRITE);
        try {
            var lock = channel.tryLock();
            if (lock == null) {
                channel.close();
                return null;
            }
            if (lock.position() != 0 || lock.size() != Long.MAX_VALUE || lock.isShared()) {
                throw new AssertionError("Unexpected Java lock range");
            }
            return channel;
        } catch (IOException | RuntimeException failure) {
            channel.close();
            throw failure;
        }
    }

    private static AutoCloseable stock(Path root) throws Exception {
        // Reflection keeps the ordinary compatibility test independent of the JAR.
        var type = Class.forName("net.minecraft.util.DirectoryLock");
        try {
            return (AutoCloseable) type.getMethod("create", Path.class).invoke(null, root);
        } catch (InvocationTargetException failure) {
            // On Windows the initial marker write may fail before tryLock().
            if (failure.getCause() instanceof IOException
                    && (boolean) type.getMethod("isLocked", Path.class).invoke(null, root)) {
                return null;
            }
            throw failure;
        }
    }
}
