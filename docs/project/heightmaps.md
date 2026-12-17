# Java 26.4 Overworld heightmaps

[The provider](../../crates/crabgen-worldgen/src/heightmaps.rs) computes four
saved heightmaps from a full normal Overworld chunk. It uses the block
registry and nested tags from the [local cache](version-data.md) with reports.
The generator can share one immutable `Rules` across workers. The Rust
implementation makes no Java calls.

## Inputs and encoding

Call `Rules::load(&pack, &registry)` once with the registry built from that
pack. Resolve section palette entries to `StateId` values. Pass the 98,304
IDs to `Rules::compute` in ascending Y, Z, X order, X fastest, starting at
Y = −64. Each map covers 256 columns. `first_available(x, z)` returns the
absolute Y just above the highest matching block, −64 for an empty column
or `None` outside the chunk.

| Saved key | Column predicate |
|---|---|
| `WORLD_SURFACE` | Any block outside the air tag |
| `OCEAN_FLOOR` | Member of `blocks_motion_in_heightmap` |
| `MOTION_BLOCKING` | That motion tag or a nonempty fluid |
| `MOTION_BLOCKING_NO_LEAVES` | Member of `blocks_motion_in_heightmap_no_leaves` or a nonempty fluid |

The block report omits fluid state. The [resolver](../../crates/crabgen-worldgen/src/heightmaps/predicates.rs)
recognizes waterlogged states and seven inherently wet block types. This
means even waterlogged leaves contribute to `MOTION_BLOCKING_NO_LEAVES`.
The two worldgen-only variants of surface and ocean floor use the same
predicates, applied at earlier stages of generation.

For each `kind` in `Kind::ALL`, store `maps.get(kind).packed()` as an NBT
long array at `Heightmaps[kind.key()]`. Heights relative to −64 range from
0 through 384 and require nine bits each. Column X + 16 × Z selects a slot
from low to high bits, seven slots per long. Entries never cross words.
The 37th long holds four heights. The encoder clears padding and the decoder
ignores padding. The save comparison checks the exact packed longs.

## Check stopped worlds

Run these commands from the repository root after [preparing reports](version-data.md)
and [running the pilot](testing.md). The [example](../../examples/check_heightmaps.rs)
only reads stopped worlds. It rejects missing maps, invalid states, malformed
arrays or any packed difference. Its defaults select a 512 × 512 square at
(16384, 16384) for seed 12345 with structures enabled.

```sh
cargo test -p crabgen-worldgen --lib heightmaps --locked
cargo run --release --locked --example check_heightmaps -- test/runs/data-dev/26.4 test/runs/pilot/02-frozen/world
cargo run --release --locked --example check_heightmaps -- test/runs/data-dev/26.4 test/runs/pilot/03-frozen/world
cargo run --release --locked --example check_heightmaps -- test/runs/data-dev/26.4 test/runs/zero-origin/01-frozen/world --seed 0 --x 0 --z 0
```

| Stock 26.4 saves | Seed | Chunks per axis | Packed arrays | Differing arrays |
|---|---:|---|---:|---:|
| Frozen 2 and 3 | 12345 | 1008 through 1039 | 8,192 | 0 |
| Normal 1 and 4 | 12345 | 1008 through 1039 | 8,192 | 0 |
| Frozen at origin | 0 | −16 through 15 | 4,096 | 0 |

The five saves contributed 5,242,880 height values. Each reconstruction used
its own save's blocks. The [pilot](vanilla-26.4.md) found differences
between vanilla runs, including 102 chunks with different heightmaps across
the frozen pair. Reconstructing both correctly tests the map calculations
and encoding. Generating the same blocks independently remains separate.

## Check all state predicates against Java

The optional [probe](../../test/vanilla/HeightmapVectors.java) initializes
the bundled vanilla registries and tags without launching a server. It calls
the four Java predicates and the fluid accessor on every state. It also
checks the two worldgen variants. Each output row contains a numeric ID,
the four predicate bits in table order starting at bit zero, and a fluid
bit. The [Rust test](../../versions/java-26-4/tests/heightmaps.rs) matched
all 37,840 rows in debug and release. The LF-terminated output from
OpenJDK 25.0.1 had SHA-256
`076cfb47891a80a74ad542f184802191dd9e900b590eebbae8dc52a85a2d6cd1`.

Use PowerShell 7 with `JAVA_HOME` set to JDK 25. Keep extracted JARs and
outputs in ignored `test/runs`. The probe requires a new `masks.txt`. If it
already exists from the same probe, run just the final test command.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$sha256 = '1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d'
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA256).Hash -ne $sha256) {
    throw 'Expected the pinned vanilla Java Edition 26.4 server'
}
$probe = (Resolve-Path test/vanilla/HeightmapVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/heightmaps-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw 'JAR extraction failed' }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $probe ../masks.txt
    if ($LASTEXITCODE -ne 0) { throw 'Heightmap probe failed' }
} finally {
    Pop-Location
}
cargo test --locked -p crabgen-java-26-4 --test heightmaps -- --ignored
```

## Nether and End

Use `Rules::compute_256` for 65,536 resolved states in ascending Y
from 0 through 255. Use `Heightmap::decode_256` for the packed maps in
these dimensions. Both still use nine bits per column and 37 longs per
map. The first free Y is 0 for an empty column and 256 above a solid
ceiling. [Stock comparisons](complete-records.md#nether-and-end-reference-saves)
recompute all four maps as part of the terrain record test.
