# Inheriting Java 26.4 settings for expansion

Use [`save::inherit::Settings`](../../crates/crabgen-app/src/save/inherit.rs) for a stopped,
initialized save. Back up the world and keep the game and server stopped
throughout expansion. The reader performs no writes. It does not search for
a spawn, place a chest, modify rules or refresh timestamps.

## Caller contract

1. For a read-only plan, call `Settings::preview(root, dimension)`. This
   applies the writer profile without creating or acquiring `session.lock`.
   Keep the fingerprint with the plan.
2. Under a single [exclusive session](session.md) across all dimensions,
   call `Settings::read(&session, dimension)`. If the fingerprint differs
   from the plan, discard that plan and inspect again. Check coverage of
   both the requested area and any required support neighbors.
3. Pass `world()`, `dimension()` and `options()` to generation for **missing**
   chunks. Keep the existing spawn even when the requested area or border
   excludes it. Skip every first-boot action. Never pass the inherited
   options to the [fresh metadata writer](fresh-save.md).
4. Use `local_multiplier()` when finalizing new residents. A generator that
   can only use fresh-world odds must call `require_initial_multiplier()?`
   first. This guard reports an incompatible clock and base difficulty.
5. Call `settings.revalidate(&session)?` immediately before publishing a
   batch. Continue to enforce the transaction's destination checks. A
   matching settings snapshot alone cannot authorize replacing any chunk.

## Inputs

| Saved file | Validated inputs and defaults |
| --- | --- |
| `level.dat` | Initialized world, saved global spawn dimension and block, mode, cheats, difficulty, hardcore and lock flags, nonnegative game time. |
| `data/minecraft/world_gen_settings.dat` | Version, signed seed, preset, structure flag and stock dimension definitions via the session. `had_bonus_chest()` records the original request. `options().bonus_chest` stays false. |
| `data/minecraft/game_rules.dat` | The same 58 typed vanilla rules as fresh creation. An absent file or missing rule uses stock defaults. Unknown identifiers, wrong widths and out-of-range values fail. In particular, `NaturalSpawner.spawnMobsForChunkGeneration` checks `minecraft:spawn_mobs`. |
| `dimensions/minecraft/<dimension>/data/minecraft/world_border.dat` | Only the requested dimension's border, in its own block coordinates. A missing file gives the stationary vanilla default. Reject moving borders until the transition finishes in vanilla. Validate center, size, warnings, damage and safe zone. |
| `data/minecraft/world_clocks.dat` | Overworld clock ticks, defaulting to zero. The optional End clock is independent and does not control local difficulty. |

All additional documents use the bounded gzip NBT reader and must declare
the 26.4 data version. Unrelated saved data, player files and opaque fields
remain untouched. The fingerprint includes complete documents, so an edit
to an unrelated field in a tracked document also invalidates a plan.

`fingerprint()` is a SHA-256 digest with a versioned domain, the dimension
directory, and five ordered relative names. Each name has a presence marker
and each present document contributes the digest of its canonical binary
NBT. Missing files differ from explicit defaults. Compression, absolute
paths, modification times, the session marker and OS file IDs do not enter
this digest. Revalidation separately compares root and file identities,
checks session ownership and reads the current inputs again. Copies may
have equal fingerprints while belonging to different sessions.

## Clock and difficulty evidence

The supplied Java 26.4 `WorldGenRegion.getCurrentDifficultyAt` uses the
Overworld clock, zero inhabited ticks and the current dimension's moon
brightness. `level.dat` game ticks are separate. The Overworld moon timeline
repeats every 192,000 ticks in eight phases. The Nether and End use the
default full moon attribute. Local difficulty can change after 72,000 clock
ticks, and its age contribution saturates at 1,512,000 ticks.

The fixture in [tests/inherit.rs](../../tests/inherit.rs) checks 32 binary32
results from the stock `DifficultyInstance` constructor. For each listed
tick count, call `new DifficultyInstance(difficulty, ticks, 0L, brightness)`
for Normal and Hard using both the Overworld moon brightness and 1.0.
Compare `Float.floatToRawIntBits(instance.getSpecialMultiplier())`.
No Java runtime or extracted game data is needed by the Rust reader.

## Verification

Run the synthetic settings, revalidation and clock checks with
`cargo test --locked -p crabgen --test inherit -j 2`.

The opt-in check copies only the seven metadata documents from the two
seed 12345 frozen pilots and the seed zero frozen origin pilot into
disposable directories under `test/runs/inherit-dev`. It acquires locks
only on the copies and checks all three dimensions.

```powershell
$env:CRABGEN_INHERIT_RUNS = (Resolve-Path test/runs).Path
cargo test --locked -p crabgen --test inherit -j 2 -- --include-ignored --test-threads=2
```
