# CrabGen

CrabGen is a Rust project for generating Minecraft Java Edition worlds offline.
The current CLI calculates which chunks a square covers. The egui desktop
interface and Rust world generator are planned. The separate Python test tools
run stock Java Edition 26.4 to measure how vanilla behaves.

**Our current focus** is matching vanilla Java 26.4 generation and producing
standard vanilla saves on Windows and Linux x86-64. The planned engine will
use multiple CPU cores to generate one world and share those cores across
jobs. Convenience exports for Fabric, Paper, Folia and Canvas are deferred.
See the [release specification](docs/project/specification-1.0.md) and
[implementation roadmap](docs/project/roadmap.md) for planned support.

## Try the planner

From the repository root with rustup installed, run

```sh
cargo run --locked -- plan 512 16384 16384
```

This plans a 512-block square centered at (16,384, 16,384). It covers 1,024
chunks and leaves your saves untouched.

## Explore CrabGen

- [User guide](docs/user-guide/README.md) covers builds and interpreting a plan.
- [CLI command reference](docs/user-guide/commands.md) lists syntax, defaults, examples and exit codes.
- [Project overview](docs/project/README.md) explains the architecture and development priorities.
- [Test tooling](test/README.md) covers the Python tools, saved trials and results.
- [Documentation index](docs/README.md) lists the guides and experiment reports.

## License

All original CrabGen code and other project material we can license are
available under the [GNU General Public License, version 3 only](LICENSE)
(`GPL-3.0-only`). This includes the application, reusable libraries such as
Anvil, tools, tests, examples and documentation. Third-party dependencies
and materials retain their own licenses and notices.
