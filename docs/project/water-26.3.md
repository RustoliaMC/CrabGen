# Enclosed water flow during Java 26.3 activation

The [structure-free square](square-26.3.md#linked-activation-across-fresh-owners)
at seed 12345 included a marked source at (16444, −24, 16502). The owner
of chunk (1027, 1031) held air immediately west of the source. All four
frozen worlds held water at level 1 there. The other 98,303 states and
all 1,536 quart biomes in this chunk agreed.

## Reproduce

Prepare Java 25, the [Python environment](testing.md#set-up-the-python-tools),
the 26.3 data cache with reports and the four [frozen trials](square-26.3.md).
Capture the positive 32 × 32 owner square with the [earlier Rustolia
branch revision](https://github.com/RustoliaMC/Rustolia/blob/71562d8438e98c184d75eb83a43c666b868bbeed/CRABGEN.md).
Set `$owners` to that directory of NBT files. A capture made after flow
has already consumed those marks cannot serve as the initial state.

```powershell
.\.venv\Scripts\python.exe test/vanilla/live263_water.py --owner $owners
.\.venv\Scripts\python.exe test/vanilla/live263_water.py --verify --owner $owners
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_water.py -v
$env:CRABGEN_DATA_263 = (Resolve-Path test/runs/data-dev/26.3).Path
$env:CRABGEN_WATER_263 = (Resolve-Path test/runs/live263/water-study/stock).Path
cargo test --locked -p crabgen-java-26-3 --lib -- activation::tests::water:: --include-ignored
```

The [driver](../../test/vanilla/live263_water.py) expects a fresh
directory below `test/runs/live263/water-study`. Use `--out` on both
invocations for another directory. Verification reads the saved evidence
and the frozen trials without launching Java.

## What the probe measures

The [Java probe](../../test/vanilla/LiveWater.java) and [test level](../../test/vanilla/PocketLevel.java)
use a pinned, unmodified server JAR. The driver checks the dispatch path
with `javap`. The probe models the initial dispatch and the decision to
produce a level 1 flow. It uses stock predicates, `spreadTo`, level and
chunk writes, direct notifications, shape callbacks and saved queues.
No game tick runs. This isolates the effects of a single placement.

The natural pocket, four rotations and a higher-priority existing tick
exercise successful placement. Seven exclusions cover a lower opening
under either block, a second exit, an open side, a second contributor,
an obstruction above and an occupied destination. An excluded case
only tests the limits of this rule.

| Request in order | Position | Result with empty queues |
| --- | --- | --- |
| Flowing water on placement | (16443, −24, 16502) | Delay 5 |
| Water on direct notification | (16444, −24, 16502) | Delay 5 |
| Water on shape update | (16444, −24, 16502) | Duplicate |

The [Rust replay](../../versions/java-26-3/src/activation/tests/water.rs)
checks the shape order, requests and packed results. The column control
includes all 21 local marks. A repeated wet lichen mark adds one accepted
water tick. The last three ticks are visible in all four frozen saves at
X 16447, Z 16499 and Y 9 through 11. A separate Rust replay supplies
one eastern mark at (16448, 8, 16499) and reproduces that suffix.
This leaves the complete 113-mark eastern column for a live check.

## Limits

The [rule](../../versions/java-26-3/src/activation/water.rs) requires a
single horizontal opening and one source behind the marked source. Both
blocks have air above them. All remaining floor and side positions must
be default stone throughout or default deepslate throughout. Both blocks
must lie inside one chunk, at local X and Z 1 through 14 and Y −63
through 318. A missing read, earlier replacement in the footprint,
marked destination or repeated source prevents publication of the
candidate. The queue-only API cannot change blocks. Real terrain outside
the supported cases can retain pending work.
