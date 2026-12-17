# Bounded fresh generation

The [sweep schedule](../../crates/crabgen-app/src/decorated/stream.rs) plans a moving interval
of terrain for fresh 26.4 worlds. It shares the [direct dependency
footprint](chunk-dependencies.md) with the current generator. The planning
API is available independently. Larger saves remain under development.

## Invariants

- The exact full mask decides each final status. Expand by one chunk in
  every direction eleven times, recording a position only on its first
  appearance. Carry both ways across 64-bit row segments. This works for
  nonrectangular selections, including separated runs in a star.
- Compute base terrain in parallel. Visit feature centers in X then Z order
  and write through the same nine live chunks. No internal boundary restarts
  the random streams, clears marks or replays a feature.
- One placement can write to an adjacent chunk. Light needs the final
  immediate neighbors. A structure owner can receive placement flags from
  centers as far as eight chunks away. Once column X finishes, records up
  to X − 8 can be encoded. Keep one column on the west for the first
  unfinished record's light inputs.
- The global spawn search can inspect an 11 × 11 spiral. Hold the earliest
  candidate, its possible bonus torches and their light inputs until the
  eastern candidates are ready. Resolve spawn just once. A secondary
  dimension has no such barrier.
- Retire all remaining columns after the last center. Save the complete
  support footprint once per coordinate. Keep terrain work, staged full
  targets, committed targets and neighboring records separate.

The current schedule uses four placement columns per batch. Its bound of
128 target chunks per axis leaves a finite structure geometry and inventory
budget while the terrain buffers move. These are planned chunk counts for
squares aligned to the origin, with the spawn search starting there.

| Side in blocks | Full targets | Entire terrain rectangle | Peak live terrain |
| ---: | ---: | ---: | ---: |
| 512 | 1,024 | 1,444 | 760 |
| 1,024 | 4,096 | 4,900 | 1,400 |
| 2,048 | 16,384 | 17,956 | 2,680 |

These figures count terrain chunks. They exclude structure geometry,
scratch buffers, encoded records and disk staging. They are not measured
process memory.

[Schedule tests](../../crates/crabgen-app/src/decorated/stream/tests.rs) exercise one to four
columns per batch, all spawn barrier alignments used by the fixtures, word
boundaries in the mask and the tail flush. Run them with
`cargo test --locked -p crabgen-app --lib decorated::stream::`.
