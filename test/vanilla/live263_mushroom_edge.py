"""Verify an east-edge mushroom shape update against Java 26.3 and frozen terrain.

The shape test forces the mushroom at the marked position even if a vanilla
decorator would have rejected it at the observed light. This never edits a save.
"""

import argparse
import base64
from copy import deepcopy
import json
from pathlib import Path
import re
import subprocess
import tempfile
from types import SimpleNamespace
import zipfile

from check_live263 import events, registry as owner_registry
from live263 import BASE, tool
from live263_activation import FACES, Grid, marks, registry, trial
from live263_bubble import square
from live263_check import require
from live263_mushroom import brightness, layer, prepare, run_probe, validate
from live263_window import decode, owner_file
from prepare_data import CACHE_ROOT, JAVA_26_3, ROOT

CHUNK = (1009, 1033)
TARGET = (16159, 69, 16537)
OUTPUT = BASE / "mushroom-edge"


def sample(grid):
    x, y, z = TARGET
    return dict(x=x, y=y, z=z, recorded=grid.cell(TARGET),
                mushroom=grid.ids["minecraft:brown_mushroom"],
                neighbors=[grid.cell((x + dx, y + dy, z + dz)) for dx, dy, dz in FACES],
                light=layer(grid, x // 16, y // 16, z // 16))


def check_site(site, ids):
    x, y, z = (site[k] for k in "xyz")
    require((x, y, z) == TARGET and x % 16 == 15 and
            tuple(site["light"][k] for k in "xyz") == (x // 16, y // 16, z // 16),
            "Expected the east edge of the trial chunk")
    air = ids["minecraft:air"]
    require(site["mushroom"] == ids["minecraft:brown_mushroom"] and
            site["neighbors"] == [air, air, air, air, ids["minecraft:grass_block"], air],
            "Unexpected support or neighbor at the trial site")
    require(brightness(site) == 13, "Expected raw brightness 13")


def dimmed(site):
    """Isolate the boundary by changing only the sky nibble at the mushroom."""
    control = deepcopy(site)
    x, y, z = (site[k] for k in "xyz")
    index = (x & 15) | ((z & 15) << 4) | ((y & 15) << 8)
    sky = bytearray(base64.b64decode(site["light"]["sky"], validate=True))
    shift = 4 * (index & 1)
    sky[index // 2] = (sky[index // 2] & ~(15 << shift)) | (12 << shift)
    control["light"]["sky"] = base64.b64encode(sky).decode("ascii")
    require(brightness(control) == 12, "Block light masks the threshold")
    return control


def pending_site(folder, grid, ids):
    """A separate load can see different decoration and light. Retain that history."""
    source = trial(folder)
    require(source.distance(CHUNK) == 2 and source.seed == grid.source.seed and
            source.time == grid.source.time and source.difficulty == grid.source.difficulty,
            "Incompatible distance-two control")
    before = Grid(source, CHUNK, ids)
    site = sample(before)
    x, y, z = TARGET
    code = (x & 15) | ((y & 15) << 4) | ((z & 15) << 8)
    entries = marks(before.root)
    return dict(center=source.center, state=site["recorded"], support=site["neighbors"][4],
                neighbors=site["neighbors"], raw=brightness(site),
                target_marks=entries[y // 16 + 4].count(code), total_marks=sum(map(len, entries)))


def check_owner(before, after, site):
    """Require the exact marked host site and unchanged ordered owner queues."""
    require([tuple(entry[2:]) for entry in before["posts"]] == [TARGET],
            "Expected exactly one owner mark at the trial position")
    require(before["state"] == site["mushroom"] and before["neighbors"] == site["neighbors"],
            "Owner mushroom or adjacent state mismatch")
    for key in ("block_ticks", "fluid_ticks"):
        require(before[key] == after[key], f"Ordered {key} changed at the owner")


def owner_site(window, data, grid, site):
    """The host dump has no light arrays. Reuse only blocks and queued events."""
    tables = owner_registry(data)
    snapshots = {}

    def block(pos):
        x, y, z = pos
        column = x // 16, z // 16
        if column not in snapshots:
            snapshots[column] = decode(owner_file(window, column), column, tables)
        return int(snapshots[column]["blocks"][(y + 64) * 256 + (z & 15) * 16 + (x & 15)])

    state = block(TARGET)
    x, y, z = TARGET
    neighbors = [block((x + dx, y + dy, z + dz)) for dx, dy, dz in FACES]
    owner = snapshots[CHUNK]
    before = dict(state=state, neighbors=neighbors, posts=owner["posts"],
                  block_ticks=owner["block_ticks"], fluid_ticks=owner["fluid_ticks"])
    check_owner(before, events(grid.root), site)
    return before


def method(code, signature):
    """Select one disassembled method and retain only its instruction lines."""
    bodies = [body for body in code.split("\n\n") if signature in body.split("\n", 1)[0]]
    require(len(bodies) == 1, f"Expected one method matching {signature}")
    return [(int(pc), " ".join(text.split())) for pc, text in
            re.findall(r"^\s*(\d+):\s+(.+)$", bodies[0], re.MULTILINE)]


def guarded_calls(body, bit, branch, names):
    """Check that one tested bit skips every listed call in the pinned method."""
    push = "iconst_1" if bit == 1 else f"bipush {bit}"
    guards = [i for i in range(3, len(body))
              if [op for _, op in body[i - 3:i]] == ["iload_3", push, "iand"] and
              body[i][1].startswith(branch + " ")]
    require(len(guards) == 1, f"Expected one guard for flag {bit}")
    start, jump = body[guards[0]]
    end = int(jump.split()[1])
    for name in names:
        sites = [pc for pc, op in body if name + ":" in op]
        require(sites and all(start < pc < end for pc in sites),
                f"Unexpected unguarded call to {name}")


def verify_flags(chunk, level, writer):
    """Check the stock write path separately from the forced shape replay."""
    post = method(chunk, " postProcessGeneration(")
    calls = [i for i, (_, op) in enumerate(post) if "ServerLevel.setBlock:" in op]
    require(len(calls) == 1 and calls[0] > 0, "Unexpected postprocessing writes")
    write = calls[0]
    shapes = [i for i, (_, op) in enumerate(post[:write]) if "Block.updateFromNeighbourShapes:" in op]
    require(len(shapes) == 1 and post[write - 1][1] == "sipush 276" and
            any(op.startswith("if_acmpeq ") and int(op.split()[1]) > post[write][0]
                for _, op in post[shapes[0] + 1:write]),
            "Unexpected postprocessing flags")
    wrapper = method(writer, " boolean setBlock(net.minecraft.core.BlockPos, "
                             "net.minecraft.world.level.block.state.BlockState, int);")
    require(len(wrapper) >= 6 and [op for _, op in wrapper[3:5]] == ["iload_3", "sipush 512"] and
            "setBlock:" in wrapper[5][1], "Unexpected write forwarding")
    body = method(level, " boolean setBlock(")
    # The three-argument overload passes the same flags. Bit 1 is unset and
    # bit 16 is set. Both jumps therefore bypass their respective callbacks.
    guarded_calls(body, 1, "ifeq", ["updateNeighborsAt", "updateNeighbourForOutputSignal"])
    guarded_calls(body, 16, "ifne", ["updateNeighbourShapes", "updateIndirectNeighbourShapes"])
    return 276


def flags(work):
    def inspect(name):
        return subprocess.check_output(
            [tool("javap"), "-J-Xmx128m", "-J-XX:ActiveProcessorCount=1", "-J-XX:+UseSerialGC",
             "-J-Djava.io.tmpdir=.", "-p", "-c", "-cp", "server.jar",
             f"net.minecraft.world.level.{name}"], cwd=work, text=True, encoding="utf-8")

    return verify_flags(inspect("chunk.LevelChunk"), inspect("Level"), inspect("LevelWriter"))


def generate(args):
    out = args.out.resolve()
    require(OUTPUT.resolve() in out.parents and not out.exists(),
            "Use a fresh directory under test/runs/live263/mushroom-edge")
    ids = registry(args.data)
    folder = args.square.resolve()
    source = square(folder, CHUNK)
    require(source.seed == 12345 and source.difficulty == "easy", "Unexpected trial settings")
    grid = Grid(source, CHUNK, ids)
    site = sample(grid)
    check_site(site, ids)
    require(site["recorded"] == ids["minecraft:air"] and not any(marks(grid.root)),
            "Expected air and cleared marks in the activated square")
    pending = pending_site(args.pending.resolve(), grid, ids) if args.pending else None
    owner = owner_site(args.owner.resolve(), args.data, grid, site) if args.owner else None
    # Keep the existing seeded placement and light controls in this replay.
    data = prepare(SimpleNamespace(square=folder, scan=False, pending=None), ids)
    i = len(data["sites"])
    data["sites"].extend([site, dimmed(site)])
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        work = Path(tmp)
        result = run_probe(work, data, args.jar)
        update_flags = flags(work)
    validate(result, data, ids)
    edge, control = (result["cases"][2 * index + 1] for index in (i, i + 1))
    require(edge["shape"] == ids["minecraft:air"] and control["shape"] == site["mushroom"],
            "Expected removal at 13 and survival at 12")
    record = dict(version=1, data_version=5023, chunk=CHUNK, seed=source.seed,
                  input=site, pending=pending, owner=owner,
                  update_flags=update_flags, forced=edge, dimmed=control)
    out.mkdir()
    with (out / "edge.json").open("x", encoding="utf-8") as stream:
        json.dump(record, stream, separators=(",", ":"))
    if pending:
        print("Distance-two control", pending)
    print(TARGET, "support", edge["support"], "brightness", edge["brightness"],
          "shape", edge["shape"], "flags", update_flags)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--square", type=Path, default=BASE / "full-one/01-frozen")
    parser.add_argument("--owner", type=Path, help="optional mounted owner window with pending marks")
    parser.add_argument("--pending", type=Path, help="optional frozen distance-two control")
    parser.add_argument("--data", type=Path, default=CACHE_ROOT / JAVA_26_3.version)
    parser.add_argument("--jar", type=Path, default=ROOT / "vanilla26.3server.jar")
    parser.add_argument("--out", type=Path, required=True)
    try:
        generate(parser.parse_args())
    except (ValueError, KeyError, TypeError, IndexError, OSError, subprocess.CalledProcessError,
            zipfile.BadZipFile) as error:
        parser.exit(1, f"26.3 edge mushroom probe failed: {error}\n")


if __name__ == "__main__":
    main()
