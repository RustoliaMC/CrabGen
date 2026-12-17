# Java 26.3 terrain at the Rustolia boundary

These Windows x86-64 comparisons use the normal Overworld, structures off
and seed 12345 unless otherwise stated. The [stock 26.3 reference](reference-26.3.md)
uses DataVersion 5023. The baseline library was built from
[Rustolia `aad780da`](https://github.com/RustoliaMC/Rustolia/commit/aad780daa78b4222339c577d4540207b8f1dde3f).
The isolated integration branch incorporated upstream `development` at
`208cecdb` before building the candidate server. The two builds include
different host changes. Timings across them cannot isolate the engine's cost.

## Baseline player request

A local protocol 777 test client joined an isolated Rustolia server on
loopback with view and simulation distances set to two. A temporary Java
save contained level settings, no region files and a creative player's
starting position at (16384.5, 272, 16384.5). The target (1024, 1024) was
absent from memory and storage. No plugin or pregenerator supplied terrain.

The baseline returned a 62,975-byte chunk packet in 2.222 seconds. A task
on the owning region read a full chunk, changed air at (16392, 280, 16392)
to a diamond block and read it back. The client crossed west to X 16383.5
and returned. After saving, shutting down and reopening the world, the
65,026-byte packet arrived in 1.761 seconds. It contained the edit, also
visible on the owning region and in the full region record. The original
`level.dat` remained byte-identical. These are single observations from the
**original Rustolia generator**. This test starts the player in new terrain.
It does not measure an unrelated player's tick latency or a cold teleport.

## Comparing terrain before publication

The isolated comparison repeats the seed, settings and target of the
player request. It creates no live holder, opens no save and has no
simulation or plugin callbacks. The initial terrain and the eventual
client packet belong to different stages.

The unmodified Rustolia `Generator::load` at the carved preview stage
produces a partial `minecraft:biomes` record. The stock status is
`minecraft:terrain`. Compare the corresponding pre-decoration fields,
without equating the status labels. Resolve block palettes by full states
and quart biomes by key. The stock dictionaries matched all 35,723 host
states and 67 biome entries. The baseline probe used a 3×3 halo to query
zoomed biomes, read the two saved generation maps and reconstructed the
four live maps using host opacity predicates.

| Seed | Target chunk | Stock requests | Baseline requests | Distinct positions |
| ---: | --- | ---: | ---: | ---: |
| 12345 | (1024, 1024) | 11 | 11 | 11 |
| 0 | (−1, −1) | 14 | 14 | 14 |
| 12345 | (1036, 1016) | 2,080 | 1,415 | 1,415 |

All three baseline targets matched the stock block states, quart and
zoomed biomes, six heightmaps and projected flags. The first two also
matched every ordered request. We selected the third from the 512-block
square for the largest gap between event and unique-position counts.
It demonstrates why a bit per block loses information. It cannot be used
to estimate the mismatch rate for the square.

At that third target the original host lost **665 repeated requests**.
The first mismatch was section −1, zero-based offset 7. Stock requested
(16586, −6, 16256) and Rustolia recorded (16586, −5, 16256). Even after
keeping only the first occurrence at each position, 91 of 98 entries in
section −1 and all 1,290 in section 0 were out of order.

## Original generator across both squares

We expanded the same comparison to the two 512 × 512 block squares in
[the terrain study](terrain-26.3.md). Each run generated 34 × 34 carved
previews, using the outer ring only for biome lookup. The inner 32 × 32
targets cover 100,663,296 blocks, 1,572,864 quart samples and 24,576
sections per seed. The table counts differences from the stock reference.

| Field | Seed 12345 | Seed 0 |
| --- | ---: | ---: |
| Block states | 284 in 166 chunks | 588 in 214 chunks |
| Quart biomes | 1 | 1 |
| Block-resolution biome lookups | 60 | 89 |
| Surface heights, each of the two surface maps | 15 | 105 |
| Floor heights, each of the two floor maps | 48 | 128 |
| Motion blocking heights, each variant | 15 | 105 |
| Postprocessing flags | 63 | 1 |
| Ordered section lists | 725 in 494 chunks | 327 in 210 chunks |
| Lists differing only in order | 553 | 282 |
| Missing repeated events | 3,347 | 509 |

The first block differences were deepslate becoming water at
(16142, −1, 16141) on seed 12345 and air becoming deepslate at
(−227, −33, −253) on seed zero. The baseline lost all 3,856 repeated
events. Even the correct set of positions cannot establish correct order.

### Two biome decisions

The original host and the stock report agreed on all 7,594 ordered
climate rows. A separate stock probe compared the six climate channels
at the two mismatching **quart coordinates**. Both point sampling and
volume sampling produced the same stock targets.

- Seed 12345 at (4095, −4, 4053) had stock humidity 0.201298 and host
  humidity 0.20130104. Java quantized the former to 2012. Frozen ocean
  and lush caves tied at squared distance 24,880,144. The preceding
  winner was frozen ocean. At 2013 the host instead preferred lush caves.
  Replacing just humidity and replaying the previous samples restored
  frozen ocean. A fresh cursor still chose lush caves on the tie.
- Seed zero at (16, 4, −46) had stock erosion −0.004894074 and host
  erosion −0.0049037826. The quantized values were −48 and −49.
  Correcting erosion alone switched the host from forest to sulfur
  caves, matching Java with either cursor history.

These locations account for all 149 different biome lookups. The
first affected 60 positions with no accompanying block differences.
The other 89 positions also differed in block state. This explains
the two biome decisions. Most block differences need separate analysis.

## Adapter checks

The [engine](engine.md) at `6b753349` generated each fresh input. The
adapter precomputed state and biome mappings, transposed each X-fastest
block and flag array to Rustolia's Y-fastest columns and retained the
24 ordered lists separately. These isolated checks used the baseline
Rustolia library and the engine compiled with the host JSON features.

All three selected targets matched, including every repeat. Both complete
512-block [terrain squares](terrain-26.3.md) also matched all 2,048 targets.
The adapter test compared 201,326,592 block states, the same number of
flags, 3,145,728 quart biome entries, 1,048,576 stored first-free heights
and all 101,733 ordered requests across the two squares. The adapter does
not store the engine's zoomed biome array or live heightmaps. Those are
checked separately in the engine suite.

Keep the terrain lists through decoration. Later writes may clear flags
for a replaced block. Prepend the original terrain requests before
feature requests, then suppress flag-based reconstruction. The host
owns activation and persistence. Independent stage agreement leaves
[the live checks](testing.md#live-generation-in-rustolia) open until
verified on the integrated build.
