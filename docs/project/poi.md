# Java 26.4 points of interest

Use [poi::Rules](../../versions/java-26-4/src/poi.rs) on freshly
generated Overworld chunks after all block placements are complete.
The rules derive points of interest (POIs) from final block states.
They assign all initial tickets as free. Applying this process to a
played world would erase existing claims.

Compile once with `Rules::load(&pack, &blocks)` and call
`rules.record([chunk_x, chunk_z], &chunk.blocks)`. Supply the complete
98,304-state volume in X-fastest, then Z, then Y order starting at −64.
The input must use the same block report as the rules.

- `Ok(None)` means the chunk has no points. Leave its Anvil slot absent.
  An area with no points needs no POI region file.
- `Ok(Some(document))` supplies a named NBT document with an empty root
  name, `DataVersion` 5136 and the `Sections` compound. Use the
  corresponding chunk position in `dimensions/minecraft/overworld/poi`.
  Only nonempty sections are present.
- Each section uses its decimal Y coordinate as the key and contains
  `Valid` as byte 1 plus a `Records` list. Each record contains an
  absolute `pos` int array and namespaced `type`. The `free_tickets`
  integer is omitted at zero.

## Registration and order

The [prepared cache](version-data.md) provides the 21 registered
POI names, block states and block tags. The block-to-type associations
and ticket rules are native to this version. The 13 workstation types
and the head half of each colored bed have one ticket. A bell creates
a meeting point with 32. Bee nests, beehives, nether portals,
lodestones, lightning rods and test instance blocks have zero.
Bed feet and straw beds create no points.

Each section scan advances X, then Y, then Z. Java keys points by
`(local_x << 8) | (local_z << 4) | local_y`. The
[section encoder](../../versions/java-26-4/src/poi/section.rs)
reproduces the stock short-key hash table's linear probing and
descending rehash traversal. When packing the list, the value stream
visits key zero first, then occupied buckets in ascending order.
This distinction matters for ordered NBT comparisons. The encoder
allocates the table only after finding a point.

## Stock evidence

[PoiVectors.java](../../test/vanilla/PoiVectors.java) checks the
registered type and initial ticket count of every state. The
[Rust tests](../../versions/java-26-4/src/poi/tests.rs) matched
all 37,840 states, including 496 with a POI. The Java fixture uses
`SectionPos.blocksInside()`, `PoiSection.add`, `pack` and the stock
section codec to exercise 12,024 points in chunk (−17, 32).
All 24 sections matched, including an entirely occupied section and
multiple resizes.

[check_poi](../../examples/check_poi.rs) reads each stopped save's
terrain palettes, builds fresh POI records and compares decoded NBT.
The check rejects unexpected or missing slots and compares list order,
integer widths and field presence. The three 512 × 512 block trials
all matched.

| Trial | Seed | Absent slots | Occupied slots | Occupied with negative X or Z | Sections | Points |
|---|---:|---:|---:|---:|---:|---:|
| Pilot 02 frozen | 12345 | 1,010 | 14 | 0 | 17 | 22 |
| Pilot 03 frozen | 12345 | 1,010 | 14 | 0 | 17 | 22 |
| Zero origin 01 frozen | 0 | 1,000 | 24 | 13 | 26 | 31 |

The stopped saves contained fisherman workstations, homes and bee
nests. The synthetic fixture covers all 21 types. The stopped-save
comparison uses vanilla's final blocks as input and does not measure
the accuracy of Rust structure or feature placement.

## Reproduction

Use PowerShell 7, JDK 25, [pilot libraries](testing.md) and a local
cache with reports at `test/runs/data-dev/26.4`. The Java probe
runs in a private directory without starting a server.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/poi-dev/$(New-Guid)"
$run.FullName
$probes = @("test/vanilla/PoiVectors.java")
& "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -proc:none -encoding UTF-8 -cp $cp -d $run.FullName @probes
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" PoiVectors poi.txt poi.nbt
    if ($LASTEXITCODE) { throw "Stock point of interest probe failed" }
    Get-FileHash poi.txt,poi.nbt
} finally {
    Pop-Location
}
$env:CRABGEN_POI_VECTORS = $run.FullName
cargo test --locked -p crabgen-java-26-4 --lib -j 3 --message-format short -- poi:: --include-ignored --nocapture
```

| Local fixture | SHA-256 |
|---|---|
| `poi.txt` | `c53ffbe058da3a54cd81c2d1afdad9c24efd3704f5db64e406548c65fca44935` |
| `poi.nbt` | `ec3e27545b8bdc4edf2603f8dfb14b74a5edd3a6eaba590c76532acba2453b9e` |

Run the independent read-only save checks after the trial servers exit.

```powershell
cargo build --locked --release --example check_poi -j 3
if ($LASTEXITCODE) { throw "Build failed" }
foreach ($run in @("02-frozen","03-frozen")) {
    & "target/release/examples/check_poi.exe" test/runs/data-dev/26.4 "test/runs/pilot/$run/world"
    if ($LASTEXITCODE) { throw "Pilot comparison failed" }
}
& "target/release/examples/check_poi.exe" test/runs/data-dev/26.4 test/runs/zero-origin/01-frozen/world --seed 0 --center 0 0
```
