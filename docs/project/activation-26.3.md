# Java 26.3 pending updates when chunks start ticking

A full chunk can retain ordered `PostProcessing` entries until it enters
the ticking area. Freezing the game clock still allows this transition.
This [reference probe](../../test/vanilla/LiveActivation.java) tests a
limited set of unchanged shapes and confined source water. Rustolia owns
live activation. The probe never launches a server or writes a save.

## Reproduce the six observations

Use Java 25, the [test Python environment](testing.md#set-up-the-python-tools),
the pinned 26.3 server JAR and a [verified 26.3 cache](version-data.md)
with `--reports`. First run the [two frozen pilot trials](live-save-26.3.md).
Once the servers exit, request one chunk two chunks farther east in a fresh
world. Run the first command only after accepting the
[Minecraft EULA](https://www.minecraft.net/eula).

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 12345 --center 16424 16392 --side 16 --processors 1 --modes frozen --compare --out test/runs/live263/activation-dev/offset --accept-eula
.\.venv\Scripts\python.exe test/vanilla/live263_activation.py --out test/runs/live263/activation
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_activation.py -v
```

The [Python driver](../../test/vanilla/live263_activation.py) reads the
`01-frozen` trial from each controller output. Repeat the second command with
`--pilot test/runs/live263/mounted-pilot/02-frozen` and a fresh `--out`
to check repeatability. Outputs must be new directories under the ignored
`test/runs/live263` folder. The driver verifies the archive and registry,
then compiles and runs the probe in a temporary directory there. Keep the
saves, archive and derived data private. The synthetic tests need no JAR.

For another pair pass `--pilot PATH` and `--offset PATH` naming completed
frozen trial directories, each containing `run.json` and `world/`. Supply
`--chunk X Z` for each requested case, up to 16 per command. Mark a known
bubble-column negative control with `--bubble X Z` as well. Both trials
must request exactly one chunk with the same seed, normal Overworld,
structures disabled, equal difficulty and the same frozen game time.
For each comparison the chosen chunk must be full in both saves, at
Chebyshev distance two from one center and at most one from the other.
A neighboring section may have reached an earlier status. The probe reads
its saved blocks and checks all accessed positions against the second save.

## Reference path and limits

The 26.3 `ChunkMap.prepareTickingChunk` path calls
`LevelChunk.postProcessGeneration` before `ServerLevel.startTickingChunk`.
The first operation visits section indices in ascending order and each
stored short in insertion order, keeping duplicates. It clears the list
after the section. Coordinates use `x | (y << 4) | (z << 8)` with local
nibbles in the range 0 through 15. Block entity reconciliation and upgrade
work follow. The second operation unpacks previously pending ticks.

The probe reconstructs that visit order using stock
`ProtoChunk.unpackOffsetCoordinates`. Its read-only level adapter supplies
real registry states, vanilla tags and stock tick queues. It calls the
following tested parts of the 26.3 path directly.

1. The server ticks a nonempty fluid first, including waterlogged states.
   For a full water source the probe calls the stock
   `FlowingFluid.canMaybePassThrough` predicate below, then north, east,
   south and west. Each must reject spread. Open faces, flowing water
   and other active fluids require a real simulation and stop the probe.
2. Liquid blocks use the stock bubble eligibility check and
   `BubbleColumnBlock.updateColumn`. A write of the current state with
   flags 2 returns false. The first such call still allows a check above.
   The diagnostic records a genuine bubble replacement and immediately
   abandons its private queues without writing any blocks.
3. Other tested states use `Block.updateFromNeighbourShapes` with the
   stock west, east, north, south, down, up order. The probe covers gravel,
   glow lichen, stone, dirt, diorite and magma blocks. Lichen can attach
   to a full opposite support or collision face. Waterlogged lichen
   schedules water before checking the face. Gravel schedules its own
   block for every direction. A different final shape would require the
   server's replacement with flags 276 and stops this probe.
4. `LevelAccessor` creates scheduled ticks. `LevelTicks` routes them to
   `LevelChunkTicks`, which reserves pending keys before new calls.
   Within each queue the first tick for an identical type and position
   wins regardless of delay or priority. Packing orders ticks by sub-tick
   sequence. A separate JVM control checks collisions with earlier
   deadlines and higher priorities, different types at the same position,
   ordering by insertion and the pending queue. The Python driver also
   reconstructs the queue and checks the actual stopped save in list order.

The proxy replays individual methods. A complete trace of a running
`ServerLevel` remains outside its scope. The two saves come from independent
trials. Neither save
captures the exact neighbor state at every intermediate step. Positive
cases require unchanged states at every observed position, equality of
both saved and replayed tick queues, and empty final mark lists. This
does not establish causality for every block elsewhere in the chunk.
No elapsed game ticks, block entity reconciliation, upgrade work, lighting
changes or subsequent simulation are modeled.

## Observations

Both centers used seed 12345, DataVersion 5023, easy difficulty, one
reported processor and game time 1. The first three rows use the eastern
trial for pending input. The remaining rows use the western trial.
Pairing the same eastern save with each of two separate western frozen
saves produced six byte-identical JSON files across the two runs.
This repeats the western trial only.

| Chunk | Visits | Block reads | Write attempts | Scheduling attempts | Saved block / fluid ticks |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1024, 1023 | 19 | 144 | 29 | 0 | 0 / 0 |
| 1024, 1024 | 30 | 226 | 33 | 60 | 8 / 2 |
| 1024, 1025 | 35 | 262 | 46 | 30 | 5 / 0 |
| 1026, 1024 | 47 | 372 | 55 | 0 | 0 / 0 |
| 1026, 1025 | 0 | 0 | 0 | 0 | 0 / 1 |
| 1026, 1023, unresolved | 26 of 27 | 195 | 30 | 0 before stop | 11 / 19 in stock |

For (1024, 1024), all 127 accessed positions agreed, including 20 reads
in neighboring chunks. Outside that set the two saves differed in 25
block states, comprising 17 andesite versus diorite, four lapis ore
and four iron ore versus their deepslate variants. The probe retains
that distinction by comparing only the activation inputs.

The 30 visits covered 29 positions. Two dry glow lichens kept their east
and south faces on deepslate. One north-facing waterlogged lichen on
stone at (16385, 22, 16397) was marked twice. All 100 spread tests on 18
liquid blocks and two visits to the waterlogged state rejected flow. All
33 attempted writes preserved the existing water. The two lichen visits
requested 12 water ticks at delay 5. Eight gravel blocks at Y 42
requested 48 block ticks at delay 2. All used normal priority 0. Relative
sub-tick indices 0, 12, 18, 24, 30, 36, 42, 48 and 54 survived. The
preexisting delay-zero water tick at (16397, −49, 16392) stayed first.

The empty case retained a preexisting lava tick. At (1026, 1023), the
first genuine change was a downward bubble column at (16419, 31, 16373).
The stopped saves differ at five bubble-column cells and 17 other block
states. The diagnostic cannot reproduce those downstream updates. Its
negative test requires deferring the whole transition with the original
marks, blocks and queues intact.

## Fixture schema 1

Each `X.Z.json` contains one compact UTF-8 object. Coordinates are absolute
block coordinates except for `chunk`, which uses chunk units. State IDs
come from the pinned Java 26.3 block report. A tick is
`[namespaced_type, x, y, z, delay, priority]`, with delay relative to
the frozen game time. Visit indices are zero-based in flattened mark order.

| Field | Meaning |
| --- | --- |
| `version`, `data_version`, `seed`, `chunk`, `time` | Schema 1, DataVersion 5023, signed seed, `[X,Z]`, frozen game time |
| `resolved` | True for a completed replay. False requires no partial mutation. |
| `cells` | Sorted `[x,y,z,before_id,after_id]` rows for the sparse input, including neighboring blocks |
| `marks` | 24 lists of packed offsets, sections −4 through 19 |
| `block_ticks`, `fluid_ticks` | Original ordered queues |
| `final_block_ticks`, `final_fluid_ticks` | Ordered queues in the activated stock save |
| `reads` | `[visit,x,y,z]` in order, excluding the initial lookup of each mark |
| `writes` | Attempted `[visit,x,y,z,state_id,flags]`, including identical replacements |
| `attempts` | `[visit,is_fluid,accepted,tick]` in order, including duplicate requests |

For unresolved cases the event arrays stop at the first actual write
attempt. Both saved snapshots remain available for context. Never use the
observed final queues to publish a partial replay.

## In-memory Rust plan

The Java 26.3 engine feature exposes
[`activation_263::Rules`](../../versions/java-26-3/src/activation.rs).
Load the rules once from `World::blocks()` to bind the exact state table.
For a newly activated normal Overworld column supply the 24 original
section lists and two read-only callbacks. The block lookup resolves
absolute positions from a stable snapshot including the one-block
border. The pending lookup checks the exact queue, type and position
among existing requests. No clock, random stream or worker is started.

A successful plan keeps the first scheduled tick at a given key, preserves
the sub-tick order of accepted requests and counts rejected attempts.
Append those ticks at normal priority after the original queue contents.
Revalidate ownership and input revisions before applying the plan and
clearing the original lists together. An error or stale snapshot leaves
the lists and queues unchanged. Hosts must still arrange later simulation.

The queue-only planner can resolve unchanged shapes, [wet lichen and
snow](wet-26.3.md), confined source water and [confined source lava](supports-26.3.md).
It checks each fluid against neighbors containing that same fluid. It defers unknown callbacks,
unsupported attachments, possible flow and real bubble-column changes.
A plan only describes these postprocessing events. It does not advance
chunk status or run the scheduled ticks. The separate
[mutable probe and Rust transition](activation-bubble-26.3.md)
cover an interior downward bubble column.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_ACTIVATION_263 = (Resolve-Path test/runs/live263/activation).Path
cargo test --locked --release -p crabgen-java-26-3 --lib activation::tests::stock_activation -- --ignored
```

The [Rust replay](../../versions/java-26-3/src/activation/tests.rs)
compared every recorded neighbor read, identical-state write, scheduling
attempt, acceptance decision and final tick queue on the five completed
cases. The pilot's 60 attempts produced nine additions at relative orders
0, 12, 18, 24, 30, 36, 42, 48 and 54. The bubble-column case returned
`Deferred` without a partial plan. Ordinary tests cover unsupported
attachments, existing queue entries, invalid marks, missing neighbors,
negative positions and duplicate requests.
