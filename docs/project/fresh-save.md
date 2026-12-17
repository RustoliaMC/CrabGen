# Fresh Java 26.4 world metadata

[`save::fresh::metadata`](../../crates/crabgen-app/src/save/fresh.rs) builds two named NBT
documents in memory for a new world. Both root names are empty.
The caller supplies a resolved signed seed, preset, structure setting, display name
and Overworld spawn block in X, Y, Z order. The function does no I/O and
uses no template or Java runtime.

| Output | Path below the new world | Contents |
|---|---|---|
| `level` | `level.dat` | `Data` holds the release, pack selection, game settings, spawn and initial time. |
| `generation` | `data/minecraft/world_gen_settings.dat` | `DataVersion` and `data` hold the seed, structure flag, bonus chest flag and dimension definitions. |

Use `crabgen_nbt::encode_gzip` for each file. Prepare both in private staging
before publishing a new save. Never apply these defaults to an existing save.
In stock 26.4, `LevelStorageSource.getLevelDataAndDimensions` can log an error
and fall back to a random seed if it fails to decode the separate generation
document. A successful launch alone cannot establish that the seed survived.

## Configuring a new world

Pass [`fresh::Options`](../../crates/crabgen-app/src/save/fresh/options.rs) to
`metadata_with_options(settings, name, spawn, &options)`. Call
`options.validate()` before generation and stage every
`(relative_path, document)` from `options.additional_files()?` along with
the two primary documents. The existing `metadata` entry point uses
`Options::default()`, preserving its two-document behavior.

```rust
use crabgen::{profile::WorldSettings, save::fresh::{self, Difficulty, GameMode, Options, WorldBorder}};

fn main() -> Result<(), fresh::Error> {
    let mut options = Options {
        mode: GameMode::Creative,
        difficulty: Difficulty::Normal,
        cheats: true,
        border: Some(WorldBorder::new([-5.5, 12.25], 256.0)?
            .with_damage(0.5, 7.25)?
            .with_warning(11, 440)?),
        ..Options::default()
    };
    options.rules.set("keep_inventory", "true")?;
    options.rules.set("minecraft:random_tick_speed", "0")?;
    let primary = fresh::metadata_with_options(
        WorldSettings::normal(12345), "Example", [96, 146, -32], &options,
    )?;
    let additional = options.additional_files()?;
    assert_eq!(additional.len(), 4);
    assert_eq!(primary.settings.seed, 12345);
    Ok(())
}
```

| Setting | Encoding and validation |
| --- | --- |
| Game mode | `Data.GameType` is an integer. Survival, creative, adventure and spectator use 0, 1, 2 and 3. |
| Difficulty | `Data.difficulty_settings.difficulty` accepts peaceful, easy, normal or hard. The difficulty lock flag is false. |
| Hardcore | The `hardcore` byte in `difficulty_settings` requires survival, hard, cheats off and no bonus chest for fresh creation. |
| Cheats | `Data.allowCommands` is a byte. A dedicated server controls its own command permissions. |
| Bonus chest | `world_gen_settings.dat` stores the `bonus_chest` byte. The caller must handle chest placement before publishing an initialized save. |
| Game rules | A changed rule emits `data/minecraft/game_rules.dat` with all enabled vanilla rules, including unchanged defaults. |
| Border | An explicit stationary border emits `dimensions/minecraft/<dimension>/data/minecraft/world_border.dat` for overworld, the_nether and the_end, using each dimension's own coordinates. |

[`GameRules`](../../crates/crabgen-app/src/save/fresh/rules.rs) accepts bare names and
`minecraft:` names. Use `iter()` for all 58 effective values and
`overrides()` for non-default settings. A flag accepts `true` or `false`
and saves as a byte. The 11 numeric rules save as signed 32-bit integers.
Most have a lower bound of zero. The minimum for `max_block_modifications`
is one, the minimum for `fire_spread_radius_around_player` is −1, and
`max_snow_accumulation_height` ranges from zero to eight. The remaining
upper limits are 2,147,483,647. Unknown, legacy and experimental names
such as `max_minecart_speed` fail before publication.

[`WorldBorder`](../../crates/crabgen-app/src/save/fresh/border.rs) accepts a finite center
in ±29,999,984 and full side length from 1 to 59,999,968 blocks. Edges
are clipped to the global limits. The lower bounds are inclusive and the
upper bounds exclusive. The spawn block must be inside. Damage per block
and safe distance are finite and nonnegative. Warning distance is in
blocks and warning time in ticks. The stationary border has a zero lerp
time and equal initial and target sizes. It does not change the requested
generation area.

These metadata constructors do no terrain, entity or spawn generation.
Pass the effective rules and border to population checks. A fresh
`DifficultyInstance` at zero game and inhabited time gives a special
multiplier of 0 for peaceful, easy and normal, and 0.125 for hard.
Equipment and other difficulty-dependent mob properties need their own
generation checks. Metadata reload alone cannot establish resident parity.

## Defaults and limits

- Java 26.4 uses data version 5136 and Anvil format 19133. Save the three
  built-in dimension definitions even when only Overworld chunks are planned.
  The Nether and End use different names for their dimension types and noise
  settings. The Nether uses its own multi-noise biome preset.
- The three Overworld noise settings use `minecraft:overworld`,
  `minecraft:large_biomes` or `minecraft:amplified`. All three retain
  `minecraft:overworld` as the multi-noise biome preset. [Superflat](flat.md)
  uses the exact stock `minecraft:flat` compound. Reject other layers,
  biome sources and settings on read.
- Defaults match the dedicated pilot with survival, easy difficulty, vanilla
  data packs, no hardcore, no commands and no bonus chest. Structures
  follow the supplied `WorldSettings`.
- `Time` and `LastPlayed` start at zero for deterministic output. Server brand
  history starts empty until a server has actually opened the save. The
  display name must contain non-whitespace text and fit a 65,535-byte Java
  modified UTF-8 string. It is independent of the filesystem path.
- `initialized` is true so the stock first-boot spawn search cannot replace
  the supplied position. X and Z use the planner's half-open bounds
  `[-29_999_984, 29_999_984)`. Y ranges from −64 through 319. Terrain
  clearance, a safe floor and coverage around spawn remain the caller's
  responsibility. In the [pilot](vanilla-26.4.md) at seed 12345, the two
  normal runs saved spawn at (96, 145, −32) and the two default-CPU frozen
  runs at (96, 146, −32). The [initial spawn search](spawn.md)
  reproduced both positions using the corresponding final block states.

## State created by vanilla

The frozen pilot also saved clocks, weather, random sequences, game rules,
scheduled events, boss events, scoreboard and stopwatches. Stock 26.4 loads
these through `SavedDataStorage.computeIfAbsent`. It handles raids, borders
and the End dragon fight similarly. A new world has no persisted forced
chunk tickets. Supply only explicitly configured game rules and borders
from this group. Leave runtime files, player data, backups and locks to
the server. The generator still needs to supply valid region records for
any chunks it claims as finished.

## Evidence and remaining checks

Run `cargo test -p crabgen-app --lib save::fresh --locked` for
[synthetic tests](../../crates/crabgen-app/src/save/fresh/tests.rs). These cover exact tag types,
seed extremes including zero, both structure choices, dimension IDs, Unicode
name limits, spawn bounds and repeatable gzip round trips through
`save::inspect`. With the stopped [stock pilot](testing.md) available locally,
run `cargo test --locked -p crabgen-app --lib matches_frozen_pilot -- --ignored`
and `cargo test --locked -p crabgen-app --lib default_side_documents -- --ignored`
to compare against `02-frozen`. For the same
inputs as the pilot, the entire decoded generation document matched. Only
`Time`, `LastPlayed` and `ServerBrands` differed in the level document.

### Custom settings and stock round trips

Use the local [test environment](testing.md) and the same pinned JAR
and extracted classpath `$cp` as the [light probe](light.md#reproduction).
Run from the checkout root in PowerShell. Use `--accept-eula` only if you
accept the Minecraft EULA for the isolated trials.

```powershell
$run = New-Item -ItemType Directory -Path "test/runs/fresh-dev/$(New-Guid)"
$probe = (Resolve-Path test/vanilla/FreshVectors.java).Path
$env:CRABGEN_FRESH_VECTORS = Join-Path $run.FullName "settings.txt"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=2 -Xmx1800m -cp $cp $probe $env:CRABGEN_FRESH_VECTORS
    if ($LASTEXITCODE) { throw 'Stock game settings probe failed' }
} finally {
    Pop-Location
}
cargo test --locked -p crabgen-app --lib stock_settings_and_rule_contracts -- --ignored
if ($LASTEXITCODE) { throw 'Game settings contract differs' }
python test/vanilla/fresh_options.py --out (Join-Path $run.FullName "trials") --accept-eula
if ($LASTEXITCODE) { throw 'Stock server settings check failed' }
```

[FreshVectors.java](../../test/vanilla/FreshVectors.java) reads the enabled
stock registry and probes both numeric boundaries through each rule's NBT
codec. All rule defaults, types and ranges, all four mode IDs and the four
initial special difficulty multipliers matched on Windows x86-64 with JDK 25.

[The console check](../../test/vanilla/fresh_options.py) starts an unmodified
26.4 server separately on two new Rust-built saves. One is creative with
normal difficulty and cheats. The other is hardcore survival on hard.
Both used seed 12345, a deliberately different fallback seed, matching
gameplay properties, four game rule overrides and a 256-block border at
(−5.5, 12.25). Vanilla reported the correct seed, difficulty, rule values
and width in all three dimensions. After a flush and shutdown all six
documents matched, excluding only time, last-played and server brand history.
The test does not log in a player or generate terrain.

### Stock startup and restart

The Windows smoke test used the pinned 26.4 JAR, OpenJDK 25.0.1, four JVM
processors and a 2,500 MiB maximum heap. Each disposable world began with
only the two Rust-built files. To detect fallback, `server.properties`
specified seed −9999 and the opposite structure setting for each trial.

| Name | Seed | Structures | Explicit spawn | Console seed on both starts |
|---|---:|---|---|---:|
| Fresh 0 | 0 | Off | (−37, 81, 6) | 0 |
| Fresh 12345 | 12345 | On | (99, 154, −36) | 12345 |

For each world the test used the [console controller](../../test/vanilla/vanilla.py)
to wait for startup, freeze gameplay, query the seed and clock, run
`save-all flush` and stop. It repeated that sequence with the same world.
Rust re-read the full generation settings after each shutdown and found no
changes. After the second shutdown, an independent NBT comparison confirmed
the level name, spawn, version, packs and game settings survived. Only the
clock (0 to 2 ticks), last-played timestamp and server brand history changed.
The logs showed no save errors, recovery or upgrades. JVM and Windows
performance-counter warnings were unrelated to save loading.

Both worlds grew from two to twenty `.dat` files. No players connected and
no chunks were requested. Vanilla loaded zero persistent chunks and wrote
zero region files. This check verifies metadata startup and persistence.
Testing whether finished terrain survives a reload and adjacent generation
still requires a fixture with complete terrain slots.
