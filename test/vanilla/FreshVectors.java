// Registry contracts for save::fresh. No server or save necessary.
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;

import net.minecraft.nbt.IntTag;
import net.minecraft.nbt.NbtOps;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.Difficulty;
import net.minecraft.world.DifficultyInstance;
import net.minecraft.world.flag.FeatureFlags;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.gamerules.GameRule;
import net.minecraft.world.level.gamerules.GameRules;

class FreshVectors {
    // Find both ends of the stock integer codec's contiguous accepted range.
    private static int boundary(GameRule<?> rule, int accepted, long rejected) {
        while (Math.abs(rejected - accepted) > 1) {
            int mid = (int) ((rejected + accepted) / 2);
            if (rule.valueCodec().parse(NbtOps.INSTANCE, IntTag.valueOf(mid)).isSuccess()) {
                accepted = mid;
            } else {
                rejected = mid;
            }
        }
        return accepted;
    }

    public static void main(String[] args) throws Exception {
        if (args.length != 1) throw new IllegalArgumentException("Expected NEW_OUTPUT");
        SharedConstants.tryDetectVersion();
        if (!"26.4".equals(SharedConstants.getCurrentVersion().id())) {
            throw new IllegalArgumentException("Expected vanilla 26.4");
        }
        Bootstrap.bootStrap();
        var rows = new ArrayList<String>();
        for (var mode : GameType.values()) {
            rows.add("mode " + mode.getSerializedName() + " " + mode.getId());
        }
        for (var difficulty : Difficulty.values()) {
            var local = new DifficultyInstance(difficulty, 0L, 0L, 1.0F);
            rows.add("difficulty " + difficulty.getSerializedName() + " " + local.getSpecialMultiplier());
        }
        var rules = new GameRules(FeatureFlags.DEFAULT_FLAGS);
        for (var rule : rules.availableRules().toList()) {
            String row = "rule " + rule.getIdentifier() + " " + rules.getAsString(rule);
            if (rule.defaultValue() instanceof Integer value) {
                row += " " + boundary(rule, value, Integer.MIN_VALUE - 1L)
                        + " " + boundary(rule, value, Integer.MAX_VALUE + 1L);
            } else if (!(rule.defaultValue() instanceof Boolean)) {
                throw new AssertionError("Unknown rule type " + rule);
            }
            rows.add(row);
        }
        Files.write(Path.of(args[0]), rows, StandardCharsets.UTF_8, StandardOpenOption.CREATE_NEW);
    }
}
