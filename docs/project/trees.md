# Tree growth in Java Edition 26.4

[Trees](../../versions/java-26-4/src/trees.rs) handles 28 of 36 standing
tree definitions, five of six fallen tree definitions and both huge
mushroom definitions reachable through
Overworld biome decoration. The [profile list](../../versions/java-26-4/src/trees/config.rs)
covers spruce, pine, oak, dark oak, fancy oak, swamp oak, birch, super birch,
acacia, azalea, jungle trees and bushes, giant spruce, giant pine,
giant jungle trees and related fallen trees. The seven pilot placements
are `trees_snowy`, `trees_taiga`, `trees_water`, `trees_birch`,
`trees_birch_and_oak_leaf_litter`, `trees_plains` and `trees_savanna`.
The optional [settlement graph](branches.md#settlement-placements)
adds a 29th supported standing definition, the undecorated birch used
by the `minecraft:birch_checked` placement.

## Integration

Call `Trees::load(&data, &blocks, &branches)` once per verified
[placement graph](branches.md). At each configured terminal, check
`trees.supports(leaf.id)` and call
`trees.place(world, leaf.id, at, random)` with absolute block coordinates
and the current counted stream. A failed world operation can leave
partial changes. Discard the partial neighborhood before retrying.

The following configured IDs can be routed through `Branches::visit`
in addition to the seven pilot IDs. Apply the `minecraft:` namespace
to each ID. Pass `grass_jungle` to the simple block engine when reached
through bamboo vegetation. The other terminals use `Trees::place`.

| Group | Configured IDs |
| --- | --- |
| Forest and mushrooms | `birch_tall`, `dark_forest_vegetation`, `mushroom_island_vegetation`, `trees_flower_forest` |
| Hills and dry biomes | `trees_badlands`, `trees_grove`, `meadow_trees`, `trees_windswept_hills` |
| Swamp and jungle | `swamp_oak`, `trees_sparse_jungle`, `trees_jungle`, `bamboo_vegetation` |
| Old growth | `trees_old_growth_pine_taiga`, `trees_old_growth_spruce_taiga` |

The placed slot `trees_meadow` points to `meadow_trees`.
`trees_windswept_forest` shares `trees_windswept_hills` and
`trees_windswept_savanna` shares `trees_savanna`. The remaining
configured roots are `cherry_bees_005`, `pale_garden_vegetation`,
`trees_dappled_forest` and `mangrove_vegetation`.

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

## Dark forest vegetation

Dark oak uses three clearance layers. The trunk can bend near the top
and checks air or leaves at the northwest corner of each two-by-two
layer before attempting its four logs. Hanging side logs line up with
the base, even when the trunk bends. Each side receives a separate
single-trunk crown. The main crown uses a signed corner test on the
widest row before applying the double-trunk distance transform. Shape
updates can remove an unsupported vine at the boundary of the tree.

Both huge mushrooms draw a height and a possible doubling before checking
the height limits and substrate tag. The brown mushroom checks full
clearance above the fourth trunk cell. The stock red mushroom checks
only its center column because the caller supplies −1 as the nominal
height to the radius query. Each cap and stem write still checks the
live destination against air or the mushroom replacement tag. Cap
positions and face states are precomputed in order. Cap writes precede
stem writes and use flags 3.

## Swamp and sparse jungle

Swamp oak and jungle trees hang vines from unique foliage positions,
sorted by height after traversing the placement set in hash bucket order.
Each side receives an independent chance in west, east, north, south
order. A vine can extend down four additional air blocks. Jungle trees
first attempt cocoa on the lowest three trunk levels and place single
vines beside logs. Bushes draw a corner test even at radius zero.
When an older trunk blocks every new log, cocoa still draws its
chance. Bee nests skip the probability draw in the same situation.

## Giant trees

The giant trunk starts over four soil positions. It places four logs
per layer except for the final single log. Jungle branches use the
same quantized sine and cosine table as [carvers](carvers.md). Their
smaller foliage attachments follow the main one. The leaf decorator
can still run when an earlier tree occupies all attempted log positions.

Pines and spruces build the crown from the bottom. An even absolute
Y can expand the row when consecutive computed widths match. Each
lowest trunk position contributes four guaranteed patches of podzol,
then five trials for perimeter patches. These use live block tags,
so overlapping patches can write the same block more than once.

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
    $direct = 'core','pilot','related','azalea','birch','dark','tropical','giant'
    $chains = 'chains','forest','wet','tall','bamboo'
    foreach ($group in ($direct + $chains)) {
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
| Dark oak and huge mushrooms | 384 | 247 | 46,146 | 21,043 | 83 | 0 | 0 |
| Swamp oak, jungle trees and bushes | 384 | 306 | 56,673 | 30,635 | 970 | 0 | 0 |
| Giant trees | 384 | 273 | 262,773 | 109,014 | 2,383 | 0 | 0 |
| Chains | 448 | 267 | 273,028 | 330,708 | 0 | 2 | 6 |
| Forest chains | 640 | 392 | 478,585 | 503,758 | 0 | 10 | 18 |
| Swamp and sparse jungle chains | 128 | 124 | 52,693 | 28,462 | 0 | 0 | 0 |
| Jungle and old growth taiga chains | 192 | 192 | 559,762 | 600,441 | 0 | 0 | 13 |
| Bamboo vegetation | 64 | 64 | 227,842 | 122,719 | 0 | 0 | 0 |

Direct trials reset the world for each attempt and include obstacles,
height boundaries, shallow water, existing trees and unsupported logs.
Azalea adds vines and persistent leaves. The chain trials use the seven
pilot slots in stock order over 64 synthetic layouts, with seeds 12345
and 0 and chunk pairs (−16, 15) through (15, −16). Each slot receives
a compatible biome. Each layout shares writes between slots and uses
height 64 with alternating bare grass blocks and short grass.

The forest chain comparison uses the same layouts and ten additional
placed slots. They cover dark forest and mushroom island vegetation,
tall birch, badlands, flower forest, grove, meadow and three windswept
placements. All slots have matching return values and stream positions.
Grove and meadow produced no successful placements on these layouts.
The dark oak comparison exercises the tree type supporting the
[seed 12345 spawn](spawn.md). Reproducing that specific live spawn
height also depends on earlier features and placement order.

The tall tree layouts exercise `trees_jungle` and both old growth taiga
selectors. The separate `bamboo_vegetation` comparison combines the
giant trees with the [simple block engine](simple-blocks.md) for
`grass_jungle`. Bamboo stalks are a separate feature.

SHA-256 values recorded on Windows x86-64 with OpenJDK 25.0.1 follow.

```text
1d9bcb1521bf4a24b95e374487ffebbb2b541c54fcaa5c576671708f39f57bc7  core.txt
f7af826c31b59b985d394cbe112b6ed51daebaaa14941d903791150b60c571e6  pilot.txt
e605887d6585b82b101da53b91bea5435637e986c55f334d1d1d5f751ac751c4  related.txt
e10d23371c8469628835eba2ae247679444f0bc8502b5fedaa1793913e1281a9  azalea-trees.txt
b637dcfdf54f27d8a88ff7df9bf7fa8c951440ee5cf82b1dbdf8255b79034b39  birch.txt
4cb30c00d387eded7fd1129357449687139dad4d99eb62019a7d1907a42a187a  dark.txt
e3c87f9d333b3ed5b89fff5c92f793cb1bbea21d4b08fcda9d1ce9593ee93adb  tropical.txt
29b5027506f8e44639028296f73bd396d6451700a340d627aac0b20edccc1988  giant.txt
a0860bdb7e4a7b2b80187694b7874d5f9c44fe2ab2f8b22524cda23f66bbfdaf  chains.txt
abaaa7587541a887079077667c113b2f4efd321f42d0666e6c39025876846c72  forest.txt
4744c4250ee2be87d5b5bf65e189898ce070bd48971aeec330bdec9afed62537  wet.txt
1cc888c9c806839b4e9767e9f4c8d05288d161566a695a5109c96e2d7b4e6e9f  tall.txt
9bc4380c5d0b7fff4d2c463b17e79b26fde376c8007f5bbc31873292a773941d  bamboo.txt
```

## Limits of the evidence

These trials cover controlled tree placement. The exposed-face logic
handles leaves, vines, water, falling sediment and two-block flowers
and ferns. Other neighbor shape changes, including loss of support for
single-block plants, still need independent coverage. Log and leaf
sets assume Java's linked bucket iteration. A bucket dense enough
to switch to a tree could change iteration order. Fancy oak branch
angles use platform sine and cosine before rounding, so other targets
and seeds need comparisons. The remaining profiles include mangroves,
cherry, pale oak and poplar.
Full neighborhood and saved-world parity are separate checks.
