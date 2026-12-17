# CrabGen

CrabGen creates small Minecraft Java 26.4 saves, plans
nine selection shapes, benchmarks terrain and checks existing saves offline. Both
the Rust CLI and [egui desktop](docs/user-guide/README.md#desktop-app)
run without starting Minecraft or Java once the cache is ready.

**Early development.** Use [inspect and verify](docs/user-guide/commands.md#inspect-and-verify)
to check a stopped world. `inspect --inventory` counts existing stores and
`inspect --scan` reports gaps and damaged records in a selection. The [terrain benchmark](docs/user-guide/commands.md#benchmark)
generates carved terrain in memory using a prepared local cache.
[Create](docs/user-guide/commands.md#create) and [Batch](docs/user-guide/commands.md#batch)
are experimental. Batch generates multiple saves in one shared worker pool. Some
placements are missing and generated blocks can differ from vanilla.
[Expand](docs/user-guide/commands.md#expand) fills gaps in compatible saves.
It can leave seams and will reject partial records it cannot safely advance.
Expansion, [trim and compact](docs/user-guide/commands.md#trim-compact-and-recover)
preview changes by default. Use an independent backup and test on a stopped
copy before confirming an operation.

## Try the planner

Install [rustup](https://rustup.rs/), then run the following commands.
The first build downloads the pinned Rust toolchain if needed.

```sh
git clone https://github.com/RustoliaMC/CrabGen.git
cd CrabGen
cargo run --locked -- plan 512 16384 16384
```

```text
512 × 512 blocks centered at (16384, 16384)
Chunk X 1008..=1039    Chunk Z 1008..=1039
1024 chunks
```

Both endpoints count, so this square spans 32 chunks on each axis. A chunk
counts even if the square touches just one block in it. Omit both center
coordinates to plan around the origin. Add `--seed 12345` for the world
settings used by the vanilla pilot, or `--random-seed` for a fresh number.

For the point-and-click desktop, run

```sh
cargo run --release --locked --features gui --bin crabgen-gui
```

Use **Copy command** to reproduce the same inputs in a terminal.
The default build stays headless.

See the [user guide](docs/user-guide/README.md) for build instructions and
the [command reference](docs/user-guide/commands.md) for limits and examples.

The [extended planner](docs/user-guide/commands.md#shapes-and-saved-worlds)
can count full, partial and missing terrain in a stopped world using
its saved spawn or border. Generation currently takes square selections.

## Create a test world

Prepare the [local 26.4 cache with reports](docs/project/version-data.md#prepare-a-cache)
once with your server JAR, Python and Java 25. Choose a new destination.
Use `--nether 128 0 0 --end 128 0 0` on `create` to include two
additional squares, each centered at its dimension's origin.
Use `--preset` on `create` and `verify` to select `normal` (default),
`large_biomes`, `amplified` or `superflat`.
The example generates a normal Overworld square at the origin and
verifies the saved records before exposing `level.dat`.

```sh
cargo run --release --locked -- create my-world 512 --data test/runs/data-dev/26.4 --seed 0 --threads 4
```

The experiment is limited to 32 chunks on each axis. See the
[desktop steps](docs/user-guide/README.md#create-a-test-world) and
[remaining parity gaps](docs/project/decorated.md#woodland-mansion-and-stronghold).

## Development direction

The [two primary workstreams](docs/project/roadmap.md#concurrent-primary-workstreams)
are live Java 26.3 generation in Rustolia and the
[public Rust integration contract](docs/project/integration-contract.md).
The [engine-only example](docs/project/engine.md#reference-consumer) generates
fresh normal Overworld terrain with structures disabled or enabled.
Rustolia still handles later stages, including placement and lighting.
The CLI and native egui desktop still target 26.4. Check each provider
against its matching stock server.

How closely do two runs of Minecraft itself agree? In our [six vanilla
trials](docs/project/vanilla-26.4.md), every run saved all 1,024 chunks.
Even with game ticks frozen, two runs differed at 37,417 block positions.
The [Python tools](test/README.md) let you repeat the experiment.

## Development

- [Feature matrix](docs/project/feature-matrix.md) tracks implementation and test coverage.
- [Development guide](docs/project/README.md) explains the proposed architecture and milestones.
- [Contributing](CONTRIBUTING.md) covers local checks and what to include in a pull request.
- [Documentation index](docs/README.md) lists the guides and experiment reports.

## License

CrabGen's original code, tools, tests and documentation are licensed under
the [GNU General Public License, version 3 only](LICENSE) (`GPL-3.0-only`).
Third-party materials retain their own licenses and notices.
