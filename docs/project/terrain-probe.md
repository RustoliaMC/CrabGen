# Java Edition 26.4 materialized terrain probe

[TerrainVectors.java](../../test/vanilla/TerrainVectors.java) records the
normal Overworld after block material selection. It uses unmodified game
classes with fresh terrain. By default it skips carving. Each standard
row holds all 98,304 block state IDs and the positions marked for
postprocessing in one chunk.

## Generation path

1. Bind the vanilla block tags from the pinned server data pack. Verify
   that bedrock is uncarvable and dirt can be recognized after carving.
   Load the built-in Overworld noise settings and multinoise biome preset.
   Create a seeded random state. The probe uses in-memory palettes only.
2. Run `createNoiseBiomes` for the target chunk and eight neighbors.
   Supply those quart samples to the generator's `createBiomes` for the
   center chunk. This uses the stock cached biome lookup at block resolution.
3. Call the private `NoiseBasedChunkGenerator.createNoiseChunk` factory
   with the same empty context as the [aquifer probe](aquifers.md). Use
   its volume and cached density samplers to construct the game's
   `ChunkTerrainBuilder` with the Overworld material rule.
4. For `--carvers`, call the generator's private `generateCarvingMask`
   with its Overworld biome resolver and an empty blender. Passing no
   region makes the game query source biomes directly. Without this
   option the mask stays null.
5. Call `fillChunk` with the chosen mask. Read the generated block
   states from the center `ProtoChunk`. Unpack every section's postprocessing
   list into absolute positions and record membership as one bit per block.

This includes biome-conditioned surface layers, local surface extensions,
bedrock, underground materials and large ore veins. It excludes
structures, old terrain blending, feature decoration, lighting,
entities, gameplay ticks and save serialization. A set bit marks future
postprocessing. The probe does not perform those updates. This deliberately
isolates a subset of the stock terrain pass for comparison with Rust.

## Reproduce the reference

Use PowerShell 7, JDK 25 and the pinned 26.4 server bundle. First follow
the [density setup](../../test/vanilla/DensityVectors.md#reproduce-the-probe),
then the [eight-chunk volume check](density-26.4.md#volume-checks) and
[boundary check](aquifers.md#evidence-and-reproduction) in the same session.
These steps leave `$cp`, `$run`, `chunks.txt` and `boundary.txt` available.
From the repository root run

```powershell
$terrain = (Resolve-Path test/vanilla/TerrainVectors.java).Path
Push-Location $run.FullName
try {
    @(
        '-4626 8828', '-11478 10255', '4449 7185', '-7028 -10897',
        '11348 -7881', '-11305 4147', '-4690 5491', '534 1638',
        '10786 7296', '11072 3705', '1693 3635', '-8972 1849',
        '-12144 10823', '-672 8183', '-4065 1227', '456 -10294',
        '-2544 -4951', '8913 -12040', '-4119 -6503', '-7653 -7876'
    ) | ForEach-Object { "12345 $_" } | Set-Content -Encoding utf8NoBOM special.txt

    $expected = @{
        'chunks' = 'e96bd1498ab9ba27455ce1433134abf9d980919032933309cce6e46183b4acd8'
        'boundary' = '43c2c3de0b7d2de9de130066899f110dd14a46bdf9a0f1b7b5a550494ac9a046'
        'special' = '9592bb1cc03b80944968d4fdea803c4437ab0d6f9242195ea1047ae6ee7997da'
        'chunks-carved' = '67586ecfa6fbf744bc002d631cd7c08dc0827db000ebd1b3587b96fe6d214c95'
        'boundary-carved' = '7d7d44897d044d4d0e880d690e1d722fe6a13e67b9c319a9f3eace16939c2833'
        'special-carved' = 'd6ec9a98c73ec6deb9491498ac8707950614697560982cb1997bd27684a2a7b3'
        'special-audit' = '874e6a5883777f13a79c74684646e4d23c7fecb8271702f4a300cf17ae5ffe9d'
    }
    foreach ($case in $expected.Keys) {
        $source = ($case -split '-')[0] + '.txt'
        $options = @()
        if ($case.EndsWith('-carved')) { $options = @('--carvers') }
        if ($case.EndsWith('-audit')) { $options = @('--audit-extensions') }
        $out = "terrain-$case.txt"
        & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $terrain $source $out @options
        if ($LASTEXITCODE -ne 0) { throw "Terrain probe failed on $case" }
        $hash = (Get-FileHash -LiteralPath $out -Algorithm SHA256).Hash
        if ($hash -ne $expected[$case]) { throw "Unexpected $case transcript $hash" }
    }
} finally {
    Pop-Location
}
```

Keep input and output under the ignored `test/runs` directory.
Input is UTF-8 without a byte-order mark. Each nonempty row contains a
signed seed and signed chunk X and Z. Lines starting with `#` are ignored.
The output must be a new path. Ignore any partial output on failure.

## Reading the transcript

Each space-separated row repeats the seed and chunk coordinates and
appends 98,304 unsigned decimal values. For a row value `v`, `v >> 1`
is the stock block state ID and `v & 1` is the postprocessing flag. Resolve
IDs against the matching [local block state report](version-data.md).
The rows use UTF-8 with LF line endings and no header.

The order is local X outermost, local Z next and absolute Y from −64
through 319 innermost. The zero-based index after dropping the first
three columns is `(local_x * 16 + local_z) * 384 + (y + 64)`. For example,
the first block at seed 12345, chunk (1008, 1008) has value 176. It decodes
to state 88, bedrock, without a postprocessing mark.

## Measured Java output

OpenJDK 25.0.1 on Windows x86-64 produced the following counts.
The pilot and boundary inputs share three chunks. Their complete output
rows matched in the independent default runs. The special set adds 20
chunks for a total of 73 distinct seed and chunk combinations.

| Set | Chunks | Blocks | Distinct block names | Marks before carving | Marks with carving | Block states changed by carving |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Pilot | 8 | 786,432 | 15 | 120 | 221 | 4,679 |
| Boundary | 48 | 4,718,592 | 18 | 3,641 | 4,871 | 53,078 |
| Special | 20 | 1,966,080 | 37 | 672 | 909 | 11,894 |

The special set includes one red sandstone, eight raw copper, six raw
iron, 12 ice, 495 powder snow, 987 mud and 256 mycelium blocks in both
modes. The default run marked 633 water and 39 lava positions. The carved
run marked 870 water and 39 lava positions. The counts describe the Java
reference before any comparison with a Rust material implementation.

## Surface extension audit

The optional `--audit-extensions` mode compares each complete uncarved
chunk with direct `fillColumn` calls on fresh noise using the same biomes.
The direct calls skip the eroded badlands and frozen ocean extensions.
This measures changed block states, beyond simply locating candidate
biomes. A change outside one of the three expected biomes fails the audit.

The audit file repeats the seed and chunk coordinates followed by three
pairs of counts. Each pair gives changed columns, then changed blocks.
The order is eroded badlands, frozen ocean and deep frozen ocean. These
seven seed 12345 chunks showed a difference. The other 13 had none.

| Biome | Chunk X | Chunk Z | Changed columns | Changed blocks |
| --- | ---: | ---: | ---: | ---: |
| Eroded badlands | −4626 | 8828 | 33 | 288 |
| Eroded badlands | −11478 | 10255 | 50 | 153 |
| Eroded badlands | −4690 | 5491 | 17 | 138 |
| Frozen ocean | 4449 | 7185 | 223 | 4,625 |
| Frozen ocean | −7028 | −10897 | 92 | 1,647 |
| Deep frozen ocean | 11348 | −7881 | 187 | 3,251 |
| Deep frozen ocean | −11305 | 4147 | 119 | 1,808 |

## Ordered postprocessing lists

Append `--postprocessing` to the default command or after `--carvers` to
capture the original section lists before converting them to membership
bits. This mode is independent of the surface extension audit. Each row
begins with `seed chunkX chunkZ`, followed by 24 slash-delimited lists in
ascending section Y order, −4 through 19. Each slash starts a section,
including empty ones. The numbers are decimal packed shorts with local X
in bits 0–3, Y in 4–7 and Z in 8–11.

The following check compares the isolated fill pass with the
[terrain records](terrain-records.md) around the two stopped frozen pilot
saves. It reads 444 neighboring chunks at distances two, three and four
from the selected square. Use the same `$terrain`, `$run` and `$cp` as above.
The output must be a new file.

```powershell
$env:CRABGEN_POSTPROCESSING = Join-Path $run.FullName 'updates.txt'
Push-Location $run.FullName
try {
    $rows = foreach ($x in 1004..1043) {
        foreach ($z in 1004..1043) {
            if ($x -lt 1007 -or $z -lt 1007 -or $x -gt 1040 -or $z -gt 1040) {
                "12345 $x $z"
            }
        }
    }
    $rows | Set-Content -LiteralPath neighbors.txt -Encoding utf8NoBOM
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $terrain neighbors.txt updates.txt --carvers --postprocessing
    if ($LASTEXITCODE -ne 0) { throw 'Ordered probe failed' }
    Get-FileHash -LiteralPath updates.txt -Algorithm SHA256
} finally {
    Pop-Location
}
cargo test --release --locked -p crabgen-app --lib neighbor_postprocessing -- --ignored --nocapture
```

The ordered probe produced 28,904 requests with no repeated positions,
in ascending X, ascending Z, descending Y order within each section.
OpenJDK 25.0.1 produced SHA-256
`b36177144458d395b14c72499ab2002755ab9a36c61fc41e920e557e46f86fee`.
The Rust test checks every pre-decoration list against the flag encoder,
then checks order and repetitions in the saved lists independently.
