# Scheduled block and fluid updates on a mounted Java 26.3 owner

A [generation transition](integration-contract.md#activation-and-pending-ticks)
returns changes and requests. Rustolia owns their acceptance, simulation
and persistence. Testing a saved queue alone leaves open what happens
after a player changes the block or a simulation dispatcher becomes
available. This control uses the unmodified Java 26.3 server to observe
one such case independently of Rustolia.

## Reproduce

Prepare the [frozen mounted pilot](live-save-26.3.md) with seed 12345,
normal Overworld, easy difficulty and structures off. Use the
[Python environment](testing.md#set-up-the-python-tools), JDK 25 and
the pinned 26.3 server bundle. From the CrabGen root choose an unused
trial name directly inside `test/runs/live263/mounted-control`.
Only use the acceptance flag after accepting the
[Minecraft EULA](https://www.minecraft.net/eula).

```powershell
$script = "test/vanilla/live263_mounted.py"
$trial = "test/runs/live263/mounted-control/stock3"
.\.venv\Scripts\python.exe -B $script --out $trial --accept-eula
.\.venv\Scripts\python.exe -B $script --verify-only $trial
```

The [controller](../../test/vanilla/live263_mounted.py) reads four metadata
files from the stopped pilot. It writes a fresh 3 × 3 ring of synthetic
full chunks, with no copied player, entity, ticket or terrain records.
Use `--pilot` to choose a different matching trial. Substitute
`--prepare-only` for `--accept-eula` to inspect the input without Java.
A real run needs a new directory. Verification needs the original JAR
to confirm its digest, with no server launch.

## Prepared state

The center owner is (2, 2). All positions below are absolute block XYZ.
A two-cell downward bubble column was prepared above magma at (40, 63, 40).
Before the first tick, stone replaces the lower bubble at (40, 64, 40)
without changing the pending lists. There are no remaining generation
marks. The upper bubble at (40, 65, 40) is next to a water source at
(40, 65, 39) with an open outlet at (40, 65, 38). Gravel to the west
and sand to the east of the stone both rest on solid floors.

The input represents a host immediately after activation and a quiet
edit. An independent invocation of the bound 26.3 activation planner
at [the first contract pin](contract-validation-26.3.md) supplied the
pre-edit stone volume, two water cells above magma, the side source and
the two marks `0x808` and `0x818` in section Y 4. Twelve attempts
retained the following six requests, with priority zero.

| Queue | Position order | Initial delays |
| --- | --- | --- |
| Blocks | Gravel (39, 64, 40), sand (41, 64, 40), upper bubble | 2, 2, 5 |
| Fluids | Water at upper bubble, side source, replaced lower bubble | 5, 5, 5 |

## Stock observations

Freeze the server before requesting the center. Check all seven cells
against live command predicates and saved NBT at every observation.
Use the simulation clock to measure elapsed ticks. A clean chunk can
keep an older save timestamp. In that case the controller briefly
changes and restores buried stone at (33, 0, 33) while frozen to force a
fresh save. Each observation records whether this was necessary.

| Elapsed ticks | Upper cell and outlet | Remaining block work | Remaining fluid work |
| ---: | --- | --- | --- |
| 0, 1 | Downward bubble, air | All three with elapsed time deducted | All three with elapsed time deducted |
| 2, 4 | Downward bubble, air | Upper bubble only | All three with elapsed time deducted |
| 5, 6 | Source water, level-one water | Empty | Flowing water at outlet, then water at side source, both due at tick 10 |
| 10, 16 and stop | Source water, level-one water | Empty | Empty |

All eight samples and the stopped owner agreed with this table. The
stone edit survived. Supported gravel and sand stayed in place. The water
entry at the replaced lower cell produced no visible edit. No held-over
generation marks appeared. These observations establish the cells and
saved queue order for this prepared input. They cannot determine how
many callbacks ran, the relative dispatch order at equal deadlines,
or falling-entity behavior over an empty floor.

## Rustolia replay

The [host fixture](https://github.com/RustoliaMC/Rustolia/blob/c35803b9d17b1c59086d86c0cabf700fe7c39282/src/play/world/tests/crabgen_ticks.rs)
ran against CrabGen `9c319b1d02d116aed787e9d1947768b86523c454` on Rustolia
`1924a04202db6701c33ef645b3ad50746af70e16` with the dispatch changes
committed as `c35803b9d17b1c59086d86c0cabf700fe7c39282` and the concurrent
generation-height work committed as `bceb00c0d3bee7d9be2dbd7b65abfa0d4003507b`.
It matched the stock cells and ordered block and fluid requests in this
case and kept the stone edit after restart. The host also tested a
missing dispatcher, a neighboring writer, a removed floor, a replaced
request and an unrelated leaf record. Unsupported falling work and
undispatched leaf requests stayed pending. These guards are host checks.
Do not infer Java behavior for the additional cases.

Keep [mounted Rustolia execution](https://github.com/RustoliaMC/CrabGen/issues/222)
separate from this control. Require a missing dispatcher, an active writer
and a read-only image to leave protected work intact. Check the resulting
states and queues through unload and restart.
