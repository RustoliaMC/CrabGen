# Overworld jigsaw starts in Java Edition 26.4

`crabgen_java_26_4::jigsaw::Jigsaws` generates the layout before block placement for trial chambers, villages, ancient cities, trail ruins, pillager outposts and abandoned camps. The input is a prepared [data cache](version-data.md), its block registry, seed, biome sampler and placement table. The provider discards template blocks once it has indexed the dimensions and connectors.

## Using the layout

The provider binds the 26.4 release, biome selectors, weighted structure
choices and surface-height callback. The [shared catalog](../../crates/crabgen-worldgen/src/jigsaw/catalog.rs)
loads template pools from that same cache. The [layout](../../crates/crabgen-worldgen/src/jigsaw/layout.rs)
keeps typed geometry and junctions in acceptance order. The 26.4 provider
requests the corresponding child tags for its existing `Generated` starts.
Nether bastions use separate rigid pools and vertical bounds.

Build `Jigsaws::overworld(data, registry, seed, biomes, placements)?` once per world. `in_chunk([cx, cz])?` takes absolute chunk coordinates and returns the [generated starts](pieces.md) owned by that chunk. Each call uses its own random streams, collision state and terrain-height cache. Chunk evaluation order is independent.

Gather these and the other supported starts across the target chunk and its square eight-chunk halo. Pass that collection to `pieces::structures` for starts and references. The reference box for these six families is the union of the child boxes inflated by 12 blocks on each side. The saved children keep their original boxes.

`jigsaw::beardifier([cx, cz], &starts)?` selects [density inputs](beardifier.md) from the same neighborhood. It follows the serialized reference arrays, then visits children and junctions in insertion order. Rigid boxes may touch either edge of the 12-block horizontal margin. Junctions must be strictly inside it. Terrain-matching pieces contribute junctions alone.

## Decisions that affect parity

- The structure-set draw and each candidate layout use separate large-feature random streams. A failed biome check removes the drawn entry without swapping the other choices. A named anchor can shift the start before the projected height and biome checks.
- Trial chamber aliases use a positional stream keyed by the unshifted start. Weighted pools retain repeated entries. The stock ancient city wall pool refers to one nonexistent stairs template. It still consumes rotation draws and supplies no connectors. An explicit empty pool element instead ends that connector's search.
- Shuffle connectors before stable sorting by descending selection priority. Higher placement priorities preempt queued work, with FIFO ties. A parent shares its interior free space across inward-facing exits. Other exits inherit the parent's enclosing space. Integer inclusion and intersection checks suffice for the supported axis-aligned boxes.
- Reuse each requested surface column within one start. The height query samples base terrain before any structure influence. It consumes no layout draws.
- Pool element descriptors, rotation, origin, ground deltas, both junction directions and liquid settings are part of the pre-placement child tags. Processor execution, block and entity writes, loot, and postprocessing remain separate work.

## Local validation

The stock probe calls placement, generation-point, start serialization and terrain influence code from a local unmodified Java Edition 26.4 JAR. It tests the 32 by 32 chunk pilot squares plus their eight-chunk halos, using seed 12345 at minimum chunk (1008, 1008) and seed 0 at (-16, -16). Additional naturally selected starts cover the six families, including all five village climates.

The two halos produced 29 placement candidates and eight accepted starts. Ten extra positives raised the totals to 39 candidates, 18 accepted starts, 2,382 pieces and 4,728 junctions. The release comparison matched the grid, rejections, selected names, generation points, full typed start tags and adjusted bounds. All 90 density hashes matched, covering 414,720 sampled float values in the owner chunks and their four axial neighbors two chunks away. Each probe isolates one start. Mixed-family accumulation order remains unverified.

As a separate check, all eight halo starts matched their saved frozen-world compounds. Intersecting the probe bounds with the 2,048 interior chunks reproduced all 156 saved jigsaw links, 99 for seed 12345 and 57 for seed 0. This check used the existing local pilot saves. The command below requires only the server JAR, prepared cache, Rust and Java with `JAVA_HOME` set. Run it in PowerShell from the repository root. Keep the extracted files and probe output in the ignored run directory.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/JigsawVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/jigsaw-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe jigsaw.nbt
    if ($LASTEXITCODE -ne 0) { throw "Jigsaw probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_JIGSAW = Join-Path $run.FullName jigsaw.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib jigsaw::tests::stock_jigsaws -- --include-ignored
```
