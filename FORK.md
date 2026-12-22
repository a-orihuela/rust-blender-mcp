# Changes in this fork

This repository is a modified version of [EL4CTEO/rust-blender-mcp](https://github.com/EL4CTEO/rust-blender-mcp),
distributed under the same Apache License 2.0 (see `LICENSE`). Forked from upstream commit `7c11615` (0.6.0).

## Files added

- `CLAUDE.md`, `.claude/notes/index.md`, `FORK.md`: working notes of the fork.
- `rig` tool (skin weights and bones): `crates/proto/src/rig.rs`, `crates/geom/src/weights.rs`,
  `crates/bridge/src/ops/rig.rs`, `crates/server/tests/rig.rs`, `crates/server/tests/rig_damage.py`, `docs/rig.md`.

## Upstream files modified

- For `rig`: `crates/proto/src/args.rs`, `crates/proto/src/lib.rs` (also the `rig` capability), `crates/geom/src/lib.rs`,
  `crates/bridge/src/ops/mod.rs`, `crates/server/src/tools.rs`, `crates/server/src/instructions.md`,
  `crates/server/tests/e2e.rs` (number of tools), `README.md`.
