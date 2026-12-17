# Tree growth in Java Edition 26.4

[Trees](../../versions/java-26-4/src/trees.rs) handles all 36 standing
tree definitions, all six fallen tree definitions, both huge mushrooms
and both bamboo profiles reachable through Overworld biome decoration.
The [profile compiler](../../versions/java-26-4/src/trees/config.rs)
covers spruce, pine, oak, dark oak, fancy oak, swamp oak, birch, super birch,
acacia, azalea, cherry, jungle trees and bushes, giant spruce, giant pine,
giant jungle trees, poplars, pale oak, mangroves and related fallen trees.
The seven pilot placements
are `trees_snowy`, `trees_taiga`, `trees_water`, `trees_birch`,
`trees_birch_and_oak_leaf_litter`, `trees_plains` and `trees_savanna`.
The optional [settlement graph](branches.md#settlement-placements)
adds undecorated birch, cherry and three poplar definitions. Resolve by
configured type so an additional named profile uses the same trunk,
foliage and decorator rules whether requested by a biome or a structure.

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
| Forest and mushrooms | `birch_tall`, `dark_forest_vegetation`, `mushroom_island_vegetation`, `trees_flower_forest`, `trees_dappled_forest`, `pale_garden_vegetation` |
| Hills and dry biomes | `trees_badlands`, `trees_grove`, `meadow_trees`, `trees_windswept_hills`, `cherry_bees_005` |
| Swamp and jungle | `swamp_oak`, `trees_sparse_jungle`, `trees_jungle`, `bamboo_vegetation`, `mangrove_vegetation` |
| Old growth | `trees_old_growth_pine_taiga`, `trees_old_growth_spruce_taiga` |
| Bamboo stalks | `bamboo_some_podzol`, `bamboo_no_podzol` |

The placed slot `trees_meadow` points to `meadow_trees`.
`trees_windswept_forest` shares `trees_windswept_hills` and
`trees_windswept_savanna` shares `trees_savanna`.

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

## Cherry groves

Cherry trees choose one to three foliage attachments. The third uses a
full-height central trunk. The second branch draws its start from a
one-value interval before adjusting for collisions with the first.
Each branch advances toward a fixed endpoint with the chance of a
vertical step determined by remaining vertical and total distance.
Two lower canopy rows can extend downward from previously placed
leaves. Their perimeter tests follow north, east, south, west order.

## Dappled forest

Each poplar trunk level shuffles all six directions before checking
whether branches belong there. Two opposite corners give the canopy
its asymmetric shape. Horizontal logs replacing leaves inside the
crown count as foliage placements during distance propagation. Shelf
mushrooms use the ordered trunk positions. A fallen poplar can place
shelves on both sides of its horizontal section but none on its stump.

## Pale garden

The moss decorator shuffles the trunk before choosing a lowest
position. Implement `TreeWorld::pale_patch` by running the configured
[`pale_moss_patch`](lush.md) at the supplied position on the same stream.
Its nested vegetation uses `Branches::visit_placed` and the simple
block engine. The decorator then tries hanging moss beneath logs and
leaves. Exposed faces can change carpet sides and hanging moss tips.

A creaking heart needs logs on all six sides. The stock decorator
places a natural dormant heart. A fresh block entity from the probe
contained only the ID, coordinates and an empty components compound.
Exposed heart faces request a block tick with delay one.

## Mangrove swamp

Both mangrove profiles raise the trunk above the placement origin.
All four root arms must fit before the first write. Each arm has its
own recursion and position budget. Muddy roots, waterlogged roots and
the moss carpet above dry roots affect subsequent growth. Branches
can add foliage attachments even when the log itself cannot replace
the target. Hanging propagules need two free cells below a leaf.
The exclusion area prevents other propagules on the same level in
the surrounding three-by-three square.

## Bamboo stalks

The placed slots `bamboo` and `bamboo_light` resolve to
`bamboo_some_podzol` and `bamboo_no_podzol`. Both check for air at
the origin first. An empty origin on unsupported terrain still returns
true without draws or writes. On valid terrain both draw a stalk height
and a podzol chance. The disc uses the live `WORLD_SURFACE` height at
each column. When three or more stalk cells fit, the final crown starts
at the first unfilled cell, even if that position held an obstacle.
All stalk and podzol writes use flags 2.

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
    $direct = 'core','pilot','related','azalea','birch','dark','tropical','giant','cherry','poplar'
    $chains = 'chains','forest','wet','tall','bamboo','grove','dappled'
    $direct += 'pale','mangrove','stalks','settlement'
    $chains += 'garden','swamp','thicket'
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
The `pale` and `garden` runs initialize a local `GameTestServer` for
the registry and level generator requested by the moss decorator.
They use fresh directories under the probe output directory and
close the temporary world without entering the tick loop.

| Trial | Calls | True | Writes | Block ticks | Water ticks | Bees | Marks |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Core | 108 | 86 | 10,122 | 11,671 | 70 | 0 | 0 |
| Pilot | 708 | 648 | 138,426 | 95,551 | 185 | 46 | 0 |
| Related | 396 | 326 | 61,472 | 42,801 | 163 | 138 | 0 |
| Azalea | 64 | 42 | 11,806 | 8,793 | 16 | 0 | 0 |
| Settlement birch | 36 | 28 | 3,286 | 3,123 | 17 | 0 | 0 |
| Settlement cherry and poplars | 144 | 100 | 52,301 | 34,720 | 64 | 0 | 0 |
| Dark oak and huge mushrooms | 384 | 247 | 46,146 | 21,043 | 83 | 0 | 0 |
| Swamp oak, jungle trees and bushes | 384 | 306 | 56,673 | 30,635 | 970 | 0 | 0 |
| Giant trees | 384 | 273 | 262,773 | 109,014 | 2,383 | 0 | 0 |
| Cherry | 192 | 181 | 103,369 | 65,727 | 18 | 40 | 0 |
| Poplars | 512 | 422 | 155,549 | 100,326 | 131 | 0 | 0 |
| Pale oak | 256 | 201 | 88,188 | 39,945 | 169 | 0 | 0 |
| Mangroves | 384 | 282 | 292,211 | 75,649 | 3,424 | 5 | 0 |
| Bamboo stalks | 512 | 380 | 4,067 | 0 | 0 | 0 | 0 |
| Chains | 448 | 267 | 273,028 | 330,708 | 0 | 2 | 6 |
| Forest chains | 640 | 392 | 478,585 | 503,758 | 0 | 10 | 18 |
| Swamp and sparse jungle chains | 128 | 124 | 52,693 | 28,462 | 0 | 0 | 0 |
| Jungle and old growth taiga chains | 192 | 192 | 559,762 | 600,441 | 0 | 0 | 13 |
| Bamboo vegetation | 64 | 64 | 227,842 | 122,719 | 0 | 0 | 0 |
| Cherry grove chains | 64 | 64 | 352,728 | 278,319 | 0 | 72 | 0 |
| Dappled forest chains | 64 | 64 | 162,186 | 119,862 | 0 | 0 | 6 |
| Pale garden chains | 64 | 64 | 183,662 | 98,892 | 0 | 0 | 0 |
| Mangrove swamp chains | 64 | 64 | 1,901,659 | 798,912 | 0 | 3 | 0 |
| Bamboo and light bamboo chains | 128 | 28 | 24,946 | 0 | 0 | 0 | 0 |

Direct trials reset the world for each attempt and include obstacles,
height boundaries, shallow water, existing trees and unsupported logs.
Azalea adds vines and persistent leaves. Mangrove trials add mud,
muddy roots, existing mangrove roots, deeper water, moss carpet and
a drop deep enough to exceed the root budget. The chain trials use the seven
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
f1c3e26a8134a8b311443f00c29d4ee5668aefdfd39c0e5dd9189f182f968060  settlement.txt
483e36aaa9a0070b57503efd2c7b39824e789d0f65c35eec86353fb4f7b35a86  cherry.txt
f7a03c406f0b21b3b5cacce3d69bda38f9a5dad2d5126dec0a424752dc7c9021  poplar.txt
6d39b334baf3a49de57d855eec6a5290c0c04900fc9a548fde0eef28919ac87f  pale.txt
c81e4f30129a53fbe666f2bad5ce43b58791efca24f5af13971ed7f52b9df2c8  mangrove.txt
08fc3bc32fad8a1d7f3be416bceacb159098703a7351162f010edb5f3cda78d0  stalks.txt
a0860bdb7e4a7b2b80187694b7874d5f9c44fe2ab2f8b22524cda23f66bbfdaf  chains.txt
abaaa7587541a887079077667c113b2f4efd321f42d0666e6c39025876846c72  forest.txt
4744c4250ee2be87d5b5bf65e189898ce070bd48971aeec330bdec9afed62537  wet.txt
1cc888c9c806839b4e9767e9f4c8d05288d161566a695a5109c96e2d7b4e6e9f  tall.txt
9bc4380c5d0b7fff4d2c463b17e79b26fde376c8007f5bbc31873292a773941d  bamboo.txt
e726cd07f7b78a9241404bd924d934161b22fa3a9e870895e9b7b9a3e3c7745a  grove.txt
abfce2cee6fe8a5f0e970114b11ce3ebca36d333bb5abedb950c9e86dfd81d68  dappled.txt
dbe0c82533d4940b5590cba0d7102ee571e1745a05667ef05fdd72e91f507776  garden.txt
bba0e723c1dfd755c0fdddfe61c56e343ee5e4fc099cb0f4f055edce262c522f  swamp.txt
ebd29e3ca8268ce2cbacab2f4d449decc2cbc2402523dad8498db399eab8af5a  thicket.txt
```

## Limits of the evidence

These trials cover controlled tree placement. The exposed-face logic
handles leaves, vines, water, falling sediment and two-block flowers
and ferns. Other neighbor shape changes, including loss of support for
single-block plants, still need independent coverage. Log and leaf
sets assume Java's linked bucket iteration. A bucket dense enough
to switch to a tree could change iteration order. Fancy oak branch
angles use platform sine and cosine before rounding, so other targets
and seeds need comparisons.
Full neighborhood and saved-world parity are separate checks.
