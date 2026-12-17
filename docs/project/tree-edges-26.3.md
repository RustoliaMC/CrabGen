# Java 26.3 tree edges and proto ticks

[LiveTreeEdges](../../test/vanilla/LiveTreeEdges.java) runs the stock
`StructureTemplate.updateShapeAtEdge` callback used by `TreeFeature` after
leaf distances have been computed. It tests scheduling during generation,
before [full-chunk activation](activation-26.3.md). The inputs are synthetic
block neighborhoods. The probe never starts a server, loads a save or runs
a game tick.

## Reproduce

Use Java 25, the [test Python environment](testing.md#set-up-the-python-tools)
and the pinned `test/vanilla/vanilla26.3server.jar`. The
[driver](../../test/vanilla/live263_tree_edges.py) checks both JAR digests,
uses only the bundled libraries, and compiles and runs the probe sequentially.
Each JVM reports one processor and has a 164 MiB heap limit. Each capture
needs a fresh output directory under `test/runs/live263/tree-edges`.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_tree_edges.py
.\.venv\Scripts\python.exe test/vanilla/live263_tree_edges.py --verify
.\.venv\Scripts\python.exe test/vanilla/live263_tree_edges.py --out test/runs/live263/tree-edges/repeat
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_tree_edges.py -v
```

The first command creates `stock/scenes.json`, `stock/traces.json` and
`stock/summary.json` in that tree. Use `--jar` for a different location of
the same pinned bundle. Verification replays the expected call sequences,
queues and fingerprints without Java. The [unit tests](../../test/vanilla/test_live263_tree_edges.py)
use the recorded trace digest and require no game files.

## What the trace checks

The probe loads the vanilla block and fluid tags. A small level adapter
supplies the chosen cells, game time 731, a monotonic sub-tick counter,
the default environment attributes and a random source seeded with 12345.
It rejects reads beyond the halo, writes, and unsupported level interactions.
The two root controls also invoke stock `TreeFeature.updateLeaves` with
one trunk position and a separate root directly below it. Other cases
supply the occupied voxel shape directly.

The edge call uses flags 3. For each exposed face the level records both
block reads, then a random-source lookup immediately before each side's
shape callback. The occupied side goes first. A single voxel visits north,
south, down, up, west and east in order. The irregular canopy also checks
the X/Y/Z, Z/X/Y and Y/Z/X scan orders, with the last axis varying fastest.
An internal face between two occupied voxels produces no calls.

Each `block` or `fluid` row in `traces.json` contains the queue kind,
absolute X/Y/Z, registry ID, requested delay, priority, sub-tick order
and queue count increase. Zero increase means an existing request won.
The adapter calls the real scheduling defaults and `WorldGenTickAccess`
routes requests to stock `ProtoChunkTicks` instances by chunk and queue.
Packed rows contain X/Y/Z, ID, saved delay and priority. Negative positions
use floor division by 16. The probe checks that packing, loading and
conversion through `LevelChunkTicks.unpack` preserve all rows in order.

## Observations

Two independent runs on 26.3, data version 5023, produced byte-identical
files. The SHA-256 of `traces.json` was
`4b4471cd7ce25d9f082903d01d7d27e4901e45ba867e3d1ff8d34f57a3de342f`.
The 27 cases covered 194 exposed faces and 388 callbacks. Of 248 tick
requests, five were deliberately queued before the repeated shape control.
The proto queues retained 38 block and 38 fluid entries.

| Control | Observed requests before proto conversion |
| --- | --- |
| Leaves against logs | A distance-one leaf facing a block tagged `prevents_nearby_leaf_decay` skips its leaf tick. Distances 2–7 request a block tick with delay 1. |
| Waterlogged leaves | Water with delay 5 precedes the leaf request, even when a leaf tick is suppressed. |
| Sand, red sand and gravel | Each exposed side requests its own block type with delay 2. A gravel cell touching two occupied voxels keeps one tick. |
| Flowing liquid | Either neighbor being a source is sufficient. Each liquid requests its own fluid ID, including `flowing_water` or `flowing_lava`. The default delays are 5 for water and 30 for lava. Two flowing states without a source make no request. |
| Mangrove roots | The wet root below a log requests water on all five exposed faces. One entry survives. The dry control has none. An outside wet root receives the reverse callback too. |
| Bubble supports | Source water above magma or soul sand requests both a fluid tick with delay 5 and a **block** tick for `minecraft:water` with delay 20. |

New proto entries have delay zero. Their first priority and insertion order
survive. The same position may have different registry IDs in one queue and
may occur independently in both queues. In `two_passes`, a prior spruce
leaf request at priority −1 survives a later request at priority 1. An oak
leaf at the same position survives as a separate entry. A second traversal
adds no entries. At that same position the fluid queue preserves flowing
water before source water.

These controls distinguish a waterlogged mangrove root from an inert
neighbor and a water block tick from its fluid tick. The latter pair is a
synthetic boundary condition. This experiment does not establish how often
it occurs in natural tree shapes. Tree placement, callbacks which replace
blocks, fluid spreading, later tick execution and live save parity require
separate evidence.
