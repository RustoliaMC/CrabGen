# Java 26.3 terrain postprocessing

A terrain result carries postprocessing requests for later activation.
Each request records a position. It does not execute a fluid tick.
Java 26.3 can append the same position more than once. Keep the ordered
section lists when passing terrain into a later stage or writing a save.

## Calling the worker

[The shared terrain worker](../../crates/crabgen-worldgen/src/terrain/updates.rs)
offers two ordered methods for a verified 26.3 pack.

- `worker.with_updates([chunk_x, chunk_z], influences)` samples biomes internally.
- `worker.from_biomes([chunk_x, chunk_z], biomes, influences)` takes ownership
  of exactly 98,304 pre-zoomed block biome IDs, varying X fastest, then Z,
  then Y from −64 to 319. This avoids recomputing the live neighborhood.
  The worker validates the release, chunk bounds, length and ID range.
  The caller must ensure the volume came from the correct seed, biome
  table and neighboring quart samples.

Both methods take an optional borrowed `Beardifier` and return
`(Chunk, [Vec<u16>; 24])` on success. Each list belongs to one section,
starting at section −4. Decode the block within a section with
`x = offset & 15`, `y = (offset >> 4) & 15`, `z = offset >> 8`.
The parallel `Chunk::updates` flag is true if the position occurs at
least once. Never reconstruct the lists by sorting or expanding flags.

The existing `generate_terrain` and `with_structures` methods use the same
release-specific block algorithm. Callers needing only flags skip the
ordered scans and allocations. On 26.4 the original column pass remains
in use. Both ordered methods reject a 26.4 source.

## Why ordering changes across releases

Stock 26.3 performs three passes over fresh terrain.

1. The noise fill visits Z outermost, then X, with Y descending. A scheduled
   nonempty aquifer fluid appends a postprocessing position.
2. Surface materials and frozen ocean extensions run before carving.
   A fluid placed by a material rule also requests postprocessing. Surface
   traversal uses X outermost, then Z and descending Y.
3. The carving mask visits columns in X then Z order. It finds contiguous
   runs of selected heights from low to high, then processes each run
   from top to bottom. A carve samples the aquifer again at zero density
   even for existing fluid. An overlapping request appends another offset.
   Exposing grass or mycelium can also trigger a fresh material evaluation
   for the dirt immediately below.

The distinction affects block states as well as marks. On the frozen
square, applying the 26.4 combined column algorithm to 26.3 left 192
differences across dirt, grass, gravel, air, packed ice and water.
Running the surface and carving passes separately resolved them. The
26.4 combined pass carves solids while building the column.

## Stock evidence

Use the [26.3 reference capture](reference-26.3.md) and the
[whole-terrain comparison](../../crates/crabgen-worldgen/tests/live_terrain.rs).
The packed-offset regression uses seed 12345, chunk (1036, 1016).
The stock record has 2,080 requests at 1,415 distinct positions.
In section 0 the same packed value 153 appears at indices 0 and
1,664. The test also checks the two flag-only entry points, pre-zoomed
input, out-of-range coordinates and a truncated biome volume.

```powershell
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_TERRAIN_263 = (Resolve-Path test/runs/live263/terrain).Path
cargo test --release -p crabgen-worldgen --lib terrain:: -- --include-ignored
cargo test --release -p crabgen-worldgen --test live_terrain -- --ignored --nocapture
```

On both 512 × 512 squares every section list matched stock, including order
and repeated offsets. Seed 12345 had 80,923 requests at 77,576 positions.
Seed 0 had 20,810 at 20,301 positions. The two single-chunk controls matched
as well. These tests use normal Overworld terrain with no structures.

To identify where repeated requests arose, a local diagnostic subclass of
`ProtoChunk` recorded the immediate caller of `markPosForPostProcessing`
and the previous caller at that position before delegating to the stock
method. Across the full seed 12345 square, `doFill` accounted for 56,127
requests. `applyCarvingMask` added 21,449 new positions and 3,347 already
marked by the fill. All repeated requests in this sample were fill followed
by carving. No surface rule submitted a mark here.

Running the separate 26.4 [terrain probe](../../test/vanilla/TerrainVectors.java)
with the same chunk coordinates and `--carvers --postprocessing` found
77,582 marks at 77,582 positions. This observation covers terrain only.
Later generation stages can submit more work.
