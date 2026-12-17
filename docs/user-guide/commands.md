# CrabGen CLI command reference

Use `plan` to calculate chunk coverage offline. It prints the result without
starting Minecraft, generating terrain or changing a save.

These examples assume `crabgen` is on your PATH. If you are running from the
repository root, replace `crabgen` with `cargo run --locked --`. See the
[user guide](README.md) for build instructions.

## Commands and options

| Invocation | Result |
|---|---|
| `crabgen plan <side> [<center-x> <center-z>]` | Calculate the inclusive chunk ranges and total count. |
| `crabgen`, `crabgen -h`, `crabgen --help` | Print usage and a planning example. |
| `crabgen -V`, `crabgen --version` | Print the CrabGen application version. |

Use help and version options directly after `crabgen`. In the syntax above,
angle brackets mark values to supply and square brackets mark an optional pair.

## plan

The arguments are positional. Enter whole numbers without thousands separators.

| Argument | Required | Meaning |
|---|---|---|
| `side` | Yes | Positive full side length in blocks. For a radius of 5,000 blocks, enter `10000`. |
| `center-x` | With `center-z` | Block coordinate along the X axis. Defaults to 0. |
| `center-z` | With `center-x` | Block coordinate along the Z axis. Defaults to 0. |

Supply both center coordinates or omit both. On each axis, the first block is
`center - floor(side / 2)` and the last is `first + side - 1`. All selected
blocks must be within −29,999,984 through 29,999,983 inclusive.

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
| `0` | Plan, help or version printed successfully. | Standard output |
| `2` | Unknown command, missing or invalid arguments, or out-of-bounds selection. | Standard error |

For example, `crabgen plan 0` exits with code 2 and prints

```text
Side length must be positive. Run crabgen --help for usage.
```

[User guide](README.md) · [Documentation index](../README.md)
