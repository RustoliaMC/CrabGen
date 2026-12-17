# CrabGen CLI command reference

Use `plan` to calculate chunk coverage offline, `benchmark` to generate terrain
in memory, `create` for a new experimental world and `batch` for several.
Use `inspect` or `verify` to read a stopped save and `expand` to fill an area
in one. None starts Minecraft.

These examples assume `crabgen` is on your PATH. If you are running from the
repository root, replace `crabgen` with `cargo run --locked --`. See the
[user guide](README.md) for build instructions.

The [desktop app](README.md#desktop-app) groups `expand`, `compact`, `trim` and
`recover` under **Maintain**. **Copy command** includes explicit center
coordinates and resolved seeds. For positional world directories it inserts
`--` before the directory so a folder name starting with a dash is treated
as a path.

## Commands and options

| Invocation | Result |
|---|---|
| `crabgen plan <side> [<center-x> <center-z>] [options]` | Calculate inclusive chunk ranges and total count, optionally with world settings. |
| `crabgen plan --shape <name> <size-options> [options]` | Resolve a shaped selection and optionally count existing terrain in a stopped world. |
| `crabgen create <world> <side> [<center-x> <center-z>] --data <path> --seed <value> [options]` | Write a new experimental 26.4 world. |
| `crabgen batch [limits] -- create … [--next create …]` | Generate fresh worlds together in one worker pool. |
| `crabgen benchmark <side> [<center-x> <center-z>] --data <path> --seed <value> [--threads <n>]` | Measure normal 26.4 Overworld terrain in memory. Repeat `--seed` or replace it with `--random-seed`. |
| `crabgen inspect <world>` | Read vanilla 26.4 metadata and print the version, seed, preset and structure setting. |
| `crabgen inspect <world> --inventory [--dimension <name>] [--limit <n>]` | Inventory saved terrain, entity and POI records in all dimensions or just one. |
| `crabgen inspect <world> --scan --region <x> <z> [options]` | Check the 1,024 chunk slots in one region. |
| `crabgen inspect <world> --scan <selection-options> [options]` | Inspect a shaped selection and report missing terrain. |
| `crabgen verify <world> <side> [<center-x> <center-z>] --seed <number> [--shape <name>] [--depth <z-length>] [--dimension <name>] [--preset <name>] [--no-structures]` | Check selected full chunks and report record counts. |
| `crabgen expand <world> <selection-options> --data <path> [options]` | Preview generation of unfinished chunks in one dimension of a stopped world. |
| `crabgen trim <world> <selection-options> [options]` | Preview removal of eligible chunks in one dimension. Defaults to outside the selection. |
| `crabgen compact <world> [options]` | Preview reclaiming space across one dimension while retaining all records. |
| `crabgen recover <world> [--confirm-recovery]` | Check for interrupted maintenance or expansion, or explicitly resolve it. |
| `crabgen versions` | List recognized Minecraft versions, save data versions and supported operations. |
| `crabgen`, `crabgen -h`, `crabgen --help` | Print usage and available commands. |
| `crabgen <command> --help` | Print that command's arguments and options. |
| `crabgen -V`, `crabgen --version` | Print the CrabGen application version. |

In the syntax above, angle brackets mark values to supply and square brackets
mark optional arguments. Use `--version` for the application version.

## plan

For a simple square use these positional arguments in blocks.

| Argument | Required | Meaning |
|---|---|---|
| `side` | Yes | Positive full side length in blocks. For a radius of 5,000 blocks, enter `10000`. |
| `center-x` | With `center-z` | Block coordinate along the X axis. Defaults to 0. |
| `center-z` | With `center-x` | Block coordinate along the Z axis. Defaults to 0. |

Supply both center coordinates or omit both. On each axis, the first block is
`center - floor(side / 2)` and the last is `first + side - 1`. All selected
blocks must be within −29,999,984 through 29,999,983 inclusive.

### Shapes and saved worlds

Choose a positional side or one of the size forms below. Distances
accept blocks (`160` or `160b`), chunks (`10c`) and thousands of blocks
(`0.16k`). Use positive values that resolve to whole blocks. Coordinates
are signed integer blocks in the selected dimension. There is no automatic
coordinate scaling.

| Option | Meaning |
|---|---|
| `--shape <name>` | `square` (default), `rectangle`, `circle`, `ellipse`, `triangle`, `diamond`, `pentagon`, `hexagon` or `star`. |
| `--side <length>` or `--radius <length>` | Full extent or half extent on both axes. |
| `--width <length> --depth <length>` or `--radii <x> <z>` | Separate full or half extents for rectangle and ellipse. |
| `--center <x> <z>` | Center of an explicit size. Defaults to the origin. Omit positional coordinates when using this option. |
| `--corners <x1> <z1> <x2> <z2>` | Inclusive opposite blocks in either order. Replaces both center and size. |
| `--expand <length>` or `--contract <length>` | Add or subtract this distance on each edge after resolving the box. Use at most one. |
| `--world <path>` | Read a stopped 26.4 save and inherit its settings. Incompatible with seed, preset, version and structures options. Allows `--dimension`. |
| `--spawn` | Use the saved spawn as center. Requires `--world`, a size and the spawn dimension. |
| `--border` | Use the stopped world's stationary border for center and size. Requires `--world`. Rounds out to block edges. Missing border data uses the stock default. |

Shapes other than rectangle and ellipse need equal framing extents. Do
not combine anchor types. Polygons point north. Count each chunk with
positive overlap once, excluding mere edge or corner contact. The
[geometry rules](../project/selection.md) describe rounding and exact
membership. Shape planning is read-only. Creation and verification use the same shapes
with positional sizes in whole blocks. The benchmark uses squares.

```sh
crabgen plan --shape ellipse --radii 5c 3c --center -512 -16
crabgen plan --shape rectangle --corners -592 -64 -433 31
crabgen plan --shape star --radius 10k --expand 32 --seed 0
crabgen plan --world my-world --spawn --shape diamond --radius 48
crabgen plan --world my-world --dimension nether --border --contract 1c
```

Extended plans report shape, block extents, chunk bounds, chunk and
region counts. With `--world` they also count full, partial and missing
terrain. Keep the save stopped throughout the read. Corrupt selected
records or incompatible metadata stop the command. This planner does
not verify entity or POI stores. Estimates for supporting work, time and
disk use are unavailable.

### Plan a specific world

To plan a fresh world with settings, choose one of `--seed` or
`--random-seed`. For a stopped save, use `--world` instead.

| Option | Meaning |
|---|---|
| `--seed <value>` | Signed 64-bit number including zero, or text. Quote spaces. Use `--seed=-example` for text starting with a dash. |
| `--random-seed` | Choose a fresh signed 64-bit seed and print it. Reuse the number with `--seed` to repeat the plan. |
| `--game-version <version>` | Exact game version, currently `26.4` (default). |
| `--dimension <name>` | `overworld` (default), `nether` or `end`. Coordinates are local to the selected dimension. |
| `--preset <name>` | Overworld preset for the save, even when planning another dimension. Choose `normal` (default), `large_biomes`, `amplified` or `superflat`. |
| `--no-structures` | Disable structures in the plan. Enabled by default. |

Java 26.4 trims leading and trailing characters through U+0020. Blank input
selects a random seed. Non-numeric input and numbers outside the signed
64-bit range use Java's signed string hash. Only the resolved seed is printed.

```sh
crabgen plan 512 16384 16384 --seed 12345
```

The standard coverage report is followed by

```text
Java 26.4 (DataVersion 5136)
Seed 12345    Dimension overworld
Overworld preset normal    Structures true
```

The plan stays in memory. It does not create a save or start a job.

### Plan a square around the origin

```sh
crabgen plan 10000
```

```text
10000 × 10000 blocks centered at (0, 0)
Chunk X -313..=312    Chunk Z -313..=312
391876 chunks
```

The `..=` notation includes both endpoints. The plan counts all 626 chunks
along each axis, including chunks that overlap only part of the square.

### Plan a square across a chunk boundary

```sh
crabgen plan 16 -1 8
```

```text
16 × 16 blocks centered at (-1, 8)
Chunk X -1..=0    Chunk Z 0..=0
2 chunks
```

The square covers X from −9 through 6 and Z from 0 through 15. It crosses
the X boundary at zero, so the selection touches two chunks.

## create

**Experimental.** Creates a fresh Java 26.4 world from the
[prepared data cache with reports](../project/version-data.md#prepare-a-cache).
CrabGen uses native CPU workers. Vanilla parity is partial. Expect
differences in vegetation, structures, lighting and entities. Unsupported
feature, structure or creature paths can stop a request.

```sh
crabgen create my-world 512 --data test/runs/data-dev/26.4 --seed 0 --threads 4
crabgen create three-world 256 --seed 12345 --nether 128 0 0 --end 128 0 0 --data test/runs/data-dev/26.4 --threads 2
crabgen verify three-world 128 --dimension end --seed 12345
crabgen create flat-world 128 --data test/runs/data-dev/26.4 --seed 12345 --preset superflat
crabgen create island 128 --shape circle --seed 12345 --preset superflat --nether 112 0 0 --nether-shape ellipse --nether-depth 80 --end 128 0 0 --end-shape star --data test/runs/data-dev/26.4
crabgen verify island 112 --shape ellipse --depth 80 --dimension nether --seed 12345 --preset superflat
crabgen create distant 512 16384 16384 --data test/runs/data-dev/26.4 --seed 12345 --spawn-at-center --name "Distant Pilot" --threads 4
```

| Input | Behavior |
|---|---|
| `<world>` | New world directory below an existing parent on a local filesystem supporting hard links. An existing destination is refused even if empty. |
| `<side> [<center-x> <center-z>]` | Same block coordinates and rounding as `plan`. Defaults to center (0, 0). At most 32 intersected chunks on each axis with space for eleven dependency chunks per edge. A 512-block side requires chunk-aligned centers. |
| `--shape <name>` | Any of the [nine shapes](#shapes-and-saved-worlds). The default is square. The side gives the full X width. |
| `--depth <blocks>` | Full Z length for rectangle or ellipse. Defaults to the width. |
| `--nether-shape`, `--nether-depth`, `--end-shape`, `--end-depth` | Apply those options independently to an enabled dimension. |
| `--nether <side> <x> <z>` | Add a Nether selection in Nether blocks. Supply all three integers once. Off by default. |
| `--end <side> <x> <z>` | Add an End selection in End blocks. Supply all three integers once. Off by default. |
| `--data <path>` | Required cache prepared with `--reports`. |
| `--seed <value>` or `--random-seed` | Choose exactly one. Same signed number, text and blank rules as `plan`. Prints the resolved seed before generation. |
| `--name <text>` | Display name, default `CrabGen world`. Rejects blank names or more than 65,535 Java modified UTF-8 bytes. |
| `--threads <n>` | Positive number of CPU workers. Defaults to and is capped at available logical CPUs. |
| `--preset <name>` | Choose `normal` (default), `large_biomes`, `amplified` or `superflat`. Default Superflat uses plains, four layers of blocks and only villages and strongholds. Custom layers are unsupported. |
| `--no-structures` | Disable structures. Enabled by default. |
| `--game-mode <name>` | Initial mode. Choose `survival` (default), `creative`, `adventure` or `spectator`. |
| `--difficulty <name>` | `peaceful`, `easy` (default), `normal` or `hard`. |
| `--hardcore` | Enable hardcore and default to hard. Requires survival, hard difficulty, no cheats and no bonus chest. |
| `--cheats` | Enable single-player commands. Off by default. |
| `--bonus-chest` | Place a chest with a loot seed and attempt nearby torches in the spawn area. Off by default. Uses a reproducible stream where vanilla uses runtime randomness. |
| `--rule <name=value>` | Override a [vanilla game rule](../../crates/crabgen-app/src/save/fresh/rules.rs). Use lowercase names with or without `minecraft:`. Use `true`, `false` or an integer according to the rule. Repeat for distinct names. Unspecified rules retain stock defaults. |
| `--border <size> <x> <z>` | Static diameter from 1 to 59,999,968 blocks and center within ±29,999,984. Decimals allowed. Same values in each dimension. Omit to leave the stock border unchanged. |
| `--border-damage <damage> <safe-blocks>` | Nonnegative damage per block and buffer distance, default 0.2 and 5. Requires `--border`. |
| `--border-warning <blocks> <ticks>` | Nonnegative integer warning distance and time, default 5 and 300. Requires `--border`. |
| `--spawn <x> <y> <z>` | Exact Overworld block inside a full chunk and the configured border. Y from −64 through 319. Bypasses surface search, including checks for safe footing. Incompatible with `--spawn-at-center`. |
| `--spawn-at-center` | Start the global spawn search in the center chunk. By default use vanilla's climate origin or (0, 0) on Superflat. The search can move across chunks and must finish within the full selection. |

Example with a fixed spawn on the default Superflat surface, a 256-block
border and two changed rules. The border limits play independently of the
pre-generated area. A dedicated server can override mode, difficulty and
hardcore on startup. Use matching server settings to retain those choices.

```sh
crabgen create flat-lab 64 --seed 12345 --preset superflat --data test/runs/data-dev/26.4 --game-mode creative --difficulty normal --cheats --bonus-chest --spawn -4 -60 3 --border 256 0 0 --rule keep_inventory=true --rule spawn_mobs=false
```

The positional area always selects the Overworld. Each optional area
has the same size and bounds limits. The seed and structure setting apply
to all three. There is no portal scaling. Omitting a dimension leaves its
terrain for Minecraft to generate. Global spawn belongs to the Overworld.

The command reserves the destination, records the seed and writes staging
files there. It reads back the terrain, entities and points of interest
before publishing `level.dat` last. Allow memory for the whole selected
area plus supporting records up to eleven chunks from a target. Each
dimension saves these partial records separately from its full chunk count. Do not open the folder until the command
succeeds. After an interruption or disk error, keep any incomplete
directory separate and choose a fresh path for another attempt. There
is no automatic resume.

Progress goes to standard error. Success prints the directory, seed,
global spawn, preset, structure setting, counts for each dimension, worker
limit and elapsed time. The first example produced 1,024 full targets
and 420 partial neighbors. [Verification](#inspect-and-verify) checks the
full targets. It cannot prove parity.

## batch

Each entry is a complete [create](#create) command, starting with the
word `create`. Use `--` once after the shared limits, then `--next`
between entries. The exact token `--next` is reserved. Paths resolve from
the working directory. No shell scripts or other commands are accepted.

```sh
crabgen batch --threads 3 --jobs 2 --writers 1 --memory-mib 6144 -- create test/runs/decorated-dev/cli-12-origin 256 --seed 12345 --nether 128 0 0 --end 128 0 0 --data test/runs/data-dev/26.4 --threads 2 --next create test/runs/decorated-dev/cli-12-village 192 240 32 --seed 0 --preset superflat --spawn-at-center --threads 2 --data test/runs/data-dev/26.4
```

Prepare the cache with registry reports and create the parent directory
`test/runs/decorated-dev` first. Each world must have its own absent
destination. This example creates a normal Overworld, Nether and End for
seed 12345 and a separate Superflat world for seed 0.

| Shared option | Default | Positive integer limit |
|---|---|---|
| `--threads` | Available CPUs | CPU workers across all worlds. Each entry's own `--threads` can reduce its individual cap. |
| `--jobs` | 2 | Worlds admitted at once, also limited by shared workers and estimated memory. |
| `--memory-mib` | 6144 | Estimated combined working sets in MiB. See [reservation calculation](../project/scheduler.md#concurrent-world-creation). Actual process memory can differ. |
| `--writers` | 1 | Simultaneous storage operations, each including staged file creation, verification and publication. |

All world settings, selected bounds, destination conflicts, estimates and
cache inputs are checked before the first save. A single world that exceeds
the total estimate budget rejects the batch. Other worlds queue in order
until they fit. After launch, an individual failure leaves completed worlds
in place and allows other jobs to finish. The output lists each world in
submission order, its seed and result, followed by the total saved count.
Progress on standard error uses one-based world numbers. An incomplete
batch exits with code 1. Follow the [creation precautions](#create) for
interrupted writes. Jobs do not survive process exit.

## benchmark

First [prepare the local 26.4 cache with reports](../project/version-data.md#prepare-a-cache).
Pass its directory to `--data`. Run a release build for meaningful timings.
The following examples measure one pilot square and two smaller worlds.

```sh
crabgen benchmark 512 16384 16384 --seed 12345 --data test/runs/data-dev/26.4 --threads 4
crabgen benchmark 32 --seed 0 --seed CrabGen --data test/runs/data-dev/26.4 --threads 2
```

The square and seeds follow the [plan rules](#plan). Specify one or more
`--seed` values, or `--random-seed` for a single new seed. Each seed runs the
same square in a separate world. Groups of up to four worlds share one pool.
`--threads` is a positive upper limit across all worlds. It defaults to the
available logical CPUs and is capped by that number and the total chunk count.

Progress and resolved seeds appear on standard error. On success, standard
output reports the worker limit, setup time, chunks processed, elapsed time
and combined chunks per second, then a checksum per seed in submission order.
The timed stage includes biomes, surfaces, cave and canyon carving and
checksumming. It excludes structures, decoration, lighting, entities and
save writes. **No playable save is created.** Use the [checksums](../project/scheduler.md#terrain-benchmark)
to compare repeated runs with different worker counts on the same build.

## inspect and verify

Stop Minecraft before reading a save. Pass the world directory containing
`level.dat`, quoting paths with spaces. These read-only commands do not lock
files or take a snapshot. Both require the standard vanilla 26.4 metadata,
one of the four [stock Overworld presets](#create) and only the built-in vanilla data pack
enabled. Neither checks for modded content throughout the world.

```sh
crabgen inspect test/runs/pilot/02-frozen/world
crabgen verify test/runs/pilot/02-frozen/world 512 16384 16384 --seed 12345
crabgen verify flat-world 128 --seed 12345 --preset superflat
```

The first two commands use the [local pilot](../project/testing.md#run-fresh-trials).
The last checks the Superflat world from [create](#create).
Substitute the path to your own save and its expected settings. `inspect`
alone reads just the level and generation metadata.

### Inventory and selected scans

Add `--inventory` to check allocated records or `--scan` to measure a specific
area. Both inspect terrain, entities and points of interest (POI) and show
the corresponding store folders. They use the stricter
[native world profile](../project/session.md#writer-contract) and reject
custom packs, mixed versions in the world history, conflicting layouts and
linked input paths. A local record problem produces a diagnostic and the
scan continues. Keep the world stopped through the entire operation.

| Option | Meaning |
|---|---|
| `--inventory` | All saved records in all dimensions by default. No area is assumed, so there is no missing count. |
| `--scan --region <x> <z>` | One complete 32 × 32 chunk region. Use the signed numbers from `r.X.Z.mca`. The entire region must fit the supported bounds. |
| `--scan` with [named selection options](#shapes-and-saved-worlds) | Choose a size, corners or border. Use `--side` for a full side and `--center` for block coordinates. `--spawn` and `--border` use the positional world directory. Omit `--world`. |
| `--dimension <name>` | Restrict an inventory or choose the scan dimension. Scans default to `overworld`. Other choices are `nether` and `end`. |
| `--limit <n>` | Display up to this many examples per dimension for each of issues, partial records and missing ranges. Defaults to 8. Use 0 for totals only. Maximum 64. |

```sh
crabgen inspect my-world --inventory --limit 0
crabgen inspect my-world --scan --region -1 0 --dimension nether
crabgen inspect my-world --scan --side 512 --center 16384 16384
crabgen inspect my-world --scan --shape ellipse --radii 8c 5c --spawn --limit 4
```

**Partial** means an earlier recognized generation stage, often saved just
outside a fully generated area. **Missing** means no terrain allocation.
Examples group consecutive missing X coordinates at a fixed chunk Z.
**Unresolved** includes unreadable occupied records and every selected
slot under an unreadable terrain header. The four terrain counts add up
to the number requested. Absence of optional entity and POI records is
normal. **Orphaned** identifies ancillary records without terrain or an
external payload without a matching reference.

The diagnostic totals count findings, so one location may have several
problems. Narrow a scan to a reported region for more detail. If an input
is damaged or unsupported, preserve the original files and check your
backups. No scan repairs, generates or removes chunks. See
[inspection scope](../project/inspection.md) for validation limits.

### Verify selected full chunks

Use the same `--shape` and `--depth` as for that dimension in `create`.
Use the unprefixed options even when verifying the Nether or End.
Only intersecting chunks need to be full. Verifying a circle as a square
can fail at a corner that was saved at an earlier stage.

For `verify`, select `--dimension overworld` (default), `--dimension nether`
or `--dimension end`. Use the selected dimension's block coordinates. There
is no portal scaling. Verification requires the corresponding vanilla
generator settings and saved region files. A new Overworld-only CrabGen
save has no pre-generated Nether or End regions.

Enter the **numeric**
signed seed reported by `inspect`. Match the reported preset with
`--preset`, which defaults to `normal`. Structures are expected to be enabled
unless you pass `--no-structures`. Side and center use the same block units,
bounds and defaults as `plan`.

`verify` checks region headers, selected terrain coordinates, data versions,
full status, section coverage, packed block and biome palettes, and basic
structure of any entity and point-of-interest (POI) records. It stops at the
first failure. On the second frozen trial the result is

```text
Verified 1024 full Overworld chunks, 55 entity records and 14 POI records
```

Record counts can differ between trials. Verification does not check every
registry ID, lighting, gameplay behavior or whether terrain matches the seed.
It never regenerates or repairs missing chunks.

## expand

**Stop Minecraft, the server and other editors. Back up the entire save before
confirming any changes.** Use an initialized, [supported 26.4 world](../project/session.md#writer-contract)
on a local filesystem with working locks and hard links. Keep it stopped
through publication. This experimental feature preserves existing full
chunks and can leave seams in terrain, lighting or structures.

The following examples are read-only.

```sh
crabgen expand my-world --side 128 --center -512 0 --data cache --threads 2
crabgen expand my-world --shape circle --radius 4c --spawn --data cache --dry-run
crabgen expand my-world --dimension nether --corners -128 0 -1 127 --data cache
```

| Option | Meaning |
|---|---|
| `<world>` | Existing folder containing `level.dat`. Generation inherits the saved seed, preset, structures, difficulty, game rules and dimension border. Spawn and bonus chest initialization never run again. |
| `<selection-options>` | One [named shape and size or saved anchor](#shapes-and-saved-worlds), as for trim. Use at most 32 intersected chunks per axis and leave room for support chunks inside world limits. |
| `--dimension <name>` | `overworld` (default), `nether` or `end`. Coordinates are in this dimension. A saved spawn must belong to it. |
| `--data <path>` | Required [26.4 cache with reports](../project/version-data.md#prepare-a-cache). Preview records the path. Generation checks the cache. |
| `--threads <n>` | Positive worker limit. Defaults to the available CPU count. |
| `--dry-run` | Read-only preview, the default. No session marker or world files are created. |
| `--confirm <token>` | Approve the entire current plan using all 64 hexadecimal digits. Incompatible with `--dry-run`. |

The preview classifies both **Targets** and **Support** as full, partial or
missing. Targets are requested at full status. Approval includes neighboring
support records, which may be written outside the requested shape. Partial
status does not guarantee that the chunk can advance. CrabGen checks proposed
changes before publication and rejects unsupported or conflicting records.
If every target is full, there is no work and no approval token.

After checking all settings and coverage, repeat the exact command with
`--confirm <token>` in place of `--dry-run`. Copy the digits following
**Approval token** from the current preview. Changes to the request,
including the cache path or worker count, or to relevant saved inputs
require a new preview. There is no overwrite, regeneration or seed override
switch. A stopped or failed run can leave committed region groups in place.
Check [recovery](#recover-interrupted-work) before retrying.

## trim, compact and recover

**Stop Minecraft and every editor. Make an independent backup first.**
A confirmed trim permanently removes selected full chunks and their
associated entities, points of interest and external records. This can
delete player builds. CrabGen does not regenerate removed chunks or
repair references from other chunks.

Use a native [supported 26.4 save](../project/session.md#writer-contract)
on a local filesystem with working file locks and hard links. Keep the
world stopped from the first preview through completion or recovery.
The following examples are all read-only.

```sh
crabgen trim my-world --shape circle --radius 5k --spawn --outside --max-inhabited-time 0
crabgen trim my-world --corners -512 0 -1 511 --inside --dry-run
crabgen compact my-world --dimension nether
crabgen recover my-world
```

### Choose what to change

`compact` checks every existing region in one dimension, including
regions with no free sectors, and repacks the stores together. `trim`
requires [named selection options](#shapes-and-saved-worlds), such as
`--side 512 --center -256 256`, `--spawn --radius 5k` or `--border`.
The positional world directory supplies the saved anchors. A trim also
compacts all stores in each affected region.

| Option | Applies to | Meaning |
|---|---|---|
| `--dimension <name>` | `trim`, `compact` | One of `overworld` (default), `nether` or `end`. There is no portal scaling. |
| `--outside` or `--inside` | `trim` | Delete outside the selected shape by default. Use `--inside` to target its interior instead. |
| `--max-inhabited-time <ticks>` | `trim` | Include only chunks with a known nonnegative inhabited time **at or below** this integer threshold. The default is **0 ticks**. |
| `--all-inhabited` | `trim` | Disable the time filter. This includes full chunks with unknown or high inhabited time. Incompatible with `--max-inhabited-time`. |
| `--dry-run` | All three | Explicit read-only preview. This is the default. |
| `--page <n>` | `trim`, `compact` | Show exact details of region group `n` in a dry run. Page numbering starts at 1. |
| `--confirm <token>` | `trim`, `compact` | Apply the entire current plan after checking its 64 hexadecimal digits. Incompatible with `--page` and `--dry-run`. |
| `--confirm-recovery` | `recover` | Resolve interrupted work after checking the pending status. Incompatible with `--dry-run`. |

Partial chunks always stay in place. Both interfaces start with a
zero-tick threshold, which preserves positive and unknown times. A missing,
negative or wrongly typed `InhabitedTime` counts as unknown. **Even a
zero-tick chunk can include player changes.** Clear **Limit inhabited
time** in the desktop or specify `--all-inhabited` in the CLI to remove
this protection. Review a new preview after changing the filter.
Invalid, orphaned or incompatible records stop maintenance.

### Review and confirm

1. Run the intended operation without a confirmation flag. Check the
   world, dimension, selection and side. The summary shows all affected
   groups, files, chunks and records. The total deletions include the
   removed terrain and any associated records.
2. Review each group with `--page <n>`. The listed stores share the
   region file name. Chunk X ranges are inclusive at the stated chunk Z.
   For a trim the ranges identify deletions. For compaction they identify
   occupied terrain. Logical bytes reclaimed exclude staging, history
   and filesystem allocation overhead. Leave space for a temporary copy
   of a complete region group.
3. If every page is correct and the approval token is unchanged, run the
   same command with `--confirm <token>` in place of `--dry-run` or
   `--page <n>`. Substitute all 64 digits printed after **Approval token**.
   **Confirmation applies to every affected group**, regardless of which
   page was displayed. An empty plan needs no approval.
4. CrabGen recalculates the plan and checks approval under the world
   lock. If the inputs have changed, stop and review a new preview.
   Progress counts committed groups. Keep the world stopped until the
   command finishes.

### Recover interrupted work

A failure or cancellation can leave committed groups in place. To check
for outstanding work, run `crabgen recover my-world`. If maintenance or expansion is
pending, preserve a backup including the transaction files. With the
world still stopped, `crabgen recover my-world --confirm-recovery`
resolves the active transaction and retires the interrupted request.
Review a fresh preview before rerunning the rest.

Recovery does not undo earlier committed groups. A separate transaction
owned by another writer must be resolved by that writer. If recovery
reports a conflict, preserve the save and its journals. Never remove
lock, journal or checkpoint files to bypass an error. See
[maintenance and recovery](../project/maintenance.md) for details.

## Output and exit codes

| Exit code | Meaning | Stream |
|---|---|---|
| `0` | Requested report, help or version information printed successfully. Missing and partial terrain are normal `inspect` findings. | Standard output |
| `1` | Save read or validation failure, corrupt, unsupported or orphaned scan records, stale approval, incomplete maintenance or expansion, recovery failure, seed mismatch, cache error, creation failure, incomplete batch or benchmark failure. | Standard error for preflight failures. Inspection reports, committed progress summaries and dispatched batch outcomes appear on standard output. |
| `2` | Unknown command, missing or invalid arguments, or out-of-bounds planning selection. | Standard error |

For example, `crabgen plan 0` exits with code 2 and prints

```text
selection width and depth must both be positive. Run crabgen --help for usage.
```

[User guide](README.md) · [Documentation index](../README.md)
