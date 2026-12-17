# Fresh Java 26.4 entity records

[`save::entities::encode`](../../crates/crabgen-app/src/save/entities.rs) assembles one
in-memory entity slot from an ordered list of fresh, stationary entities.
The caller supplies every entity for the chunk, including any creatures
placed during [population](population.md). An empty list returns `None`
for an absent slot. Occupied slots contain `DataVersion`, the X/Z integer
array `Position` and a compound list `Entities`. Block entities belong in
the [terrain record](complete-records.md).

## Placement inputs

Set [fresh difficulty](difficulty.md) on the structure pass before placing
residents. Peaceful prevents some entity creation and hard can add
equipment, enchantments and private zombie bonuses.

- For a [mineshaft](mineshaft-blocks.md) pass `ChestMinecart` and a UUID
  to `Entity::minecart`. All three coordinates add half a block. The cart
  retains the abandoned mineshaft loot table. Zero loot seed omits
  `LootTableSeed`. Stock `AbstractMinecart` writes its `firstTick` flag
  as `HasTicked = 1b` before any tick.
- For a [monument](monument-blocks.md) pass the block coordinates, UUID
  and [spawn traits](../../versions/java-26-4/src/spawn_traits.rs) to
  `Entity::elder_guardian`. X and Z add half a block. Y remains integral.
  The guardian has 80 health, persistence enabled and base follow range 16.
- For another stationary creature use `Mob::fields` to build the shared
  fields. Supply the correct base follow range, health, traits, persistence
  and pickup flag. Extend this compound with species-specific data such
  as age, variants, memories or additional attributes. Set the final
  position and yaw from the accepted spawn. The serializer adds the common
  identity, position, rotation, motion and initial damage fields.

The serializer checks ownership by horizontal position, finite coordinates
and angles, duplicate UUIDs within the slot and attempts to override base
fields. The caller remains responsible for registry membership,
species-specific correctness, complete spawn order and world-wide UUID
uniqueness. Encode with bounded `crabgen_nbt::encode` before writing.

## Randomness and identity

For a fresh guardian, call `SpawnTraits::draw(&mut region)` at the point
where the monument finalizes the mob. The stream is the target feature
pass's shared world generation region random source. The counted structure
placement stream is independent. Starting from a fresh region at every
entity would lose prior draws. In 26.4 `Mob.finalizeSpawn` adds the
`minecraft:random_spawn_bonus` modifier to `minecraft:follow_range` when
absent. It draws two doubles, subtracts the second from the first and
multiplies by 0.11485000000000001. One float below 0.05 selects the left
hand. Other species can have additional draws before or after this call.

Supply reference UUIDs only for comparisons or when preserving existing
identities. Stock assigns different UUIDs across runs. For reproducible
new worlds `stable_uuid` derives a version 8 UUID from SHA-256. Hash the
following in order, with all integers big-endian.

1. ASCII `CrabGen/entity/v1` followed by one zero byte.
2. Signed 64-bit world seed.
3. Namespaced dimension ID, prefixed by its unsigned 64-bit UTF-8 byte length.
4. Floored absolute X, Y, Z as three signed 32-bit integers.
5. Namespaced entity ID, prefixed by its unsigned 64-bit UTF-8 byte length.
6. Unsigned 32-bit ordinal, starting at zero per type and block in stable
   placement order.

Take the first 16 bytes. Set the high nibble of byte 6 to 8 and the top
two bits of byte 8 to binary 10, with zero-based offsets. Save as four
big-endian signed integers. The result consumes no generation draws and
depends on neither worker count nor chunk traversal order. It deliberately
differs from stock UUIDs.

## Verification

[EntityVectors](../../test/vanilla/EntityVectors.java) initializes a local
26.4 game test level for real entity construction. It calls stock guardian
finalization with a controlled region stream and serializes both entities
before entering any game tick loop. The Rust test independently reconstructs
each record with the supplied UUID. All 128 carts and 128 guardians
matched, including four zero loot seeds and eight left-handed guardians.
The next region long matched after every finalization across four world
seeds and zero to four preceding draws.

The [stopped-save test](../../crates/crabgen-app/src/save/entities/tests/reference.rs) scans
three 512 × 512 squares. It extracts type, floored block, UUID and any loot
seed, reconstructs guardian traits from the initial region stream of each
measured chunk, and compares all fields. Every structure entity matched
including rotation, UUID, list order and nested attributes. The single
mixed slot comparison retained only the two supported types. Other entities
remain outside this check.

| Stopped square | All occupied slots | Structure-only slots | Mixed slots | Carts | Guardians |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pilot 02 | 55 | 24 | 0 | 22 | 6 |
| Pilot 03 | 53 | 23 | 0 | 21 | 6 |
| Zero origin | 79 | 15 | 1 | 18 | 0 |

The two frozen seed 12345 pilots share 27 entities of these two types at
matching positions. Every UUID changed. All other fields agreed. Pilot 02
also contained a cart at (16283.5, 6.5, 16267.5) absent in pilot 03.
Consequently identical serialization of common inputs does not establish
deterministic membership or guarantee matching UUIDs for fresh worlds.

## Reproduce

Run from the project root with the local pinned server and JDK. Keep
extracted files, temporary level and generated NBT in the new ignored
directory. The final test also needs the two frozen pilots and zero-origin
save at the paths used in the [terrain comparison](complete-records.md).

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$probe = (Resolve-Path test/vanilla/EntityVectors.java).Path
$run = New-Item -ItemType Directory -Path "test/runs/entities-dev/$(New-Guid)"
Write-Output $run.FullName
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $cp = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    & "$env:JAVA_HOME/bin/javac" -J-XX:ActiveProcessorCount=3 -J-Xmx1g -proc:none -cp $cp -d . $probe
    if ($LASTEXITCODE -ne 0) { throw "Probe compilation failed" }
    & "$env:JAVA_HOME/bin/java" -Xmx1800m -XX:ActiveProcessorCount=3 -cp ('.' + [IO.Path]::PathSeparator + $cp) EntityVectors entities.nbt
    if ($LASTEXITCODE -ne 0) { throw "Entity probe failed" }
} finally {
    Pop-Location
}
$env:CRABGEN_ENTITIES = Join-Path $run.FullName entities.nbt
cargo test --locked -j 3 -p crabgen-java-26-4 --lib -- spawn_traits::
cargo test --locked -j 3 -p crabgen-app --lib -- save::entities:: --include-ignored --nocapture
```
