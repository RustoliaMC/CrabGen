# Java 26.4 feature write post-processing

[postprocess::Rules](../../versions/java-26-4/src/postprocess.rs) models the
generic mark that follows a successful `WorldGenRegion.setBlock` during
decoration of a fresh normal Overworld. Resolve the four state IDs once
with `Rules::load(&blocks)`. Call `rules.target([x, y, z], new_state, flags)`
after each accepted region write, including same-state writes. Supply
absolute coordinates and a validated state ID.

| New state | Mark when bit 16 is clear |
|---|---|
| Brown mushroom or red mushroom | Written position |
| Soul sand or magma block | One block above |
| All other states | None |

Bit 16 (`UPDATE_KNOWN_SHAPE`) disables this check. The target returned by
the Rust function includes the protochunk build-height filter, so a magma
block at Y = 319 generates no stored mark. Append the target to its own
section in event order, preserving repetitions and crossings such as
Y = 15 to 16. [Terrain records](terrain-records.md) describe the packed
representation.

Water, lava, snow, ice, gravel, clay and regular sand have no generic
target. Explicit disk marks and scheduled spring fluid ticks remain
separate operations. Preserve existing [terrain marks](terrain-probe.md)
and any explicit marks from feature code. Direct chunk writes bypass the
region check.

## Verification

The stock 26.4 `WorldGenRegion.setBlock` bytecode checks bit 16 after
updating the chunk and block entity, then asks the new state for a
target. `ProtoChunk.markPosForPostProcessing` ignores out-of-range
targets. [PostProcessVectors.java](../../test/vanilla/PostProcessVectors.java)
checks the state rule independently with a getter that fails on any
world access. At each of three positions, 37,836 states returned no
target, two returned the written position and two returned the position
above. All 113,520 calls finished without a neighbor read. The Rust
test compares both ordinary and suppressed writes for all these cases.

Run from the checkout with a JDK and the [cache with reports](version-data.md)
at `test/runs/data-dev/26.4`. The local target file had SHA-256
`edcbbe5b4812286fa61d1882de09c8678bd143f5f862ab2eef57907a1faa91bc`.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$sha256 = '1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d'
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA256).Hash -ne $sha256) {
    throw 'Expected the pinned vanilla Java Edition 26.4 server'
}
$probe = (Resolve-Path test/vanilla/PostProcessVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/postprocess-dev/$(New-Guid)"
$run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw 'JAR extraction failed' }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=2 -cp $cp $probe targets.txt
    if ($LASTEXITCODE -ne 0) { throw 'Post-process probe failed' }
    Get-FileHash targets.txt
    Get-Content targets.txt | Select-String -NotMatch ' none$'
} finally {
    Pop-Location
}
$env:CRABGEN_POSTPROCESS_VECTORS = Join-Path $run.FullName targets.txt
cargo test --locked -p crabgen-java-26-4 --lib postprocess:: -j 3 -- --include-ignored
```
