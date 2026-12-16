# CrabGen

CrabGen aims to generate Minecraft Java Edition worlds offline in Rust. This first milestone is the independent vanilla reference runner and save comparator, targeting **Java Edition 26.4**. The Rust generator is still planned. See the [experiment results](RESULTS.md) and [interactive CLI planner](planner.html).

## Run the Rust planner

With stable Rust installed, run these commands from the project root.

```powershell
cargo run -- plan 512 16384 16384
cargo run -- plan 10000
cargo test --workspace
```

The first command reproduces the pilot selection of 1,024 chunks. The second plans a 10,000-block square centered at the origin. The CLI and library currently calculate chunk coverage only. Neither command starts Minecraft or writes a world.

## Repeat the experiment

Use Python 3.10 and Java 25. Set `JAVA_HOME` to the JDK or pass `--java` with the path to its executable. Place the official 26.4 dedicated server at `vanilla26.4server.jar` or select it with `--jar`. The runner checks its SHA-256. Use `--accept-eula` only after agreeing to the [Minecraft EULA](https://www.minecraft.net/eula). It records acceptance for each fresh test server.

PowerShell from the CrabGen directory

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements.txt
.\.venv\Scripts\python.exe -m unittest -v
.\.venv\Scripts\python.exe vanilla.py --accept-eula --compare --out runs/repeat
.\.venv\Scripts\python.exe vanilla.py --accept-eula --compare --out runs/repeat-one --processors 1 --modes frozen frozen
```

Each output directory must be new. Allow about 1 GB of disk space for both experiments. The runner starts one loopback-only server at a time with a 3 GiB Java heap limit. No clients, plugins, RCON, custom Java code or external server are needed. The controller alone uses only the Python standard library. Comparison requires the pinned dependencies.

The default order is normal, frozen, frozen, normal. Override with `--modes`. The defaults are `--seed 12345 --center 16384 16384 --side 512`. The side is the full width in blocks. Each axis starts at center minus floor(side / 2) and covers all chunks intersecting that many blocks. This does not set an in-game world border. The JVM processor setting changes Java's view of the available CPUs. It does not bind the process to a single physical core.

## Measurement

1. Create a clean normal Overworld with structures enabled, automatic empty-server pause disabled, and a nonzero seed. Wait for startup. For frozen trials, issue `tick freeze` and require server acknowledgement.
2. Record game time, then visit four 16 × 16 chunk areas in row order. Force-load one area. Chain `execute if loaded` checks for every chunk in a row and wait for a unique response. Retry unfinished rows until ready or timed out. Remove the force-load tickets before the next batch.
3. Flush the save and recheck game time. Require it to stay constant in frozen mode and advance in normal mode. Stop the server and wait for clean exit. Capture the plan, console output, game times, durations and world files in the run directory. A failed run preserves its diagnostic files.
4. The comparator checks the saved seed and structures setting. It requires every requested chunk to have the expected coordinates, data version 5136, full status and all 24 Overworld sections. It decodes 4,096 block states and 4,096 biome values per section, comparing names and properties independently of palette ordering. It also compares other chunk fields, lighting, points of interest and entity lists. Compound key order is ignored. List order is retained. A separate entity comparison removes top-level UUIDs only.

To audit existing saves again, run `.\.venv\Scripts\python.exe compare.py runs/pilot`. Results go to `comparison.json` inside that run. They include all trial pairs, mismatch counts by field, affected chunk coordinates, sample block differences and state-change frequencies. The comparator targets stock inline zlib Anvil records from this pilot. It excludes spawn, surrounding work and other dimensions outside the selection. It does not compare the complete world directory or intermediate generation stages.

## Project direction

Keep vanilla as a black-box development tool. The eventual desktop GUI and CLI should share a typed Rust command API, square selection planner and progress events. The standalone CPU generator will need explicit ordering for overlapping feature writes, bounded memory, durable checkpoints and a separate test for repeatability across worker counts. Python and Java stay outside the shipped generation path.
