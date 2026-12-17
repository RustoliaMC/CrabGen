# Testing CrabGen against vanilla

The priority is [live generation in Rustolia](#live-generation-in-rustolia).
The [first 26.3 comparison](roadmap.md#first-263-comparison) uses [stock 26.3
inputs](reference-26.3.md). Keep the existing [test tools](../../test/README.md) and examples
below as 26.4 controls. The comparator can inspect completed experiments
without starting Java. For current Rust checks see [density and saved
biomes](density-26.4.md), [terrain with carving](terrain-26.4.md),
[heightmaps](heightmaps.md), [aquifers](aquifers.md), [ore veins](veins.md),
[block states](../../crates/crabgen-data/BLOCKS.md),
[private shulker draws](end-city-blocks.md), [resident equipment at each difficulty](difficulty.md), [riders](riders.md),
[metadata startup and reload](fresh-save.md), [read-only inventory](inspection.md),
[fresh record staging](spool.md), [append recovery](append.md#tests), [expansion checkpoints](expansion-ledger.md),
[stopped-save generation and replay](expansion.md#checks), [saved settings and clocks](inheritance.md),
[direct and forced dependency probes](chunk-dependencies.md),
[light on initialized neighbors](light.md#direct-requests-and-edges),
[trim and compaction on a disposable copy](maintenance.md#stock-copy-trial), [Java writer exclusion](session.md)
and [spawn selection](spawn.md). None of these checks
establishes full save parity. For worker-count checks, see the
[terrain benchmark and opt-in tests](scheduler.md#terrain-benchmark). Use the
[isolated terrain checkpoint](proto.md) to test stock continuation and
restart at the boundary before decoration. Use [fresh creation tests](creation.md#tests-and-evidence)
for application-level spawn, cancellation, publication and verification.
Use the [circle comparison](selection.md#creation-and-readback) to verify a shaped selection across reloads. For [decorated save trials](decorated.md),
compare offline before starting vanilla on a copy with distinct chunk counters.
Run the [target-only and retained neighbor controls](decorated.md#preserving-neighbor-work)
separately to isolate additional border writes. For the [live group and template
trial](decorated.md#adding-structures-and-live-creature-groups), preserve both
ordered and position-based block entity comparisons. Exercise
[settlement effects and stock reload](decorated.md#integrating-villages-and-abandoned-camps)
on seed zero with structures enabled.

For structure diagnostics, compare [random spread placement](placement.md),
[stronghold positions](rings.md) and [density adjustments](beardifier.md)
separately. For the in-memory encoder, compare [terrain record fields](terrain-records.md)
and ordered postprocessing lists. Reconstruct and compare each
[full terrain record](complete-records.md), including light and scheduled work. Compare [jigsaw geometry](jigsaw.md)
with [strongholds](stronghold.md), [ruined portals](portals.md) and
[mansions](mansions.md) before any structure processors run.
Check [fresh references and density](structure-inputs.md) against both
squares without using saved geometry as generation input. A candidate position does not guarantee a
structure will start there. Check [weighted retries and generation points](starts.md)
against stock structure decisions over both pilot squares and their neighbors.
Compare [mineshaft child tags and packed references](mineshafts.md) before
interpreting spawner changes in stopped saves. Replay the
[mineshaft writes and effects](mineshaft-blocks.md) on clipped targets.
Test [ocean monument rooms and water updates](monument-blocks.md).
Check [shipwreck and ocean ruin rotations, archaeology and markers](marine-blocks.md).
Test [ruined portal spread](ruined-portal-blocks.md) before the
[off-center village and ruin comparisons](decorated.md#snowy-village-and-warm-ocean-ruin).
Set `CRABGEN_DATA` to a verified cache with reports and run

```sh
cargo test --release --locked -p crabgen-java-26-4 --lib overworld_dispatch_inventory -- --ignored --nocapture
cargo test --release --locked -p crabgen-app --lib snowy_village_includes_all_template_residents -- --ignored
```

The inventory checks dispatch on 197 top-level placements resolving to
148 distinct configured features. It does not imply complete nested behavior.
Replay [trial chamber templates](trial-blocks.md) and verify [saved template
payloads](template-entities.md) separately from block transformations.
Replay [template placement](template-blocks.md) across every sulfur spring rotation
and check the igloo surface samples, occupants, block entities and saved pieces.
Check [mineshafts with monster rooms](neighborhood.md#interleaving-mineshafts)
before attributing a saved dungeon difference to the monster room algorithm.
Check the [saved structure input replay](structure-inputs.md) for the
frozen pilot neighbors. Check [template geometry](templates.md) against the
stock block state and structure transforms. [Decoration scheduling](decoration.md)
verifies ordered seeds and [modifier traversal](decoration.md#modifier-replay)
separately from block changes. Trace [nested selector decisions](branches.md)
and [lava and sulfur pool writes and block ticks](lake.md) independently. Check
[geode fluid queues](geode.md), [room chest and spawner NBT](rooms.md), [magma face coverage](magma.md),
[column length and provider draws](columns.md), [iceberg rotations](icebergs.md),
[speleothems](ice-caves.md), [lush patches and roots](lush.md), [trees and bee nests](trees.md),
[multiface attachments](multiface.md)
and the regional stream for [simple blocks](simple-blocks.md). Check [ore callbacks and ordered writes](ores.md)
with controlled materials, then [overlapping real terrain](neighborhood.md)
including ordered marks and pending fluid ticks in the combined pass.
Run the [unfiltered pilot schedules](neighborhood.md#unfiltered-biome-feature-replay)
and [forced spring selector](neighborhood.md#sulfur-spring-selection) separately.
Check the [disk and spring](deposits.md) effects independently of generic
[postprocessing marks](postprocess.md). Exercise [ice and snow](freeze.md)
in isolation and after the combined pass. Compare [initial lighting](light.md) against
a fresh stock relight of identical block states and retain the separate
comparison with the stored light arrays. Verify [fresh POI records](poi.md)
against stock section encoding and the occupied and absent slots of stopped saves.
Test [initial group selection, walking and retries](population.md) separately
from [species rules and live terrain screening](population-rules.md), UUID
assignment and [entity persistence](entities.md).

Use the [shared scheduler comparison](scheduler.md#evidence) to check
one region and concurrent worlds against a serial in-memory reference.

## Testing the app and clients

Cargo runs unit tests from each package directory. Use absolute paths
for fixture variables such as `CRABGEN_DATA` and `CRABGEN_PILOTS`.
The default launcher and integration tests remain in the root package.
Use the [application packages](architecture.md#application-packages) to
run the shared code and parser directly.

```sh
cargo test --locked -p crabgen-app -p crabgen-cli --no-default-features
cargo check --locked -p crabgen --no-default-features --bin crabgen
cargo tree --locked -p crabgen-app -e normal
```

The app dependency tree should contain neither Clap nor the desktop stack.

## Desktop checks

Run the [desktop workflow](../user-guide/README.md#desktop-app) on a machine
with a display. The Windows x86-64 smoke test covered native rendering of
the planner, results and a multi-seed benchmark form. The following tests
need no display. They simulate clicks, inspect the clipboard event and
check the [CLI parser](../../crates/crabgen-cli/src/cli.rs) against the resolved requests.

```sh
cargo test --locked -p crabgen-gui --features gui --lib
cargo tree --locked -p crabgen --no-default-features -e normal
```

The second command must exclude eframe, egui and rfd. Real folder dialogs,
the OS clipboard and Linux display integration need separate manual checks.
Keep desktop tests independent of all private world fixtures.

## Set up the Python tools

Run from the repository root with Python 3.10. These PowerShell commands create
a local environment and run the fast Python tests.

```powershell
python -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install -r test/vanilla/requirements.txt
python -m unittest discover -s test/vanilla -v
```

If PowerShell blocks activation, use `.\.venv\Scripts\python.exe` in place of
`python` after creating the environment. On Linux, activate with
`source .venv/bin/activate`. The server controller uses the standard library.
The comparator and unit tests need the pinned packages.

## Compare completed trials

If you already have local runs, pass the directory containing `plan.json`
and the numbered trial folders. Wait until every server has exited.
The examples use the output directories from [Run fresh trials](#run-fresh-trials).

```sh
python test/vanilla/compare.py test/runs/repeat
python test/vanilla/compare.py test/runs/repeat-one
```

The comparator replaces `comparison.json` inside the selected directory. It
reads the saved worlds without modifying them. A fresh checkout contains
only [summary files](../../test/results/). To create your own detailed reports,
run the trials below.

## Run fresh trials

Use Java 25. Set `JAVA_HOME` to the JDK or pass an absolute executable path
with `--java`. Place the official dedicated server at
`test/vanilla/vanilla26.4server.jar` or `test/vanilla/vanilla26.3server.jar`
for the selected release, or supply its path with `--jar`. The runner
verifies the release-specific SHA-256 before launch. See the
[26.3 frozen save comparison](live-save-26.3.md) for the live pilot.

Use `--accept-eula` only after accepting the [Minecraft EULA](https://www.minecraft.net/eula).
This records acceptance in each new trial directory. Allow about 1 GB of disk
space for the two experiments. Each server runs locally on loopback with a
3 GiB heap limit. Servers start one at a time.

```sh
python test/vanilla/vanilla.py --accept-eula --compare --out test/runs/repeat
python test/vanilla/vanilla.py --accept-eula --compare --out test/runs/repeat-one --processors 1 --modes frozen frozen
```

Each output directory must be new. To repeat a run, choose another name.
The first command runs normal, frozen, frozen, normal. The second runs twice
with a single processor reported to the JVM. This setting does not guarantee
serial execution.

| Option | Default or effect |
|---|---|
| `--version` | Choose `26.4` (default) or `26.3` for the server, cache pins and save checks. |
| `--structures` or `--no-structures` | Enable (default) or disable structure generation in each fresh trial. |
| `--seed 12345` | Signed 64-bit seed including zero |
| `--center 16384 16384` | X and Z in blocks, away from initial spawn |
| `--side 512` | Full side length in blocks, matching the [Rust planner](../user-guide/README.md) |
| `--dimension` | Select `overworld` (default), `nether` or `end`. Side and center are in the selected dimension's blocks. |
| `--difficulty` | Set `peaceful`, `easy` (default), `normal` or `hard` before the server creates the level. The comparator checks the saved setting for plans containing this flag. |
| `--preset` | Stock level type. Choose `normal` (default), `large_biomes`, `amplified` or `flat`. Use `--preset superflat` in CrabGen for the last one. |
| `--modes normal frozen` | Example of a custom trial sequence |
| `--compare` | Audit completed saves after all trials exit |
| `--out` | Required directory for this experiment |

To check new game settings on a private copy, follow the
[gameplay settings trials](creation.md#gameplay-settings). The controller
matches the mode, difficulty and hardcore properties of the tested save.
It verifies changed rule and border documents on each restart.

## What the experiment measures

1. Start a fresh world with the selected preset and structure setting. Keep automatic
   empty-server pause disabled. For frozen trials, wait for acknowledgement
   of `tick freeze` before requesting chunks.
2. Record game time. Visit batches up to 16 × 16 chunks in row order. For each
   batch, force-load it and check every requested chunk with `execute if loaded`
   in the selected dimension.
   Remove the tickets when every row reports ready.
3. Flush the save, recheck game time and stop the server. Time must advance
   in normal trials and remain constant during frozen generation. Inspect
   each trial's `console.log` for startup errors, timeouts or save failures.
4. Audit the saved seed, preset, structures flag and requested chunks. Each chunk must
   have the expected coordinates, DataVersion (5023 for 26.3 or 5136 for 26.4),
   full status and all 24 Overworld sections or 16 Nether or End sections.
   The comparator decodes 4,096 block states and either 64 (26.3) or 4,096
   (26.4) biome values per section. Palette order and compound key order are ignored.
   List order is preserved. One entity comparison omits top-level UUIDs only.

## Interpret the output

- `plan.json` records the setup and trial order. Each trial has a `run.json`
  with game time, per-batch timings and total runtime.
- `comparison.json` reports differences between each pair. The `blocks` field
  counts differing block positions. The `different_chunks.blocks` field counts
  how many chunks contain them. These measure different things.
- `coordinates`, `examples` and `transitions` help locate individual differences.
  Consistent changes between tick modes warrant investigation. Repeated trials
  can also differ within one mode.

The reader targets inline zlib Anvil records from this pilot. It covers the
requested dimension and selection only. Use the [multi-dimension
trials](creation.md#multi-dimension-trials) to compare a Rust save or
test two isolated vanilla reloads of a marked copy. Startup, command polling and saving affect
timing. The [pilot report](vanilla-26.4.md) documents the original observations
and limitations.

## Round-trip the pilot

Use a stopped stock trial with seed 12345 and a new destination outside the
source. Replace the source path below if your experiment has another name.

```sh
cargo run --release --locked --example pilot_roundtrip -- test/runs/pilot/02-frozen/world test/runs/roundtrip
python test/vanilla/check_roundtrip.py test/runs/pilot/02-frozen/world test/runs/roundtrip
```

The [example](../../examples/pilot_roundtrip.rs) checks the full pilot
selection in Rust and re-encodes two metadata documents and all selected
terrain, entity and POI records. The destination must be new. The program
reopens the copy and checks the counts. On failure it may leave partial
test files in the destination. Keep this fixture out of Minecraft. It lacks
unselected chunks, player data and other world files.

The [independent checker](../../test/vanilla/check_roundtrip.py) reads inline
zlib payloads with Python, checks coverage, timestamps, typed NBT and decoded
section data, and rejects unexpected slots. It prints a JSON summary and
exits nonzero on disagreement. On the original Windows pilot, trial
`02-frozen` matched on 1,024 terrain, 55 entity and 14 POI records. This
demonstrates storage fidelity for that selection. The input terrain came
from vanilla.

For generation work, [prepare the local version data](version-data.md)
separately. Keep all game content out of Git.

## Qualification plan for 1.0.0

The following suites are planned work. Keep the independent black-box
comparison separate from unit tests that use production Rust code.

| Suite | Inputs and checks | Pass condition |
|---|---|---|
| [Live generation](#live-generation-in-rustolia) | Player movement, shared demand, cancellation, unload and restart on 26.3 | Verified stages match stock. Clients receive completed chunks, effects apply once and edits survive reload. |
| Unit and property | Coordinates, shape membership, seed parsing, RNG vectors, palette packing, malformed records | Expected values hold at boundaries and failures leave valid input untouched |
| Storage | Known regions, compressed streams, sidecars, entities, POI, metadata, interruption at each publication step | Independent readback and consistent recovery, no unintended changes |
| Single-world parallelism (J5) | One job, dimension and region, with one and multiple CPU workers | Independent generation tasks overlap on distinct workers when allowed. Serial runs match deterministic fields for the same inputs and placement history. |
| Rust repeatability | Same world settings and inputs, different worker and tile counts, concurrent jobs, pauses, restart, debug and release on both operating systems | Zero differences in deterministic decoded output, including cross-region writes |
| Vanilla compatibility | Repeated frozen reference runs and matching Rust selections, plus normal runs for simulation context | Stable fields agree exactly. Any variable behavior has an explained case and a regression check. |
| [Vanilla save compatibility](version-support.md#vanilla-save-qualification) | Copies of native saves from Rust and the matching stock release on each platform | Create, edit, extend, trim, compact, reopen and generate adjacent chunks without loss or unsolicited regeneration |
| Interface | Same resolved request through CLI, batch, egui and local background control | Matching plans, output and errors. Reconnection preserves job identity and progress. |
| Performance | [Square workloads and mixed jobs](performance.md) with independent output checks | Validated persisted output, bounded resource use and reproducible measurements |

### Public engine integration

Use the [contract checks](contract-validation-26.3.md) before updating
the Rustolia pin. Run the [consumer](engine.md#reference-consumer)
and [provider matrix](engine.md#verification) from the proposed
CrabGen revision. Record both Git revisions and all local modifications
with every host trial. Report interface conformance, Java comparisons
and performance independently.

### Live generation in Rustolia

To test [private history recovery](engine.md#recovering-an-evicted-boundary),
restore the boundary from each recorded visit order. Compare resumed
effects and all 90 private values against uninterrupted execution. Do
not reuse recovered values as a new source log or as published terrain.

For controlled source order, [replay both recorded forest traversals](feature-order-26.3.md#replay-the-recorded-orders-through-rustolia).
Report the pre-activation replay separately from player delivery.
Compare [taiga mushroom attempts](mushroom-26.3.md#mushroom-attempts-before-snow-in-the-spruce-window) with the same sites across six frozen saves.
Use the [snowy spruce control](square-26.3.md#spruce-under-a-single-ticket) to compare a single ticket with a larger request.
[Compare retained heights](feature-order-26.3.md#generation-heights-after-neighboring-feature-writes) before diagnosing placement offsets.

See the [baseline and integrated requests](rustolia-26.3.md). Run the
[packet and owner comparison](rustolia-26.3.md#compare-the-packet-and-owner-with-stock)
with each recorded stock result. For pending work, use the
[activation controls](activation-26.3.md) to separate full chunk creation
from promotion to a ticking chunk. Run the [paired bubble replay](bubble-edge-26.3.md)
for ticks delivered across a boundary. Check [mounted block and fluid
execution](scheduled-ticks-26.3.md) on a clocked synthetic owner.
Check [dry lichen shape changes](lichen-26.3.md)
on repeated marks and complete removal. Verify [enclosed water flow](water-26.3.md)
against all four frozen saves. Check the [same pair through a
player restart](bubble-edge-26.3.md#player-delivery-and-restart).
Compare [nine owner snapshots](window-26.3.md)
and [a frozen square](square-26.3.md) separately. Track exact matches to
a single trial for each chunk alongside any observed per-cell variation.
Repeat [the forest slot](forest-26.3.md) in both orders and in isolation.
Preserve the earlier source's writes when invoking the second source.
Exercise [moving requests and retries](engine.md#continuing-feature-placement-across-requests)
with every partially decorated column retained.
First run the [independent engine checks](engine.md#verification) and compare
[stock terrain](terrain-26.3.md). For structures enabled, start with
[the affected trial chamber controls](structures-26.3.md) and compare
[seeded starts and density](trial-26.3.md) independently of replay.
Compare the [three chamber source pairs](trial-window-26.3.md#chamber-order-controls) with their recorded feature visits and ordered gravel requests.
Check [trial chamber delivery](rustolia-26.3.md#trial-chamber-request) and
the [nine structure records](trial-window-26.3.md) against frozen saves. Run the
following test as each stage moves to CrabGen. Record the Rustolia and CrabGen revisions, provider,
settings, seed, coordinates and which implementation ran each stage.

1. Use the [26.3 comparison](roadmap.md#first-263-comparison) to verify
   the stage for the trial's settings. Keep the vanilla control separate.
   Start Rustolia with an unexplored target outside the initial load area.
   Confirm the target is absent from storage and memory.
2. Move a player close enough to request the target. Trace the ticket,
   required neighbors, worker, status changes and region commit. Compare
   the CrabGen result before plugin edits. Verify callback order separately.
   Confirm the client receives the completed chunk, can enter it and can
   change a block. Record [live timings](performance.md#live-exploration).
3. Approach a fresh region boundary with two players. Have one teleport
   away mid-request. Verify the other receives the chunk and shared work
   commits once. In a separate trial, unload and replace a holder while a
   worker is outstanding. Release the old result and verify it changes
   neither the new holder nor its neighbors.
4. Unload, restart, revisit the edited chunk and explore an adjacent one.
   Check that completed terrain is reused, the edit remains and no structures,
   residents or pending ticks are duplicated.

Report the tested stages and settings. A playable chunk assembled with
remaining Rustolia stages is an integration milestone. Close G3 only after
CrabGen supplies the whole sequence across the required profiles.

### Prove parallel work within a single job

1. At P07, queue two independent synthetic chunk tasks in the same region.
   With two workers, hold the first task at a test gate and require the
   second to signal entry on a different worker before release. Bound the
   wait and release both tasks on failure. Verify a dependent task starts
   only after its prerequisites finish. Use synchronization events, never
   sleeps or elapsed speedup, to prove overlap.
2. Repeat with one worker and the gate disabled. Assert that at most one
   task runs at a time and all tasks finish. Repeat with a larger pool and
   a per-job cap of one. Verify the limit in both cases.
3. At P09, trace overlapping terrain tasks for distinct requested chunks
   in the 512-block square centered at (256, 256). Require the same job,
   dimension and region on different workers. Exclude bootstrap work, I/O
   and compression from this evidence. Compare intermediate terrain with
   a one-worker run.
4. At P11, repeat with full saves, also testing the four-region crossing at
   (0, 0). Verify all 1,024 requested chunks in each case, compare decoded
   results with one worker and check for duplicate commits. At P13, measure
   [scaling](performance.md#single-world-scaling) without test gates.

### Expand the reference harness

1. Retain the existing 512-block pilot as a repeatable control. Add a
   per-case manifest covering the exact version, JAR hash, world settings,
   seed, dimensions, selection, traversal, tick mode and expected coverage.
   Generate fixtures away from spawn and at both signed region boundaries.
2. Extend the reference driver beyond its current numeric seed constraint. Verify the **saved** effective seed and
   settings before comparison. Include negative and zero seeds, signed limits,
   text seeds, structures disabled, all presets, caves, oceans, mountain
   terrain, complex structures and dimension-specific features.
3. Extend the independent reader to compare a fresh Rust save directly with
   stock trials. Reject mismatched inputs, missing coordinates and incomplete
   chunks. Record the comparison **before** opening any copy in Minecraft.
   Add independent coverage for other compression modes and external payloads
   before using those formats in release tests.
4. Compare coordinates, full status, blocks and properties, biome values,
   structures, heightmaps, lighting, scheduled work, postprocessing, loot,
   block entities, entity population, POIs, spawn and world settings. Retain
   raw diagnostics before normalizing representation differences.
5. Test a disposable copy with the pinned stock server. Before first startup,
   place distinctive test blocks at known positions in completed chunks on
   the copy to detect silent regeneration. Check them after loading, saving,
   restarting and generating adjacent terrain. Separately, save a vanilla edit,
   stop the server, run the offline operation and check that the edit survives
   restart. Exercise a refused live-world write and verify no bytes changed.

### Investigate a mismatch

Record the first differing coordinate or field path, expected and actual
values, affected count and a minimal reproduction. For compression, palette
ordering, compound key order or timestamps, explain which differences are
representational and why the decoded value is unchanged. Treat entity UUIDs
carefully. Preserve cross-references if identities are normalized. Do not
discard all entities, scheduled ticks or whole regions.

Repeat the stock case and compare normal and frozen runs before attributing
a difference to gameplay. Vary only one factor in follow-up tests. A difference
between two frozen saves alone does not establish its cause. Classify proven
order dependence separately from unexplained divergence. Require matching
invariants and an evidenced vanilla-compatible ordering for variable behavior.
An unresolved correctness difference blocks release of that capability.

For each result, record the revision, case, operating system, vanilla JAR hash,
input fingerprints, comparison rules, summary and reproduction instructions.
Link evidence from the [feature matrix](feature-matrix.md). Keep private paths,
raw worlds and server distributions out of published results.

[Project overview](README.md) · [Release checklist](roadmap.md#release-checklist) · [Documentation index](../README.md)
