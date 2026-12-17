# Region traversal for generation plans

[`ChunkPlan::regions()`](../../crates/crabgen-app/src/traversal.rs) returns an owned, lazy
iterator. Its results are generation priorities for the
[scheduler](generation-pipeline.md#parallel-generation-within-one-world).
Reading the iterator does no I/O and makes no changes to a save.

```rust
use crabgen::ChunkPlan;

fn main() -> Result<(), crabgen::PlanError> {
    let plan = ChunkPlan::square(512, 0, 0)?;
    assert_eq!(plan.region_count(), 4);
    for mask in plan.regions() {
        let region = mask.position();
        assert_eq!(mask.chunk_count(), 256);
        for chunk in mask.chunks() {
            assert_eq!(chunk.region(), region);
        }
    }
    Ok(())
}
```

## Revision 1

The [curve](../../crates/crabgen-app/src/traversal/curve.rs) starts at the minimum region X
and Z. It encloses the inclusive region rectangle in a power-of-two
square, then walks a Hilbert curve while skipping out-of-bounds subtrees.
The orientation of each child depends on its parent. A two-by-two
rectangle visits local positions (0, 0), (0, 1), (1, 1), (1, 0). A
four-by-four square has the following zero-based priorities.

| Local Z ↓ / Local X → | 0 | 1 | 2 | 3 |
| --- | ---: | ---: | ---: | ---: |
| 0 | 0 | 1 | 14 | 15 |
| 1 | 3 | 2 | 13 | 12 |
| 2 | 4 | 7 | 8 | 11 |
| 3 | 5 | 6 | 9 | 10 |

Clipping preserves that order. Gaps at the clipped boundary can leave
consecutive regions farther than one step apart. Translate back to
absolute coordinates using the original minimum. The region containing
chunk (−1, −1) is (−1, −1), with both local chunk coordinates equal to 31.

Each `RegionMask` holds 32 rows of 32 bits. Row index is local Z. Bit
zero is the westernmost chunk. `mask.chunks()` yields absolute positions
in ascending Anvil slot order, with X changing fastest. The iterator
owns a copy of the rows and can outlive the mask. `mask.contains(chunk)`
also checks the region key. This prevents two regions' identical slot
numbers from being mistaken for the same chunk.

Use `ChunkPlan::from(selection)` for the [nine supported outlines](selection.md).
The generator, lighting pass and stopped-save verifier iterate the same
nonempty masks. For nonrectangular shapes the iterator counts selected
regions one row at a time, skips empty subtrees during traversal and
seeks by advancing over selected masks. The iterator retains its exact
remaining count. [Tests](../../crates/crabgen-app/src/traversal/tests.rs) compare every
mask, seek position and length with the geometric selection.

For custom shapes, `traversal::hilbert(first, last, membership)` visits
an inclusive rectangle of region keys. The callback returns a
`[u32; 32]` mask for each candidate. Empty regions are omitted. The
callback determines membership, including clipping and holes. Reversed
bounds return an empty stream. Seeking through arbitrary masks may
require inspecting all preceding candidates.

## Scale and resume

- `plan.region_count()` and `plan.chunk_count()` return analytical
  `u64` counts. The maximum supported square contains 13,733,027,344
  regions and 14,062,485,000,004 chunks.
- The iterator retains at most three siblings per level plus one
  current tile. At the maximum square size the enclosing side is
  131,072 regions, giving at most 52 pending tiles. The walk stores
  no list of all regions or chunks.
- For an unmodified square, `plan.regions().nth(index)` uses the
  clipped area under each subtree to seek in logarithmic work.
  `index` is a zero-based region ordinal. Calling `nth` again on the
  same iterator skips relative to its new position.
- Preserve the resolved plan and `traversal::REVISION` with a resume
  cursor. A single ordinal represents a completed prefix only.
  Parallel workers may finish later regions first or leave one partly
  complete. The scheduler must reconcile actual committed chunk records
  before dispatch. The iterator alone does not establish durability.

## Checks

[Traversal tests](../../crates/crabgen-app/src/traversal/tests.rs) compare the curve
against an independent distance-to-coordinate implementation for all
289 rectangles with widths and depths from 1 through 17. They compare
membership against direct enumeration for aligned, partially covered
and negative-coordinate squares. They also cover the pilot, arbitrary
holes, empty masks, cloned and resumed walks, single-axis strips
65,537 regions long and extreme Anvil coordinates.

From the workspace root run

```sh
cargo test --locked -p crabgen-app --lib traversal::tests
cargo test --locked -p crabgen-app --lib --release traversal::tests
cargo test --locked -p crabgen-app --doc traversal
```
