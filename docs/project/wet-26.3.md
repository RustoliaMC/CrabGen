# Java 26.3 activation beside wet glow lichen

[LiveWet](../../test/vanilla/LiveWet.java) exercises stock fluid and shape
callbacks on small, synthetic neighborhoods. It uses the immutable
[activation probe](activation-26.3.md) to check which pending marks can
clear without changing any blocks. This experiment runs without a server
or a world save. It does not establish how often these marks occur in a
generated world or when a live host processes them.

## Reproduce

Use Java 25, the [test Python environment](testing.md#set-up-the-python-tools),
the pinned local `test/vanilla/vanilla26.3server.jar` and a
[26.3 cache with reports](version-data.md) at `test/runs/data-dev/26.3`.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_wet.py
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_wet.py -v
```

The [driver](../../test/vanilla/live263_wet.py) verifies the JAR and cache,
compiles and runs the probe in a temporary directory, and checks all three
traces before creating the output. Each JVM uses one reported processor.
The probe has a 360 MiB heap limit. Use `--jar` and `--data` for other
locations and `--out` for a fresh directory under `test/runs/live263`.
Keep the fixtures local. The unit tests need neither Java nor local game
files.

## Results

The three files in `test/runs/live263/wet` use
[activation schema 1](activation-26.3.md#fixture-schema-1) with extra fields
`synthetic=true` and `case`. Each represents a separate input at chunk
(−1, −1). The fixtures use game time 1 and a nominal seed of 12345.
The probe does not generate terrain or draw from the seed. Unspecified
cells in each one-block halo are stone.

| File | Marks | Reads | Identical writes | Water requests | Accepted | Final water ticks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `wet.json` | 36 | 360 | 12 | 144 | 17 | 18 |
| `ground.json` | 15 | 111 | 3 | 18 | 3 | 3 |
| `snow.json` | 16 | 144 | 0 | 0 | 0 | 0 |

There were no block tick requests. The driver checks the complete
interleaving of reads, write attempts and scheduling calls per mark, then
compares the packed stock queues to an independently constructed order.
Initial and final states must match. A different state, an unhandled
callback, a missing neighbor or a possible flow prevents publication.

### Water and lichen

The first six pairs put water next to a waterlogged glow lichen in each
of the six directions. The next six pair two waterlogged lichens. The
probe visits the first cell, the second cell and the first cell again.
Horizontal pairs have support below and vertical pairs have support to
the west.

* Both blocks contain full source water. The probe checks the stock
  `FlowingFluid.canMaybePassThrough` predicate below, north, east, south
  and west, in that order. Each call rejected spread, including towards
  the wet lichen. The source above a mark is outside these five checks.
* A water block then reads below and at the mark, attempts to write
  unchanged water with flags 2 and reads above. Its bubble-column check
  ends without changing a block.
* Wet lichen follows the shape path. Each west, east, north, south, down
  and up neighbor read is immediately followed by a water tick request
  for the marked position with delay 5 and priority 0. All support faces
  survived. No water block replacement is attempted for wet lichen.
* The queue retains the first entry per fluid type and position. A
  preexisting water tick at (−9, −25, −8) with delay 10 stays first
  despite six requests with delay 5. The other 17 unique lichen positions
  contribute one tick each, in first-visit order.

### Ice, grass, sandstone and snow

The ground case places ordinary ice, grass with `snowy=false` or sandstone
below, above and east of confined source water. Each of the three
materials is also tested below a separate waterlogged lichen. The nine
marked ground blocks each read six neighbors without scheduling work.
The snow case tests layers 1 through 8 on grass with `snowy=true`.
The grass reads six neighbors. Each of the six snow shape checks also
reads the supporting block below, giving twelve reads per snow mark.

Separate Java controls check replacement states without applying them.
Grass below a snow layer becomes snowy. Snowy grass exposed to air loses
that property. Snow directly on ordinary ice and a one-face glow lichen
without its only support both return air. These outcomes require a
different transition and are excluded from the three successful traces.
The experiment cannot justify treating arbitrary attachments, supports,
open water or subsequent scheduled ticks as inert.

## Replay in Rust

After creating the traces, run the same three cases through
`crabgen_java_26_3::activation::Rules` with the matching block registry.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_WET_263 = (Resolve-Path test/runs/live263/wet).Path
cargo test --locked --release -p crabgen-java-26-3 --lib stock_wet_and_ground -- --ignored
```

The Rust replay matched the reads, unchanged states and tick requests in
the table. It adds 17 new water ticks for the wet case and three for the
ground case. The host keeps the existing tick in its original position.
The planner defers a whole input when a grass property must change, a snow
layer lacks confirmed snowy grass below, or a fluid could spread. These
checks exercise individual callbacks. Compare the [frozen owner
square](square-26.3.md) separately for coverage in generated terrain.
