# Structure templates for Java Edition 26.4

The [template reader](../../versions/java-26-4/src/templates.rs) loads a
local gzip-compressed NBT resource. It preserves block and entity records,
alternate palettes and embedded NBT for use by structure pieces. This
provider stage works independently of a server and of [start selection](starts.md).

## Reading a template

Open a [verified cache with reports](version-data.md), then create one
`BlockRegistry` from it. Use the same registry for all state ID lookups.
`Template::load(&data, &registry, "minecraft:igloo/top")` resolves a name
in `data/minecraft/structure`. The `minecraft:` namespace is optional.
`Template::decode(bytes, &registry)` accepts an in-memory gzip stream.
Both paths reject a registry bound to another DataVersion. A registry
created from a standalone report has no release identity. Use the verified
cache and `load` at the provider boundary.

- `size()` gives the original X, Y and Z dimensions.
- `palettes()` returns the state IDs of each palette in file order.
  For a chosen alternative, the state of a record is
  `template.palettes()[alternative][block.palette_index]`.
- `blocks()` returns unique local positions, palette indices and optional
  raw block entity compounds. The volume can be sparse.
- `entities()` returns precise positions, integer anchors and raw entity
  compounds. The two position fields have separate transformation rules.

The [shared reader](../../crates/crabgen-worldgen/src/templates.rs)
checks the verified pack against the registry fingerprint before loading.
The 26.4 wrapper requires data version 5136. The 26.3 provider uses the
shared reader against its own data version 5023 and block registry.
The [parser](../../crates/crabgen-worldgen/src/templates/read.rs) requires
the expected data version, positive dimensions, exactly one palette representation,
nonempty palettes of equal width and complete block state properties when
specified. It checks every slot and rejects duplicate or out-of-volume
blocks. Entity coordinates must be finite. The [NBT codec](../../crates/crabgen-nbt/src/lib.rs)
limits compressed and expanded streams to 16 MiB each. The template reader
allows 1,048,576 tags and 64 levels of nesting. Allocation follows the
actual records, independent of the declared volume.

## Transforming pieces

[Transform](../../crates/crabgen-worldgen/src/templates/transform.rs) uses
X, Y and Z coordinates. Mirror in local space first, rotate about the
local pivot second, then add the world origin. A left-right mirror changes
north and south. A front-back mirror changes east and west. Positive
quarter turns rotate north toward east.

- `block(position)` transforms an integer block or entity anchor. It
  computes intermediate values in signed 64-bit arithmetic and rejects
  final positions outside the signed 32-bit range.
- `point(position)` transforms the precise entity position relative to
  block centers. For example, reflecting X sends a fractional coordinate
  to `1 - x` while an integer block anchor goes to `-x`.
- `bounds(size)` returns an inclusive world-space box around the full
  transformed volume, including any empty space.
- [`state(&registry, id)`](../../crates/crabgen-worldgen/src/templates/state.rs)
  mirrors and rotates a registered state. Compute this once for each
  palette slot. Position and pivot have no effect on the state. Rules
  include directional connection names, rotation steps, rails, hinges,
  jigsaw orientations and axis-dependent stair corners. Fire and chorus
  plant keep their face properties. Anvils rotate without mirroring.

The reader retains file order. Vanilla's placement ordering, random
palette selection, processors, jigsaw assembly, placement-time metadata
changes, entity yaw and spawning remain outside this module. In particular,
transformed block states leave the raw NBT compounds untouched.

## Verification

The [Java probe](../../test/vanilla/TemplateVectors.java) enumerates
resources directly from the stock 26.4 JAR and calls
`StructureTemplate.load`, `StructureTemplate.getBoundingBox` and both
forms of `StructureTemplate.transform`. It calls the game's block state
mirror and rotation methods for the entire state registry. The
[replay](../../versions/java-26-4/src/templates/tests/vectors.rs) reads
the independently prepared cache.

| Comparison | Matched on Windows x86-64 with OpenJDK 25.0.1 |
| --- | ---: |
| Templates | 1,511 |
| Palettes, including 20 templates with eight alternatives each | 1,651 |
| Block records | 1,170,656 |
| Block records with embedded NBT | 5,590 |
| Entity records | 288 |
| Transformed boxes over all templates | 18,132 |
| State IDs over 37,840 states and 12 transforms | 454,080 |

All state results and twelve integer and fractional point pairs are
compared directly. Each template has direct size and record-count checks,
plus a rolling 64-bit checksum covering palette state IDs, block positions
and slots, entity positions and anchors, nested metadata and all twelve
transformed boxes. The metadata comparison sorts compound keys, includes
tag types and retains list order. Empty list element IDs are omitted by
the Java comparison. A checksum collision is possible. This test checks
reader behavior and geometry, without asserting final world placement.

Run the ordinary synthetic tests without any game data.

```powershell
cargo test --locked -p crabgen-java-26-4 --lib templates::tests
```

For the optional replay, use a local vanilla 26.4 server JAR, a prepared
cache with reports and JDK 25. Run the following from the repository root
in PowerShell 7. Keep the extracted libraries and vectors in the ignored
trial directory. The probe requires a new output file.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/TemplateVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/templates-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp $cp $probe templates.txt
    if ($LASTEXITCODE -ne 0) { throw "Template probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_TEMPLATES = Join-Path $run.FullName templates.txt
cargo test --locked -j 3 -p crabgen-java-26-4 --release --lib templates::tests -- --include-ignored
```
