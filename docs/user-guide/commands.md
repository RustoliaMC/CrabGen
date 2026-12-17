# CrabGen CLI command reference

Use `plan` to calculate chunk coverage offline. It prints the result without
starting Minecraft, generating terrain or changing a save.

These examples assume `crabgen` is on your PATH. If you are running from the
repository root, replace `crabgen` with `cargo run --locked --`. See the
[user guide](README.md) for build instructions.

## Commands and options

| Invocation | Result |
|---|---|
| `crabgen plan <side> [<center-x> <center-z>] [options]` | Calculate inclusive chunk ranges and total count, optionally with world settings. |
| `crabgen versions` | List recognized Minecraft versions, save data versions and supported operations. |
| `crabgen`, `crabgen -h`, `crabgen --help` | Print usage and available commands. |
| `crabgen plan --help` | Print planning options and an example. |
| `crabgen -V`, `crabgen --version` | Print the CrabGen application version. |

In the syntax above, angle brackets mark values to supply and square brackets
mark optional arguments. Use `--version` for the application version.

## plan

Enter distances and coordinates as whole numbers without thousands separators.

| Argument | Required | Meaning |
|---|---|---|
| `side` | Yes | Positive full side length in blocks. For a radius of 5,000 blocks, enter `10000`. |
| `center-x` | With `center-z` | Block coordinate along the X axis. Defaults to 0. |
| `center-z` | With `center-x` | Block coordinate along the Z axis. Defaults to 0. |

Supply both center coordinates or omit both. On each axis, the first block is
`center - floor(side / 2)` and the last is `first + side - 1`. All selected
blocks must be within −29,999,984 through 29,999,983 inclusive.

### Plan a specific world

For coverage alone, omit all options. To include world settings, choose one
of `--seed` or `--random-seed`. All other world options require that choice.

| Option | Meaning |
|---|---|
| `--seed <value>` | Signed 64-bit number including zero, or text. Quote spaces. Use `--seed=-example` for text starting with a dash. |
| `--random-seed` | Choose a fresh signed 64-bit seed and print it. Reuse the number with `--seed` to repeat the plan. |
| `--game-version <version>` | Exact game version, currently `26.4` (default). |
| `--dimension <name>` | `overworld` (default), `nether` or `end`. Coordinates are local to the selected dimension. |
| `--preset <name>` | Overworld preset for the save, even when planning another dimension. Choose `normal` (default), `large_biomes`, `amplified` or `superflat`. |
| `--no-structures` | Disable structures in the plan. Enabled by default. |

Java 26.4 trims leading and trailing characters through U+0020. Blank input
selects a random seed. Non-numeric input and numbers outside the signed
64-bit range use Java's signed string hash. Only the resolved seed is printed.

```sh
crabgen plan 512 16384 16384 --seed 12345
```

The standard coverage report is followed by

```text
Java 26.4 (DataVersion 5136)
Seed 12345    Dimension overworld
Overworld preset normal    Structures true
```

The plan stays in memory. It does not create a save or start a job.

### Plan a square around the origin

```sh
crabgen plan 10000
```

```text
10000 × 10000 blocks centered at (0, 0)
Chunk X -313..=312    Chunk Z -313..=312
391876 chunks
```

The `..=` notation includes both endpoints. The plan counts all 626 chunks
along each axis, including chunks that overlap only part of the square.

### Plan a square across a chunk boundary

```sh
crabgen plan 16 -1 8
```

```text
16 × 16 blocks centered at (-1, 8)
Chunk X -1..=0    Chunk Z 0..=0
2 chunks
```

The square covers X from −9 through 6 and Z from 0 through 15. It crosses
the X boundary at zero, so the selection touches two chunks.

## Output and exit codes

| Exit code | Meaning | Stream |
|---|---|---|
| `0` | Plan, help or version information printed successfully. | Standard output |
| `2` | Unknown command, missing or invalid arguments, or out-of-bounds selection. | Standard error |

For example, `crabgen plan 0` exits with code 2 and prints

```text
Side length must be positive. Run crabgen --help for usage.
```

[User guide](README.md) · [Documentation index](../README.md)
