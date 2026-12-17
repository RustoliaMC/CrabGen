# Trial chamber owner window against Java 26.3

The [window checker](../../test/vanilla/live263_window.py) can compare
nine cold Rustolia `trial_chambers` owner snapshots with two to eight
stopped, structure-enabled stock trials. Use `--structures` and supply
each `--square` explicitly. The [ordinary window check](window-26.3.md)
still requires the `biome_features` stage and structure-free trials.
The bubble replay uses only structure-free captures. To compare all
structure and block entity records, use the
[structure-enabled square checker](structure-square-26.3.md).

## Reproduce

Use the [test Python environment](testing.md#set-up-the-python-tools)
and a [verified 26.3 cache with reports](version-data.md). The reference
saves are frozen 512 × 512 normal Overworld squares centered at block
(16384, 16384), seed 12345, easy difficulty, with structures enabled.
To prepare new saves, use the following command only after accepting the
[Minecraft EULA](https://www.minecraft.net/eula). Choose a new output
directory. Skip this step when the trials already exist.

```powershell
.\.venv\Scripts\python.exe test/vanilla/vanilla.py --version 26.3 --structures --difficulty easy --seed 12345 --center 16384 16384 --side 512 --processors 2 --modes frozen frozen --compare --out test/runs/live263/full-structures --accept-eula
```

Set `$window` to the capture directory containing the nine uncompressed
`X.Z.nbt` files for chunk X 1021 through 1023 and Z 1028 through 1030.
The comparison is read-only on both inputs. It checks each trial plan,
saved world settings, frozen clock and requested batches. Each chunk
must be full at DataVersion 5023. Confirm the host seed and generation
settings from the capture setup. Owner snapshots alone do not identify
those settings.

```powershell
$ref = "test/runs/live263/full-structures"
.\.venv\Scripts\python.exe test/vanilla/live263_window.py --structures --window $window --center 1022 1029 --square "$ref/01-frozen" --square "$ref/02-frozen" --details test/runs/live263/trial-window.jsonl
.\.venv\Scripts\python.exe -m unittest discover -s test/vanilla -p test_live263_window.py -v
```

The summary goes to standard output. The optional details path must be a
new file under `test/runs/live263`. Keep all generated data local.

## Interpreting the records

Blocks, quart biomes, post-processing marks, block ticks and fluid ticks
use the [ordinary window classifications](window-26.3.md#reading-the-result).
The additional diagnostics compare the **whole** `structures` compound of
each chunk, including every start, child, reference and unrelated field.
No structure ID is filtered out.

* `category` and `per_trial[].equal` compare typed NBT after sorting only
  the keys within each compound. List element types, numeric widths,
  child order, array order and duplicate entries remain significant.
* `ordered_category` and `per_trial[].ordered_equal` also require the
  original compound key order. The checker compares the re-encoded NBT
  payloads directly. Sizes and SHA-256 describe those payloads.
* A different ordered payload produces one details row per trial with
  both full SNBT renderings. The typed comparison uses the binary tags.
* A window containing (16361, −23, 16475) additionally compares the
  block entity at that position as `vault` and an identified vault's
  configuration as `vault_config`. A missing payload appears as null.
  Duplicate entities at that position invalidate the capture.

## First observation

The [cold player capture](rustolia-26.3.md#trial-chamber-request) was compared with both frozen trials at
game time 1. Each chunk referenced the trial chamber start at (1022, 1029).
All nine complete typed structure records agreed, including the ordered
256 children of the start. Eight records matched with key order retained.
The central 143,910-byte compound differed only in key order.

The vault's 120-byte configuration matched both stock payloads exactly,
including the ominous trial key, item count and loot table. The enclosing
owner block entity lacked the `keepPacked` byte set to zero in both saves.
This measurement concerns one block entity in memory and two persisted
stock records. It does not test host save and reload.

| Field | Owner compared with the two trials |
| --- | --- |
| Blocks | 257 differences against the first and 255 against the second |
| Quart biomes | All 13,824 matched |
| Pending marks | 420 across four owner chunks, none in either stock window |
| Block ticks | 8 owner entries versus 16 in each trial, missing 8 gravel ticks |
| Fluid ticks | 7 owner entries versus 60 in each trial, missing 53 water ticks |

The trials agreed with each other and the owner on 884,417 block states.
At 126 positions the two trials differed and the owner matched one of
them. At the other 193 positions the owner differed from both stable
observations. Those involved 158 packed ice transitions, 15 water sources
versus dragging bubble columns, 13 dirt versus sand, three lapis ore
variants, two granite versus diorite and two glow lichen differences.
The comparison does not establish the cause of those differences.

## Second observation

The [revised fresh promotion](https://github.com/RustoliaMC/Rustolia/commit/572c962d8a8b4caf8844b71330366f2aea91ba93)
sets the live byte on newly promoted registered entities while retaining
explicit flags and stored records. All 36 typed block entity records in
the cold window and all 36 after reopening matched by position. Four
outer lists still differed in order. All nine typed structure records
and the complete vault matched both stock controls.

The revised iceberg rotation removed the 158 packed ice differences
from the cold window. Stable block differences fell from 193 to 35.
A further 126 positions still matched one of the two observed variants.
The host retained 342 marks on three chunks. The deficits of eight block
ticks and 53 fluid ticks remained. The [larger comparison](structure-square-26.3.md#first-complete-structured-square)
shows discrepancies outside this window.

## Linked activation

The next [fresh activation check](bubble-edge-26.3.md#player-delivery-and-restart)
left 129 marks on one owner at (1022, 1028). That owner also accounted
for all 42 missing fluid ticks. Two other owners at (1022, 1029) and
(1022, 1030) still lacked eight gravel ticks between them. The host
stored eight block ticks and 18 fluid ticks across the window.

The [dry lichen replay](lichen-26.3.md) checks two marked sites on the
eastern edge of the owner with pending work.

The cold window matched both controls at 884,579 block positions and
one control at another 126. The 31 stable differences included 13 dirt
versus sand states, 11 water sources versus bubbles, three lapis ore
variants, two granite versus diorite states and two lichen differences.
The nine typed structure compounds, vault and all quart samples matched
both controls. All 36 block entities again matched by position on cold
login and after restart. Four outer lists still differed in order.

## After dry lichen support changes

The [next player run](https://github.com/RustoliaMC/Rustolia/commit/fe9243fd529301f03e478c27cb75088a6348773b)
included the [dry lichen rule](lichen-26.3.md).
The two unsupported lichen states changed as in both stock controls.
The newly completed pass also replaced 11 water sources with downward
bubbles. All nine chunks had empty mark lists and all 60 ordered fluid
ticks matched both vanilla saves. The eight missing gravel ticks on
(1022, 1029) and (1022, 1030) remain unresolved.

| Cold window field | Compared with both frozen saves |
| --- | --- |
| Stable equal blocks | 884,592 |
| Blocks matching one of two observed variants | 126 |
| Stable differences | 18 |
| Quart biomes | All 13,824 matched |
| Typed structures, vault and vault configuration | All matched |
| Block ticks | 8 of 16, no extras |
| Fluid ticks | 60 of 60 in the same order |

Thirteen differences were dirt where both controls had sand. Three
were deepslate lapis ore where both controls had regular lapis ore and
two were granite where both controls had diorite. The player crossed
the boundary and rejoined with the edit intact. The two structure-free
[windows](window-26.3.md#repeated-windows-after-linked-activation) and
the [paired edge](bubble-edge-26.3.md#player-delivery-and-restart) also
passed again. The scoped tests ran with simulation frozen. All 36 block
entities matched by position on cold login and after reopening. The same
four outer lists still differed in order.

## Chamber order controls

The [isolated adapter](https://github.com/RustoliaMC/Rustolia/commit/bceb00c0d3bee7d9be2dbd7b65abfa0d4003507b)
repeated the table above with CrabGen
`9c319b1d02d116aed787e9d1947768b86523c454`. The player run used the clean
published host. The library was built from `1924a04202db6701c33ef645b3ad50746af70e16`
with the scheduled grain and generation height changes committed as
`c35803b9d17b1c59086d86c0cabf700fe7c39282` and
`bceb00c0d3bee7d9be2dbd7b65abfa0d4003507b`. All 36 block entities again matched
by position on both visits. Four list orders differed.

Two fresh unmodified Java 26.3 recordings at seed 12345 used a single
frozen ticket centered on chunk (1022, 1029), normal Overworld, easy
difficulty, structures enabled and one processor. Both runs stayed at
game time 1. Each recorded 1,898 stage events, including 49 feature
sources around the request. The order changed at 38 ranks. Of the 92
reversed pairs, 15 had overlapping receiver windows. Both saves agreed
on the center blocks, quart biomes, postprocessing and pending queues.
Across all 25 local FULL chunks, 147 blocks differed between the saves.

The three pairs below retained their relative order. Ranks are zero-based
within the 49 sources. Each pair lists the southwest source first.
The last column describes saved blocks and scheduled work in **both**
recordings. These measurements isolate an ordering hypothesis for the
18 differing blocks and eight missing gravel requests.

| Overlap | Southwest and northeast chunks | First ranks | Second ranks | Saved result |
| --- | --- | --- | --- | --- |
| Dirt and sand disk | (1022, 1030), (1023, 1029) | 5, 7 | 5, 7 | 13 sand blocks underneath eight gravel caps. Five plus three gravel requests, delay 2 and priority 0. |
| Granite and diorite | (1022, 1028), (1023, 1027) | 3, 18 | 3, 15 | Two diorite blocks |
| Granite and buried lapis | (1021, 1030), (1022, 1029) | 2, 4 | 2, 4 | Three regular lapis ore blocks |

The same 34 positions cover the disputed blocks, the caps and the water
above them. Two earlier structured 512-block squares also had these
states and requests. Four structure-free 512-block squares had the
same sand, gravel, water and diorite. The three lapis sites in those
controls held air, air and granite. The squares have no recorded visit
orders. The saves preserve within-chunk queue order only.

### Reproduce the chamber controls

Use the [recording procedure](feature-order-26.3.md#reproduce) with
`test/runs/live263/chamber-order` as the fresh study directory. Use the
following controller arguments inside its recording block after accepting
the EULA.

```powershell
& $python $controller --version 26.3 --structures --difficulty easy --seed 12345 --center 16360 16472 --side 16 --processors 1 --modes frozen frozen --compare --out one --java "$env:JAVA_HOME/bin/java.exe" --accept-eula
```

Return to the repository root. Extract once, then recheck the original
files without a JVM. The second checker can also read a frozen square
with `--source` alone. Supply one or more control directories, each with
its own `plan.json`, or a specific `--trial` directory.

```powershell
$python = ".venv/Scripts/python.exe"
$study = "test/runs/live263/chamber-order"
& $python -B test/vanilla/live263_order.py --chamber
& $python -B test/vanilla/live263_order.py --chamber --verify
& $python -B test/vanilla/live263_chamber.py --source "$study/one" --order "$study/evidence" --require-known
& $python -B test/vanilla/live263_chamber.py --source test/runs/live263/full-structures
```

`--order` rechecks both traces and reports a failure if the paired
predictions disagree with the saves. `--require-known` also rejects
unclassified state and queue combinations. Keep new observations for
investigation. A pair match does not establish a unique order for
other visits or validate production decoration.

## Replaying a shared chamber grid

The [Rustolia control](https://github.com/RustoliaMC/Rustolia/commit/c167530fb11585040c4ee65e1111868b9027a25a)
uses both measured orders with seed 12345. Each run loads 81 structured
CrabGen terrain columns, applies the 49 Rustolia feature visits once
each on a shared grid and captures the central 25 previews. The only
template reference at each source must be the trial chamber at (1022,
1029). The fixture rejects mineshafts, additional starts and templates
that would require routing pending spawns. The test uses Rustolia's
placement code. The engine's experimental `FeaturePlan` requires
structures disabled.

After [extracting both orders](#reproduce-the-chamber-controls), follow
[the host test instructions](https://github.com/RustoliaMC/Rustolia/blob/c167530fb11585040c4ee65e1111868b9027a25a/CRABGEN.md#shared-placement-around-one-trial-chamber).
Keep the path to the fresh capture and return to CrabGen.

```powershell
& $python -B test/vanilla/live263_order_chamber.py --host $env:CRABGEN_CHAMBER_CAPTURE_263
```

The [checker](../../test/vanilla/live263_order_chamber.py) verifies
every source permutation and stock reference, then decodes each preview.
It matches the NBT against the independently written binary arrays
and retained block requests before comparing both saves. A malformed
capture fails. A generation difference is recorded in the report.

| 25-column region | First stock save | Second stock save |
| --- | ---: | ---: |
| First order, differing blocks | 17 | 164 |
| Second order, differing blocks | 164 | 17 |

For each corresponding recording, 2,457,583 of 2,457,600 blocks and
all 38,400 biome samples matched. The 147 additional differences when
swapping the orders equal the number of positions where the two saves
differ. All 34 selected positions across the three pairs matched both
saves. Both replays retained ten and six postprocessing marks at the
eight gravel caps and the water above them. The two saves instead held
five and three gravel requests.

Treat preview and activated data separately. In each matching run 15
water blocks still needed bubble columns and two pieces of glow lichen
differed at a chunk edge. The host had 2,240 pending marks, zero block
requests and three fluid requests. The stopped saves had 1,501 marks,
18 block requests and 61 fluid requests. The nine columns with different
marks account for 739 extra host entries. No differing tag values were
found across the 79 block entities by position, the start or the 25
references. Fourteen block entity lists and one structure record
differed in order. Preserve those diagnostics independently of block
accuracy. The [live test](#chamber-order-controls) still uses host
request order and has separate discrepancies.
