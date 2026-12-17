# Java 26.4 terrain checkpoints

The [private fixture](../../examples/proto_world.rs) tests whether a stock
server can continue generation from a Rust-built `minecraft:terrain`
checkpoint. Rust produces nine carved, undecorated chunks with structures
disabled. Vanilla owns feature placement, neighboring writes, lighting,
spawning and promotion to `minecraft:full`. The fixture has no public
generation command. It must never count as a completed save.

## Reproduce

Prepare the [26.4 data cache including reports](version-data.md) and the
[Python environment](testing.md#set-up-the-python-tools). Run from the
repository root.

```sh
cargo test --locked -p crabgen-app --lib save::proto
cargo run --release --locked -p crabgen --example proto_world -- test/runs/data-dev/26.4
```

Use the printed world path in place of `WORLD`. The first command below
only reads the private fixture. The second runs the independent check
again, then starts the pinned 26.4 server on disposable copies. Use
`--accept-eula` only if you accept the [Minecraft EULA](https://www.minecraft.net/eula).

```sh
python test/vanilla/check_proto.py WORLD
python test/vanilla/check_proto.py WORLD --accept-eula
```

Use `--data` for a different cache path. The server check also accepts
`--jar` and `--java`. It verifies the JAR hash and uses three JVM processors,
a 3 GiB maximum heap, loopback networking and an ephemeral port. The five
starts run sequentially. Inspect the printed `stock-*` folder for logs.

The writer accepts only an input cache. It checks ordinary directory
components under the repository and creates a new exclusive
`test/runs/proto-dev/run-<timestamp>-<pid>/world`. The checker accepts
only that private layout. It copies the two metadata files and the one
region file into fresh trial directories as needed. It never opens the
source world in a server. Failed trials may leave incomplete test files
under the ignored test directory.

## What the record contains

[`save::proto::terrain`](../../crates/crabgen-app/src/save/proto.rs) builds an in-memory
document. It requires the normal 26.4 settings with structures off,
[materialized terrain](terrain-records.md), corresponding pre-zoom biome
samples and registry lookups. The caller must supply the actual carved
terrain before decoration. Status cannot be inferred from arbitrary
arrays.

| Field | Meaning immediately after the terrain pass |
| --- | --- |
| `status`, `DataVersion` | `minecraft:terrain`, 5136 |
| `sections` | 24 sections from Y = −4 through 19, each with 4,096 block states and 4,096 zoomed biomes |
| `sections[].noise_biomes` | 64 pre-zoom samples per section in X, Z, Y order, X fastest. A uniform palette omits the long array. |
| `Heightmaps` | Four [live maps](heightmaps.md) and the `WORLD_SURFACE_WG` and `OCEAN_FLOOR_WG` snapshots |
| `PostProcessing` | 24 lists of ordered local offsets from the terrain pass |
| `structures` | Empty `starts` and `References` compounds |
| `entities`, `block_entities`, `block_ticks`, `fluid_ticks` | Empty lists before placement |
| `InhabitedTime`, `LastUpdate` | Long zero in the new tick-zero checkpoint |

Stock `ChunkStatusTasks` primes the four final heightmaps and copies the
surface and ocean floor into their world-generation maps at this point.
Later writes can change the live maps independently. Partial records in
an active generation neighborhood may already contain additional events
and block changes. This encoder only handles the isolated earlier state.
No lighting fields, entity regions or POI regions are supplied.

## Independent terrain evidence

The seed is 12345. The nine chunks cover X = 1003 through 1005 and
Z = 1019 through 1021. The [metadata](fresh-save.md) specifies spawn at
(16072, 70, 16328). A local instrumented run of the [stock carved terrain
probe](terrain-probe.md) captured the ordered updates, both biome grids
and heightmaps after the same priming and copying operations. The stock
chunks had no pending ticks, entities or block entities.

The [Python checker](../../test/vanilla/check_proto.py) uses `nbtlib` and
the independent [Anvil reader](../../test/vanilla/compare.py). All 884,736
block states, 884,736 zoomed biome cells, 13,824 quart samples, 1,998
packed heightmap words and 530 ordered requests matched. The reference
SHA-256 is
`1def97410acdea924f0e2ad5d6b9bd095e4c69538afa3f02a573ae06128feba2`.
Only the digest is stored in the checker.

To reconstruct this digest, traverse chunks in increasing X then Z. For
each chunk append the following to the same hash, without separators
between fields. Both biome grids and the states use X fastest, then Z,
then Y ascending.

1. Append stock block state IDs as unsigned big-endian 32-bit integers.
2. Append each block-resolution biome key as UTF-8 with one LF, then
   each pre-zoom biome key the same way.
3. Append the six heightmap arrays in sorted key order as signed
   big-endian 64-bit integers.
4. Append the 24 lists of packed offsets in ascending section Y order
   as UTF-8 from Python `json.dumps` using its default separators.

## Stock continuation and restart

Each trial freezes gameplay, checks the seed, force-loads all nine slots,
waits for every row, removes the tickets, flushes the save and stops.
The properties file intentionally asks for seed −9999 and structures on.
The checker requires the original generation settings to survive. It
decodes all requested slots after shutdown and checks full status and
lighting. The control uses the same metadata and no region. A third
copy assigns a distinct `InhabitedTime` from 987654321 through 987654329
to each supplied slot to detect silent chunk replacement.

Two Windows x86-64 trials with OpenJDK 25.0.1 gave these results.

- The checkpoint and control both completed all nine slots. Their first
  loads matched across every field compared, including all block and
  biome cells. Each restart changed only `LastUpdate` in the nine records.
- The third copy retained all nine counters on both trials. In the first
  trial it also differed from the unmarked checkpoint by nine spruce leaf
  states in (1005, 1019), block ticks, skylight and heightmaps. In the
  second trial only the counters differed. Cross-run comparisons after
  decoration are reported separately from the strict restart check.
- Gameplay advanced zero ticks during the frozen loads. The logs showed
  no chunk repair, upgrade, seed fallback or save failure. Windows
  performance counter and server lag warnings occurred during startup
  and first generation.

The [Rust tests](../../crates/crabgen-app/src/save/proto/tests.rs) reject structures enabled,
a missing noise section and an unresolved quart biome. They also check
three-bit padding and the sign bit of a packed long. Separate negative
checks on disposable copies rejected an out-of-scope directory, missing
slots, false full status, unexpected structure entries and reversed update
lists. These results cover one normal Overworld fixture. They do not
establish completion by Rust or general parity for decorated worlds.
