import java.nio.file.Path;
import java.time.Instant;
import jdk.jfr.consumer.RecordingFile;

// Stream the timestamps directly to avoid rounding to milliseconds or
// assuming physical event order across JFR chunks and worker threads.
final class FeatureEvents {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            throw new IllegalArgumentException("Expected a JFR recording");
        }
        try (var input = new RecordingFile(Path.of(args[0]))) {
            int rows = 0;
            while (input.hasMoreEvents()) {
                var event = input.readEvent();
                if (!event.getEventType().getName().equals("minecraft.ChunkGeneration")
                        || !event.getString("level").equals("minecraft:overworld")) {
                    continue;
                }
                if (++rows > 20000) {
                    throw new IllegalArgumentException("Expected one fresh ticket");
                }
                Instant start = event.getStartTime();
                var worker = event.getThread();
                long nanos = Math.addExact(Math.multiplyExact(start.getEpochSecond(), 1_000_000_000L),
                        start.getNano());
                System.out.println(event.getString("status") + "\t" + event.getInt("chunkPosX")
                        + "\t" + event.getInt("chunkPosZ") + "\t" + nanos
                        + "\t" + event.getDuration().toNanos() + "\t"
                        + (worker == null ? -1 : worker.getJavaThreadId()));
            }
        }
    }
}
