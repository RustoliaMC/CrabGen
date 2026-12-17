// Local verification only. Its output includes game data and stays under test/runs.
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.jar.JarFile;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import net.minecraft.world.level.levelgen.XoroshiroRandomSource;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

class StockNoise {
    private static final String ROOT = "data/minecraft/worldgen/noise/";

    public static void main(String[] args) throws Exception {
        try (JarFile game = new JarFile(args[0])) {
            for (var entry : game.stream().toList()) {
                var path = entry.getName();
                if (!path.startsWith(ROOT) || !path.endsWith(".json")) continue;
                var name = "minecraft:" + path.substring(ROOT.length(), path.length() - 5);
                try (var json = new InputStreamReader(game.getInputStream(entry), StandardCharsets.UTF_8)) {
                    check(name, JsonParser.parseReader(json).getAsJsonObject());
                }
            }
        }
    }

    private static void check(String name, JsonObject json) {
        var params = NormalNoise.DIRECT_CODEC.parse(JsonOps.INSTANCE, json).getOrThrow();
        var source = new XoroshiroRandomSource(12345).forkPositional().fromHashOf(name);
        var sampler = params.create(source);
        if (json.has("normalize") && !json.get("normalize").getAsBoolean()) {
            throw new IllegalArgumentException("Unexpected normalization mode");
        }
        int octave = json.get("base_octave").getAsInt();
        int count = json.has("octave_count") ? json.get("octave_count").getAsInt() : 1;
        double amplitude = json.has("base_amplitude") ? json.get("base_amplitude").getAsDouble() : 1;
        System.out.print(name + " " + octave + " " + count + " " + amplitude);
        var modifiers = json.getAsJsonArray("amplitude_modifiers");
        System.out.print(" " + (modifiers == null ? 0 : modifiers.size()));
        if (modifiers != null) {
            for (var modifier : modifiers) System.out.print(" " + modifier.getAsDouble());
        }
        for (int i = 0; i < 128; ++i) {
            float value = sampler.get(16128 + i * 4, -64 + i * 3, 16639 - i * 4);
            System.out.printf(" %08x", Float.floatToRawIntBits(value));
        }
        System.out.println();
    }
}
