# CrabGen world generation primitives

This crate implements the seeded random sources and [scalar noise](NOISE.md)
used in vanilla Java 26.4. The library runs entirely in Rust. The current
tests cover random draws, forks, seed recipes and scalar noise values.
The counted wrapper's Gaussian draws have a separate precision check below.
The primitive tests alone cannot establish complete save parity.

## Working with streams

Use `LegacyRandom` for the 48-bit Java generator and `Xoroshiro` for
xoroshiro128++. Both implement the `RandomSource` trait. Use
`WorldgenRandom` only where the version calls for the counted, bit-oriented
wrapper. For example, calling `next_long` on a wrapped xoroshiro draws two
successive high words. A direct xoroshiro call returns a single 64-bit word.

```rust
use crabgen_worldgen::random::{PositionalRandom, RandomSource, Xoroshiro};

let key = Xoroshiro::new(12_345).fork_positional();
let mut by_name = key.by_name("minecraft:temperature");
let mut by_position = key.at(-12_345_678, -64, 29_999_983);
assert_eq!(by_name.next_long(), 5_634_266_678_086_618_857);
assert_eq!(by_position.next_long(), 3_899_837_252_673_600_556);
```

Each factory is immutable. Tasks can reuse a factory across workers and
derive their own local streams in any order. Forking the parent advances
it. Preserve the version's draw order when creating factories.

Names use Java's UTF-16 string hash for legacy streams and a UTF-8 MD5
digest interpreted as two big-endian words for xoroshiro. The `md5`
dependency is used solely for compatibility with these game identifiers.

## Evidence and reproduction

Run `cargo test -p crabgen-worldgen --locked` from the workspace root.
The [Rust tests](tests/random.rs) compare against [numeric vectors](tests/reference/26.4.txt)
from the [independent Java probe](tests/reference/RandomVectors.java).
The probe directly calls the game classes on the local classpath, without
starting a Minecraft server. The vectors were captured with OpenJDK 25.0.1
and the stock 26.4 bundled server JAR whose SHA-256 is
`1b7108022d738aa558ae4834cc361f9fc0082f63b9d4962f21b191866e62465d`.

The first 56 rows cover seven seeds including the signed extremes, zero
and the pilot seed. Each row begins with the Java source class, seed and
operation. For `WorldgenRandom` rows the underlying source is xoroshiro.

| Operation | Values in order |
|---|---|
| `seq` | Long, int, Boolean, raw float and double bits, six bounded draws, then a long after skipping 262 draws |
| `fork` | First long from position, two names (including a supplementary character and NUL), a seed and a stream fork, then the parent's next long |
| `worldgen` | Decoration seed, first longs from feature, large feature and salted large feature reseeds, then the wrapper's draw count |

Three final rows check the all-zero xoroshiro fallback, a Java string hash
and two position seeds with signed overflow. These samples cover the
specified sequences. Integration tests must separately check which stream
and draw order each generation stage uses.

To verify the fixture with your local 26.4 JAR, run from the workspace
root in PowerShell 7 with `JAVA_HOME` pointing to JDK 25. Use a fresh
directory so that other versions cannot enter the classpath.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$reference = (Resolve-Path crates/crabgen-worldgen/tests/reference).Path
$run = New-Item -ItemType Directory -Path "test/runs/rng-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "JAR extraction failed" }
    $classpath = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
    $actual = & "$env:JAVA_HOME/bin/java" -Xmx512m -cp $classpath "$reference/RandomVectors.java"
    if ($LASTEXITCODE -ne 0) { throw "Reference probe failed" }
    $expected = Get-Content -LiteralPath "$reference/26.4.txt"
    if (($actual -join "`n") -cne ($expected -join "`n")) { throw "Vector mismatch" }
} finally {
    Pop-Location
}
```

JDK 25 reports a deprecation warning for the two direct `Mth.getSeed`
calls. The comparison uses standard output only. Keep the extracted JARs
and all run artifacts local.

## Gaussian pairs and reseeding

`WorldgenRandom::next_gaussian` keeps a spare Gaussian across calls to
`set_feature_seed`. Use one wrapper for a chunk's decoration sequence.
In the [probe](tests/reference/GaussianVectors.java), the first pair
spans a reseed. Both calls report a total of four draws.

On Windows x86-64 with OpenJDK 25.0.1, the [Rust test](tests/gaussian.rs)
matched all eight fixture doubles bit for bit. Across 100,000 samples, all
draw counts and all single-precision conversions used in clamped normal
placement matched. Rust `f64::ln` and Java `Math.log` do not guarantee the
same rounding. **92 double results differed**, by at most two units in
the last place. Recheck double-sensitive consumers independently.
Set `CRABGEN_REQUIRE_EXACT_GAUSSIAN=1` to require raw double equality
in the extended check. It fails on the tested machine. The regular
extended comparison reports the first raw discrepancy and requires
bitwise equality of every float and exact draw counts.

After running the preceding PowerShell block, use the same extracted
classpath and a new output path for the extended check.

```powershell
$env:CRABGEN_GAUSSIAN = Join-Path $run.FullName "gaussian.bin"
& "$env:JAVA_HOME/bin/java" -Xmx512m -cp $classpath "$reference/GaussianVectors.java" $env:CRABGEN_GAUSSIAN
if ($LASTEXITCODE -ne 0) { throw "Gaussian probe failed" }
cargo test -p crabgen-worldgen --locked --release --test gaussian -- --include-ignored --nocapture
```
