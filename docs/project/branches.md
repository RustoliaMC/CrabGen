# Nested placements and feature dispatch in Java Edition 26.4

[Branches](../../versions/java-26-4/src/branches.rs) resolves every configured
feature reachable from the normal Overworld's 197 [placement chains](decoration.md).
At run time it handles six kinds of dispatch and calls a supplied function
for each terminal algorithm.

## Inventory

The pinned data has 148 distinct configured roots. Counting descendants
gives 291 configured nodes, including 203 named and 88 inline definitions.
There are 164 additional placed features, including 39 named and 125 inline.
A named resource keeps its namespaced ID even when shared across parents.
An inline node gets its parent's ID plus a field path such as
`minecraft:ice_cave_ore_coal#/features/0/feature`. These local paths let
the loader distinguish inline algorithms with unrelated parameters.

| Dispatch type | Nodes | Behavior |
| --- | ---: | --- |
| `random_selector` | 21 | Draw a float per candidate until one passes. Use the default if all miss. A failed placement ends the attempt. |
| `simple_random_selector` | 5 | Choose one entry by bounded integer index. |
| `random_boolean_selector` | 2 | Draw a boolean and place one of two children. |
| `weighted_random_selector` | 7 | Draw one integer below the total weight and select by cumulative weight. |
| `sequence` | 19 | Visit in order and stop on the first false result. |
| `overlay` | 7 | Visit all children in order. Return true if any succeeded. |

58 top-level slots lead to these dispatchers. Among the 230 terminal
definitions are 26 inline ore configurations across 13 ice cave ore
sequences. All 36 top-level `patch_*` slots use count and offset modifiers
directly in their placement chains. They invoke `simple_block` in 30 cases
and `block_column` in six.

The nested chains contain 72 block predicate filters, 28 offsets, 11
environment scans, ten random chances, nine counts, five cuboids and two
randomly selected offsets. The [cuboid implementation](../../versions/java-26-4/src/decoration/modifiers/nested.rs)
draws the Y, X and Z sizes in that order. It walks the six open faces
with Z varying fastest, leaving edges, corners and the interior untouched.
Only the stock combinations of these modifiers are supported.

## Integration

Construct `Modifiers::with_blocks(&data, &blocks)` and then
`Branches::load(&data, &blocks, &modifiers)` once per verified data cache.
The immutable catalog exposes `configured()`, `placed_ids()` and
`terminals()` in stable ID order. Resolve terminal parameters from each
`Terminal::definition` once during setup.

Call `branches.visit(&modifiers, world, id, at, random, callback)` from
the [top-level modifier traversal](decoration.md#traversing-placement-modifiers)
with its configured ID, absolute block X, Y, Z and current counted stream.
The callback receives the mutable world, a terminal, the current block
position and the same random stream. Return the actual placement result.
The graph walks children depth first. Each write and draw affects later
visits, including later predicates in the same chain.

Root systems, coral trees, coral claws and both vegetation patch variants
depend on their parent algorithm to determine placement positions.
Their `Terminal::child` holds the nested placement ID to pass to
`branches.visit_placed` when the algorithm calls for it. Entering a
child keeps the current stream. A nested biome filter is invalid because
there is no top-level feature reference in that context.

The compiler rejects cycles encountered while resolving named resources
and caps the active stack at 16 configured nodes. It validates lists,
weights, probabilities and nested modifier shapes. A callback or traversal
error propagates immediately. Discard any pending mutations from an
aborted generation attempt before retrying.

## Ancient city placement

Call `branches.with_ancient_city(&data, &blocks)` to include the city's
named sculk placement. It shares the [patch algorithm](multiface.md#sculk-patches)
with deep dark biome decoration and has an additional catalyst and shrieker
overlay. Pass the structure's current stream through the placement and
back to the next piece. The world generator chains both pool extensions.
The inventories below describe the settlement extension alone.

## Settlement placements

Call `branches.with_settlement_placements(&data, &blocks)` before building
terminal catalogs for villages or abandoned camps. This consumes the
original graph, reuses existing nodes and returns the extended graph.
The normal biome-only constructor retains its original inventory.

The 119 stock pools under `village/` and `abandoned_camp/` contain
56 direct feature references with 34 distinct named placements. Fourteen
are already reachable from biome decoration. The extended graph contains
301 configured nodes and 184 nested placements. The added configured
definitions are plain birch, plain cherry, three poplars and all five
[village piles](piles.md).

Pass the pool element's placed feature ID to `branches.visit_placed`,
with its absolute origin and the current structure placement stream.
For example, `minecraft:oak_checked` and `minecraft:oak` both test
oak sapling survival and dispatch `minecraft:oak`. Snowy village
`minecraft:spruce` also performs a sapling test. Visiting a pile
forwards the same position, ID and stream to the terminal callback
without any modifier draws. Each terminal algorithm still needs a
matching implementation. The extension compiles traversal and filters,
including for types whose terminal algorithms remain unsupported.

## Reproduce the comparison

Use PowerShell 7 with JDK 25 and the [cache with reports](version-data.md#prepare-a-cache).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and keep the session with `$run` and `$cp`. From the workspace root,
choose a fresh output name under the ignored run folder.

```powershell
$probe = (Resolve-Path test/vanilla/BranchVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe branches.txt
    if ($LASTEXITCODE -ne 0) { throw "Branch probe failed" }
    $hash = (Get-FileHash -LiteralPath branches.txt -Algorithm SHA256).Hash
    if ($hash -ne 'e5b613dcf4717ebacfdeb90a9ac29ea7ed5f1cce5eea9d6526ce72c9bec82fc9') {
        throw "Unexpected branch transcript $hash"
    }
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe settlement.txt settlements
    if ($LASTEXITCODE -ne 0) { throw "Settlement placement probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_BRANCHES = Join-Path $run.FullName branches.txt
$env:CRABGEN_SETTLEMENTS = Join-Path $run.FullName settlement.txt
cargo test --locked --release -p crabgen-java-26-4 --lib branches:: -- --include-ignored
```

[BranchVectors.java](../../test/vanilla/BranchVectors.java) loads the
stock biome source and sorted feature list. It reconstructs the six
stock dispatchers with the original child placements and substitutes
a recorder for each terminal. The recorder draws one signed integer.
A negative value writes stone to the live overlay and returns true.
The overlay resets for each trial. This isolates branch decisions and
placement effects from the implementation of trees, plants and ores.

Each dispatcher runs 64 times, each terminal once and each nested
placement eight times. Trials use X of −17 or 16, Y of 64 and Z of −1
or 29,999,967. The probe records each seed and one of eight fixed
profiles covering grass, water, a cave, powder snow, clay, podzol,
coral and solid stone. There are no game ticks.

The [Rust replay](../../versions/java-26-4/src/branches/tests.rs) matched
4,134 configured calls and 1,312 nested placement calls on Windows x86-64
with OpenJDK 25.0.1. All 34,493 ordered terminal callbacks matched on
ID, position, prior state ID and draw. All return values, draw counts
and subsequent signed longs matched, with 1,776 successful trials.
The comparison covers the dispatcher and modifier behavior on these
inputs. Individual terminal algorithms and final saves require their own
comparisons.

The optional `settlements` mode independently walks the runtime template
pool registry. It runs each of the 34 placed features 40 times against
ten surfaces, adding sand and a snow layer over grass. Each trial starts
with zero through 22 preceding integer draws. The Rust replay matched
all 1,360 calls, 2,161 ordered callbacks across 29 configured IDs and
321 successful returns, including each trial's draw count and next long.
The SHA-256 of `settlement.txt` was
`206a25668d464a57378986625c8b652eebe021f9dd57e41820f57e91cd4d1201`.
