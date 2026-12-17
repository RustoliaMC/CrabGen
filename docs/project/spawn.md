# Initial spawn in a normal Java 26.4 Overworld

[The spawn module](../../versions/java-26-4/src/spawn.rs) determines the
global Overworld spawn for [fresh level metadata](fresh-save.md). It
separates the generator's climate origin from the server's block search.
Player-specific respawn radius and later collision adjustments are
outside this search. The module does no I/O to the world.

## Use with the generator

1. Prepare the [verified cache with reports](version-data.md), a block
   registry and the seeded normal Overworld density router. Call
   `spawn::Origin::find(&pack, &router)`. The winning horizontal block and
   the generator's origin chunk are available through `block()` and
   `chunk()` before generating any chunks.
2. Load `spawn::Rules::load(&pack, &registry)` once. Call
   `rules.search(origin, read)` with a fallible reader that accepts
   `[chunk_x, chunk_z]` and returns a borrowed slice or owned volume of
   98,304 state IDs, X fastest, Z next, then Y increasing from −64 to 319.
   The reader's error must implement `From<spawn::Error>`.
3. Supply decorated blocks, including neighbor writes, as they would
   appear at spawn selection. The reader can generate on demand or use
   cached results. Prefetching can use `origin.candidates()` but the first
   successful candidate in iterator order always wins. A missing chunk,
   short volume or unknown state fails the search. The scan retains only
   one candidate volume at a time.
4. Inspect `Spawn.inspected` and `Spawn.fallback`. The returned
   `Spawn.block` is global X, Y, Z with zero pitch and yaw. Validate the
   position and the planned coverage before writing metadata. A surface
   at the build ceiling can yield Y = 320, outside the fresh metadata
   builder's accepted range. Do not silently clamp it.

## Selection rules

The stock `NoiseSpawnFinder` scores the two `spawn_target` entries in
the normal Overworld noise settings. Each constrains continents, erosion,
ridges, temperature and vegetation. Sample the densities at Y = 0 with
X and Z rounded down to multiples of four. Convert both bounds and
samples to climate units by multiplying in single precision by 10,000
and truncating. For a sample `v` the distance is
`max(0, low - v, v - high + 1)`. Sum squared distances within each target.
The lower sum multiplied by 2048², plus the original block X² + Z²,
gives the candidate score. The first minimum wins.

Start at (0, 0). Search radii 512 through 2048 in steps of 512, then
32 through 512 in steps of 32 around the first winner. Each pass keeps
a fixed center. On each ring advance a single-precision angle from zero
by step divided by radius until it exceeds 2π. Truncate the double
precision sine and cosine offsets towards zero before adding them to X
and Z. Floor-divide the winning coordinates by 16 for the origin chunk.

The server searches an 11×11 spiral, beginning with chunk offsets
(0, 0), (1, 0), (1, 1), (0, 1), (−1, 1). Within each chunk it checks
local X from 0 through 15 and, for each X, local Z from 0 through 15.
The scan recomputes [heightmaps](heightmaps.md) from the supplied states.
Using first available heights, reject a column if motion blocking is
at or below −64, or if ocean floor < world surface ≤ motion blocking.
Descend from the motion-blocking height to −64, skipping the empty
position above the world. Any fluid, including a waterlogged state,
ends the column scan. A complete upward collision face selects the
position one block above it. Leaves can qualify. If all 121 chunks
fail, retain the origin chunk's local (8, 8) at Y = 64.

## Stock comparisons

[SpawnVectors.java](../../test/vanilla/SpawnVectors.java) compares the
stock block origin with the generator's chunk origin and checks the
normal fallback height. It emits 100 seed and position rows, then one
state ID and upward collision bit per state. Rust matched all 100 origins
and all 37,840 faces, including 8,159 complete top faces. The probe uses
the empty block getter at the origin. This tests stationary states, with
no moving piston or gameplay-dependent collision context.

Run from the checkout with a JDK and the prepared cache at
`test/runs/data-dev/26.4`. The local vector file's SHA-256 was
`807ab911430aa2ddba9e998897b8bf3c47cd1aacb999bf408d6e0ab94935dd9a`.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$sha256 = '1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d'
if ((Get-FileHash -LiteralPath $jar -Algorithm SHA256).Hash -ne $sha256) {
    throw 'Expected the pinned vanilla Java Edition 26.4 server'
}
$probe = (Resolve-Path test/vanilla/SpawnVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/spawn-dev/$(New-Guid)"
$run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw 'JAR extraction failed' }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/java" -Xmx2g -XX:ActiveProcessorCount=3 -cp $cp $probe stock.txt
    if ($LASTEXITCODE -ne 0) { throw 'Spawn probe failed' }
    Get-FileHash stock.txt
} finally {
    Pop-Location
}
$env:CRABGEN_SPAWN_VECTORS = Join-Path $run.FullName stock.txt
cargo test --release --locked -p crabgen-java-26-4 -j 3 --lib spawn::tests -- --include-ignored
```

[check_spawn](../../examples/check_spawn.rs) reads stopped 26.4 saves
without changing them. It recomputes the climate origin from each seed,
decodes full chunk palettes in search order and checks the result against
`level.dat` at `Data.spawn.pos`. Use unmodified saves with automatic
spawn selection. Changed blocks or a manually set spawn invalidate this
comparison.

| Stock trials | Seed | Climate block X, Z | Origin chunk | Saved and replayed X, Y, Z | Chunks read |
|---|---:|---|---|---|---:|
| Two normal and two one-CPU frozen | 12345 | 103, −28 | 6, −2 | 96, 145, −32 | 1 |
| Two default-CPU frozen | 12345 | 103, −28 | 6, −2 | 96, 146, −32 | 1 |
| Frozen | 0 | −31, 6 | −2, 0 | −32, 70, 0 | 1 |
| Three-CPU frozen | 172 | 112, −125 | 7, −8 | 112, 63, −128 | 1 |
| Three-CPU frozen | 225 | 43, −58 | 2, −4 | 48, 63, −36 | 3 |

The [pilot](vanilla-26.4.md) at seed 12345 starts on dark oak leaves at
Y = 144 or 145. Their height explains the replay difference. The server
chooses spawn before the controller can freeze ticks, so these trials
alone cannot attribute canopy differences to ticking. At seed 172 the
terrain probe showed water across Y = 62, while the completed candidate
had 256 ice blocks there. Seed 225 retained water in every column of the
first two chunks. Local (0, 12) in chunk (3, −3) provided stone at Y = 62.

To reproduce the last two cases with the [controller](testing.md), use
fresh output paths. Run the server commands only if you accept the
[Minecraft EULA](https://www.minecraft.net/eula).

```powershell
python test/vanilla/vanilla.py --out test/runs/spawn-dev/spiral-172 --seed 172 --processors 3 --modes frozen --side 16 --center 120 -120 --accept-eula
python test/vanilla/vanilla.py --out test/runs/spawn-dev/spiral-225 --seed 225 --processors 3 --modes frozen --side 16 --center 40 -56 --accept-eula
cargo run --release --locked -p crabgen -j 3 --example check_spawn -- test/runs/data-dev/26.4 test/runs/spawn-dev/spiral-172/01-frozen/world test/runs/spawn-dev/spiral-225/01-frozen/world
```

## Live spawn on a bounded square

[`Trial::with_spawn`](../../crates/crabgen-app/src/decorated.rs) resolves the origin first,
runs the whole placement sweep, then scans the completed target blocks.
Use `SpawnSearch::Climate` for vanilla's default or `SpawnSearch::Near`
to begin the same spiral in an explicitly chosen chunk. Neither option
reads an incomplete supporting chunk. A missing candidate is an error.
The live path rejects linked structures with no placement handler.

The integration test uses the 64-block square centered at (0, 0), seed
zero, structures enabled. On Windows x86-64, one and three workers found
(−32, 69, 0) on the first candidate. A separate 512-block trial has oak
leaves at Y 66 through 68 in that column, matching the second stock run
with two processors. The first six-processor reference has birch leaves
at Y 68 and 69 and spawn at Y 70. The scan follows the actual canopy.
Do not treat the spawn at either height as a universal seed fixture.

Set `CRABGEN_DATA` to the verified 26.4 cache with reports and run

```sh
cargo test --release --locked -p crabgen-app --lib climate_search_uses_live_negative_chunk_across_worker_counts -- --ignored
```
