# Contributing to CrabGen

Start with the [planner](README.md#try-the-planner) to see what works today.
The [feature matrix](docs/project/feature-matrix.md) tracks progress toward
offline world generation. For design changes, check the
[roadmap](docs/project/roadmap.md) and [architecture](docs/project/architecture.md).

## Run the checks

Install [rustup](https://rustup.rs/) and run these commands from the repository
root. Rustup reads the [pinned toolchain](rust-toolchain.toml) automatically.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings -F unsafe-code
cargo test --workspace --all-features --locked
cargo test --workspace --all-features --release --locked
cargo build --workspace --all-features --release --locked
cargo doc --workspace --all-features --no-deps --locked
```

The Rust checks run without Java, Python or a Minecraft installation.
For changes under `test/vanilla/`, follow the [Python setup guide](docs/project/testing.md#set-up-the-python-tools)
and run `python -m unittest discover -s test/vanilla -v`. The unit tests
run without a server. Only the [reference trials](docs/project/testing.md#run-fresh-trials)
need a local server JAR.

## Prepare a pull request

- Describe the behavior you changed and how you checked it. For a bug,
  include the smallest input that reproduces it and a regression test.
- Follow the [engineering standards](AGENTS.md). Keep Rust code safe and
  use [Conventional Commits](https://www.conventionalcommits.org/).
- Update the [command reference](docs/user-guide/commands.md) and CLI help
  when changing an option, default or output. Run the examples you changed.
- Keep server binaries, decompiled material, worlds and local trial directories
  out of Git. Check shared reports for local paths and credentials.

CrabGen's first-party work is licensed under [GPL-3.0-only](LICENSE).
