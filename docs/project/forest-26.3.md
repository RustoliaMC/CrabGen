# Forest placement across a Java 26.3 chunk boundary

A tree started in one chunk can scatter leaf litter into another.
That write changes the next planting decision even when both sources
start from the same seed. This check separates placement order from
[leaf update order](tree-edges-26.3.md) and game ticks.

## Reproduce

Use the [Python test environment](testing.md#set-up-the-python-tools),
Java 25, the pinned 26.3 server bundle, the matching cache and the
[seed-zero terrain capture](terrain-26.3.md). Run from the CrabGen root.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_forest.py --out test/runs/live263/forest/stock
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_forest.py -v
```

For comparison with the [two seed-zero saves](square-26.3.md#a-second-seed-across-the-origin),
set `$owner` to the matching 32 × 32 directory of Rustolia owner snapshots.
The comparison can read a previous capture without running Java again.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_forest.py --verify --out test/runs/live263/forest/stock --owner $owner --stock test/runs/live263/full-zero/01-frozen test/runs/live263/full-zero/02-frozen
```

The [driver](../../test/vanilla/live263_forest.py) only creates a new
subdirectory under `test/runs/live263/forest`. The [probe](../../test/vanilla/LiveForest.java)
runs the stock feature sorter and feature placer in one JVM. An adapter
exposes block, heightmap, biome and random access over real protochunks.
It records writes and tick requests without running a server, executing
ticks or generating unrelated features. Keep the local records out of Git.

## Source order

The feature is `minecraft:trees_birch_and_oak_leaf_litter`, index 28 of
step 9. The northern source is (3, −15) and the southern source is
(3, −14). Each control starts again from 12 normal Overworld columns,
X 2 through 4 and Z −16 through −13. All three sets matched the seed-zero
terrain capture on blocks, biomes, zoomed biomes, update flags, heights
and ordered marks. Each source can access only its own 3 × 3 window.

| Source order | Feature random draws, by source | First southern root | Second southern root | Northern root |
| --- | --- | --- | --- | --- |
| South | 3,944 | Four logs | Air | Litter |
| North, south | 4,732 then 3,952 | Litter | Six logs | Five logs |
| South, north | 3,944 then 5,499 | Four logs | Air | Litter |

The draw count starts after setting each feature seed. The separate
region random source is tracked independently.

1. When north runs first, draw 3,156 places an oak log at (55, 78, −225).
   Draw 3,865 writes litter to (57, 78, −223) in the southern chunk.
2. South reaches (57, 78, −223) at draw 3. Its ocean floor is still 78,
   but the surface is 79. The zero-depth filter rejects the candidate
   before the biome lookup. The next pair of coordinates reaches
   (62, 79, −215) at draw 5. Draw 11 places the first log there.
3. With south first, both heights at the first site are 78. The biome
   lookup returns forest and draw 9 places an oak. When north runs last
   its own candidate at (55, 78, −225) sees a surface of 80.

Both frozen saves matched the north-first result at the three root
sites. They also matched the six logs, 47 local and nine eastern leaf
positions and 30 litter states of the second southern tree. The leaf
comparison checks species. Log and litter comparisons retain the full
block state. The final saves do not record a complete source order.
Other feature slots or earlier neighbors may produce the same result.

## Host comparison

The [linked activation capture](square-26.3.md#linked-activation-across-fresh-owners)
had all four logs and all 48 local leaves of the first southern oak, but
none of its eight northern leaves. At the second site, it had none of
the six logs or the 47 local leaves, yet all nine eastern leaves were
present. The northern root had litter state 33702. Neither isolated
order explains that combination.

A [separate host test](https://github.com/RustoliaMC/Rustolia/blob/da177ffc54a8f86675530d2113f8749b94e92a9c/src/generation/crabgen/shadow/history.rs)
on the same 12 pre-feature inputs selected only
this slot. It matched all three draw sequences, the initial candidate
heights, the sampled root states and the log heights. Repeat stock
captures produced identical traces. This narrows the discrepancy to
how earlier placements reach each target in the full run. Track the
[remaining work](https://github.com/RustoliaMC/CrabGen/issues/208)
on shared source histories, retries and ordering.

## A second tree in a complete decoration pass

A seed-zero birch rooted at (34, 89, −176) crosses the edge between
chunks (2, −11) and (2, −12). Both frozen saves have five logs and a
northern birch leaf at distance one. The [host control](https://github.com/RustoliaMC/Rustolia/blob/da177ffc54a8f86675530d2113f8749b94e92a9c/CRABGEN.md#adjacent-tree-histories)
replays all registered structure-free features at the two targets.
It checks grass at Y 88 with air above before placement. Both source
histories chose X 34 and Z −176 on draw 3 of slot 9:28.

The northern 5 × 5 input window saw an ocean floor and surface of 89.
The southern 5 × 5 input window saw 94 for both after earlier feature
writes. The northern result contained the tree, the southern result
had no birch logs. Combining the northern leaf with the independently
computed southern column produced an incomplete tree. A shared 5 × 6
history produced all five logs and the northern leaf on both runs.
Unlike the separate oak control, the birch discrepancy affects both
heights. No stock source order is inferred from these saved positions.

## Ordered tree tick evidence

The same verification command also emits `tick_runs`. Compare the first
request for each block ID and absolute position with the unfiltered
saved queue of the receiving chunk. The report retains the request delay
and saved delay and priority separately. Its ranges are zero-based and
exclude the upper endpoint. The longest contiguous run can come from a
single source. A separate measurement requires the run to cross from one
source to the next.

Both frozen seed-zero squares preserved a run of 188 keys in chunk
(3, −14) for the north-first experiment. The first 18 came from the
northern source and the following 170 from the southern source. The
requested delay was 1 and the saves held delay 0 at normal priority.
The northern owner (3, −15) had a two-source run of 82 keys. Neither
the reverse order nor the single-source control produced such a run.
The [previous host square](square-26.3.md#linked-activation-across-fresh-owners)
also lacked a matching two-source run. This evidence distinguishes
the two histories locally. Other sources can interleave their writes.
The [single-ticket recordings](feature-order-26.3.md) capture the opposite
order for this same pair and an independent two-source tick match.
