# Vegetation patches and root systems in Java Edition 26.4

[Lush](../../versions/java-26-4/src/lush.rs) implements all five vegetation
patch profiles and both root systems reachable in the normal Overworld.
It delegates the nested placed features, including the child of the
sulfur root system. That child's structure templates still need a
template placement implementation.

## Integration

Compile `Lush::load(&data, &blocks, &branches)` once from the verified
[placement graph](branches.md). Check `lush.supports(leaf.id)` at each
configured terminal. Pass the live [OreWorld](ores.md), absolute X/Y/Z
position and current feature stream to
`lush.place(world, leaf.id, at, random, child)`.

The callback receives the world, **nested placed ID**, position and
random stream. Use `branches.visit_placed` and the usual terminal
dispatcher. Keep world updates visible to subsequent children and
preserve the shared stream. A callback error may follow successful
ground writes. Discard the partial neighborhood before retrying.

| Configured profile | Placement behavior |
| --- | --- |
| `moss_patch` | Replace floor blocks and attempt [moss vegetation](simple-blocks.md) above them. |
| `moss_patch_ceiling` | Replace the ceiling, then grow [cave vines](columns.md) down into the room. |
| `pale_moss_patch` | Use a smaller footprint and the pale vegetation provider. |
| `clay_with_dripleaves` | Build clay columns and call the dripleaf selector above the surface. |
| `clay_pool_with_dripleaves` | Keep enclosed surface cells, fill them with water and call the selector at water level. |
| `rooted_azalea_tree` | Find a supporting surface, attempt an [azalea](trees.md), then place rooted dirt and hanging roots. |
| `rooted_sulfur_spring` | Test the terrain at four horizontal offsets before attempting a sulfur spring. Place sulfur on success. |

### Patch order

Draw both horizontal radii before scanning. Visit columns in X then Z
order, skipping corners. Columns on the edge get one additional chance
test. For each accepted column search through air toward the surface,
then back out of solid material to find exposed ground. Both searches
have their own range. Ground depth and the extra bottom block draw
depend on finding air next to a sturdy face. An existing matching block
consumes a layer without advancing the cursor.

Nested vegetation runs in [Java position set order](../../versions/java-26-4/src/lush/order.rs).
A default Java hash set starts with 16 buckets. A ninth entry in one
bucket triggers a resize below capacity 64, then a conversion to a
red-black tree at larger capacities. The conversion moves the root to
the front. Further insertions link a new key immediately after its
insertion parent before promoting the balanced root. A resize can split
the bucket back into lists. The replay includes a sparse 49-column moss
patch where this changes the next vegetation position. Sorting by the
final bucket index alone misplaces a carpet.

Pools filter the first position set by checking all four sides and the
bottom against [sturdy face masks](../../versions/java-26-4/src/multiface/support.rs).
Finish those checks before flooding any position. Add the retained
positions to a second set in the first set's iteration order. Fill in
the second set's order and visit that same order for dripleaves. Set
the waterlogged property of a successful child at the surface when
needed. A pool can return false after placing clay if it retains no
enclosed cells.

### Root systems

The initial block must be air. Search upwards from the next position,
checking the current `WORLD_SURFACE` height each time. Azaleas require
a suitable substrate and clearance above the candidate. Sulfur uses a
separate elevation test eight blocks away on each side. Lava or a
non-solid base ends the search. A failed child can leave the search
free to continue. A successful child triggers the column's material
attempts followed by hanging root attempts centered on the original
position. Each offset is the difference between two bounded draws.
Once the origin passes the air test, the parent returns true even if
no child succeeds.

## Reproduce the comparison

Use PowerShell 7, JDK 25 and the [cache with reports](version-data.md#prepare-a-cache).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and keep `$run` and `$cp`. Start in the repository root with a fresh
output location under the ignored run directory.

```powershell
$graph = (Resolve-Path test/vanilla/BranchVectors.java).Path
$probe = (Resolve-Path test/vanilla/LushVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -d . -cp $cp $graph $probe
    if ($LASTEXITCODE -ne 0) { throw "Lush probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes LushVectors lush-trials.txt
    if ($LASTEXITCODE -ne 0) { throw "Lush probe failed" }
    $hash = (Get-FileHash -LiteralPath lush-trials.txt -Algorithm SHA256).Hash
    if ($hash -ne '64958659e450c0aefa7703d8dd47f8c6d4c5afd2b053973e1305b73d416ba8dc') {
        throw "Unexpected lush transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_LUSH = Join-Path $run.FullName lush-trials.txt
cargo test --locked --release -p crabgen-java-26-4 --lib lush:: -- --include-ignored
```

[LushVectors.java](../../test/vanilla/LushVectors.java) places each
configured parent 128 times on a fresh controlled world. The 16 terrain
profiles per family include stepped floors and ceilings, shallow water,
holes, partial supports, long root columns and height boundaries.
Six parents use their original children. The sulfur test replaces
only the nested placed feature with a recorder that takes a single
signed integer draw and succeeds on negative values. Its 56 callbacks
check placement positions and draw order independently of templates.

The [Rust replay](../../versions/java-26-4/src/lush/tests.rs) checks
positions, state IDs, flags, tick requests, child calls, success,
counted draws and the following signed long from both feature and
region streams. Results on Windows x86-64 with OpenJDK 25.0.1 follow.

| Profile | True results | Writes | Counted draws |
| --- | ---: | ---: | ---: |
| Floor moss | 103 | 22,963 | 28,765 |
| Ceiling moss | 103 | 20,745 | 42,804 |
| Pale moss | 103 | 7,581 | 11,082 |
| Clay | 97 | 41,997 | 34,527 |
| Clay pool | 86 | 74,333 | 40,636 |
| Rooted azalea | 120 | 26,019 | 141,407 |
| Rooted sulfur with recorder | 120 | 5,619 | 38,562 |
| **Total** | **732** | **199,257** | **337,783** |

The azalea trials requested 13,467 leaf ticks and 117 water ticks.
The probe records each request before any deduplication. No gameplay
ticks run. Separate checks compare four deliberately dense position
sets with `HashSet<BlockPos>`, including a resize after tree conversion.
These checks cover configured feature behavior on controlled inputs.
Real neighborhood ordering and saved chunks require independent tests.
