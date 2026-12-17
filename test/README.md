# CrabGen test tooling

Run commands from the repository root. Rust unit tests and doctests stay
beside the code in each workspace package. This directory holds the independent vanilla tools
and their evidence.

| Location | Contents | In Git |
|---|---|---|
| [live263_activation.py](vanilla/live263_activation.py) | [Compare ordered mark processing](../docs/project/activation-26.3.md) across full and activated 26.3 chunks | Yes |
| [live263_bubble_shapes.py](vanilla/live263_bubble_shapes.py) and [live263_mushroom_edge.py](vanilla/live263_mushroom_edge.py) | Verify [bubble callbacks](../docs/project/activation-bubble-26.3.md#falling-blocks-and-caps) and [edge mushroom survival](../docs/project/mushroom-26.3.md#edge-control) on Java 26.3 | Yes |
| [host_audit.py](integration/host_audit.py) | Record the [two checkouts and pinned Java provider](../docs/project/engine.md#record-a-host-test) before and after testing | Yes |
| [check_dependencies.py](integration/check_dependencies.py) | Check the [reference consumer](../docs/project/engine.md#reference-consumer) and the engine-only dependency boundary in each provider configuration | Yes |
| [live263_mounted.py](vanilla/live263_mounted.py) | [Step and verify a Java 26.3 owner after an edit](../docs/project/scheduled-ticks-26.3.md) | Yes |
| [live263_spruce.py](vanilla/live263_spruce.py) | Check [35 spruce mushroom positions](../docs/project/mushroom-26.3.md#mushroom-attempts-before-snow-in-the-spruce-window) against two ticket recordings and four frozen squares | Yes |
| [live263_wg.py](vanilla/live263_wg.py) | Check [retained Java 26.3 generation heights](../docs/project/feature-order-26.3.md#generation-heights-after-neighboring-feature-writes) independently of live mutations | Yes |
| [live263_order_host.py](vanilla/live263_order_host.py) | [Check shared host histories](../docs/project/feature-order-26.3.md#replay-the-recorded-orders-through-rustolia) against both verified recordings and saves | Yes |
| [live263_chamber.py](vanilla/live263_chamber.py) | Compare [chamber blocks and gravel requests](../docs/project/trial-window-26.3.md#chamber-order-controls) with recorded source order | Yes |
| [live263_order.py](vanilla/live263_order.py) | Compare [single-ticket Java 26.3 feature orders](../docs/project/feature-order-26.3.md) and the saved rings | Yes |
| [live263_edge.py](vanilla/live263_edge.py) | [Trace water requests across a shared chunk edge](../docs/project/bubble-edge-26.3.md) on Java 26.3 | Yes |
| [live263_bubble.py](vanilla/live263_bubble.py) and [live263_mushroom.py](vanilla/live263_mushroom.py) | Compare [bubble transitions](../docs/project/activation-bubble-26.3.md) and [mushroom survival](../docs/project/mushroom-26.3.md) in Java 26.3 | Yes |
| [live263_tree_edges.py](vanilla/live263_tree_edges.py) | Verify [tree face callbacks and generation ticks](../docs/project/tree-edges-26.3.md) on stock Java 26.3 | Yes |
| [live263_supports.py](vanilla/live263_supports.py) | Check [solid supports and confined lava](../docs/project/supports-26.3.md) with stock Java 26.3 | Yes |
| [live263_wet.py](vanilla/live263_wet.py) | Check [waterlogged lichen, grass and snow activation](../docs/project/wet-26.3.md) against Java 26.3 | Yes |
| [live263_window.py](vanilla/live263_window.py) and [live263_square.py](vanilla/live263_square.py) | Compare [nine live owner records](../docs/project/window-26.3.md), a [trial chamber window](../docs/project/trial-window-26.3.md) or a [forced square](../docs/project/square-26.3.md) including optional [structure and block entity checks](../docs/project/structure-square-26.3.md) with frozen trials | Yes |
| [check_live263.py](vanilla/check_live263.py) | [Compare a Rustolia player capture](../docs/project/rustolia-26.3.md#compare-the-packet-and-owner-with-stock) with stopped 26.3 trials | Yes |
| [live263.py](vanilla/live263.py) and [live263_structures.py](vanilla/live263_structures.py) | Java 26.3 [terrain and graph capture](../docs/project/reference-26.3.md), [structure controls](../docs/project/structures-26.3.md) and a [shared Rust reader](vanilla/live263_stock.rs) | Yes |
| [vanilla/vanilla.py](vanilla/vanilla.py) | Python controller for the stock [26.3](../docs/project/live-save-26.3.md) and 26.4 servers | Yes |
| [DensityVectors.java](vanilla/DensityVectors.md) and [AquiferVectors.java](vanilla/AquiferVectors.java) | Java reference probes for [density and biome checks](../docs/project/density-26.4.md) | Yes |
| [VeinVectors.java](vanilla/VeinVectors.java) | Isolated copper and iron [material rule comparisons](../docs/project/veins.md) | Yes |
| [TerrainVectors.java](vanilla/TerrainVectors.java), [CarverVectors.java](vanilla/CarverVectors.java) | [Pre-decoration block IDs and update flags](../docs/project/terrain-26.4.md), [carving masks](../docs/project/carvers.md) | Yes |
| [SurfaceVectors.java](vanilla/SurfaceVectors.java), [ExtensionVectors.java](vanilla/ExtensionVectors.java) | [Surface sampling](../docs/project/surface.md) and [badlands and frozen oceans](../docs/project/extensions.md) | Yes |
| [HeightmapVectors.java](vanilla/HeightmapVectors.java) | [Heightmap and fluid predicates](../docs/project/heightmaps.md) | Yes |
| [PlacementVectors.java](vanilla/PlacementVectors.java) and [RingVectors.java](vanilla/RingVectors.java) | [Spread candidates](../docs/project/placement.md) and [stronghold locations](../docs/project/rings.md) | Yes |
| [BeardVectors.java](vanilla/BeardVectors.java) | [Density adjustments](../docs/project/beardifier.md) for synthetic boxes and junctions | Yes |
| [StructureInputs.java](vanilla/StructureInputs.java) and [DecorationVectors.java](vanilla/DecorationVectors.java) | [Saved structure influences](../docs/project/structure-inputs.md) and [feature order](../docs/project/decoration.md) | Yes |
| [vanilla/check_decorated.py](vanilla/check_decorated.py) and [tests](vanilla/test_decorated.py) | [Decorated save comparison and reload](../docs/project/decorated.md) | Yes |
| [DifficultyVectors.java](vanilla/DifficultyVectors.java), [RiderVectors.java](vanilla/RiderVectors.java) and [ShulkerVectors.java](vanilla/ShulkerVectors.java) | Compare [difficulty](../docs/project/difficulty.md), [nested passengers](../docs/project/riders.md) and [End city shulkers](../docs/project/end-city-blocks.md). | Yes |
| [vanilla/compare.py](vanilla/compare.py) | Anvil save comparator | Yes |
| [vanilla/check_roundtrip.py](vanilla/check_roundtrip.py) and [tests](vanilla/test_roundtrip.py) | Check a selected Rust copy against the original records | Yes |
| [vanilla/prepare_data.py](vanilla/prepare_data.py) and [tests](vanilla/test_prepare_data.py) | Build and verify the [private vanilla data cache](../docs/project/version-data.md) | Yes |
| [vanilla/test_crabgen.py](vanilla/test_crabgen.py) | Selection, state decoding and palette tests | Yes |
| [vanilla/requirements.txt](vanilla/requirements.txt) | Pinned comparison and test dependencies | Yes |
| [results/](results/) | Compact summaries for the published pilot | Yes |
| `vanilla/vanilla26.3server.jar` and `vanilla/vanilla26.4server.jar` | User-supplied Minecraft server | No |
| `runs/<experiment>/` | Plans, trials, saves, logs and detailed reports | No |

## Quick checks

With the Python environment [set up](../docs/project/testing.md), run

```sh
cargo test --workspace --locked
python -m unittest discover -s test/vanilla -v
```

These checks do not start a server. See the [testing guide](../docs/project/testing.md)
for the full experiment and the [26.4 pilot report](../docs/project/vanilla-26.4.md)
for the results. Keep the small summaries shareable by excluding local paths,
credentials, server binaries and raw worlds.
