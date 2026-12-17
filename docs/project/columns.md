# Block columns in Java Edition 26.4

[Columns](../../versions/java-26-4/src/columns.rs) handles all nine
`minecraft:block_column` definitions reachable in the normal Overworld.
The five named definitions are sugar cane, cactus, kelp and two cave
vines. Four inline definitions set big dripleaf orientations.

## Integration

Build `Columns::load(&data, &blocks, &branches)` once from the verified
registry and [nested placement graph](branches.md). From a terminal
callback check `columns.supports(leaf.id)` and call
`columns.place(world, leaf.id, at, random)` with the live
[OreWorld](ores.md) and current feature stream. The origin is absolute
block X, Y, Z. All configured column reads and writes stay in that
horizontal column. The [placement modifiers](decoration.md#traversing-placement-modifiers)
that supply the origin can cross chunk boundaries.

Sample every layer height before checking any blocks. A sampled total of
zero returns false. Otherwise scan **one block beyond the origin** in the
growth direction and advance until the requested length has been checked
or a predicate fails. Subtract any excess length from the stem first for
a prioritized tip, or from the tip first for a prioritized stem.

Start writing at the original position, using live block updates and
the existing feature RNG. The configured algorithm returns true even
when truncation removes every block. Do not infer success from the
number of writes. Stop on unavailable reads or writes and discard the
partial neighborhood before retrying.

| Configured feature | Length before trimming | Checks and output |
| --- | --- | --- |
| `sugar_cane` | 2–4 | Two nested bounded draws favor short stems. Require air above. |
| `cactus` | 1–3 plus optional flower | Sample the flower layer after the stem. Trim the flower first. |
| `kelp` | 0–9 plus one head | Each checked position and the block above it must be water blocks. Keep the head with age 20–23. |
| `cave_vine` | 0–19 plus one head | Grow down through air. Sample berries per block and head age 23–25. |
| `cave_vine_in_moss` | 0–7 plus one head | Use the moss variant's shorter weighted distribution and the same berry providers. |
| Big dripleaf | 0–4 plus one leaf | Grow up through air or water, keeping the configured orientation and waterlogged values. |

The pinned column loader accepts one or two layers of at most 32 blocks
each. Actual longest reach is twenty blocks below the origin for cave
vines, or eleven blocks above the origin for kelp's extra water check.
State providers run only for remaining blocks. The cave vine tip chooses
its berry state before drawing the age. [Feature value helpers](../../versions/java-26-4/src/feature_values.rs)
share ordered weighted draws, state lookup and property replacement
with [simple blocks](simple-blocks.md).

## Reproduce the comparison

Use PowerShell 7, JDK 25 and the [cache with reports](version-data.md#prepare-a-cache).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and keep the session with `$run` and `$cp`. From the workspace root,
choose a fresh output name under the ignored run folder.

```powershell
$graph = (Resolve-Path test/vanilla/BranchVectors.java).Path
$probe = (Resolve-Path test/vanilla/ColumnVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -d . -cp $cp $graph $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes ColumnVectors columns.txt
    if ($LASTEXITCODE -ne 0) { throw "Column probe failed" }
    $hash = (Get-FileHash -LiteralPath columns.txt -Algorithm SHA256).Hash
    if ($hash -ne '546020fe073707089c6722aeac160d6d40908abcc5f222942b7fca7031859a16') {
        throw "Unexpected column transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_COLUMNS = Join-Path $run.FullName columns.txt
cargo test --locked --release -p crabgen-java-26-4 --lib columns:: -- --include-ignored
```

[ColumnVectors.java](../../test/vanilla/ColumnVectors.java) uses the
original terminal definitions from [BranchVectors.java](../../test/vanilla/BranchVectors.java).
The [Rust replay](../../versions/java-26-4/src/columns/tests.rs) matched
all ordered block positions and state IDs, return values, counted draws
and subsequent signed longs on Windows x86-64 with OpenJDK 25.0.1.

| Trial | Calls | True results | True without writes | Writes |
| --- | ---: | ---: | ---: | ---: |
| Direct configured placements | 6,912 | 6,912 | 2,560 | 10,202 |
| Top-level placement chains | 576 | 240 | 0 | 20,723 |

Direct trials use 16 material profiles including air, water, cave air,
stone and interruptions at specific heights. Each `attempt` row records
the configured ID, profile, seed and origin. Y values include −64, −63,
64, 318 and 319. Each trial resets the world. Out-of-height reads supply
void air and the probe records every requested write, including requests
that a full neighborhood might discard.

The second comparison invokes the stock `FeaturePlacer` over 64 chunks
from (−32, 31) to (31, −32). It exercises nine top-level slots, including
four sugar cane patches, two cactus patches, two kelp placements and cave
vines. The `chunk` rows identify seeds and coordinates, and `slot` rows
give a compatible biome for each placed feature. The controlled view
uses fixed heightmaps, alternating wet and sandy columns and stone bands
through caves. Writes remain visible for the rest of that chunk's trial.
All nine slots produced writes. No game ticks run. These trials isolate
the configured algorithms and their interaction with placement chains.
They do not cover natural terrain or final save serialization.
