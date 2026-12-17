# Java 26.3 brown mushroom placement and light

At (16404, 65, 16393), the frozen stock Overworld contains air above
packed ice. A second stock observation two chunks from its load request
also contains air there with no pending mark at this position. Both have
sky light 15 and block light 0. They establish that this particular
difference can already exist before activation. They cannot tell us which
light layers were visible while decorating.

## Reproduce the observation

Use Java 25, the pinned server JAR, the [Python environment](testing.md#set-up-the-python-tools)
and a [prepared 26.3 cache with reports](version-data.md). Generate the
[full-one frozen square](activation-bubble-26.3.md#reproduce-the-reference)
and the [west single-chunk trial](activation-bubble-26.3.md#nine-comparisons-with-the-activated-pilot).
These trials use seed 12345, the normal Overworld, easy difficulty and
structures disabled. Use new output paths and keep all captures local.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263.py --cases square --out test/runs/live263/mushroom-terrain --data test/runs/data-dev/26.3
.\.venv\Scripts\python.exe test/vanilla/live263_mushroom.py --square test/runs/live263/full-one/01-frozen --pending test/runs/live263/activation-dev/west/01-frozen --terrain test/runs/live263/mushroom-terrain --scan
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_mushroom.py -v
```

An existing `live263.py` capture with the `square` case also works. The
[driver](../../test/vanilla/live263_mushroom.py) only needs the pinned
cache, JAR and full square for its shorter default run. Omitting
`--pending` or `--terrain` skips that independent cross-check. Omitting
`--scan` selects two recorded mushrooms in addition to the four air
sites. The [probe](../../test/vanilla/LiveMushroom.java) runs in a private
directory with one reported processor and a 430 MiB JVM heap. It reads
saved inputs, never starts a server and never changes the saves.

## Seeded feature

The probe builds the stock placed-feature order from the vanilla Overworld
biome source. It calls `FeaturePlacer.placeWithBiomeCheck` for
`minecraft:brown_mushroom_normal` at chunk (1025, 1024), step 9, index 76.
The decoration seed is −5742252937782009463. The rarity and biome filters
pass. The motion-blocking height gives the origin (16400, 63, 16392)
in deep frozen ocean. Of 96 offsets, 56 reach the brightness check.
The target is offset 92 and check 53, counting from one.

All 1,800 input states in the 15 × 15 × 8 candidate and support volume
agree between the [terrain capture](terrain-26.3.md) and the stopped
square. All 256 quart cells in the four supplied sections, the origin
height and the zoomed biome at the origin also agree. The replay isolates
one slot. It cannot reconstruct intervening writes by other features.

| Light input | Initial raw | Queued raw | Visible raw | Feature writes |
| --- | ---: | ---: | ---: | --- |
| Empty Overworld engine | 15 | 15 | 15 | None |
| Nonempty west section only | 15 | 15 | 0 | One brown mushroom at the target |
| Saved section layers | 15 | 15 | 15 | None |

Each case starts with a fresh stock `LevelLightEngine` with block and sky
light enabled. The world adapter verifies by reflection that
`WorldGenRegion` inherits the same default `getRawBrightness` method as
the proxy, then calls that method with sky subtraction 0. Stored section
arrays are supplied through `queueSectionData`. The west control only
calls `updateSectionStatus` with nonempty section (1024, 3, 1024). It
introduces no dark layer explicitly. The queued column measures the
target before `runLightUpdates`, the visible column after publication.
The disabled target column can acquire a blank layer through its
neighbor. No chunk propagation, light sources or scheduled ticks are
supplied or accepted by the adapter.

The stock generation status graph puts `INITIALIZE_LIGHT` after
`FEATURES` for the owner. A neighbor can reach `INITIALIZE_LIGHT` while
the owner has reached only `TERRAIN`. Its section bookkeeping can
therefore matter during the owner's step 9. The west case demonstrates
a possible lighting input to the placement callback. It does not
establish that the stock scheduler published that state during a
particular generation run. Final saved light alone cannot decide the
original placement. The seeded write uses flags 2 and returns its own
position from `getPostProcessPos`. The adapter records that mark without
emulating the complete region write path.

## Placement and forced shape controls

The probe places a mushroom in a temporary air cell via
`SimpleBlockFeature`. A second, independent control installs the mushroom
even after rejected placement and calls `Block.updateFromNeighbourShapes`.
A real rejected placement produces no mark or later survival callback.
The forced shape result is a returned block state. The probe does not
apply a level write, drops or neighbor notifications.

With saved target light, placement reads the support and brightness once
and rejects the candidate. The forced shape call visits west first, reads
the support and brightness, and returns air for that side. East, north,
south, down and up still receive neighbor reads with air as the current
state. Over dim packed ice at (16410, 65, 16389), raw 0, placement succeeds
and all six shape checks retain the mushroom. No tick was scheduled.

The full scan exercised 31 real sites twice, plus 128 synthetic controls
for 190 placement and shape comparisons. The controls vary sky and block
light independently from 0 through 15. Packed ice and stone accept
brightness 0 through 12. Podzol accepts every value without reading
light. Ice rejects every value. Among the 27 recorded mushrooms,
26 brown mushrooms on grass survived the saved-light replay at brightness
10 through 12. A red mushroom on a horizontal spruce log at
(16162, 70, 16350) failed the forced check at 15. Presence in a save
does not identify the original decorator or imply a survival check ran.

## Fixture

The driver writes `test/runs/live263/mushroom/mushroom.json` in a new
directory, configurable with `--out`. Version 1 carries DataVersion 5023,
the two optional verification flags, sparse inputs, three seeded attempt
traces and the site cases. Section light layers are base64-encoded packed
nibbles with the low nibble first. Each event records the call, absolute
block coordinates and value. A state read or write carries the numeric
block state ID, a mark carries the write flags and a raw read carries
brightness. The slot seed in each attempt is the decoration seed before
`setFeatureSeed`. The validator checks ordered candidates, reads, marks,
writes, survival results and forced shape order. Probe failure or a
mismatched reference prevents fixture publication.

## Rust survival check

After the probe succeeds, run

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_MUSHROOM_263 = (Resolve-Path test/runs/live263/mushroom).Path
cargo test --locked --release -p crabgen-java-26-3 --lib stock_mushrooms -- --ignored
```

[`Rules::transition_with_light`](../../versions/java-26-3/src/activation/mushrooms.rs)
uses a caller-supplied raw light sample from the same immutable neighborhood
as the block states. The caller must revalidate both before publishing.
Only marked mushrooms receive this check. A failed check replaces the
mushroom with air. Later visits see air, including a second visit to the
same position. The plan contains no drops, notifications or tick requests
from this replacement. Unknown support, missing light, invalid brightness
or incomplete neighbor states defer the entire plan. The older
interfaces without lighting still reject marked mushrooms.

The [Rust replay](../../versions/java-26-3/src/activation/mushrooms/tests.rs)
matched all 190 survival results and all three seeded decisions at the
target. With the recorded support and otherwise inert neighbors, 111
mushrooms survived, 74 interior and five edge removals produced air. These are forced shape tests. They do not reproduce the
scheduling of initial light publication.

## Edge control

The [edge probe](../../test/vanilla/live263_mushroom_edge.py) inserts a
brown mushroom at (16159, 69, 16537), on the east edge of (1009, 1033).
It uses the saved light and grass from the structure-free seed 12345
[square](square-26.3.md), where that position holds air. It reuses the
stock shape methods, checks the Java update flags and compares brightness
13 and 12. These are forced inputs.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_mushroom_edge.py --out test/runs/live263/mushroom-edge/replay
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_MUSHROOM_EDGE_263 = (Resolve-Path test/runs/live263/mushroom-edge/replay).Path
cargo test --locked -p crabgen-java-26-3 --lib stock_mushroom_edge -- --ignored
```

The mushroom became air at brightness 13 and survived at 12. Both
cases read the eastern neighbor across the border. The replacement
flags are 276, including the known-shape bit. No recursive shape or
direct neighbor update runs. The [Rust plan](../../versions/java-26-3/src/activation/mushrooms.rs)
can therefore remove a marked edge mushroom within the original owner.
The host still needs valid light and height data and must recheck the
full read set before publication.

Use `--owner` with the [earlier owner capture](square-26.3.md) for an
optional input check. It had one mark in section 4 at offset 2399.
Its mushroom, six neighbors and both queues matched the forced input,
including 257 block ticks and no fluid ticks. In a separate frozen
16-block trial centered at (16184, 16536), seed 12345, one processor,
easy, structures off, the distance-two chunk held snow and snowy grass,
raw brightness 15 and no marks. Pass that stopped trial as `--pending`
to record the different placement history. It cannot establish that
vanilla removed a naturally occurring mushroom at this coordinate.

## Mushroom attempts before snow in the spruce window

The [spruce order replay](square-26.3.md#replay-with-the-shared-host-window)
retained 35 brown mushrooms on grass where each corresponding single-ticket
save had snow or air. These include the earlier edge control at
(16159, 69, 16537). The edge test established what can happen to one
marked mushroom during activation. It cannot establish whether the
earlier feature wrote a mushroom in each of these histories.

Use the same verified spruce recordings, the pre-activation Rustolia
captures and the four structure-free [frozen squares](square-26.3.md).
The [checker](../../test/vanilla/live263_spruce.py) revalidates both
recordings, compares 25 columns per traversal and follows the **same**
35 positions through the four independent saves. Point `--two` to
the two-processor pair and `--one` to the single-processor pair if
using different locations. The checker targets these specific retained
differences. A new traversal can require a separate characterization.

```powershell
.venv/Scripts/python.exe -B test/vanilla/live263_spruce.py --host $env:CRABGEN_SPRUCE_CAPTURE_263
.venv/Scripts/python.exe -B -m unittest discover -s test/vanilla -p test_live263_spruce.py -v
```

The placement graph put `brown_mushroom_taiga` at step 9, slot 83.
The later freeze pass runs at step 10. The checker reproduces the
rarity and horizontal draws, uses each saved `MOTION_BLOCKING` height
as a candidate Y and compares all 96 offset attempts per source.

| Source | Visit ranks | Candidate origin | Matching positions |
| --- | --- | --- | ---: |
| (1010, 1033) | 2 and 2 | (16166, 69, 16535) | 21 |
| (1013, 1031) | 12 and 9 | (16211, 69, 16505) | 14 |

Each position matched the candidate offsets of exactly one of these
sources. Each had grass beneath it in the host capture. In both
recordings no neighboring light initialization had finished before
either visit began. Two initializations overlapped the second visit
and none overlapped the first. The 19 exposed positions all had saved
brightness 15, a snow layer and snowy grass. The other 16 had spruce
leaves above them and ended in air. Six of these had saved brightness
10–12 and ten had 13–14.

| Stock requests | Snow | Air | Brown mushrooms |
| --- | ---: | ---: | ---: |
| Single ticket, each recording | 19 | 16 | 0 |
| Single-processor square, each recording | 16 | 19 | 0 |
| Two-processor square, first recording | 0 | 29 | 6 |
| Two-processor square, second recording | 16 | 19 | 0 |

The six retained mushrooms occupied precisely the six dimmer air
positions in the single-ticket saves. None of the six saves retained
a postprocessing mark at any of the 35 positions. The saved heights
and light are final observations. JFR does not show individual feature
callbacks or publication of light sections. Keep [placement-time
visibility](https://github.com/RustoliaMC/CrabGen/issues/228) open.
Neither unconditional rejection nor a final-light survival test alone
explains these results.
