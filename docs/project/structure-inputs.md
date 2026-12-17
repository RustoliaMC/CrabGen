# Structure density in the stopped 26.4 pilots

The [Rust diagnostic](../../examples/structure_inputs.rs) reads saved
structure metadata to isolate its effect on terrain. It compares the same
chunk with and without the structure density term. It never writes to a
save. The optional `--fresh` mode creates starts and references directly from
the seed. Neither mode places the structure blocks.

## Fresh layouts

The [structure provider](../../versions/java-26-4/src/structures.rs)
combines [center-height sets](starts.md), [mineshafts](mineshafts.md),
[ruined portals](portals.md), [jigsaws](jigsaw.md), [strongholds](stronghold.md)
and [mansions](mansions.md). Build one
`Structures::overworld(&data, &terrain, &placements)` per seeded world.
Independent `in_chunk` calls find initial pieces owned by one chunk.
`tile(min, max)` prepares a rectangle with both corners inclusive, plus
eight extra chunks on all sides. Each working set supports up to 64
targets per axis. Retain the immutable tile across workers, query
`tag(position)` for the initial NBT and pass `density(position)` to
`Worker::with_structures`. Adjacent tiles can overlap. Queries outside
the target rectangle fail even inside the dependency border.

The [pilot replay](../../examples/structure_inputs/fresh.rs) checks all
start keys and child counts over each 48 × 48 chunk window including
the eight-chunk border. It also checks all ordered reference arrays in the
inner 32 × 32 square. Saved child fields can change during placement.
Compare full initial tags separately using the family probes.

| Seed | Minimum chunk X and Z | Reference tables | Starts including border | Children including border | Packed references |
| --- | ---: | ---: | ---: | ---: | ---: |
| 12345 | 1008 | 1,024 | 24 | 2,276 | 445 |
| 0 | −16 | 1,024 | 19 | 1,779 | 394 |

All these checks matched the frozen saves. The two seed 12345 trials
also matched all 1,867,776 stock density words on the perimeter described
below using seed-derived geometry. These samples contain no stronghold
starts. All six ruined portals lie outside the interior squares.
The diagnostic reports differences between pre-placement and saved
child tags separately. Both seed 12345 trials differed on one igloo,
five mineshafts and three cold ruins. Seed 0 differed on six mineshafts
and a beached ship. These observations do not establish per-field causes.
The two squares have no woodland mansion starts. Separate probes cover
that family. The remaining block
and postprocessing differences below are still present.

```sh
cargo run --release --locked -p crabgen --example structure_inputs -- test/runs/data-dev/26.4 test/runs/zero-origin/01-frozen/world --fresh
cargo run --release --locked -p crabgen --example structure_inputs -- test/runs/data-dev/26.4 test/runs/pilot/02-frozen/world --fresh
```

For the two seed 12345 pilots, add `--density PATH` to compare the bit
patterns with a fresh stock probe file produced below.

## Run the diagnostic

Use the [offline cache with reports](version-data.md) and the two
[stopped frozen worlds](testing.md) for normal seed 12345. The example
checks the 156 partial `minecraft:terrain` chunks on the perimeter of
the square from chunk 1004 to 1043 inclusive. This is ring four around
the selected 512 × 512 blocks.

```sh
cargo test --locked -p crabgen --example structure_inputs
cargo run --release --locked -p crabgen --example structure_inputs -- test/runs/data-dev/26.4 test/runs/pilot/02-frozen/world
cargo run --release --locked -p crabgen --example structure_inputs -- test/runs/data-dev/26.4 test/runs/pilot/03-frozen/world
```

The example requires the expected count of chunks with adjusted starts,
matching biomes and exact prefixes for the recovered terrain updates.
It reports block differences and additional saved events separately.
The optional `--density` check below also requires identical floating-point
bits for each sample.

## Reconstructing the inputs

1. Look up each key of `structures.References` in the cached
   `worldgen/structure` registry. Skip absent or `none` terrain adaptation.
   Read each packed long as signed chunk X in the low 32 bits and signed Z
   in the high 32 bits. Follow the reference to `structures.starts` under
   the same key and check the stored origin.
2. Keep the original order of reference arrays, `Children` and junction
   lists. Read each inclusive `BB` in X, Y, Z order. Retain pieces whose
   horizontal bounds intersect the target chunk expanded by 12 blocks
   on every side. Touching this boundary counts.
3. A rigid jigsaw contributes its box with the signed
   `ground_level_delta` from the minimum Y. A terrain-matching jigsaw
   contributes no box. Both can contribute junctions at `source_x`,
   `source_ground_y`, `source_z` strictly inside the expanded horizontal
   boundary. Keep repeated junctions. The density sampler sums boxes
   first, then junctions.

Both pilots had trial chambers at (1004, 1036) and a snowy village at
(1007, 1045). Sixteen chunks referenced one of these starts and three
referenced both. Two of the 19 contained no nearby boxes or junctions
after filtering. NBT compounds do not promise the original runtime
iteration order. The diagnostic sorts structure keys by name. Reversing
the two starts at X = 1004, Z = 1040 through 1042 changed no block states
or update flags in either trial. This leaves general accumulation order
unresolved.

## Evidence from partial chunks

All 15,335,424 biome cells matched in each trial. The table counts
differing block states. Each trial had 153 chunks with at least one
remaining difference.

| Trial | 137 chunks without adjusted starts | 19 referenced, adjustment off | Same 19, adjustment on | Reduction |
| --- | ---: | ---: | ---: | ---: |
| Frozen 2 | 50,273 | 12,441 | 8,888 | 3,553 |
| Frozen 3 | 50,188 | 12,479 | 8,926 | 3,553 |

The [isolated terrain pass](terrain-probe.md#ordered-postprocessing-lists)
gave 10,993 postprocessing requests in this ring. Using the recovered
starts removed exactly the three, six and four excess requests in
section Y = 0 of chunks (1004, 1034), (1004, 1035) and (1004, 1036).
Those three chunks reference trial chambers. This resolves the
[13 previously unexplained requests](terrain-records.md#why-postprocessing-needs-an-ordered-stream).

Each of the 3,744 saved section lists in each trial begins with the exact
generated sequence, including empty prefixes. The comparison uses
ascending local X, ascending Z and descending Y, with each short packed as
`x | y << 4 | z << 8`. The 10,980 terrain requests comprise 10,555 in
the unaffected group and 425 in the referenced group. Saved lists still
have 744 additional requests, including 64 repeats. A partial chunk can
receive later writes from neighbors. Neither the saved status nor these
counts establish which features caused those writes. These results do
not demonstrate full chunk parity.

## Optional independent stock density check

[StructureInputs.java](../../test/vanilla/StructureInputs.java) reads
the pilot's inline zlib records with Java NBT, reconstructs the jigsaw
geometry and passes all pieces to the unmodified 26.4
`Beardifier.forStructuresInChunk`. Its minimal structure manager supplies
the starts in the same chosen key order. Only projection, bounds, ground
delta and junctions are needed. The probe omits template loading and
placement. Run it with JDK 25 in an isolated ignored folder.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$sha256 = '1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d'
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA256).Hash -ne $sha256) {
    throw 'Expected the pinned vanilla Java Edition 26.4 server'
}
$probe = (Resolve-Path test/vanilla/StructureInputs.java).Path
$world = (Resolve-Path test/runs/pilot/02-frozen/world).Path
$run = New-Item -ItemType Directory -Path "test/runs/structure-dev/$(New-Guid)"
$reference = Join-Path $run.FullName density.bin
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw 'JAR extraction failed' }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $probe $world $reference
    if ($LASTEXITCODE -ne 0) { throw 'Structure probe failed' }
    Get-FileHash -LiteralPath $reference -Algorithm SHA256
} finally {
    Pop-Location
}
cargo run --release --locked -p crabgen --example structure_inputs -- test/runs/data-dev/26.4 $world --density $reference
```

Repeat with `03-frozen`. For each referenced chunk in ascending chunk X
then Z, the binary stream stores two big-endian signed chunk coordinates,
then 98,304 big-endian binary32 words, X fastest, then Z, then Y from
−64 through 319. The two independent probe runs both produced SHA-256
`6d3f40fc12b58190c33a183897acbcc86e668c72ca3d52e14e751d75866743f3`.
Rust matched all 1,867,776 samples bit for bit in each trial.
