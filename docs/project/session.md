# Exclusive sessions for stopped Java 26.4 saves

A mutation job needs exclusive access to one save root across **all** dimensions. Stop the game or server, back up the world and keep it stopped through publication. A stray `session.lock` is normal. Never delete it to bypass contention.

## Writer contract

1. For a preview use `save::session::inspect(&root)`. This checks the writer profile without acquiring ownership or creating files. The original `save::inspect` and `save::verify` remain read-only.
2. Call `save::session::Session::acquire(root)` only for an explicit mutation job. It validates metadata and layout, opens or creates `session.lock`, takes a nonblocking exclusive lock and validates the snapshot again. Existing marker bytes are preserved. A newly created lock file can stay empty. The guard releases ownership on drop.
3. Use `session.settings()` for inherited generation inputs. Check `session.preflight(dimension, &selection, &cancellation)` and any additional support neighbors before scheduling writes. The returned counts separate existing full terrain to preserve from absent locations. `session.slot(dimension, position)` distinguishes absent, full and recognized partial stages. Preflight rejects partials. Finish them in vanilla before expansion.
4. Hold the same session through the entire transaction. Call `session.revalidate()` before publication alongside the transaction's checks of individual destination files. Any changed definition, replaced pinned directory or lost lock identity terminates the job. If another writer owns the lock, wait until it exits and restart preflight.

Acquisition inspects the root, `level.dat`, `data/minecraft/world_gen_settings.dat`, native dimension paths and conflicting layouts. It requires the 26.4 main release, Anvil format 19133, single-version history, unmodified flags, vanilla packs, known generation keys and built-in generators for all three dimensions. Legacy paths, alternate roots, custom packs or dimensions, symlinks, Windows reparse points and multiply linked input files fail closed. Missing dimension stores are valid.

Preflight streams the existing region directories, skips regions outside the selection and decodes selected records under the Anvil and NBT limits. It checks coordinates, data versions, recognized stages, full section palettes, terrain upgrade markers, non-vanilla palette namespaces, entity and POI envelopes, orphan records and external payload references. Ordinary missing entity or POI records are allowed. The checks are structural. They do not validate every registry identifier, reconstruct partial stages or prove gameplay equivalence. Acquisition and preflight alone grant no permission to replace existing chunks.

Use local filesystems honoring the platform lock APIs. This protocol coordinates cooperating writers. A hostile process replacing paths during use, an editor ignoring locks or a network filesystem with incompatible locking can violate these assumptions.

## Lock semantics and dependencies

The supplied stock 26.4 `net.minecraft.util.DirectoryLock.create` opens the marker for writing with create enabled, writes a UTF-8 snowman, forces the write and calls `FileChannel.tryLock()`. The exclusive range starts at zero with length `Long.MAX_VALUE`. The lock determines ownership. Linux can allow the marker write before denying the lock. On Windows the write itself can fail under contention.

- Windows x86-64 uses [Rust File::try_lock](https://doc.rust-lang.org/std/fs/struct.File.html#method.try_lock) and [OpenJDK's Windows file dispatcher](https://github.com/openjdk/jdk25u/blob/jdk-25.0.1%2B8/src/java.base/windows/native/libnio/ch/FileDispatcherImpl.c#L433-L475). Both use `LockFileEx`. CrabGen permits other processes to open the marker for reading or writing and prevents deleting it through normal sharing semantics. [winapi-util 0.1.11](https://docs.rs/winapi-util/0.1.11/winapi_util/file/fn.information.html) (MIT or Unlicense) provides safe, stable by-handle access to the volume, file index and link count.
- Linux x86-64 uses [nix 0.31.4](https://docs.rs/nix/0.31.4/nix/fcntl/enum.FcntlArg.html) (MIT, `fs` feature) for a safe nonblocking `F_OFD_SETLK` write lock from offset zero to EOF, including future growth. [Linux record locking](https://man7.org/linux/man-pages/man2/fcntl_locking.2.html) makes these locks conflict with [OpenJDK's Unix POSIX record locks](https://github.com/openjdk/jdk25u/blob/jdk-25.0.1%2B8/src/java.base/unix/native/libnio/ch/UnixFileDispatcherImpl.c#L222-L252). Closing another descriptor in this process cannot silently release an open-file-description lock. Linux `File::try_lock` uses the independent `flock` mechanism and cannot provide this guarantee against Java. Unsupported OFD locking is an error.

## Reproduction and evidence

`cargo test --locked -p crabgen --test session -j 2` uses disposable fixtures. With a JDK 11+ available it also exercises a Java subprocess taking an ordinary file-channel lock. The protocol checks Java ownership blocking Rust, Rust ownership blocking Java, a rejected second Rust acquisition, repeated revalidation and reacquisition after release.

The opt-in stock test needs a stopped [vanilla pilot](../../test/vanilla/) and the matching JDK. It copies just the two metadata files, marker and available Overworld stores for region (31, 31) into an isolated temporary directory under `test/runs/session-dev`. The probe invokes stock `DirectoryLock` directly and never launches a server. Run from the repository root in PowerShell with the local stock bundle.

```powershell
$jar = (Resolve-Path test/vanilla/vanilla26.4server.jar).Path
$run = New-Item -ItemType Directory -Path "test/runs/session-dev/$(New-Guid)"
Push-Location $run.FullName
try {
    & "$env:JAVA_HOME/bin/jar" xf $jar META-INF/versions META-INF/libraries
    if ($LASTEXITCODE -ne 0) { throw "Extraction failed" }
    $env:CRABGEN_SESSION_CP = (Get-ChildItem META-INF -Recurse -Filter *.jar).FullName -join [IO.Path]::PathSeparator
} finally { Pop-Location }
$env:CRABGEN_SESSION_SAVE = (Resolve-Path test/runs/pilot/02-frozen/world).Path
cargo test --locked -p crabgen --test session -j 2 -- --include-ignored --test-threads=1
```

All 11 tests passed locally on Windows x86-64 with OpenJDK 25.0.1 and the pinned 26.4 server. The copied pilot retained 256 full records in chunks 1008 through 1023 on both axes before and after mutually exclusive access. Linux x86-64 passed cross-target compilation and strict Clippy here. The Linux runtime check requires the subprocess test on a Linux host.
