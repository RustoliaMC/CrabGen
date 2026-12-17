# Structure-enabled owner square in Java 26.3

The [square checker](../../test/vanilla/live263_square.py) accepts
`--structures` with two to eight explicit `--square` trials. This mode
requires the `trial_chambers` owner stage and checks complete structures
and block entities alongside the [five ordinary fields](square-26.3.md).
The original structure-free mode retains its `biome_features` stage,
trial defaults and report format.

## Compare a capture

Use the verified cache with reports and two stopped structure-enabled
frozen trials from the [trial window procedure](trial-window-26.3.md).
The checker verifies the release, plan, saved settings, game clock,
chunk-aligned 512 × 512 reference area and completed request batches.
Both trials must match the selected seed, normal Overworld, easy
difficulty and structures setting. Mixed trials and wrong owner stages
abort the comparison. Record the owner seed and settings when capturing
the files. They cannot be verified from the owner chunks alone.

Set `$owner` to a directory of full, uncompressed `X.Z.nbt` files named by
absolute chunk coordinates. From the CrabGen root, compare the nine
trial chamber chunks around (1022, 1029) with the following command.

```powershell
$ref = "test/runs/live263/full-structures"
.\.venv\Scripts\python.exe test/vanilla/live263_square.py --structures --window $owner --square "$ref/01-frozen" --square "$ref/02-frozen" --bounds 1021 1028 1023 1030 --details test/runs/live263/structure-preview.jsonl
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_square.py -v
```

For a complete 1,024-chunk capture omit `--bounds` and choose a new
details filename. Use `--seed N` for a different expected seed. The
comparison starts no servers. Keep captures and reports private.

## Diagnostics

The ordinary `totals`, `chunks_by_category` and `matching_chunks_per_trial`
still measure blocks, quart biomes, post-processing marks and both tick
queues. A separate `diagnostics` object in the summary and each detail row
measures `structures` and `block_entities`.

* `chunks` classifies complete records across trials. `ordered_chunks`
  also requires equal re-encoded NBT payloads, including compound key
  order. The per-trial summary counts matching chunks under `equal` and
  `ordered_equal`. The corresponding per-chunk values are booleans.
  `first_mismatches` identifies up to eight ordered differences.
* `structures` includes all structure types and every field, including
  starts, children and references. Typed equality sorts compound keys
  only. Numeric widths, empty list types, list order and array order
  remain significant. Start counts use the number of named entries.
  Reference counts include all long array elements with duplicates.
  Per-chunk sizes and SHA-256 describe the re-encoded compounds.
* `block_entities` compares each full typed compound by absolute X, Y, Z.
  Typed equality ignores only compound key order and the order of entries
  in the outer list. The ordered comparison retains both. A duplicate
  position, a position outside the chunk or an invalid ID or coordinate
  type aborts the comparison. The local limit is 4,096 entries per chunk.
* Per-trial `missing` and `extra` count positions absent from the owner or
  from stock, respectively. `changed` counts positions found in both
  with different typed records. Its subset `keep_packed_only` requires
  the owner to lack `keepPacked` and the entire typed record to match
  after adding exactly a zero byte to a private copy. These entries still
  count as differences. No input record is modified.

The checker binds the registry once and visits one chunk at a time in
Z then X order. Complete NBT records stay local to that iteration.
Summary state retains counts and bounded examples. JSONL contains up to
eight missing, extra and changed block entity examples per chunk and
trial. The checker keeps the [ordinary region cache limits](square-26.3.md#planning-a-larger-capture)
and writes details through a temporary file in the destination directory.
Allow space for two copies during publication.

## Nine-chunk preview

The `eng12` cold trial chamber window used seed 12345. The five-field
totals reproduced the [window results](trial-window-26.3.md#first-observation).
All nine typed structure compounds matched both trials. Each side had
one start and nine references. Eight of nine ordered payloads matched.
Only the center differed in compound key order.

The owners and each trial contained 36 block entities at the same
positions across five chunks. All 36 differences were exclusively the
missing `keepPacked` zero byte. These were 19 decorated pots, four
barrels, four trial spawners, three dispensers, three vaults, two
hoppers and one chest. Only the four empty lists matched in full.
This compares owner memory with persisted stock records. It does not
establish a difference after host persistence or measure the rest of
the square.

The nine-row JSONL occupied 31,564 bytes. A separate 81-chunk
structure-free control reproduced its prior summary exactly.

## First complete structured square

At [Rustolia 572c962d](https://github.com/RustoliaMC/Rustolia/commit/572c962d8a8b4caf8844b71330366f2aea91ba93),
run the [host square test](https://github.com/RustoliaMC/Rustolia/blob/572c962d/CRABGEN.md#frozen-owner-square)
with `CRABGEN_SQUARE_STRUCTURES_263=1` and side 32. Use the same pair
of stopped trials and [full comparison](#compare-a-capture) as above.
Seed 12345 covers 1008 through 1039 on both axes.

All four passes met the start-owner coverage check. The 1,024 selected
chunks contained eight starts, 445 references and 199 block entities
in each capture. Both Java saves agreed on the records that differed
from the host.

| Comparison | Chunks matching both trials |
| --- | ---: |
| Typed structures | 1,020 |
| Structures retaining key order | 1,016 |
| Typed block entities by position | 998 |
| Block entities retaining key and list order | 960 |
| Original five fields | 333 |

At least one trial matched the original five fields for 380 chunks.
All 1,572,864 quart biomes matched. There were 48,059 stable block
differences and 747 unseen variants. There were 54,102 pending marks
on 304 owners, with none in the two stock saves. Compare the
[structure-free results](square-26.3.md#full-squares-after-iceberg-and-support-corrections)
separately.

### Fields to investigate

* At (1016, 1014), (1036, 1016) and (1029, 1017), 109 mineshaft
  crossing directions had matching values but the host encoded an
  integer where stock used a byte. Four spider corridors recorded
  `hps=false` even though their cave spider spawners existed. A change
  to the source piece needs evidence from the actual successful write.
  Two other spider corridors had false flags in both copies.
* The cold ruin at (1021, 1020) recorded a mossy layer at Y 58 instead
  of 57. The third child had different `TPY` and bounding box fields.
  A brushable block was missing at (16336, 57, 16320) and one was extra
  at (16336, 58, 16323). Check the frozen ocean floor used for the
  starting height independently from the live depth scan.
* All 30 changed records at shared block entity positions were unopened
  chests. The host added an empty `Items` list for 29 dungeon chests
  and one small underwater ruin chest. Loot tables and loot seeds agreed.
  No record differed solely by a missing `keepPacked` flag. An inventory
  reader must preserve unrelated contents and consume a loot table only
  once.

## Revised structure and inventory records

The [host correction](https://github.com/RustoliaMC/Rustolia/commit/1ac7a65ef5436b04844a94412d649431f3f012db)
uses byte tags for mineshaft crossing directions and samples the original
ocean floor at the start of each cold ruin layer. The depth scan still
reads previous writes. Fresh unopened loot chests retain their table and
seed and omit an empty inventory. The inventory test also rejects unrelated
metadata and verifies that the same loot cannot be claimed twice.

Repeating the 1,024-owner capture with those changes and [linked
activation](bubble-edge-26.3.md#player-delivery-and-restart) gave the
following results against both frozen saves.

| Comparison | Chunks matching both trials |
| --- | ---: |
| Typed structures | 1,022 |
| Structures retaining key order | 1,016 |
| Typed block entities by position | 1,024 |
| Block entities retaining key and list order | 960 |
| Original five fields | 367 |

All 199 block entities matched by position. The remaining four typed
structure differences were `hps` bytes on mineshaft corridor children 46
and 89 at (1016, 1014) and children 124 and 163 at (1036, 1016).
Those spawners exist in the generated chunks. A source start serialized
before the placement can miss that update. Changing every spider corridor
would also change two correctly false entries.

At least one trial matched all five fields on 420 chunks. All 1,572,864
quart samples matched, with 46,620 stable block differences and 726 unseen
variants. The host retained 43,288 marks on 231 owners. It had 67,236
block ticks and 44,834 fluid ticks. Relative to the first save it lacked
8,248 block ticks and 6,198 fluid ticks and added 7,057 and 137,
respectively. A matching structure record alone cannot establish terrain
or tick parity.

## After dry lichen and passive receiver checks

The [next capture](https://github.com/RustoliaMC/Rustolia/commit/da177ffc54a8f86675530d2113f8749b94e92a9c)
included [dry lichen changes](lichen-26.3.md) and allowed a fresh
neighbor with empty mark lists to receive callbacks. The same four
forced passes again captured 1,024 owners. The typed structure and block
entity counts remained 1,022 and 1,024. The five original fields matched
both controls on 373 chunks and at least one control on 427. Stable block
differences fell to 46,593 with 726 unseen variants.

There were 42,065 marks left on 222 owners. Relative to the first control
the host lacked 8,126 block ticks and 6,155 fluid ticks and added 7,057
and 137. The [player's chamber window](trial-window-26.3.md#after-dry-lichen-support-changes)
matched all fluid ticks. That smaller result does not extend to the
entire structured square.

## Frozen terrain heights

The [three-square rerun](square-26.3.md#three-squares-with-frozen-terrain-heights)
matched all five generation fields in at least one control for 457
structured chunks. The 199 block entities still matched by position.
Their outer list order differed on 64 owners. Structure comparisons
matched on 1,022 owners with the documented normalization and 1,016 in
the original order. Relative to the first frozen control, the host
lacked 7,939 block and 6,065 fluid requests and added 6,919 block and
137 fluid requests. The 41,929 pending marks on 220 owners still need
activation coverage.
