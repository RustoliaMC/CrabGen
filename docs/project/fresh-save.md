# Fresh Java 26.4 world metadata

[`save::fresh::metadata`](../../src/save/fresh.rs) builds two named NBT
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
- Use survival, easy difficulty, vanilla data packs, no hardcore, no commands
  and no bonus chest. Structures follow the supplied `WorldSettings`.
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
chunk tickets. Leave these runtime files, player data, backups and locks to
the server. The generator still needs to supply valid region records for
any chunks it claims as finished.

## Evidence and remaining checks

Run `cargo test -p crabgen --lib save::fresh --locked` for
[synthetic tests](../../src/save/fresh/tests.rs). These cover exact tag types,
seed extremes including zero, both structure choices, dimension IDs, Unicode
name limits, spawn bounds and repeatable gzip round trips through
`save::inspect`. With the stopped [stock pilot](testing.md) available locally,
append `-- --include-ignored` to compare against `02-frozen`. For the same
inputs as the pilot, the entire decoded generation document matched. Only
`Time`, `LastPlayed` and `ServerBrands` differed in the level document.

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
