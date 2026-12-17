# Java 26.3 downward bubble-column activation

The [read-only activation probe](activation-26.3.md) stops at a genuine
write. This separate [Java diagnostic](../../test/vanilla/LiveBubble.java)
allows one kind of change in a private sparse map. A water source above
magma can become a downward bubble column. The probe uses stock methods
for propagation, shape callbacks and tick queues. It never changes a
world or runs a server.

## Reproduce the reference

Prepare the frozen pilot and offset saves, pinned JAR and 26.3 data cache
with reports as described in [activation](activation-26.3.md).
Add a frozen 512 × 512 reference centered on blocks (16384, 16384).
Run the first command only after accepting the
[Minecraft EULA](https://www.minecraft.net/eula). Each output path must
be new. Keep all reference data local.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --no-structures --difficulty easy --seed 12345 --center 16384 16384 --side 512 --processors 1 --modes frozen frozen --compare --out test/runs/live263/full-one --accept-eula
.\.venv\Scripts\python.exe test/vanilla/live263_bubble.py --square test/runs/live263/full-one/01-frozen --square test/runs/live263/full-one/02-frozen --out test/runs/live263/bubble
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_bubble.py -v
```

The [driver](../../test/vanilla/live263_bubble.py) uses the pre-activation
side of each of the six single-chunk comparisons. `--pilot` and `--offset`
override those frozen trial directories. It obtains each final observation
from an independent activated square. Repeat `--square` to require equality
with every supplied trial. With no such argument it uses
`test/runs/live263/full-one/01-frozen`. To repeat with two processors,
run the first command with `--processors 2` and a new directory, then
include its two trial paths in a fresh probe run. The probe itself uses
one reported processor and a 430 MiB JVM heap.

## State changes and pending work

For each marked source directly above magma, collect its vertical run
and all six face neighbors of every source from the pending input.
This extends the original one-block halo. The final save supplies
expectations only. Reads outside the supplied set fail.

The stock `BubbleColumnBlock.updateColumn` method requests writes with
flag 2. The adapter accepts identical states as a failed replacement
and stops upward propagation when the stock method does. For actual
replacements it requires full water to become a dragging bubble column,
checks that stock light properties and all six heightmap predicates
agree, and updates the private map before calling the following methods.

1. Run the old state's indirect shape updates.
2. Call the new state's `updateNeighbourShapes` with flags 2 and limit
   511, one below the initial recursion budget. Each immediate shape
   callback uses stock `NeighborUpdater.executeShapeUpdate`.
3. Run the new state's indirect shape updates.

The six adjacent blocks are visited west, east, north, south, down and
up. The callback direction points back to the changed cell. Water and
bubble neighbors each schedule water at delay 5, priority 0. Survival
checks on an existing bubble may read the block below it. The observed
supports remained valid. Shape callbacks that would mutate another
block, unsupported neighbors, unconfined flow and upward columns fail
the replay. Nested updates, chunk dirty tracking, client notifications,
concurrent edits and later simulation still need host handling. The
diagnostic assumes no other queued neighbor work. It does not invoke
the complete `ServerLevel.setBlock` path.

## Measured results

All trials used the normal Overworld, seed 12345, easy difficulty,
structures disabled and game time 1. Two one-processor and two
two-processor square saves agreed with all six sparse results, cleared
marks and both ordered tick queues. Repeating with the second western
pilot and the same eastern trial yielded byte-identical fixtures.
The separate read-only probe still emitted the original six fixtures,
including its unresolved case, byte for byte.

| Chunk | Marks | Sparse cells | Actual changes | Initial → final block ticks | Initial → final fluid ticks | Other block differences across the chunk |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1024, 1023 | 19 | 83 | 0 | 0 → 0 | 0 → 0 | 83 |
| 1024, 1024 | 30 | 127 | 0 | 0 → 8 | 1 → 2 | 25 |
| 1024, 1025 | 35 | 178 | 0 | 0 → 5 | 0 → 0 | 268 |
| 1026, 1023 | 27 | 140 | 5 | 0 → 0 | 0 → 19 | 2 |
| 1026, 1024 | 47 | 195 | 0 | 0 → 0 | 0 → 0 | 0 |
| 1026, 1025 | 0 | 0 | 0 | 0 → 0 | 1 → 1 | 0 |

The last column counts differing states outside the sparse comparison
among 98,304 decoded cells. The trials have different request histories.
All 1,536 quart biomes and saved heightmaps agreed per chunk. Some
other chunks had differences in stored light arrays. The bubble chunk
had identical light arrays and two diorite-to-andesite differences
outside the comparison. The probe checks the observed block inputs and
queues only.

In (1026, 1023), visits 25 and 26 in zero-based order changed five cells.
At X 16419, the first column at Z 16373 changed Y 31, 32 and 33 in order.
The second at Z 16374 changed Y 31 and 32. Both stopped under granite.
There were 242 reads, 34 attempted writes and 30 callbacks. The callbacks
visited 19 water sources, five existing bubbles, three granite blocks,
two magma blocks and one stone block. Of 24 water requests, zero-based
requests 13, 16, 18, 21 and 23 duplicated earlier keys. The resulting
19 entries matched stock in order, including all coordinates and delays.

The eastern single-chunk activated save also had 11 gravel ticks at Y 39.
Each was directly above a dirt-to-sand difference at Y 38, with six
additional sand differences at Y 37. The pending chunk contained no
marks at these gravel positions. None of the four square outcomes had
the extra sand or gravel ticks. The eastern observation remains a
separate negative control. The replay cannot attribute these differences
to the bubble transition or establish the precise decoration history.

## Fixture schema 2

Each `X.Z.json` includes the [schema 1 fields](activation-26.3.md#fixture-schema-1)
with `version` set to 2, `resolved` true and two added arrays.

| Field | Entry in event order |
| --- | --- |
| `changes` | `[visit, x, y, z, old_state_id, new_state_id, flags]` for each actual mutation |
| `callbacks` | `[visit, x, y, z, neighbor_state_id, direction, flags, limit]` for each neighbor at callback time |

The direction is lowercase. Every change has six consecutive callbacks.
`writes` includes identical replacements. `reads` preserves repeats and
`attempts` includes rejected duplicates. A missing input or failed
callback invalidates the entire probe. No fixture is emitted until all
requested comparisons pass.

## Rust transition

[`Rules::transition`](../../versions/java-26-3/src/activation/bubbles.rs)
uses a private set of positions already changed by this pass. Each
callback sees earlier downward columns while the caller's snapshot stays
unchanged. The result includes ordered before and after state IDs,
accepted tick requests and the total number of attempts. Every write
must stay off horizontal chunk edges so all scheduled neighbors still
belong to this column. Unknown callbacks, earlier unsupported columns,
missing inputs and invalid vertical continuations defer the entire plan.
The queue-only [`Rules::plan`](activation-26.3.md#in-memory-rust-plan)
continues to reject real changes.

The caller must validate the original states, queue identities and
neighborhood again at publication. Write the replacement states, update
the two queues and clear the marks in one operation. Preserve unrelated
NBT. Existing columns, upward flows, attachment changes and cross-chunk
writes need separate evidence.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_BUBBLE_263 = (Resolve-Path test/runs/live263/bubble).Path
cargo test --locked --release -p crabgen-java-26-3 --lib activation::tests::stock_bubbles -- --ignored
```

All six [Rust cases](../../versions/java-26-3/src/activation/tests.rs)
matched the sparse final states, reads, writes, changes, callback
directions, attempted ticks and both final queues, including all five
changes at (1026, 1023). Synthetic cases also cover negative coordinates,
existing pending keys, edge rejection and rollback after a later failure.
