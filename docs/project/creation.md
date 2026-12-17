# Experimental fresh world creation

The [user workflow](../user-guide/README.md#create-a-test-world) and
[`create` command](../user-guide/commands.md#create) use the same
[typed action](../../crates/crabgen-app/src/action.rs). [Creation](../../crates/crabgen-app/src/create.rs)
accepts one new Java 26.4 world with a required Overworld selection and
optional Nether and End selections. Each uses the same [mask as planning](selection.md#generation-targets). It cannot edit, adopt
or resume an existing destination. [Batches](scheduler.md#concurrent-world-creation)
use this same creation path with a shared worker limit and cache.

All four stock Overworld presets use the same typed request. Carry the
selected preset through to [metadata](fresh-save.md), readback and
verification. [Noise presets](terrain-26.4.md#amplified-and-large-biomes)
use their own terrain sampler. [Superflat](flat.md) supplies fixed heights
and plains biomes, including the outer neighbors' unzoomed quart palettes.
It skips initial creature groups and runs structure placement without biome
decoration. Its default spawn search begins in chunk (0, 0).

## Execution

The CLI and egui resolve the seed before submission. The desktop
remembers a random choice so that rerendering or copying the command
does not draw a second seed. Validate all selections, display name and
dependency bounds before filesystem work. A 512-block square can touch
33 chunks on a misaligned axis. Reject anything over 32 per axis until
a tiled implementation preserves neighbor semantics.

Use the [bounded decorated pipeline](decorated.md) with a single CPU
budget. The live path uses [spawn selection](spawn.md#live-spawn-on-a-bounded-square),
refuses missing linked structure placements and reports preparation,
terrain, ordered decoration columns, lighting and neighbor encoding.
The cache must include reports. World generation requires no server
or Java process. Preparing the cache currently requires separate tooling.

[Secondary dimension generation](../../crates/crabgen-app/src/decorated/secondary.rs) reuses
the worker pool, handling one dimension at a time in Overworld, Nether,
End order. All dimensions share the seed and structures switch. The
Overworld supplies global spawn. Each additional selection uses its own
block coordinates, terrain sampler, biomes, structure slots, feature
order, lighting rules and height range. The Nether includes fortress
placement flags, [bastions](bastion.md) with residents and
[fossils and portals](nether-ruins.md). The [End](end-features.md)
includes islands, cities, spikes, crystals and initial gateway blocks.
UUIDs are derived deterministically. Existing regional entity lists are
never imported. Every dimension uses the [direct 26.4 dependencies](chunk-dependencies.md),
with up to eleven rings of partial neighbors. Encoded records remain in memory until readback.

## Storage and cancellation

The [writer](../../crates/crabgen-app/src/create/storage.rs) is for fresh saves on a trusted
local filesystem. The output parent must exist and support hard links.
Do not open the destination or change its ancestors while a job is active.

1. Create the final directory exclusively. This reserves the name against
   another creator. Refuse existing directories, files and symlinks.
2. Use a temporary subdirectory for the seed, chunk bounds and structure
   flag. Flush this record and exercise hard links before scheduling.
   The existing `tempfile` dependency is used here with default features
   disabled. It owns only the newly allocated staging subdirectory.
3. Hold the bounded area in memory. Write each region in one pass,
   including the supporting ring records. Finish each writer and sync
   the level and generation documents and any requested rules and borders.
4. Compare every decompressed record, including partial chunks and
   external streams, against the encoded bytes. Compare every staged
   metadata file with its expected gzip bytes. Use the stopped-save
   verifier to check the metadata, full target coverage and record schemas.
5. Check cancellation once more. Create each target subdirectory exclusively
   and install only the known payload files using hard links that refuse
   replacement. Link sidecars before regions, then generation settings
   and finally `level.dat`. Ignore late cancellation once publishing starts.
   Successful reports count full and partial chunks separately.
6. Drop temporary links. On a normal earlier error remove the reservation
   only if empty. A crash or late I/O error may leave an incomplete
   directory. Do not promote it on startup or retry into that directory.

This boundary prevents accidental overwrites and ordinary partial
publication. It does not provide a multi-file power-loss transaction,
checkpoint recovery, protection against hostile local directory swaps,
or an existing-world lock. Those remain in the [roadmap](roadmap.md).

## Tests and evidence

Run the workspace checks and prepare the [cache](version-data.md) with
reports. Set `CRABGEN_DATA` to its path before the following additional tests.

```sh
cargo test --release --locked -p crabgen-app --lib decorated::tests:: -- --include-ignored --test-threads=1
cargo test --release --locked -p crabgen-app --lib create::tests:: -- --include-ignored --test-threads=1
```

The seed-zero cancellation test stops immediately before publication,
reuses the released path, regenerates and verifies 16 full and 84
supporting chunks. Normal tests cover duplicate reservations, an existing
empty folder, a late conflicting level file, an unrelated file left in
the reservation and a corrupt supporting region.

For manual end-to-end checks run the examples in the [command
reference](../user-guide/commands.md#create). To repeat the independent
audit use a second fresh output for each seed. For the checker, create a
new parent named `test/runs/decorated-dev/run-<number>-<number>` and set
the destination to its absent `world` child. Supply
`--name "CrabGen decoration probe"`, change the worker count to two and
keep the rest of the generation options. Follow the [stock restart
procedure](decorated.md#reproduction) using the second output as the
source and the first as the reference. Never launch stock on the originals.

On Windows x86-64, four workers generated and verified 1,024 full
targets and 420 supporting chunks for each 512-block case. Seed zero
used climate spawn (−32, 69, 0). Seed 12345 used a center search near
(16384, 16384) and found (16384, 65, 16384). The individual runs took
27.88 s and 28.48 s. They include preparation, storage and readback
under concurrent development load. These are functional checks.
See the [frozen comparisons](decorated.md#integrating-villages-and-abandoned-camps)
for remaining block and entity differences.

Two-worker CLI runs produced identical decoded target records to the
four-worker runs for both seeds. Both marked copies retained every
counter and the global spawn on two stock launches with adjacent terrain
generation. After the second launch vanilla had changed 870 block states
for seed zero and 5,475 for seed 12345. A separate 64-block run with
structures disabled passed both `inspect` and `verify`. None of these
tests includes a player joining or a dimension change.

## Saved preset comparisons

On Windows x86-64 the 26.4 stock controller and a two-worker Rust build
generated the following areas with structures enabled. The controller
used two active processors, froze after startup and reported zero elapsed
ticks during the requested generation. Each count compares decoded block
states before a Rust save's first launch. All requested biomes matched at
block resolution. A zero block difference does not imply equal timestamps.

| Preset | Seed | Side and center in blocks | Full chunks | Different blocks |
|---|---:|---|---:|---:|
| Superflat | 12345 | 128 at (0, 0) | 64 | 0 |
| Superflat village | 0 | 192 at (240, 32) | 144 | 2 |
| Superflat stronghold | 0 | 192 at (−336, −1728) | 144 | 287 |
| Large Biomes | 12345 | 128 at (0, 0) | 64 | 1,297 |
| Large Biomes | 12345 | 128 at (80, −704) | 64 | 3,640 |
| Amplified | 12345 | 256 at (0, 0) | 256 | 110,187 |

Use `--spawn-at-center` for the first four cases. Default climate spawn
matched vanilla at (80, 76, −704) for Large Biomes and (96, 268, −32)
for Amplified. A 128-block Amplified square at the origin failed safely
when even the center search needed chunk (4, −3) outside the target.
Enlarge the selection when this happens.

The village differences were oak fence connections. At the stronghold
vanilla updated 286 blocks on loading a copy, leaving one dandelion
difference against the reference at (−289, −60, −1824). All ten block
entity payloads matched at their shared coordinates. Amplified differences
include large changes to clay and moss. The initial terrain comparisons
do not include these decoration stages.

To reproduce the village case from the repository root, use fresh paths
and the [controller prerequisites](testing.md#run-fresh-trials). Use
`--accept-eula` only after accepting the Minecraft EULA.

```sh
python test/vanilla/vanilla.py --out test/runs/village-flat --seed 0 --side 192 --center 240 32 --preset flat --processors 2 --modes frozen --accept-eula
crabgen create test/runs/decorated-dev/cli-village 192 240 32 --seed 0 --preset superflat --spawn-at-center --threads 2 --data test/runs/data-dev/26.4
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-village test/runs/village-flat/01-frozen/world --reload-plan test/runs/village-flat/plan.json --witness --accept-eula
```

Create the parent `test/runs/decorated-dev` first. For read-only
comparison use `--offline-plan` in place of `--reload-plan` and omit
`--witness --accept-eula` on the last command. Both modes check the
saved generator against the plan and the reference. Older plans without
a preset mean normal terrain. Reload mode requires a new, unplayed
`cli-*` output under that parent. It starts vanilla twice on a private
copy, checks the seed, generation settings, global spawn, lighting flag
and a neighboring chunk, and checks every target counter when requested.
The log check reports the exact Windows process enumeration diagnostic
separately and still fails on other errors and save recovery warnings.

Two launches each retained all 608 marked targets in the village,
stronghold, Large Biomes spawn and Amplified trials. Each kept its
generation settings and global spawn. Comparing the second launch
against the original Rust save gave 0, 286, 246 and 1,329 changed
blocks respectively. Unchanged counters establish retention, without
proving every block, entity or scheduled update matches fresh vanilla.

## Multi-dimension trials

These Windows x86-64 trials used normal Overworld terrain, two CPU workers,
structures and climate spawn. The reference requested the extra dimension
directly with two active processors. Frozen gameplay time did not advance
during loading. Counts compare the new Rust save before launch to the
independent stock world. All biome cells matched.

| Dimension | Seed | Overworld side | Side and center in this dimension | Full chunks | Different blocks | Block entities matched by position and payload |
|---|---:|---:|---|---:|---:|---:|
| Nether | 12345 | 256 | 128 at (0, 0) | 64 | 580 | 1 of 1 |
| End | 12345 | 256 | 128 at (0, 0) | 64 | 0 | 0 of 0 |
| Nether bastion | 12345 | 256 | 128 at (−1536, 96) | 64 | 47 | 9 of 9 |
| End city | 0 | 64 | 192 at (432, −1968) | 144 | 0 | 28 of 28 |

The first two rows used the same save. It contained 384 full targets and
492 partial neighbors. A single worker and two workers produced identical
SHA-256 digests for all 22 files. The two runs took 34.00 and 19.57 seconds
under other development load. These measurements are useful for checking
the path through the application, without qualifying performance.

The Nether origin includes differences in crimson vegetation and scheduled
work. Of 47 changed blocks near the bastion, 44 swapped blackstone and magma
blocks. All 22 piglins and 14 brutes matched by type, position and fields
apart from UUID. At the End city, the item frame and 18 shulkers matched
apart from UUID and shulker yaw. A [controlled probe](end-city-blocks.md)
reproduced all 18 tags with matching private randomness. Seven chunks had different block entity
list order. Eight city chunks and one End origin chunk differed in sky
light. See [light history](light.md) for a stock reproduction of the spike
case. These differences remain in the reports.

To reproduce the first row, use the [controller prerequisites](testing.md#run-fresh-trials),
an existing `test/runs/decorated-dev` parent and unused destinations.
Use `--accept-eula` only after accepting the Minecraft EULA.

```sh
python test/vanilla/vanilla.py --out test/runs/nether-origin --dimension nether --seed 12345 --side 128 --center 0 0 --processors 2 --modes frozen --accept-eula
crabgen create test/runs/decorated-dev/cli-09-origin 256 --seed 12345 --nether 128 0 0 --end 128 0 0 --data test/runs/data-dev/26.4 --threads 2
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-09-origin test/runs/nether-origin/01-frozen/world --reload-plan test/runs/nether-origin/plan.json --witness --accept-eula
```

Use the plan for the dimension being checked. The checker copies all
generated dimension stores, marks the selected full records only and
requests a neighbor in the same dimension. The `residents` diagnostic
compares unique type and position pairs and counts ambiguous keys.
It retains UUID, raw list and per-field differences. For an offline
comparison use `--offline-plan` and omit `--witness --accept-eula`.

All 336 marked secondary targets survived two launches and retained
their block and biome cells. Every launch checked the global spawn and
generation settings. Vanilla changed other data, including scheduled
updates at the Nether origin and some structure and entity fields in
the bastion trial. Travel between dimensions was not exercised.

## Gameplay settings

[Creation metadata](fresh-save.md#configuring-a-new-world) includes
mode, difficulty, commands, hardcore, structure and bonus chest flags,
the exact global spawn and optional rule and border documents. The
[bonus chest](bonus.md) runs once after resolving the spawn and before
lighting. The application uses a dedicated repeatable stream. The live
game has an independent runtime stream, so do not expect the same chest
position or loot seed in two new worlds. Explicit spawn coordinates are
used literally, including Y. A request must cover the spawn chunk and
any configured border must contain the spawn block.

The initial creature planner checks the border where the stock spawn
predicate requires it. The rule `spawn_mobs=false` skips initial creature
groups. It does not remove structure inhabitants. [Structure inhabitants](difficulty.md)
use the selected difficulty before placement, including Peaceful eligibility
and Hard equipment rolls. Each world in a batch uses its own setting.
A dedicated server may override saved gameplay settings at startup.

The following commands exercise the creative case
from a Windows x86-64 trial. Start with the same prerequisites as the
[multi-dimension trial](#multi-dimension-trials). Use `--accept-eula`
only after accepting the Minecraft EULA.

```sh
python test/vanilla/vanilla.py --out test/runs/settings-flat --preset flat --seed 12345 --side 64 --center 0 0 --processors 2 --modes frozen --accept-eula
crabgen create test/runs/decorated-dev/cli-10-creative 64 --seed 12345 --preset superflat --spawn -4 -60 3 --border 256 0 0 --border-damage 0.3 9.5 --border-warning 8 500 --rule keep_inventory=true --rule spawn_mobs=false --rule random_tick_speed=0 --rule max_snow_accumulation_height=8 --game-mode creative --difficulty normal --cheats --bonus-chest --data test/runs/data-dev/26.4 --threads 2
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-10-creative test/runs/settings-flat/01-frozen/world --reload-plan test/runs/settings-flat/plan.json --witness --accept-eula
```

For the second trial replace `cli-10-creative` in both paths with
`cli-10-hardcore` and replace `--game-mode creative --difficulty normal
--cheats --bonus-chest` with `--hardcore`. The unmodified reference uses
default gameplay settings. Before first launch the creative trial had
one extra chest and four torches. All 16 hardcore chunks matched every
block and biome. After two stock launches per trial the 32 counters,
all blocks, biomes, chest payload, global spawn, mode, difficulty,
commands, rules, borders and generation settings were retained. Vanilla
rewrote skylight and other section data in one hardcore chunk. These
checks do not exercise player joins or opening the chest.

### Bastion residents at Peaceful and Hard

Run the following from the same setup as the multi-dimension trial.
Use `--accept-eula` only if you accept the Minecraft EULA.

```sh
python test/vanilla/vanilla.py --out test/runs/bastion-peaceful --compare --dimension nether --difficulty peaceful --seed 12345 --side 128 --center -1536 96 --processors 2 --modes frozen --accept-eula
python test/vanilla/vanilla.py --out test/runs/bastion-hard --compare --dimension nether --difficulty hard --seed 12345 --side 128 --center -1536 96 --processors 2 --modes frozen --accept-eula
crabgen batch --threads 3 --jobs 2 --writers 1 -- create test/runs/decorated-dev/cli-13-peaceful 256 --seed 12345 --nether 128 -1536 96 --difficulty peaceful --data test/runs/data-dev/26.4 --threads 2 --next create test/runs/decorated-dev/cli-13-hard 256 --seed 12345 --nether 128 -1536 96 --difficulty hard --data test/runs/data-dev/26.4 --threads 2
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-13-peaceful test/runs/bastion-peaceful/01-frozen/world --offline-plan test/runs/bastion-peaceful/plan.json
python test/vanilla/check_decorated.py test/runs/decorated-dev/cli-13-hard test/runs/bastion-hard/01-frozen/world --offline-plan test/runs/bastion-hard/plan.json
```

Both unmodified servers advanced zero game ticks during the timed commands.
The following table covers all 64 selected Nether chunks before activation.

| Difficulty | Piglins | Brutes | Residents matching by position and every field except UUID | Block differences |
|---|---:|---:|---:|---:|
| Peaceful | 22 | 0 | 22 of 22 | 45 |
| Hard | 22 | 14 | 36 of 36 | 47 |

Each comparison matched nine block entities at shared positions. Seven
chunks in each case differed in block states and block lighting. Other
differences included scheduled fluids, post-processing, timestamps and
UUIDs. An additional default Easy creation matched all 16 files from the
earlier standalone bastion save byte for byte.
