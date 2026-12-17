# Overworld structure placement in Java Edition 26.4

[Placement](../../versions/java-26-4/src/placement.rs) determines which
chunks a structure set can nominate. A candidate must still pass local
biome, height and generation checks. Structure selection, start creation,
piece layout, terrain influence and references belong to later stages.

The [shared grid](../../crates/crabgen-worldgen/src/placement.rs) validates
spacing, separation and salt at construction. It performs floor division
at negative coordinates and consumes X draws before Z. The 26.4 provider
loads the settings and applies its frequency and exclusion rules. The
[26.3 trial chamber control](structures-26.3.md) separately checks that
seed 12345 selects (1022, 1029) in the cell containing (1024, 1024).
A grid match alone cannot establish that the start generates.

## Querying placement

Build `Placements::overworld(&data)` once from a verified
[local generation cache](version-data.md). Both cache profiles work.
The immutable settings can be shared across seeds and workers. Each query
uses its own local Java-compatible random stream.

- `random_spread()` lists the 17 applicable random spread sets by
  namespaced ID. `get("minecraft:villages")` selects one set.
- `candidate(seed, [cx, cz])` gives the chosen X and Z chunk coordinates
  in the grid cell containing the query. It also reports whether frequency
  and exclusion each allow that selected position. Several queries in the
  same cell return the same candidate, which can lie outside a selection.
- `accepts(seed, [cx, cz])` tests the exact queried chunk against all three
  conditions. Use this when visiting every chunk in a selection.
- `strongholds()` returns the concentric ring settings separately. The
  stock settings request 128 positions, a distance parameter of 32,
  initial spread 3 and 39 preferred biomes. Use [ring positions](rings.md)
  for seeded generation and relocation toward preferred biomes.

The [loader](../../versions/java-26-4/src/placement/load.rs) checks whether
any structure in each set can use any biome in the Overworld. It expands
nested biome tags. The 26.4 `minecraft:is_overworld` tag has the same 57
members as the normal Overworld climate report. The dimension filter
leaves out End cities, Nether complexes and Nether fossils. This filter
does not predict the biome at a candidate position.

## Decision order

Divide chunk coordinates by the set spacing with floor division. Seed a
legacy stream with the world seed, placement grid coordinates and set salt.
The offset range is spacing minus separation. Linear spreads draw once
per axis. Ocean monuments and woodland mansions use triangular spreads
and draw twice per axis, averaging the two nonnegative integers with
truncation. Complete the X draws before moving to Z.

The pinned Overworld contains three frequency reductions.

| Set | Method | Decision at the selected chunk |
| --- | --- | --- |
| Pillager outposts | `legacy_type_1` | Reseed from the world seed and 16-chunk groups, discard one integer and require a zero draw from five values. |
| Buried treasures | `legacy_type_2` | Use the historical salt 10387320 and compare a float draw to the configured frequency. |
| Mineshafts | `legacy_type_3` | Use the large feature seed and compare a double draw to the widened float frequency. |

Outposts also exclude a village placement within ten chunks on each axis,
including the edges and corners. An actual village start is unnecessary.
The Rust check visits only the village cells intersecting this square.
The loader verifies that the referenced grid itself has neither a
frequency restriction nor another exclusion. No neighboring chunk needs
to have finished generating.

## Reproduce the stock comparison

Prepare the [embedded data cache](version-data.md#prepare-a-cache) and
follow the [Java classpath setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe).
Keep that PowerShell 7 session with JDK 25, `$cp` and `$run`. From the
repository root, run

```powershell
$placement = (Resolve-Path test/vanilla/PlacementVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $placement placements.txt
    if ($LASTEXITCODE -ne 0) { throw 'Placement probe failed' }
    $hash = (Get-FileHash -LiteralPath placements.txt -Algorithm SHA256).Hash
    if ($hash -ne '54fa6250979b8e8376f238690dddee30c2a96d729802d99f6db1ab11b95d80c1') {
        throw "Unexpected placement transcript $hash"
    }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4-raw).Path
$env:CRABGEN_PLACEMENT = Join-Path $run.FullName placements.txt
cargo test --locked --release -p crabgen-java-26-4 --lib placement -- --include-ignored
```

[PlacementVectors.java](../../test/vanilla/PlacementVectors.java) loads
the bundled stock server data pack and world registries, including biome
tags. The probe enumerates the sets returned by
`ChunkGeneratorStructureState.createForNormal`. Each `spread` row records
the seed, set ID, query X and Z, selected X and Z, independent frequency
and exclusion decisions, then the game's `isStructureChunk` result at
the selected and queried chunks. Each `rings` row records only seed, set
ID, count, distance, spread and preferred biome count. Output is UTF-8
with LF separators. Use a new path under the ignored `test/runs` directory.

The [Rust tests](../../versions/java-26-4/src/placement/tests.rs) matched
all 35,410 spread rows and five ring metadata rows with OpenJDK 25.0.1
on Windows x86-64. Seeds were 12345, 0, −1 and both signed 64-bit
extremes. Queries include negative cell boundaries, pilot coordinates,
world edges and reproducible pseudorandom positions. These are query
counts and may revisit the same grid cell.

| Set | Queries | Passed frequency | Passed both restrictions |
| --- | ---: | ---: | ---: |
| Pillager outposts | 5,170 | 1,049 | 635 |
| Buried treasures | 10,290 | 85 | 85 |
| Mineshafts | 10,290 | 35 | 35 |
| Other 14 random spread sets | 9,660 | 9,660 | 9,660 |
