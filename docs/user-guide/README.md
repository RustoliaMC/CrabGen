# Using CrabGen

CrabGen calculates how many Minecraft chunks intersect a square, measures
terrain generation and reads existing normal Overworld saves. The current
commands work offline and leave saves unchanged.

## Build and run

Install [rustup](https://rustup.rs/) and open a terminal in the CrabGen
repository. The [toolchain file](../../rust-toolchain.toml) selects the Rust
version and components. The first build may download them.

```sh
cargo run --locked -- plan 512 16384 16384
```

Expected output

```text
512 × 512 blocks centered at (16384, 16384)
Chunk X 1008..=1039    Chunk Z 1008..=1039
1024 chunks
```

Both range endpoints count. The example spans 32 chunks along each axis.
Minecraft and Java are unnecessary for these calculations.

To include the same seed and world settings as the vanilla pilot, run
`cargo run --locked -- plan 512 16384 16384 --seed 12345`. Use
`cargo run --locked -- versions` to check which game versions are recognized.

To build a standalone executable, run `cargo build --release --locked`.
Use the executable directly on Windows in PowerShell

```powershell
.\target\release\crabgen.exe plan 10000
```

On Linux, use `./target/release/crabgen plan 10000`.

## Measure terrain generation

After [preparing a local cache with reports](../project/version-data.md#prepare-a-cache),
run the [benchmark](commands.md#benchmark) in release mode. You can measure one
world across multiple CPU workers or supply multiple seeds for concurrent
worlds. The benchmark discards each chunk after calculating its checksum.

## Check a stopped world

Run `cargo run --locked -- inspect "path/to/world"` to see the saved seed and
settings. Then use [verify](commands.md#inspect-and-verify) to check a square
of completed chunks. These commands currently support the vanilla Java 26.4
normal Overworld only.

## Command reference

See the [CLI command reference](commands.md) for all commands, positional
arguments, coordinate limits, examples and exit codes. The CLI is available
today. The [egui desktop interface](../project/README.md#user-interfaces)
is planned.

## How to read a plan

A chunk spans 16 × 16 blocks horizontally. CrabGen counts a chunk even when
the square covers only one of its blocks. A square can therefore touch a
different number of chunks on each axis.

| Command | Chunk X | Chunk Z | Total |
|---|---|---|---:|
| `crabgen plan 1 -1 0` | −1 | 0 | 1 |
| `crabgen plan 16 -1 8` | −1 through 0 | 0 | 2 |
| `crabgen plan 512` | −16 through 15 | −16 through 15 | 1,024 |
| `crabgen plan 10000` | −313 through 312 | −313 through 312 | 391,876 |

The 10,000-block example touches 626 chunks along each axis, covering 10,016
blocks in each direction across the full chunk footprint. This count excludes
neighbors that a future generation engine may need for intermediate work.
Planning does not change a Minecraft world border.

[Documentation index](../README.md) · [Project status](../project/README.md)
