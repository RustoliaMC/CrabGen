# Loss of support on dry glow lichen in Java 26.3

Two marked blocks on the eastern edge of chunk (1022, 1028) differ
between the [chamber window](trial-window-26.3.md#linked-activation)
and both frozen saves. Their six immediate neighbors agree.

| Position | Mark count | Initial faces | Remaining faces |
| --- | ---: | --- | --- |
| (16367, −26, 16460) | 1 | East | Air |
| (16367, −30, 16460) | 2 | East and up | Up, attached to polished tuff |

## Reproduce

Prepare the [two structured saves](structure-square-26.3.md), the matching
cache with reports, Java 25 and the [Python test environment](testing.md#set-up-the-python-tools).
From the CrabGen checkout, run the [driver](../../test/vanilla/live263_lichen.py).

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_lichen.py
.\.venv\Scripts\python.exe test/vanilla/live263_lichen.py --verify
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_lichen.py -v
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_LICHEN_263 = (Resolve-Path test/runs/live263/lichen-study/stock).Path
cargo test --locked -p crabgen-java-26-3 --lib -- activation::tests::lichen:: --include-ignored
```

The default capture creates a new `stock` directory under
`test/runs/live263/lichen-study`. Use `--out` for another fresh path
there and pass it to `--verify` for the offline replay. To check the
unprocessed positions, also pass `--owner` with the earlier cold window
containing the three marks. The two stock saves must show the final
states and no scheduled work at those positions.

## Observations

The [probe](../../test/vanilla/LiveLichen.java) evaluates the six
stock shape callbacks in west, east, north, south, down and up order.
It checks the combined stock result separately and applies it to the
sparse input for the next visit. The 728 synthetic controls cover
every nonempty attachment mask and every subset that remains supported.
Some include unrelated stone faces to check that no attachment appears.

The 730 cases gave 64 removals, 603 reductions and 63 unchanged states
over 1,459 visits. No tick was scheduled. Losing the last face changed
the light and height predicates. Retaining any original face kept them
unchanged. The probe does not propagate lighting or rebuild heightmaps.

The [Rust planner](../../versions/java-26-3/src/activation/lichen.rs)
checks the same six reads, final state and queue for every fixture.
It holds earlier writes in the private overlay, so a repeated visit
cannot remove a face twice. An absent read or an unknown backing block
defers publication. The [wet lichen controls](wet-26.3.md) still only
cover supported waterlogged faces. Replacing waterlogged lichen remains
outside this check. The [host comparison](trial-window-26.3.md#after-dry-lichen-support-changes) measures the effect on the complete chamber window.
