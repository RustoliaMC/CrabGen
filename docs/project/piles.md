# Village block piles in Java Edition 26.4

[The pile catalog](../../versions/java-26-4/src/piles.rs) resolves the
five stock village pile placements. Build `Piles::load(&data, &blocks)`
once per block registry. After selecting and positioning a feature pool
element, pass its namespaced ID, absolute block origin and the existing
structure placement stream into `piles.place(world, id, origin, random)`.
The caller owns pool selection and placement order. Each of these placed
features refers to a configured feature with the same name and has an
empty modifier chain.

| Feature path | Village pools | Provider |
| --- | --- | --- |
| `pile_hay` | Desert, plains and savanna | Hay with a random direction's axis |
| `pile_ice` | Snowy | Blue ice with weight 1 and packed ice with weight 5 |
| `pile_snow` | Snowy | Single snow layer |
| `pile_melon` | Savanna | Melon |
| `pile_pumpkin` | Taiga | Pumpkin with weight 19 and jack o'lantern with weight 1 |

The hay provider draws a direction from six choices. The two vertical
directions map to Y, north and south to Z and west and east to X.
A direct uniform draw from three axes would assign the same draws to
different states.
The fixed-direction rotated providers for coral are already handled
separately by [simple blocks](../../versions/java-26-4/src/simple_blocks/provider.rs).

## Placement contract

1. An origin below Y = -59 fails before drawing any randomness. An attempt
   at or above that threshold succeeds even when no block is placed.
2. Draw X and Z radii independently from two or three. Visit both layers
   from the origin through one above it, iterating X first, Y next, Z last.
3. Compare horizontal squared distance with `10 * a - 6 * b` using two
   float draws and binary32 arithmetic. If outside, take another float
   draw and compare its binary64 promotion with 0.031.
4. At selected cells read the destination first. Only air proceeds to a
   support check. Dirt paths consume a boolean. Other supports use the
   upward face sturdiness flag. Only a supported cell samples its provider.
5. Make each accepted block visible before advancing. A first-layer write
   can support a second-layer placement in the same pass. The stock write
   flags are 260. None of the nine possible output states require generic
   region postprocessing or explicit tick scheduling. Writes outside build
   height are ignored after the provider draw.

The `OreWorld` view must supply adjacent cells across chunk boundaries.
The footprint extends at most three blocks horizontally from the origin,
one below and one above. It is independent of the structure template's
rotation. This catalog handles the placed features after a piece has been
selected. Jigsaw layout and the other village feature types are separate.

## Stock comparison

Use JDK 25, a [local cache with reports](version-data.md#prepare-a-cache)
and the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Keep `$run` and `$cp`. From the repository root in PowerShell 7, run the
following with a fresh output filename.

```powershell
$probe = (Resolve-Path test/vanilla/PileVectors.java).Path
$bootstrap = (Resolve-Path test/vanilla/BranchVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/javac" -J-Xmx2g -J-XX:ActiveProcessorCount=3 -cp $cp -d . $probe $bootstrap
    if ($LASTEXITCODE -ne 0) { throw "Pile probe compilation failed" }
    $classes = "." + [IO.Path]::PathSeparator + $cp
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $classes PileVectors piles.txt
    if ($LASTEXITCODE -ne 0) { throw "Pile probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_PILES = Join-Path $run.FullName piles.txt
cargo test --locked --release -p crabgen-java-26-4 --lib piles:: -- --include-ignored
```

[PileVectors.java](../../test/vanilla/PileVectors.java) calls the stock
placed features with a mutable test region. Cases include stone, dirt
paths, powder snow, leaves, obstructed sites, mixed surfaces and gaps.
The probe covers negative coordinates, chunk crossings, lower and upper
build-height boundaries and streams advanced by zero through 16 draws.
The Rust comparison reproduced all 3,360 attempts, including 2,520
successful returns, 82,748 ordered reads and 10,930 accepted writes.
It also matched the draw count and following long after every trial.
The local transcript SHA-256 was
`0194367d4212654b667e1ba97109d29008201694e4b900af21d8ff2a00056a7c`.
