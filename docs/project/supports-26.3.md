# Java 26.3 solid supports and confined lava

[LiveSupports](../../test/vanilla/LiveSupports.java) tests pending block
updates on 30 specific solid states and on full lava sources. It uses
stock Java 26.3 classes, registry entries and tags in synthetic
neighborhoods. It runs without a server or a world save.

## Reproduce

Use Java 25, the [test Python environment](testing.md#set-up-the-python-tools),
the pinned local `test/vanilla/vanilla26.3server.jar` and the
[verified cache with reports](version-data.md) at `test/runs/data-dev/26.3`.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_supports.py
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_supports.py -v
```

The [driver](../../test/vanilla/live263_supports.py) verifies both inputs
and uses a temporary directory inside `test/runs/live263/supports` for
the JARs, compilation and traces. It runs the compiler and probe in
sequence with one reported processor each and respective heap limits
of 160 and 360 MiB. Keep generated files private. For another run choose
a new or empty directory such as `--out test/runs/live263/supports/repeat`.
The unit tests use synthetic IDs and need no game files.

## Completed cases

The two positive files use [activation schema 1](activation-26.3.md#fixture-schema-1)
with extra fields `case` and `synthetic=true`. Each describes an independent
chunk at (−1, −1) with nominal seed 12345 and game time 1. No terrain is
generated. Positions use absolute block coordinates. All observed states
must match before and after. The two fixtures start with empty queues.

| Output | Marks | Reads | Unchanged writes | Tick requests | Final fluid ticks |
| --- | ---: | ---: | ---: | ---: | ---: |
| `supports.json` | 240 | 2,400 | 30 | 1,080 | 180 |
| `lava.json` | 48 | 240 | 0 | 0 | 0 |

Every tested support had an empty fluid state, a full collision cube
and an unchanged result from `Block.updateFromNeighbourShapes`. No
support scheduled a block tick. The inventory covers all 20 ore states
in the pinned report and ten additional candidates.

| Group | Tested states |
| --- | --- |
| Ordinary and deepslate ores | Coal, copper, diamond, emerald, gold, iron and lapis, plus both lit and unlit redstone in each family |
| Other ores | Nether gold and Nether quartz |
| Other blocks | Moss block, smooth basalt, calcite, amethyst block, budding amethyst, sulfur and cinnabar |
| Spruce log | X, Y and Z axes |

In `supports.json` each candidate is marked once. A separate marked water
source has that candidate on every face. Six marked waterlogged glow
lichens surround the original candidate, each with one attachment to the
candidate. All six retained their attachment. The probe checks the
[ordered water and lichen callbacks](wet-26.3.md) including the unchanged
water write with flags 2. Each lichen made six requests at delay 5
and priority 0. The stock queue retained the first request at each
position. The driver compares every read and request in order, then
checks the packed queue.

## What confined lava means here

The probe follows the source-only branch of `FlowingFluid.tick`.
It checks a full default lava source against the actual
`FlowingFluid.canMaybePassThrough` predicate below, north, east, south and
west. The horizontal order comes from `Direction.Plane.HORIZONTAL`.
If all five checks return false, the fluid needs no new-liquid calculation
or placement. The separate `LiquidBlock.tick` gate
`shouldBubbleColumnOccupy` must also return false. The stock fluid tag
for that check excludes lava. The probe rejects additional world lookups.

All 30 candidate enclosures passed. Six more cases put two adjacent
sources in stone, one pair per direction. The first position, its
neighbor and the first position again are marked in order. Every visit
needed five reads. An upper neighbor is outside the spread checks.
No lava mark requested a write or tick.

This is a bounded replay of the stock predicates. It stops before any
operation that would require a mutable level. It does not test the later
random ticks of lava, ores or budding amethyst, ignition, flowing-fluid
evolution or contact reactions. The results apply to these states in
these callbacks. A full collision cube by itself does not establish that
a block lacks other effects.

## Negative controls

`lava-controls.json` has a separate diagnostic format with `version=1`,
`data_version=5023`, `chunk=[-1,-1]`, `synthetic=true` and a `controls`
array. Every control has a `case`, `reason`, `resolved=false`, 24 section
lists in `marks`, initial `cells` as `[x,y,z,state_id]` and the ordered
successful neighbor `reads` as `[x,y,z]`. The single mark is at
(−8, −60, −8). A missing lookup is absent from both arrays. There is no
completed plan or final queue in this format.

| Reason | Cases | Required stop |
| --- | ---: | --- |
| `flowing` | 2 | A lava center at level 1 or 8 is not a source. Stop before reading neighbors. |
| `open` | 20 | Air, source water, level 1 lava or level 8 lava on each spread face makes the stock predicate return true. Stop at that face. |
| `missing` | 5 | The input omits one spread face. Stop before evaluating its predicate. |

An open face requires further stock decisions. It does not prove a
particular replacement. In all 27 cases the caller must preserve the
original marks, states and queues until it can evaluate the full path.

## Check the Rust planner

Once the files exist, point the test at the verified registry and traces.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_SUPPORTS_263 = (Resolve-Path test/runs/live263/supports).Path
cargo test --locked --release -p crabgen-java-26-3 --lib stock_supports_and_lava -- --ignored
```

The [Rust replay](../../versions/java-26-3/src/activation/tests/supports.rs)
matched both positive traces including the 180 water additions and empty
lava queues. The 27 rejected cases stopped at the same read as the probe.
A missing cell returns `Missing`, while an open face or flowing center
returns `Deferred`. The planner keeps water and lava confinement separate.
Use the [square comparison](square-26.3.md) for generated neighborhoods.
