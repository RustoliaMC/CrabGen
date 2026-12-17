# Monster rooms in Java Edition 26.4

The [room generator](../../versions/java-26-4/src/rooms.rs) handles both
normal Overworld monster room slots. Bind `Rooms::load(&pack, &blocks)`
once, then pass the current live `RoomWorld`, absolute origin and counted
placement stream to `place`. It returns false on an unsuitable site. An
error can leave partial writes, so discard the working set before retrying.

## Placement and storage

- The radius including the wall is three or four in X and Z independently.
  Require solid floor and ceiling and one to five two-block-high openings
  in the perimeter. Check support up to two blocks below the origin.
- Descend within each X slice. An unsupported wall becomes cave air even
  if the old material normally resists replacement. A protected solid
  floor can consume a moss draw without changing state.
- Two chest searches each have up to three attempts. Exactly one adjacent
  block must be solid. Use the separate solid-render predicate for facing.
  Preserve the signed random long for the simple dungeon loot table.
- At the center, keep an existing spawner or try to install a new one.
  Draw a mob only when a spawner is present. For example a chest at the
  center can prevent the spawner even on a successful placement.
- Attach the generated NBT to the chunk containing the actual position.
  Replacing a block with a different block type invalidates its record.
  The [neighborhood](neighborhood.md) keeps these unpacked protochunk
  payloads by absolute position. Full chunks add `keepPacked` on promotion.

## Reproduce the stock comparison

Use JDK 25, PowerShell 7, the [local data cache with reports](version-data.md)
and an extracted [frozen trial](testing.md). Run from the repository root.

```powershell
$ref = (Resolve-Path test/runs/pilot/02-frozen).Path
$cp = (Get-ChildItem "$ref/versions","$ref/libraries" -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
$run = New-Item -ItemType Directory -Path "test/runs/room-dev/$(New-Guid)"
& "$env:JAVA_HOME/bin/javac" -proc:none -encoding UTF-8 -cp $cp -d $run.FullName test/vanilla/RoomVectors.java test/vanilla/DecorationVectors.java
if ($LASTEXITCODE) { throw "Probe compilation failed" }
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/java" -XX:ActiveProcessorCount=3 -Xmx2G -cp ".;$cp" RoomVectors rooms.nbt
    if ($LASTEXITCODE) { throw "Stock monster room placement failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
$env:CRABGEN_ROOMS = Join-Path $run.FullName rooms.nbt
cargo test --locked -p crabgen-java-26-4 --release --lib rooms:: -- --include-ignored
```

[RoomVectors.java](../../test/vanilla/RoomVectors.java) constructs sixteen
material profiles at X −16, Z 15. For each profile, use xoroshiro seeds
−32 through 31. The first four cases put Y at −64, −63, 315 and 316.
The others use −17. The probe deliberately exercises blocked spawner
sites. Stock logs a failed spawner lookup on the bedrock cases.

The [Rust replay](../../versions/java-26-4/src/rooms/tests.rs) matched all
1,024 outcomes including 682 successes, all 212,729 ordered writes, 50,998
counted draws and the following long in every trial. It also matched full
typed NBT for 1,100 chests and 615 spawners (319 zombie, 161 spider and
135 skeleton). The controlled level uses stock block entities without ticks.

For placement on naturally carved terrain use the
[streamed comparison](neighborhood.md#a-512--512-block-square). The
diagnostic order is fixed. A server can generate neighboring chunks in a
different order.
