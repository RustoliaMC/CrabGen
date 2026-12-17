# Normal Overworld density and biomes in 26.4

The [26.4 provider](../../versions/java-26-4/src/lib.rs) runs offline.
Start with a [local data cache](version-data.md) prepared with `--reports`.
A caller can share one immutable `Biomes` per seed. It owns the climate table
and a `Router` that resolves names, noise streams and spline knots at startup.
Each worker takes a sampler. No mutable cache or climate tie cursor is shared
between workers. No generation method starts Java or reads from disk.

- Use `router.sampler()` for scalar lookups. Use `router.volume_sampler()` for
  samples within the full chunk density volume. Their interpolation orders
  differ. At seed 12345 and (16128, −59, 16128), stock scalar density has
  bits `3d50fcfe` and volume density has bits `3d50fcfd`. The two modes
  have independent caches. A 5 × 49 × 5 table holds the corners of one
  chunk on the 4 × 8 × 4 lattice per active upscaled input. Every hit checks
  the full coordinate, so collisions affect only recomputation.
  The volume path reuses the [vertical interpolation step](performance.md#interpolation-experiment)
  while consecutive samples remain inside the same cell and column.
- Use `biomes.sampler().section([chunk_x, section_y, chunk_z])` to compute
  the 4,096 biome IDs in a section. Resolve IDs with `biomes.name(id)`.
  Each worker retains up to 102 source columns. On a miss it walks all
  sections of the owning chunk from bottom to top, resolving 64 quarts
  per section in X, Y, Z loop order, before [biome zoom](../../crates/crabgen-worldgen/BIOME.md).
  The cursor starts fresh per column to isolate ties across tasks.
- This provider assumes a fresh world, empty structure influence and no
  old terrain blending. Block placement, fluids and final saved chunk
  equality need separate evidence. These tests cover the normal Overworld.

## Scalar checks

Run the [density probe and pilot](../../test/vanilla/DensityVectors.md)
and keep that PowerShell session. From the repository root, run

```powershell
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_DENSITY = Join-Path $run.FullName pilot-out.txt
cargo test --locked --release -p crabgen-java-26-4 --test density -- --ignored --nocapture
```

For edge coverage, use the same probe, classpath and directory. Python 3
writes 90 boundary cases and 400 pseudorandom points per seed.

```powershell
Push-Location $run.FullName
try {
    @'
from random import Random
r = Random(5136)
with open('edges.txt', 'x') as out:
    for s in (0, 1, -1, -(2**63), 2**63-1, -1605467072):
        for x in (-29999984, -16384, -513, -1, 0, 1, 511, 512, 29999983):
            for y in (-64, -60, -40, 0, 1, 63, 127, 240, 256, 319):
                print(s, x, y, -x-1, file=out)
        for _ in range(400):
            print(s, r.randrange(-29999984, 29999984), r.randrange(-64, 320),
                  r.randrange(-29999984, 29999984), file=out)
'@ | python -
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $probe edges.txt edges-out.txt
    if ($LASTEXITCODE -ne 0) { throw 'Edge probe failed' }
} finally {
    Pop-Location
}
$env:CRABGEN_DENSITY = Join-Path $run.FullName edges-out.txt
cargo test --locked --release -p crabgen-java-26-4 --test density -- --ignored --nocapture
```

Windows x86-64 release results matched every raw float in the 2,048 pilot
and 2,940 edge rows. Each row compares six climate values, final density
and chunk surface level, for 39,904 comparisons.

## Volume checks

Run the [chunk probe](../../test/vanilla/AquiferVectors.java) from the same
PowerShell session. The inputs use chunk coordinates. The output contains
every block's density and the stock fluid decision before material rules.

```powershell
$volume = (Resolve-Path test/vanilla/AquiferVectors.java).Path
Push-Location $run.FullName
try {
    @(
        '12345 1008 1008', '12345 1024 1024', '12345 1039 1039', '12345 -1 -1',
        '0 0 0', '-1 -1 0', '-9223372036854775808 17 -17', '9223372036854775807 1874998 -1874999'
    ) | Set-Content -Encoding utf8NoBOM chunks.txt
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $volume chunks.txt volume.txt
    if ($LASTEXITCODE -ne 0) { throw 'Volume probe failed' }
} finally {
    Pop-Location
}
$env:CRABGEN_VOLUME = Join-Path $run.FullName volume.txt
cargo test --locked --release -p crabgen-java-26-4 --test volume -- --ignored --nocapture
```

Across these eight chunks Rust matched the raw bits of all 786,432
volume density values. The scalar path would give 66,066 different values.
The same test also compares the [fluid classification and update flag](aquifers.md)
before surface rules, carvers and structures.

## Saved biome checks

Use the [frozen trials](testing.md#run-fresh-trials). After accepting the
EULA, run the second command to create the origin trial in a new directory.
The comparator reads stopped saves and exits unsuccessfully on a mismatch
or a missing cell. Use your actual trial paths.

```sh
cargo run --locked --release --example check_biomes -- test/runs/data-dev/26.4 test/runs/repeat/02-frozen/world
python test/vanilla/vanilla.py --accept-eula --seed 0 --center 0 0 --side 512 --modes frozen --processors 6 --compare --out test/runs/zero-origin
cargo run --locked --release --example check_biomes -- test/runs/data-dev/26.4 test/runs/zero-origin/01-frozen/world --seed 0 --side 512 --x 0 --z 0
```

| Seed | X and Z blocks, inclusive | Full chunks | Saved biome values compared | Differences |
|---|---|---:|---:|---:|
| 12345 | 16128 through 16639 | 1,024 | 100,663,296 | 0 |
| 0 | −256 through 255 | 1,024 | 100,663,296 | 0 |

This checks biome names independently of palette entry order across all
24 sections of each chunk. Rare equal-distance ties may depend on traversal
history. Validate further seeds and worker counts before generalizing.
