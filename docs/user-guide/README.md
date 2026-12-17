# Using CrabGen

CrabGen calculates how many Minecraft chunks intersect a selection, measures
terrain generation and creates experimental Java 26.4 saves. **Create** and
**Batch** each require a new folder per world. Use **Maintain → Expand**
to preview filling an unfinished area of a stopped world.

## Build and run

Install [rustup](https://rustup.rs/) and open a terminal in the CrabGen
repository. The [toolchain file](../../rust-toolchain.toml) selects the Rust
version and components. The first build may download them.

```sh
cargo run --locked -- plan 512 16384 16384
```

Expected output

```text
512 × 512 blocks centered at (16384, 16384)
Chunk X 1008..=1039    Chunk Z 1008..=1039
1024 chunks
```

Both range endpoints count. The example spans 32 chunks along each axis.
Minecraft and Java are unnecessary for these calculations.

To include the same seed and world settings as the vanilla pilot, run
`cargo run --locked -- plan 512 16384 16384 --seed 12345`. Use
`cargo run --locked -- versions` to check which game versions are recognized.

To build a standalone executable, run `cargo build --release --locked`.
Use the executable directly on Windows in PowerShell

```powershell
.\target\release\crabgen.exe plan 10000
```

On Linux, use `./target/release/crabgen plan 10000`.

## Desktop app

Start the native egui interface from the repository root.

```sh
cargo run --release --locked --features gui --bin crabgen-gui
```

After the first build, open `target/release/crabgen-gui.exe` on Windows or
`target/release/crabgen-gui` on Linux. The desktop needs a display with
OpenGL support. On Linux it supports X11 and Wayland. If the system folder
picker is unavailable, enter the path directly. You can keep using the
headless CLI without the `gui` feature.

### Plan a square

1. Select **Plan**. Enter **Side (blocks)** and the **Center X** and
   **Center Z** block coordinates. The default is 512 blocks at (0, 0).
   **Coverage** shows inclusive chunk ranges and the total as you type.
2. For the pilot, set both center coordinates to `16384`, check
   **Include world settings** and enter `12345` in **Seed**. Leave the
   dimension at `overworld`, the preset at `normal` and structures enabled.
   A text seed shows its numeric value. A blank seed or **Random** picks
   a number once and keeps it until you change the seed.
3. Choose **Calculate plan**. The result should show 1,024 chunks.
   **Copy command** copies the displayed CLI command with resolved seeds.

```sh
crabgen plan 512 16384 16384 --seed 12345 --game-version 26.4 --dimension overworld --preset normal
```

Copied commands assume `crabgen` is on PATH. Run them in PowerShell on
Windows or a POSIX shell on Linux, with the same working directory for
relative paths. The command box wraps long lines for display. Paths must
be Unicode. Copying is disabled for control characters and for typographic
single quotes in PowerShell paths.

### Plan other shapes or inspect existing coverage

In **Plan**, enable **More selection options** to choose a **Shape**.
Use **Center** with **Full size** or **Radius**. For an ellipse, enter
`5c` and `3c` as the X and Z radii and set the center to (−512, −16).
With **Corners** the two entered blocks mark opposite corners of the
framing box. **Adjustment** expands or contracts each edge.

Select **Read a stopped world** and choose the folder containing
`level.dat` and the dimension. **World spawn** and **World border**
are then available as anchors. **Calculate plan** checks existing
terrain and reports full, partial and missing chunks. No files change.
Copied commands preserve the footprint and any saved anchor. The
planner accepts size units, corners and world anchors. **Create** and
**Verify** use the same nine shapes with whole block sizes and centers.

```sh
crabgen plan --shape ellipse --radii 5c 3c --center -512 -16
crabgen plan --world my-world --spawn --shape diamond --radius 48
```

See the [planner reference](commands.md#shapes-and-saved-worlds) for
all supported sizes and shapes.

### Create a test world

1. Prepare the [26.4 cache with reports](../project/version-data.md#prepare-a-cache)
   once. This step needs your matching server JAR, Python and Java 25.
2. Select **Create**. For the first test use **Side (blocks)** `512`,
   **Center X** and **Center Z** `0`, and **Seed** `0`. Leave
   **Overworld preset** on `normal` and **Generate structures** on.
   For another world, choose `large_biomes`, `amplified` or `superflat`. The **Coverage** card counts full targets.
   Use **Shape** to change the outline. **Side (blocks)** is the full width.
   For a rectangle or ellipse enter **Depth (blocks)** for the Z length
   or leave it blank for equal axes. Keep each selection within 32 chunks
   per axis. Corners outside a curve or polygon can contain partial records.
   Optionally select **Include the Nether**, **Include the End** or both.
   Each starts with a 128-block side at its own origin. Set each shape, size and
   center independently. Check the total and the chunk ranges in **Coverage**.
3. Under **Parent folder**, select **Browse** and choose an existing
   directory. Set **World and new folder name** to a name that does
   not exist there. Under **26.4 data cache**, select the prepared
   `26.4` directory. Set **CPU workers** to `4`.
4. For the default vanilla spawn, leave **Start spawn search in the center
   chunk** off. Use it for a distant area to start the surface search
   inside the selection.
5. Optionally expand **World settings**. Choose **Game mode** and
   **Difficulty**, then **Allow cheats** or **Bonus chest** as desired.
   **Hardcore** sets survival and hard difficulty and clears both switches.
   **Set exact spawn** takes X, Y and Z without a safety check.
   **Set world border** controls playable limits separately from generation.
   Under **Game rules**, filter by name to edit a rule. **Reset rules**
   clears all overrides. See [creation options](commands.md#create)
   for the defaults and units.
6. Select **Create world**. The app shows the active phase. **Cancel**
   can stop generation and verification up to the start of publication.
   After success choose **Verify this world** and then **Verify chunks**
   for a second read-only check. With additional dimensions, select
   **Verify Overworld**, **Verify Nether** or **Verify End** to open
   **Verify** with the corresponding selection and settings.

With the parent folder `.` and the default name the equivalent command is

```sh
crabgen create "./CrabGen world" 512 0 0 --data test/runs/data-dev/26.4 --name "CrabGen world" --seed 0 --threads 4
```

With both optional squares at their defaults the CLI command also includes
`--nether 128 0 0 --end 128 0 0`. No coordinate scaling is applied.

**Copy command** preserves the resolved seed. Change the destination
before running it a second time. Use an experimental world for testing.
The [normal Overworld feature inventory](../project/neighborhood.md#normal-overworld-feature-coverage)
has placement handlers for all stock roots. Individual combinations can still fail.
[Saved-world trials](../project/decorated.md#woodland-mansion-and-stronghold)
show differences in vegetation, creatures, lighting and pending updates. The
[command reference](commands.md#create) explains limits, failures and
which files may remain if the process stops unexpectedly.

### Create several worlds together

1. Choose **Create** and set up the first world. Select **Add to batch**.
   This records the displayed seed, all world options and the destination.
   **Create world** would run only the current form.
2. Change the folder name and any settings for the next world, then
   select **Add to batch** again. Open **Batch** to review the snapshots.
   **Remove** drops one request. **Clear queue** removes all requests.
   Neither deletes files. Closing the app discards the queue.
3. Under **Shared resources**, adjust **CPU workers**, **Parallel worlds**,
   **Memory budget (MiB)** and **Concurrent writers**. Leave the defaults
   for a first small trial. Check the [estimates and limits](commands.md#batch).
4. Select **Run batch**. Watch each world under **Progress**.
   **Cancel world** requests cancellation for just that world. **Cancel**
   requests it for the entire batch. Published worlds stay saved.
   After completion select **Verify world … · Overworld** for another
   read-only check. Remove finished jobs before retrying failed ones.

**Copy command** on **Batch** includes the limits and every queued world.
For an equivalent [CLI example](commands.md#batch), create the parent
`test/runs/decorated-dev` and prepare the cache first.

```sh
crabgen batch --threads 3 --jobs 2 --writers 1 --memory-mib 6144 -- create test/runs/decorated-dev/cli-12-origin 256 --seed 12345 --nether 128 0 0 --end 128 0 0 --data test/runs/data-dev/26.4 --threads 2 --next create test/runs/decorated-dev/cli-12-village 192 240 32 --seed 0 --preset superflat --spawn-at-center --threads 2 --data test/runs/data-dev/26.4
```

### Run a benchmark

Select **Benchmark**, enter the square and **Browse** to the
[prepared cache with reports](../project/version-data.md#prepare-a-cache).
**CPU workers** defaults to the available logical CPUs. Use **Add seed** or
**Remove** to adjust the list of worlds. They share that worker limit.
Select **Run benchmark** for progress and per-seed checksums.
**Cancel** stops after work already in progress finishes. Closing the app
also cancels active work. There is no resume or background service yet.

![Desktop benchmark with two resolved seeds and a shared limit of four workers](benchmark.png)

The screenshot corresponds to the command below. It measures terrain in
memory and leaves no world on disk.

```sh
crabgen benchmark 512 0 0 --data=test/runs/data-dev/26.4 --threads 4 --seed 12345 --seed -1605467072
```

### Check a world or list versions

Stop the game or server. On **Inspect**, use **Browse** to choose the
folder containing `level.dat`. Pick the kind of check and click **Inspect world**.

| Check | What to choose |
|---|---|
| **Metadata** | The default. Read only the version, seed, preset and structure setting. |
| **Inventory** | Scan all saved records in all dimensions or clear **All dimensions** and pick one. |
| **Region** | Read a 32 × 32 chunk region. For `r.-1.0.mca`, enter −1 and 0. |
| **Selection** | Use the same shapes, sizes and anchors as **Plan** to check all three stores in one dimension. |

For scans, **Examples per group** controls how many problems, partial chunks
and missing ranges to display. Choose 0 for totals only. **Copy command**
reproduces the request in the CLI. The scan can be cancelled at any time.

Choose **Use settings in Verify** to transfer the expected settings. A
single-dimension report also supplies the dimension, and selection scans
supply the corresponding shape, width, depth and center. Check the selection
before clicking **Verify chunks**. See [inspect and verify](commands.md#inspect-and-verify)
for how to read the results. Both tools are read-only.
**Versions** → **List versions** runs the equivalent of `crabgen versions`.

### Expand an existing world

**Stop Minecraft, the server and other editors. Make an independent
backup before confirming any changes.** Expansion is experimental.
Existing full chunks stay intact. Terrain, lighting and structures can
have seams where generated chunks meet saved ones.

1. Choose **Maintain → Expand**. Select the folder containing `level.dat`
   and one dimension. CrabGen inherits the saved generation settings.
   The existing spawn stays in place and no second bonus chest is added.
2. Set a [shape and anchor](#plan-other-shapes-or-inspect-existing-coverage).
   Include at most 32 intersected chunks per axis. Choose a
   [prepared 26.4 data cache with reports](../project/version-data.md#prepare-a-cache)
   and a positive **CPU workers** count.
3. Click **Preview expansion**. Check the world, dimension, shape,
   coordinates and coverage. **Targets** are the chunks requested at full
   status. **Support** counts neighbors needed by generation. The preview
   reads saved data and does not open the cache. If every target is full,
   no approval is offered.
4. If the entire scope is correct, choose **Copy approval token**, paste
   the complete token, select the review checkbox and choose **Apply
   expansion**. This may write support records outside the selected shape.
   If an existing partial record cannot be verified, stop and inspect the
   world before trying again.
5. Follow progress or choose **Cancel**. Already committed groups remain
   saved. Use **Maintain → Recover** to check interrupted work, then review
   a fresh preview before continuing.

**Copy command** reproduces the read-only [expansion preview](commands.md#expand).
**Copy confirmed command** becomes available only after explicit review.
Changing the form clears the approval. Run one expansion at a time on a save.

### Maintain an existing world

**Trim permanently deletes chunks.** Stop Minecraft, the server and other
editors. Make an independent backup of the entire world before confirming
any change. Use a local filesystem and keep the world stopped throughout.

1. Select **Maintain** and choose the folder containing `level.dat`.
2. Choose **Compact** to reclaim unused space while keeping all records.
   Choose **Trim** to remove full chunks in one dimension. **Outside
   selection** is the default. **Inside selection** reverses the side.
3. For a trim, choose the [shape and anchor](#plan-other-shapes-or-inspect-existing-coverage).
   Both interfaces default to **0 ticks** and preserve chunks with
   unknown or positive inhabited times. Even a zero-tick chunk may
   contain player work. Clearing **Limit inhabited time** adds
   `--all-inhabited` to the copied command and includes chunks with
   unknown times.
4. Click **Preview maintenance**. This step is read-only. Review the
   dimension, selection, filter, estimated space and removal counts.
   Use **Previous**, **Next** or the group number to review the exact
   affected chunk ranges and files. Approval covers **all groups**.
5. To proceed, choose **Copy approval token**, paste the complete token
   in the confirmation field, check the review box and use the button
   for the desired change. Editing the request clears the approval.

**Copy command** reproduces the read-only preview. **Copy confirmed
command** is available only after approval and produces a command that
can modify the save. If the world changes, review a new preview.

**Cancel** leaves already committed groups in place. After a failure or
interruption keep the world stopped. Choose **Recover**, click **Preview
maintenance** and review the pending status. If appropriate, check the
review box and choose **Recover interrupted work**. Preview and confirm
any remaining changes separately. See [maintenance commands](commands.md#trim-compact-and-recover)
for recovery limitations.

## Measure terrain generation

After [preparing a local cache with reports](../project/version-data.md#prepare-a-cache),
run the [benchmark](commands.md#benchmark) in release mode. You can measure one
world across multiple CPU workers or supply multiple seeds for concurrent
worlds. The benchmark discards each chunk after calculating its checksum.

## Check a stopped world

Run `cargo run --locked -- inspect "path/to/world"` to see the saved seed and
settings. For a region inventory or a closer look at a selection, run

```sh
crabgen inspect "path/to/world" --inventory --dimension overworld
crabgen inspect "path/to/world" --scan --shape circle --radius 10c --spawn
```

Use [verify](commands.md#inspect-and-verify) when every chunk in a selection
must be complete. These commands support the vanilla Java 26.4 world
format with four [stock Overworld presets](commands.md#create). They read
existing Overworld, Nether and End chunks without starting Minecraft.

## Command reference

See the [CLI command reference](commands.md) for all commands, positional
arguments, coordinate limits, examples and exit codes. The desktop and
CLI use the same [application requests](../project/README.md#user-interfaces).

## How to read a plan

A chunk spans 16 × 16 blocks horizontally. CrabGen counts a chunk even when
the square covers only one of its blocks. A square can therefore touch a
different number of chunks on each axis.

| Command | Chunk X | Chunk Z | Total |
|---|---|---|---:|
| `crabgen plan 1 -1 0` | −1 | 0 | 1 |
| `crabgen plan 16 -1 8` | −1 through 0 | 0 | 2 |
| `crabgen plan 512` | −16 through 15 | −16 through 15 | 1,024 |
| `crabgen plan 10000` | −313 through 312 | −313 through 312 | 391,876 |

The 10,000-block example touches 626 chunks along each axis, covering 10,016
blocks in each direction across the full chunk footprint. This count excludes
neighbors that a future generation engine may need for intermediate work.
Planning does not change a Minecraft world border.

[Documentation index](../README.md) · [Project status](../project/README.md)
