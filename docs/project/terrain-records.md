# Partial terrain records for Java 26.4

[The encoder](../../crates/crabgen-app/src/save/terrain.rs) builds an in-memory NBT compound
for diagnostics. It writes no files and assigns no chunk status. Use it
only on materialized normal Overworld columns. Retain original data when
working with existing saves.

## Inputs and fields

Pass a `save::terrain::Input` with chunk coordinates, block IDs, biome IDs,
postprocessing requests and four [packed heightmaps](heightmaps.md)
computed from the same blocks. Each ID volume contains 98,304 cells, X
fastest, then Z, then Y from −64 through 319. Block and biome lookups
resolve each distinct ID at most once per chunk. Return a `palette::State`
using the block's canonical palette properties and the biome's namespaced
string, respectively. The [test adapter](../../crates/crabgen-app/src/save/terrain/tests/pilot.rs)
demonstrates both lookups without introducing a version provider dependency
in the save layer.

| Field | Content |
|---|---|
| `DataVersion`, `xPos`, `yPos`, `zPos` | 5136, chunk X, minimum section −4, chunk Z |
| `sections` | 24 compounds with signed byte `Y`, `block_states` and `biomes`. Each local palette follows first occurrence. |
| `Heightmaps` | Four arrays of 37 longs, checked for legal heights and zero padding. |
| `PostProcessing` | 24 ordered lists of local shorts. Empty lists use the End element type. |

Use `encode` for a boolean volume from the isolated terrain pass. It emits
one short per marked cell in increasing X, increasing Z and decreasing Y
order within each section. Use `encode_ordered` for an event stream of
`Update { x, y, z }` with local X/Z and absolute Y. This preserves repeated
requests and their order within a section. The short stores local X in
the lowest nibble, then local Y, then local Z. Never sort or deduplicate
events from feature placement.

## Evidence from frozen saves

Run from the repository root after [preparing reports](version-data.md)
and [running the pilot](testing.md). The first command exercises synthetic
bounds, palette, offset and duplicate cases. The second runs two opt-in
round trips through binary NBT.

```sh
cargo test --locked -p crabgen-app --lib save::terrain
cargo test --release --locked -p crabgen-app --lib save::terrain::tests::pilot -- --ignored
```

- Both stopped frozen 26.4 saves at seed 12345 matched throughout chunks
  1008 through 1039 on both axes. The 2,048 records covered 201,326,592
  block states and the same number of biome cells. The test resolves
  source palettes to registry IDs, recomputes heights, encodes and decodes
  the fields, then compares every logical cell, coordinate, heightmap long
  and postprocessing list. All selected lists were empty.
- A separate Rust-generated seed 0 chunk at (−1, 0) retained its block and
  biome IDs, coordinates and update flags across the same NBT round trip.
  This tests storage of intermediate results. It cannot establish that the
  generated block values match stock terrain.

## Why postprocessing needs an ordered stream

The [ordered Java probe](terrain-probe.md#ordered-postprocessing-lists)
and [neighbor test](../../crates/crabgen-app/src/save/terrain/tests/updates.rs) compare the
isolated carved terrain pass with the corresponding saved chunk lists.
Distance is the number of chunk rings outside the requested square. The
probe excluded structures, decorations and old terrain blending. All
28,904 isolated entries matched the boolean encoder in order and count.
Both frozen trials retained additional marks in neighboring chunks.

| Ring | Saved status | Chunks per trial | Isolated marks | Saved marks, frozen 2 / 3 | Repeats, 2 / 3 | Lists out of terrain order, 2 / 3 |
|---|---|---:|---:|---:|---:|---:|
| 2 | `full` | 140 | 9,216 | 15,306 / 15,887 | 459 / 618 | 214 / 210 |
| 3 | `initialize_light` | 148 | 8,695 | 15,194 / 15,193 | 602 / 602 | 242 / 242 |
| 4 | `terrain` | 156 | 10,993 | 11,724 / 11,724 | 64 / 64 | 22 / 22 |

Repeats count each occurrence after the first at a position. All 888
neighbor records preserved the exact saved lists through ordered packing.
The first ring of 132 full chunks had empty lists in both trials. So did
the inspected `noise_biomes` and `structure_starts` rings five through seven.

The isolated lists were exact prefixes of all corresponding saved lists
in rings two and three. In ring four, each trial had 744 additional
entries in matching-prefix sections, all within six blocks of the edge
facing the inner chunks. All 64 repetitions came from these additions.
Three other sections at Y = 0 lacked 3, 6 and 4 isolated marks respectively,
in chunks (1004, 1034), (1004, 1035) and (1004, 1036). All three referenced
trial chambers. [Replaying the saved structure inputs](structure-inputs.md)
removed all 13 discrepancies. The adjusted terrain lists are exact prefixes
of the saved lists. The 744 additional requests still need attribution.

A chunk's own status cannot rule out writes from neighboring decorations.
At block X = 16078, Z = 16428, section Y = 3 of terrain chunk (1004, 1026)
had no isolated marks. Both saves contained a sequence at absolute heights
60, 61, 61 and 62 in that column. The repeated short was 3294. Stock
`ProtoChunk` appends each request. Features including disks and lakes can
request the two non-air positions above a change, producing overlapping
pairs. Structure placement and block-specific callbacks can also request
updates. The pattern supports neighboring writes but the saved records
do not identify the individual caller.

## Remaining publication requirements

A complete save needs actual generation completion, valid lighting and
boundary light sections, structure starts and references, block entities,
pending block and fluid ticks, inhabited time and last update metadata.
It also needs matching entities and POI stores where applicable. Preserve
the extra worldgen heightmaps and other stage-specific data when handling
partially generated neighbors. The diagnostic fields omit these items.
Assigning `minecraft:full` to this subset would falsely claim completion.
Stock load, save, restart and adjacent-generation checks remain necessary.
