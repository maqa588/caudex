# onenote_parser 2.1.0 for Caudex

Source package on crates.io and source revision `727389a674665dc07e0c31818cd4b54b64b9c684`. Author Markus Siemens. This copy retains the upstream MPL-2.0 license.

Caudex changes:

- `onenote/ink.rs` exposes normal pressure samples and their raw limits, the pressure-ignore flag, the raster operation, and the presence of other channels. X/Y still go through the existing parser. It bounds ink container work and rejects overflow in pressure deltas.
- `one/property_set/ink_container.rs` reads the Y scale from its own property. `stroke_properties_node.rs` assigns pen width and height from their matching properties.
- `onenote/mod.rs`, `section.rs` and `outline.rs` carry nested notebook warnings and limit container traversal. The desktop source bounds individual reads and rejects oversized section files.
- `onepkg.rs` bounds CAB size, rejects nonrelative, traversing and duplicate names, and shares decompressed file bytes with readers.
- The Cargo manifest keeps the Rust library target for this workspace. Registry sources for all remaining dependencies are resolved by the workspace lockfile.
