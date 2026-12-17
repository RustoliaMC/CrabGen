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
