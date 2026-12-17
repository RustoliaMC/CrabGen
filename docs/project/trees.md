# Tree growth in Java Edition 26.4

[Trees](../../versions/java-26-4/src/trees.rs) handles 21 of 36 standing
tree definitions and five of six fallen tree definitions reachable through
Overworld biome decoration. The [profile list](../../versions/java-26-4/src/trees/config.rs)
covers spruce, pine, oak, fancy oak, birch, super birch, acacia, azalea
and related fallen trees including jungle. The seven pilot placements
are `trees_snowy`, `trees_taiga`, `trees_water`, `trees_birch`,
`trees_birch_and_oak_leaf_litter`, `trees_plains` and `trees_savanna`.
The optional [settlement graph](branches.md#settlement-placements)
adds a 22nd supported standing definition, the undecorated birch used
by the `minecraft:birch_checked` placement.

## Integration

Call `Trees::load(&data, &blocks, &branches)` once per verified
[placement graph](branches.md). At each configured terminal, check
`trees.supports(leaf.id)` and call
`trees.place(world, leaf.id, at, random)` with absolute block coordinates
and the current counted stream. A failed world operation can leave
partial changes. Discard the partial neighborhood before retrying.

`TreeWorld` extends [SimpleWorld](simple-blocks.md) and
[DepositWorld](deposits.md). It records the original write flags
and bee nest occupants. The neighborhood must expose current blocks
and the live motion-blocking height without leaves across chunk
boundaries. Preserve the order of writes, postprocessing marks, bee
occupants and scheduled block and fluid ticks. Tick requests include
duplicates. The pending tick lists handle deduplication later. Stock
protochunks store newly requested ticks with zero delay, independently of
the requested trigger time. [Both pilot squares](neighborhood.md#vegetation-in-both-squares)
cover the composed trees, including support changes to sand and gravel,
removal of a broken two-block flower or fern, and bee nest payloads.

1. Draw height and canopy dimensions before checking clearance.
   Sample the orientation and place logs and foliage in attachment
   order. For azalea, try each random leaf position before choosing
   the weighted leaf state. Persistent leaves reject replacement.
2. Run decorators in configuration order. Bee nests contain two or
   three bees, each with a sampled elapsed stay and a minimum stay of
   600 ticks. Leaf litter uses the live terrain height.
3. Propagate leaf distances from the log positions in six passes.
   Order each initial set like a Java hash table and pop each frontier
   in reverse insertion order. A matching distance can still produce
   a write. Traverse exposed faces in X/Y/Z, Z/X/Y and Y/Z/X loop order,
   checking the inside then the outside of each face.
4. Fallen trees use a separate path. Place a stump first and search
   downwards for the detached trunk. The stump remains even when the
   trunk has no valid path. Mark covered blocks above each fallen log
   and shuffle the mushroom candidates.

## Reproduce the comparison

Use PowerShell 7, JDK 25 and the [cache with reports](version-data.md#prepare-a-cache).
Follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe)
and keep `$run` and `$cp`. Run from the repository root with a fresh
output directory. The probe refuses to overwrite an existing transcript.

```powershell
$graph = (Resolve-Path test/vanilla/BranchVectors.java).Path
$probe = (Resolve-Path test/vanilla/TreeVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -d . -cp $cp $graph $probe
    if ($LASTEXITCODE -ne 0) { throw "Tree probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    foreach ($group in 'core','pilot','related','azalea','birch','chains') {
        $file = if ($group -eq 'azalea') { 'azalea-trees.txt' } else { "$group.txt" }
        & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes TreeVectors $file $group
        if ($LASTEXITCODE -ne 0) { throw "Tree probe failed for $group" }
        Get-FileHash -LiteralPath $file -Algorithm SHA256
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_TREES = $run.FullName
cargo test --locked --release -p crabgen-java-26-4 --lib trees:: -- --include-ignored
```

[TreeVectors.java](../../test/vanilla/TreeVectors.java) runs stock Java
features against a controlled mutable view. The
[Rust tests](../../versions/java-26-4/src/trees/tests.rs) compare every
write position, state ID and flags, every scheduled tick and delay,
each bee and elapsed stay, each mark, success, counted feature draws
and the next signed long from both feature and region streams.

| Trial | Calls | True | Writes | Block ticks | Water ticks | Bees | Marks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Core | 108 | 86 | 10,122 | 11,671 | 70 | 0 | 0 |
| Pilot | 708 | 648 | 138,426 | 95,551 | 185 | 46 | 0 |
| Related | 396 | 326 | 61,472 | 42,801 | 163 | 138 | 0 |
| Azalea | 64 | 42 | 11,806 | 8,793 | 16 | 0 | 0 |
| Settlement birch | 36 | 28 | 3,286 | 3,123 | 17 | 0 | 0 |
| Chains | 448 | 267 | 273,028 | 330,708 | 0 | 2 | 6 |

Direct trials reset the world for each attempt and include obstacles,
height boundaries, shallow water, existing trees and unsupported logs.
Azalea adds vines and persistent leaves. The chain trials use the seven
pilot slots in stock order over 64 synthetic layouts, with seeds 12345
and 0 and chunk pairs (−16, 15) through (15, −16). Each slot receives
a compatible biome. Each layout shares writes between slots and uses
height 64 with alternating bare grass blocks and short grass.

SHA-256 values recorded on Windows x86-64 with OpenJDK 25.0.1 follow.

```text
1d9bcb1521bf4a24b95e374487ffebbb2b541c54fcaa5c576671708f39f57bc7  core.txt
f7af826c31b59b985d394cbe112b6ed51daebaaa14941d903791150b60c571e6  pilot.txt
e605887d6585b82b101da53b91bea5435637e986c55f334d1d1d5f751ac751c4  related.txt
e10d23371c8469628835eba2ae247679444f0bc8502b5fedaa1793913e1281a9  azalea-trees.txt
b637dcfdf54f27d8a88ff7df9bf7fa8c951440ee5cf82b1dbdf8255b79034b39  birch.txt
a0860bdb7e4a7b2b80187694b7874d5f9c44fe2ab2f8b22524cda23f66bbfdaf  chains.txt
```

## Limits of the evidence

These trials cover controlled tree placement. The exposed-face logic
handles leaves and water. Other neighbor shape changes, including
plants losing support, still need independent coverage. The small
log sets assume Java's linked bucket iteration. A bucket dense enough
to switch to a tree could change iteration order. Fancy oak branch
angles use platform sine and cosine before rounding, so other targets
and seeds need comparisons. The remaining profiles include mangroves,
giant conifers, jungle canopies, cherry, dark and pale oak, swamp oak
and poplar. Full neighborhood and saved-world parity are separate checks.
