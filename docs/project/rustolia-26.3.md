# Java 26.3 terrain at the Rustolia boundary

These Windows x86-64 comparisons use the normal Overworld, structures off
and seed 12345 unless otherwise stated. The [stock 26.3 reference](reference-26.3.md)
uses DataVersion 5023. The baseline library was built from
[Rustolia `aad780da`](https://github.com/RustoliaMC/Rustolia/commit/aad780daa78b4222339c577d4540207b8f1dde3f).
The isolated integration branch incorporated upstream `development` at
`208cecdb` before building the candidate server. The two builds include
different host changes. Timings across them cannot isolate the engine's cost.

## Baseline player request

A local protocol 777 test client joined an isolated Rustolia server on
loopback with view and simulation distances set to two. A temporary Java
save contained level settings, no region files and a creative player's
starting position at (16384.5, 272, 16384.5). The target (1024, 1024) was
absent from memory and storage. No plugin or pregenerator supplied terrain.

The baseline returned a 62,975-byte chunk packet in 2.222 seconds. A task
on the owning region read a full chunk, changed air at (16392, 280, 16392)
to a diamond block and read it back. The client crossed west to X 16383.5
and returned. After saving, shutting down and reopening the world, the
65,026-byte packet arrived in 1.761 seconds. It contained the edit, also
visible on the owning region and in the full region record. The original
`level.dat` remained byte-identical. These are single observations from the
**original Rustolia generator**. This test starts the player in new terrain.
It does not measure an unrelated player's tick latency or a cold teleport.

## Comparing terrain before publication

The isolated comparison repeats the seed, settings and target of the
player request. It creates no live holder, opens no save and has no
simulation or plugin callbacks. The initial terrain and the eventual
client packet belong to different stages.

The unmodified Rustolia `Generator::load` at the carved preview stage
produces a partial `minecraft:biomes` record. The stock status is
`minecraft:terrain`. Compare the corresponding pre-decoration fields,
without equating the status labels. Resolve block palettes by full states
and quart biomes by key. The stock dictionaries matched all 35,723 host
states and 67 biome entries. The baseline probe used a 3×3 halo to query
zoomed biomes, read the two saved generation maps and reconstructed the
four live maps using host opacity predicates.

| Seed | Target chunk | Stock requests | Baseline requests | Distinct positions |
| ---: | --- | ---: | ---: | ---: |
| 12345 | (1024, 1024) | 11 | 11 | 11 |
| 0 | (−1, −1) | 14 | 14 | 14 |
| 12345 | (1036, 1016) | 2,080 | 1,415 | 1,415 |

All three baseline targets matched the stock block states, quart and
zoomed biomes, six heightmaps and projected flags. The first two also
matched every ordered request. We selected the third from the 512-block
square for the largest gap between event and unique-position counts.
It demonstrates why a bit per block loses information. It cannot be used
to estimate the mismatch rate for the square.

At that third target the original host lost **665 repeated requests**.
The first mismatch was section −1, zero-based offset 7. Stock requested
(16586, −6, 16256) and Rustolia recorded (16586, −5, 16256). Even after
keeping only the first occurrence at each position, 91 of 98 entries in
section −1 and all 1,290 in section 0 were out of order.

## Original generator across both squares

We expanded the same comparison to the two 512 × 512 block squares in
[the terrain study](terrain-26.3.md). Each run generated 34 × 34 carved
previews, using the outer ring only for biome lookup. The inner 32 × 32
targets cover 100,663,296 blocks, 1,572,864 quart samples and 24,576
sections per seed. The table counts differences from the stock reference.

| Field | Seed 12345 | Seed 0 |
| --- | ---: | ---: |
| Block states | 284 in 166 chunks | 588 in 214 chunks |
| Quart biomes | 1 | 1 |
| Block-resolution biome lookups | 60 | 89 |
| Surface heights, each of the two surface maps | 15 | 105 |
| Floor heights, each of the two floor maps | 48 | 128 |
| Motion blocking heights, each variant | 15 | 105 |
| Postprocessing flags | 63 | 1 |
| Ordered section lists | 725 in 494 chunks | 327 in 210 chunks |
| Lists differing only in order | 553 | 282 |
| Missing repeated events | 3,347 | 509 |

The first block differences were deepslate becoming water at
(16142, −1, 16141) on seed 12345 and air becoming deepslate at
(−227, −33, −253) on seed zero. The baseline lost all 3,856 repeated
events. Even the correct set of positions cannot establish correct order.

### Two biome decisions

The original host and the stock report agreed on all 7,594 ordered
climate rows. A separate stock probe compared the six climate channels
at the two mismatching **quart coordinates**. Both point sampling and
volume sampling produced the same stock targets.

- Seed 12345 at (4095, −4, 4053) had stock humidity 0.201298 and host
  humidity 0.20130104. Java quantized the former to 2012. Frozen ocean
  and lush caves tied at squared distance 24,880,144. The preceding
  winner was frozen ocean. At 2013 the host instead preferred lush caves.
  Replacing just humidity and replaying the previous samples restored
  frozen ocean. A fresh cursor still chose lush caves on the tie.
- Seed zero at (16, 4, −46) had stock erosion −0.004894074 and host
  erosion −0.0049037826. The quantized values were −48 and −49.
  Correcting erosion alone switched the host from forest to sulfur
  caves, matching Java with either cursor history.

These locations account for all 149 different biome lookups. The
first affected 60 positions with no accompanying block differences.
The other 89 positions also differed in block state. This explains
the two biome decisions. Most block differences need separate analysis.

## Adapter checks

The [engine](engine.md) at `6b753349` generated each fresh input. The
adapter precomputed state and biome mappings, transposed each X-fastest
block and flag array to Rustolia's Y-fastest columns and retained the
24 ordered lists separately. These isolated checks used the baseline
Rustolia library and the engine compiled with the host JSON features.

All three selected targets matched, including every repeat. Both complete
512-block [terrain squares](terrain-26.3.md) also matched all 2,048 targets.
The adapter test compared 201,326,592 block states, the same number of
flags, 3,145,728 quart biome entries, 1,048,576 stored first-free heights
and all 101,733 ordered requests across the two squares. The adapter does
not store the engine's zoomed biome array or live heightmaps. Those are
checked separately in the engine suite.

Keep the terrain lists through decoration. Later writes may clear flags
for a replaced block. Prepend the original terrain requests before
feature requests, then suppress flag-based reconstruction. The host
owns activation and persistence.

## Integrated requests and restart

[Rustolia `a1cb444b`](https://github.com/RustoliaMC/Rustolia/tree/a1cb444bd97fc73e59bfb675df6ade6c93ed6cbf)
pins CrabGen `6b753349`. The server supplies a normal Overworld with
structures disabled. A worker fills immutable carved inputs using
CrabGen. Rustolia replays the overlapping biome features, promotes
the chunk, runs lighting, sends the packet and owns edits and storage.
This covers one type of fresh request. Structures, upgrades, blending,
custom generators and other presets still use the existing host paths.

The loopback [test](https://github.com/RustoliaMC/Rustolia/blob/a1cb444bd97fc73e59bfb675df6ade6c93ed6cbf/tests/crabgen_live.rs)
used the same player setup as the baseline. Its cold packet arrived
1.339 seconds after starting login. At the sample after delivery,
81 terrain inputs had completed with 3,268 ordered marks and 25
decoration outputs. Up to 12 workers computed terrain concurrently.
The owner changed air to a diamond block at (16392, 280, 16392).
The client crossed west in 884 ms and returned in 187 ms. The
checkpoint took 350 ms. After shutdown and restart, the edited packet
arrived in 1.214 seconds. Other missing neighbors still triggered work.
The region record, rejoined owner and final saved NBT agreed and
`level.dat` was unchanged.

In the first integrated capture the two packet payloads and four NBT
snapshots were byte-identical to the corresponding baseline files.
Both packet payloads were decoded independently at all 98,304 block
positions and 1,536 quart cells. They matched the resident chunks.
Only the marker changed on rejoin. The three client heights in this
column rose from 63 to 281. Sky light changed at 232 cells in the
column. Block light stayed unchanged.

### Overlap and parallel demand

Two plugin loads submitted by the same owner before activation, one
urgent, shared one 5 × 5 input window, 531 terrain marks and a single
decorated target. The callbacks observed the same published edit. A
separate queued producer was canceled before it ran. A neighbor request
with generation disabled missed and the stale handle rejected new work
after shutdown.

Nine plugin loads spanning four Anvil regions returned identical full
chunk compounds under both schedules. The target square covered chunks
1023 through 1025 on each axis. The overlapping 5 × 5 input windows
needed only 49 terrain computations for 1,673 ordered marks in each
world. Latency below is from submission to the owner callback.

| Requests in flight | Peak terrain workers | Total for nine | Median | 95th percentile |
| ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | 3.023 s | 309 ms | 1,127 ms |
| 9 | 9 | 1.168 s | 964 ms | 1,168 ms |

These are single Windows x86-64 trials on a Ryzen 7 5800X with 32 GiB,
Rust 1.100.1, release optimization level 1 and concurrent development
work. Nine samples make the nearest-rank 95th percentile the maximum.
Concurrent requests finished the batch earlier but had higher individual
latency. The target region's rolling measurements were 0.330–0.381 ms
per tick at the three cold-session samples. This is a short startup
observation. Sustained tick percentiles, an unrelated player's latency,
queue depths, cancellation during generation and stale holder replacement
remain part of the [live test plan](testing.md#live-generation-in-rustolia).

## Stopping a request and replacing an empty holder

Run the [two tests](https://github.com/RustoliaMC/Rustolia/blob/71562d8438e98c184d75eb83a43c666b868bbeed/tests/crabgen_live/running.rs)
with the same local inputs as the [player request](#integrated-requests-and-restart).

```powershell
cargo test --locked --release -p rustolia --test crabgen_live -- running:: --ignored --nocapture --test-threads=1
```

Both tests passed four consecutive times. Each checks that a worker
really started and the required terrain inputs were still incomplete.
On executor stop the current batch could finish and the callback
reported failure. The target was absent from the published world and
from the saved region. This test covers rejection before publication.
It does not require interrupting a worker mid-calculation.

The other case removed and recreated an empty holder during carving,
pinned an overlapping window one chunk east and withdrew the first pin.
An urgent request edited the shared target. The two 5 × 5 windows used
90 distinct carved inputs and returned 30 decorated columns. The edit
survived withdrawal of the last pin, holder retirement and shutdown.
The first request could finish its reservation. Replacing an already
populated holder and canceling a player lease during generation still
need separate checks.

## Compare the packet and owner with stock

Prepare the [two frozen saves](live-save-26.3.md) and the
[host inputs](https://github.com/RustoliaMC/Rustolia/blob/a1cb444bd97fc73e59bfb675df6ade6c93ed6cbf/CRABGEN.md).
In the Rustolia checkout, choose a new capture directory under `target/`.
Run the following in PowerShell and keep this shell open.

```powershell
$env:CRABGEN_CAPTURE_263 = Join-Path (Get-Location).Path 'target/first-263-capture'
cargo test --locked --release -p rustolia --test crabgen_live -- --ignored --nocapture --test-threads=1
```

Switch to the CrabGen checkout and run the
[comparison](../../test/vanilla/check_live263.py).

```powershell
.venv/Scripts/python.exe test/vanilla/check_live263.py --data test/runs/data-dev/26.3 --captured $env:CRABGEN_CAPTURE_263 --trials test/runs/live263/mounted-pilot
```

The test writes its packet payloads, owner and readback NBT locally.
The [protocol reader](../../test/vanilla/live263_packet.py) expects a
block-entity-free pilot. Missing inputs or a disagreement within the
host capture fail the audit. Read the JSON for differences with each
stock save. Counts compare only explicitly available light sections.
The marker intentionally changes one state on rejoin.

All six frozen saves from the [three trial pairs](live-save-26.3.md)
matched the pre-edit player packet at the pilot chunk on every block
state, quart biome, the 768 client height values and 16,384 sky and
12,288 block light values common to both formats. Areas without stock
light arrays remain unverified.

**Before activation support** the mounted chunk retained 30 requests at
29 positions and one immediate water tick. Stock had cleared the requests
and additionally scheduled a delay-five water tick at (16385, 22, 16397)
and eight delay-two gravel ticks. The waterlogged glow lichen was marked
twice. [Issue 194](https://github.com/RustoliaMC/CrabGen/issues/194) tracks the broader comparison.
The comparison cannot establish full save parity or matching execution of
scheduled ticks.

## Frozen player activation

The [host revision](https://github.com/RustoliaMC/Rustolia/blob/82e6d96a468148d8057eee80a338577676fedb70/CRABGEN.md)
pins the [queue planner](activation-26.3.md#in-memory-rust-plan).
It prepares replacements off the owner and validates all nine snapshot
identities for each eligible target before installing any result. Changes
stay within the inner 3 × 3 of an entirely new player or forced window.
The owner keeps the original snapshot and its marks if a required input
was already live, came from a previous save or has a pending writer.
Incomplete movement strips, ordinary plugin loads, columns needing block
changes and unknown callbacks remain outside this first path.

The frozen test creates a region handle using the weakest ticket, pauses
game elements and waits for a confirmed paused turn. The target must still
be inaccessible and generator counters unchanged. A real loopback player
then requests the window, receives the packet, edits the chunk, crosses
the west boundary and returns. The test saves, restarts and rejoins with
the region paused again. Set `CRABGEN_CAPTURE_263` as above. Run the same
audit three times with `--trials` set to `test/runs/live263/mounted-pilot`,
`test/runs/live263/full-one` and `test/runs/live263/full-pilot`.

All six stock comparisons at (1024, 1024) now agree on the empty marks
and both ordered queues. The original immediate water tick precedes the
delay-five water tick. The eight gravel ticks have delay two. Each tick
has normal priority. The packet, owner and file checks above also passed.
The one deliberate marker edit remains the only changed block on rejoin.

An ordinary player test retains the live clock. In a diagnostic run the
eight gravel entries were already absent when the player inspected the
chunk. A mounted Rustolia world can consume saved tick entries before
network delivery. Matching frozen queues does not verify execution of
the scheduled effects. This measurement is limited to one player target
in a normal Overworld with structures disabled.
See [the nine-chunk comparison](window-26.3.md) for the first wider
measurement with the same provider and control worlds. The
[paired delivery test](bubble-edge-26.3.md#player-delivery-and-restart)
checks cross-border callbacks directly on the second owner before and
after the player moves. The [larger comparison](square-26.3.md#linked-activation-across-fresh-owners)
uses two seeds and forced tickets.

## Trial chamber request

[Rustolia 5ab95967](https://github.com/RustoliaMC/Rustolia/commit/5ab959671ed5a62580364be1310b317815de3c2c)
uses the [CrabGen structure API](engine.md#generating-with-structure-starts)
for the normal Overworld with structures enabled. For each terrain
cache miss, it requests a 17 × 17 start window from its own 4,096-entry
owner cache. Requests share accepted starts and empty results. A terrain
worker uses the reference sampler only when all candidate traversal
orders give the same density. An ambiguity rejects the request. Rustolia
still plans placement, writes structure metadata and manages the live
world. The experiment tests this combined path.

Prepare the [stock start capture](structures-26.3.md), version data and
host registry, including the structure templates. This run used nine
locally generated structure snapshots from the stock 26.3 bundle, with
the other host snapshots in the usual registry directory. Keep all of
these files local. From the [isolated Rustolia checkout](https://github.com/RustoliaMC/Rustolia/blob/5ab95967/CRABGEN.md#trial-chamber-packet-and-restart)
set `$crabgen` to the CrabGen checkout and `$snapshots` to the directory
containing the host's `registry/` folder.

```powershell
$env:RUSTOLIA_DATA_DIR = $snapshots
$env:CRABGEN_DATA_263 = (Resolve-Path "$crabgen/test/runs/data-dev/26.3").Path
$env:CRABGEN_STRUCTURES_263 = (Resolve-Path "$crabgen/test/runs/live263/structures-repeat").Path
$env:CRABGEN_TRIAL_CAPTURE_263 = Join-Path (Resolve-Path target).Path "trial-$(New-Guid)"
cargo test --locked --release -p rustolia --test crabgen_live -- --ignored --exact trial::frozen_trial_chamber_reaches_player_and_survives_restart --nocapture
```

The frozen protocol 777 player joined chunk (1022, 1029) on seed 12345.
The first request began with zero generation counters. At delivery the
provider had computed 666 start owners, accepted five starts and produced
81 terrain inputs with 8,017 ordered marks. The decorator had returned
25 chunks and peak concurrent terrain work reached 12. Counts include
neighbor and speculative work. They can change with scheduling.

Both the initial and rejoin packets contained state 35519 at
(16361, −23, 16475), the north-facing inactive ominous vault. The owner
had a single vault record there with the ominous trial key and reward
loot table. Its complete decoded structure start with 256 children and
its references matched the stock capture. The player crossed the west
boundary and returned. A separate edit at Y 280 persisted on shutdown
and restart, with the same checked vault and structure fields.

The packet arrived in 9.152 seconds from a cold start and 8.676 seconds
after reopening. The two moves took 1.027 and 0.203 seconds. Region
samples over five seconds showed 19.98–20.02 ticks per second. These
figures include a local unoptimized host library and a paused game
clock. They establish neither a performance target nor full parity for
the contents of the decorated chunk.
