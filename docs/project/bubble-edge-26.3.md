# Bubble callbacks across a Java 26.3 chunk boundary

A water source at (16591, −1, 16249) above magma grows a downward
bubble column on the last X coordinate of chunk (1036, 1015). The
first three replacements notify water in (1037, 1015). Queuing only
in the originating chunk loses three ticks. Processing the receiver
first places those ticks after its own waterlogged lichen updates.

## Capture and replay

Prepare [the 26.3 registry and reports](version-data.md) and the four
[structure-free frozen trials](square-26.3.md) at seed 12345. The
following additional trial requests one chunk centered two rows north
of the source, leaving the pair full with pending marks. Use new output
directories and only record EULA acceptance if authorized.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --seed 12345 --no-structures --difficulty easy --side 16 --center 16584 16216 --processors 1 --modes frozen --out test/runs/live263/edge-study/before --accept-eula
.\.venv\Scripts\python.exe test/vanilla/live263_edge.py
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_edge.py -v
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_EDGE_263 = (Resolve-Path test/runs/live263/edge-study/replay).Path
cargo test --locked -p crabgen-java-26-3 --lib activation::tests::edge::stock_edge -- --ignored
```

The [controller](../../test/vanilla/live263_edge.py) requires empty
initial queues and a matching seed, difficulty and game time. Pass
`--before` for another stopped input, repeat `--square` for explicit
reference trials and use `--out` for a fresh directory under
`test/runs/live263/edge-study`. The [Java probe](../../test/vanilla/LiveEdge.java)
uses stock update methods and tick containers in an isolated replay.
It packs the eastern queue, transfers changed overlapping cells and
restores that queue before the receiver's first mark. The controller
independently reconstructs this handoff and checks the resulting states
and ordered queues against each selected frozen save.

## Observations

At game time 1 both stopped chunks still held their marks. The two
input maps cover 1,141 unique positions with 75 overlapping positions.
Three of those overlaps changed before the receiver's first visit.

| Trace | Source | Receiver |
| --- | ---: | ---: |
| Marks | 209 | 172 |
| Sparse input cells | 672 | 544 |
| Neighbor reads | 1,729 | 1,387 |
| Attempted writes | 343 | 293 |
| Replacements | 7 | 0 |
| Immediate callbacks | 42 | 0 |
| Scheduling attempts | 80 | 30 |
| Accepted requests, including outward ticks | 40 | 3 |
| Final block ticks | 4 | 0 |
| Final fluid ticks | 33 | 6 |

Source mark 69 changed the three blocks at Y −1 through 1. Requests
1, 5 and 11 targeted water one block east, with delay 5 and priority
zero. The receiver's own three accepted requests followed them. Source
marks 185 and 186 revisited upper bubbles at Y 1 and 0. Both had a
downward bubble below. A repeated visit requests water on each face and
a block tick on the downward face. The two block ticks remained ordered
above the later gravel requests.

Two runs produced identical `edge.json` files. Schema 3 stores the
source and receiver [schema 2 traces](activation-bubble-26.3.md),
`receiver_before` for the original input, `order` for the visit sequence
and `crossings` for the zero-based outward attempt indices. The
[Rust replay](../../versions/java-26-3/src/activation/tests/edge.rs)
starts from the original pair and compares both traces, state maps,
accepted requests and queues. All four frozen saves matched the sampled
endpoints. This isolates one source-first order. Java restarts the
probe's per-column attempt index at handoff. The combined index is a
relative ordering in the Rust plan, without a claim about concurrent
server execution.

## Engine contract

[`Rules::transition_window`](../../versions/java-26-3/src/activation/window.rs)
accepts up to nine distinct columns within a 3 × 3 square, in the order
supplied by the host. A shared overlay and tick-key set span the visits.
Pass original pending keys from every destination. Route accepted ticks
by absolute block coordinates while preserving their relative order.
An edge change requires each face neighbor's column to be included.
A missing destination, stale snapshot or unsupported callback requires
retaining all original marks and queues. Commit the entire group together
after revalidating every dependency. The single-column API still rejects
bubble changes at the edge. The [host](rustolia-26.3.md) exercises the same
pair through a live connection.

## Player delivery and restart

Use the [isolated Rustolia setup](rustolia-26.3.md#integrated-requests-and-restart)
with the structure-free 26.3 binding. From that checkout, set an unused
capture path and run the test on its own.

```powershell
$env:CRABGEN_EDGE_CAPTURE_263 = Join-Path (Resolve-Path target).Path "edge-$(New-Guid)"
cargo test --locked --release -p rustolia --test crabgen_live -- --ignored --exact edge::frozen_edge_callbacks_survive_restart --nocapture
```

The player connected at (1036, 1015), crossed east and returned. The
packet contained all seven downward bubbles. The western owner had four
block ticks and 33 fluid ticks. The eastern owner had no block ticks
and six fluid ticks, with the three incoming requests first. The test
read the eastern owner directly on its tick thread and checked both
saved chunks after shutdown. The player rejoined with the edit intact
and the same queues. Both owners had empty postprocessing lists.
Simulation stayed frozen throughout. This verifies scheduling and
persistence, leaving execution of the scheduled ticks open.

The host joins fresh columns when a callback needs another writable
destination. It replays the group from the original images in X-fast
order. Publication requires the full read neighborhood and every
destination write guard. A previously visible chunk still only qualifies
for [queue changes](window-26.3.md#movement-into-a-retained-column).
The four stock controls agree on this pair. Other visit orders and
larger groups still need separate evidence.
