# Underwater magma in Java Edition 26.4

[The feature](../../versions/java-26-4/src/magma.rs) starts at a water
block and searches downward. The five-block limit includes the origin.
A floor four blocks below is eligible. One five blocks below is too far.

The next 27 floats correspond to a three-block cube centered at that
floor, X fastest, then Y, then Z. Test each chance before reading the
candidate state. Reject air and water. The block below and the four
horizontal neighbors must each completely occlude their face toward
the candidate. The upper neighbor may be open. Accepted flag-2 writes
mark the position above for [postprocessing](postprocess.md).

## Checking the material rules

The [lighting rules](light.md) supply the projected faces of stairs,
slabs, snow and other partial shapes. Raw face occlusion has some
exceptions to the lighting shortcuts. Tinted glass has no occluding
face. A composter covers all faces except its top. Ordinary carpets,
comparators and repeaters cover their bottom face.

[MagmaVectors.java](../../test/vanilla/MagmaVectors.java) records the
six full-face bits, water and air flags on all 37,840 stock states.
The comparison matched all eight bits on every state. Use the verified
[26.4 cache](version-data.md), stopped [pilot](testing.md) and JDK 25
from PowerShell in the repository root.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/magma-dev/$(New-Guid)"
$probe = (Resolve-Path test/vanilla/MagmaVectors.java).Path
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=2 -Xmx1800m -cp $cp $probe states.bin
    if ($LASTEXITCODE) { throw "Magma probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_MAGMA = Join-Path $run.FullName states.bin
cargo test --release --locked -p crabgen-java-26-4 --lib magma:: -- --include-ignored
```

Use the [combined placement replay](neighborhood.md) to compare scheduled
attempts, stream counts, final states, live heights and ordered marks.
