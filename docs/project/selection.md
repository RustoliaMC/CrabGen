# Selection geometry and planning

[`Selection`](../../crates/crabgen-app/src/selection.rs) resolves a single dimension's block
coordinates into requested Anvil slots. The selection stays independent of
generation settings, support chunks, filesystem access and worker order.

## Input rules

* Use `Selection::centered` for an X, Z block anchor. A full width W
  begins at `X - floor(W / 2)` and ends W blocks later, exclusively.
  Apply the same rule to depth on Z. With an odd width the actual center
  is half a block east of the integer anchor. Odd depth shifts it south.
* A radius is half a side. `Size::Side(512)` and `Size::Radius(256)`
  select the same area. Rectangle and ellipse also accept independent
  widths and depths or radii. All framing boxes must fit in the range
  `[-29,999,984, 29,999,984)` on both axes.
* `Selection::corners` frames both supplied blocks inclusively. It
  normalizes each axis independently. Equal corners specify one block.
  For a curved or polygonal shape the corners describe its framing box.
* `Selection::spawn` uses the supplied spawn X and Z without scaling.
  `Selection::border` rounds the low edge of each axis down and its high
  edge up. Unequal rounded dimensions require a rectangle or ellipse.
* Expanding by N blocks adds N to **each edge**, preserving the center.
  Contracting subtracts the same amount and rejects empty results.
* `parse_size` reads positive lengths. Bare numbers and `b` denote blocks,
  `c` denotes chunks and `k` denotes thousands of blocks. For example,
  `10k` and `625c` both give 10,000 blocks. Decimal lengths are exact.
  `0.0625c` gives one block, while `0.1c` fails.

## Membership

A chunk belongs if it overlaps the interior with positive area. Contact
only along a line or at one point contributes no chunks. Divide absolute
block coordinates by 16 with floor semantics, including west and north
of zero. A square uses the same full and partial chunks as the original
[`ChunkPlan`](../../crates/crabgen-app/src/lib.rs).

The square and rectangle fill their axis-aligned box. The circle and
ellipse touch its four sides. The triangle, diamond, pentagon and hexagon
are regular polygons inscribed in the framing circle. The star has five
outer vertices on that circle and five inner vertices with radius ratio
`(3 - sqrt(5)) / 2`. Every polygon points north, toward negative Z.
Its occupied chunk bounds can be tighter than its framing box. Rotation
is fixed. These are CrabGen boundary rules. Equivalence with Chunky's
edge behavior has not been established.

The [projection code](../../crates/crabgen-app/src/selection/geometry.rs) doubles coordinates
so all cell edges and centers are integers. For an ellipse it tests
`dx² D² + dz² W² < W² D²` using the nearest distance to a row, then
takes an integer square root. Polygon vertices use unit coordinates rounded
to twelve decimal places. The implementation projects each edge onto the
row using integer ratios. The southern notch of the star may leave two
separate spans. The same projections supply individual membership, counts,
region masks and subtree intersections.

## Cost

Storage for the selection and each region mask is constant. Square and
rectangle counts are constant time. Other shapes take one projection per
chunk row for a chunk count, at most 3,749,998 rows, or one per region row
for a region count. Cache these counts for an unchanged interactive plan.
Iteration uses the [region Hilbert traversal](traversal.md) and skips
whole empty subtrees. Processing the first selected region of a world-sized
disk does not require visiting every empty region in the corner.

[Coordinate fixtures](../../tests/selection.rs) cover all nine outlines
at a negative region boundary. The polygon expectations were calculated
independently by testing chunk rectangles against triangles formed from
successive vertices and the center. Tests include tangencies, thin ellipses,
disconnected star rows, both diagonals, limits and arithmetic failures.
They also compare pruned traversal with an exhaustive region walk and the
original square traversal.

```powershell
cargo test --locked -p crabgen --test selection
cargo test --locked -p crabgen-app --lib -- traversal::
```

## Read-only plan actions

Use [`action::selection::Request`](../../crates/crabgen-app/src/action/selection.rs) for
a resolved area or a stopped world. The explicit geometry, saved spawn
and saved border are mutually exclusive anchors. The CLI resolves
unseeded geometry or a fresh seed once, then submits the same typed
request available to the desktop. Existing positional square commands
retain the original output. For example, these commands use the same
selection API across different input forms.

```powershell
crabgen plan --shape ellipse --radii 5c 3c --center -512 -16
crabgen plan --shape ellipse --width 160 --depth 96 --center -512 -16
crabgen plan --shape ellipse --corners -433 31 -592 -64
crabgen plan --shape star --radius 10k --expand 32 --seed 0
crabgen plan --world my-world --spawn --shape diamond --radius 48
crabgen plan --world my-world --dimension nether --border --contract 1c
```

A stopped Java 26.4 save supplies its seed, preset, structure settings
and version. The chosen dimension must have a supported generator.
`--spawn` verifies that `Data.spawn.dimension` matches it. `--border`
reads that dimension's `world_border.dat`. A missing file uses the
stock stationary border. Moving borders and invalid metadata produce
errors. Neither option changes the world. The caller must keep the save
stopped throughout the operation.

The [coverage reader](../../crates/crabgen-app/src/action/selection/stopped.rs) streams
the existing terrain directory and parses canonical Anvil file names
before opening regions. It validates the headers of relevant regions
and decodes only requested records, one at a time. A full record passes
the terrain structural checks used by `verify`. An earlier 26.4 status
counts as partial after checking its version and position. A missing
slot or region contributes to the missing count. Partial records need
separate review before expansion. Unknown stages and malformed selected
records fail the plan. This pass does not audit entity or POI stores.
Supporting generation, time and disk use remain unestimated.

### Generation targets

The library converts a validated `Selection` into a `ChunkPlan` without
losing the outline. X and Z ranges describe the bounding rectangle.
Use `contains` or `regions` for actual membership. The bounded generator
prepares this rectangle plus three rings. Only selected targets become
full records. The nearest target sets each neighbor's [required stage](chunk-dependencies.md).
Omit excluded corners more than eleven chunks from the selection. Spawn
search cannot silently move into an excluded chunk. The [generator
test](../../crates/crabgen-app/src/decorated/tests.rs) compares every selected record of
a 128-block Superflat star at the origin with the same square, structures
disabled. It also checks that excluded corners cannot host an exact spawn.

```powershell
$env:CRABGEN_DATA = (Resolve-Path test/runs/data-dev/26.4).Path
cargo test --locked -p crabgen-app --lib decorated::tests::shaped_records -- --include-ignored
```

### Desktop planning

The [desktop Plan controls](../../crates/crabgen-gui/src/planning.rs)
keep the simple square form available by default. Enable **More selection
options** for named shapes, radii, corners, units or adjustments.
**Read a stopped world** enables the saved spawn and border anchors.
The desktop previews small selections in memory. It defers large curved
counts and all saved-world reads until the worker runs the plan. Copied
commands use resolved block extents for explicit areas and preserve
saved-world anchors for later replay.

[CLI tests](../../tests/selection_cli.rs) exercise aliases, conflicts,
read-only import, cancellation, incompatible metadata and all three
terrain classifications. The frozen 26.4 pilot at seed 12345 resolved
the saved Overworld spawn to (96, −32) in X and Z. A diamond of radius
48 selected 24 chunks with one full record and 23 partial records.

```powershell
cargo test --locked -p crabgen --test planning --test selection_cli
```

## Creation and readback

Run the [create examples](../user-guide/commands.md#create) with independent
dimension masks. For the `island` example the expected full counts are
60 in the Overworld, 44 in the Nether and 38 in the End. Each verified
with its own mask. Requesting the entire Overworld square instead stopped
at the partial record (−4, −4).

For a 128-block Superflat Overworld frame at the origin, seed 12345, the
nine CLI creation and verification trials gave the following full counts.
The rectangle was 128 × 96 and the ellipse was 112 × 80. Verify the
reference square separately before using it in the comparison below.

| Square | Rectangle | Circle | Ellipse | Triangle | Diamond | Pentagon | Hexagon | Star |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 64 | 48 | 60 | 44 | 30 | 40 | 54 | 56 | 38 |

With the local 26.4 Superflat control and EULA acceptance, use a private
witness copy to check the Overworld.

```sh
python test/vanilla/check_decorated.py island test/runs/preset-flat/01-frozen/world --reload-plan test/runs/preset-flat/plan.json --circle --witness --accept-eula
```

The comparator independently checks chunk intersection with a disk. All
60 targets retained their markers through two stock launches, with zero
block or biome differences before and after reload. The four excluded
corners were partial before startup. This checks target preservation for
one flat seed. It does not establish parity of other presets or dimensions.
