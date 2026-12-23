# Changes in this fork

This repository is a modified version of [EL4CTEO/rust-blender-mcp](https://github.com/EL4CTEO/rust-blender-mcp),
distributed under the same Apache License 2.0 (see `LICENSE`). Forked from upstream commit `7c11615` (0.6.0).

## Versions

`<upstream version>+fork.<n>`, in `Cargo.toml` only: `0.6.0+fork.1` is upstream's 0.6.0 with the first set of changes,
`fork.2` adds the isometric camera and `fit`, `fork.3` what an animated character needs, `fork.4` weapons in `fit`,
`fork.5` making bones and binding meshes, `fork.6` masks, selections that follow a surface, `look shading=weights` and
clips that keep their last frame and are checked on export, `fork.7` the repairs of generated models and what hangs from a
hand. Raise `n` for each version that is installed, and start again at 1 after
merging an upstream release.

A build of the fork uses the bridge library next to its executable. Without one it stops: `bridge.sha256` has upstream's
checksums, for a version that is never the fork's, so upstream's bridge is not downloaded.

To publish one: merge, `cargo build --release --workspace --locked`, close every Blender window, and
`target/release/rust-blender-mcp install`. Restart the sessions that had the server open.

## Files added

- `CLAUDE.md`, `.claude/notes/index.md`, `FORK.md`: working notes of the fork.
- `.github/ISSUE_TEMPLATE/capability-request.md`: how the projects ask for something.
- `rig` tool (skin weights and bones): `crates/proto/src/rig.rs`, `crates/geom/src/weights.rs`,
  `crates/geom/src/curl.rs` (ported from `hand_bend.py` of iso-editor, same owner), `crates/bridge/src/ops/rig.rs`,
  `crates/bridge/src/ops/rig/curl.rs`, `crates/server/tests/rig.rs`, `crates/server/tests/rig_damage.py`, `docs/rig.md`.
- Skeletons (`rig action=create`, `add_bones`, `bind`): `crates/geom/src/skeleton.rs`,
  `crates/bridge/src/ops/rig/skeleton.rs`, `crates/server/tests/skeleton.rs`.
- Masks, surfaces and the weights view (`rig action=mask`, `remove_mask`, `select.group`, `select.surface`,
  `look shading=weights`): `crates/geom/src/surface.rs`, `crates/bridge/src/ops/rig/masks.rs`,
  `crates/bridge/src/ops/rig/surface.rs`, `crates/bridge/src/ops/look/weights.rs`, `crates/server/tests/masks.rs`.
- Tile boards (`stage ortho`, `object action=fit`): `crates/geom/src/iso.rs`, `crates/bridge/src/ops/stage/ortho.rs`,
  `crates/bridge/src/ops/object/fit.rs`, `crates/server/tests/iso.rs`, `docs/iso.md`.
- Animated characters (`object action=fit` on a rig, the clip actions of `animate`, `material mode=resize`):
  `crates/bridge/src/ops/animate/clips.rs`, `crates/bridge/src/ops/material/resize.rs`, `crates/server/tests/clips.rs`,
  `docs/character.md`.
- Weapons (`object action=fit options.length`): `crates/geom/src/axis.rs` (ported from `prepare_weapon.py` of
  sf2remaster, same owner), `crates/bridge/src/ops/object/fit/held.rs`, `crates/server/tests/held.rs`, `docs/weapon.md`.
- Generated models (`measure profile=generated`, `mesh_edit op=delete_faces`, `fill_holes` across UV seams, `material
  action=paint`): `crates/bridge/src/ops/repair.rs`, `crates/bridge/src/ops/repair/`, `crates/geom/src/paint.rs`,
  `docs/generated.md`. They do what `fill_holes.py`, `cut_faces.py` and `paint_mouth.py` of iso-editor (same owner) did.
- What hangs from a bone (`rig action=attach`, `held`): `crates/bridge/src/ops/rig/hold.rs`, `crates/bridge/src/ops/rig/hold.py`.
- Tests of both: `crates/server/tests/repair.rs`.
- Short tool definitions and the `help` tool: `crates/server/src/brief.rs`, `crates/server/tests/brief.rs`.
- Tests: `crates/server/tests/fixes.rs` (of the changes listed below), `crates/server/tests/support/mod.rs` (client
  shared by the tests of the fork).

## Upstream files modified

- For `rig`: `crates/proto/src/args.rs`, `crates/proto/src/lib.rs` (also the `rig` and `skeleton` capabilities), `crates/geom/src/lib.rs`,
  `crates/bridge/src/ops/mod.rs`, `crates/server/src/tools.rs`, `crates/server/src/instructions.md`,
  `crates/server/tests/e2e.rs` (number of tools, capabilities), `README.md`.
- `crates/bridge/src/ops/mesh_edit.rs`, `crates/proto/src/args.rs`: `fill_holes` closes loops that Blender's own fill
  refuses and reports the ones left; new `delete_pieces`.
- `crates/server/src/sessions.rs`: launching ignores the instance file that a killed Blender left under a reused pid.
- `crates/server/src/tools.rs`: `mesh_edit op=delete_pieces` is refused, by name, when the bridge is upstream's.
- `crates/bridge/src/ops/io.rs`: `verify_reimport` ignores the bone shapes of the glTF importer; exporting a rigged mesh
  without its armature warns; `verify_reimport` compares the names and lengths of glTF clips.
- `crates/bridge/src/ops/measure.rs`: `islands` says how many pieces are left once coincident vertices are joined.
- `crates/bridge/src/snapshot.rs`, `crates/bridge/src/ops/exec.rs`, `crates/server/tests/e2e.rs` (its text): vertex
  groups and number of bones in the scene diff; "none detected" says what is not compared.
- For the isometric camera and `fit`: `crates/proto/src/args.rs`, `crates/proto/src/lib.rs` (the `iso` capability),
  `crates/geom/src/lib.rs`, `crates/bridge/src/ops/stage.rs` (also the type and orthographic scale of the camera in its
  reply and in the viewpoints), `crates/bridge/src/ops/object.rs`, `crates/server/src/tools.rs`,
  `crates/server/src/instructions.md`, `crates/server/tests/e2e.rs` (capabilities), `README.md`.
- For animated characters: `crates/proto/src/args.rs`, `crates/proto/src/lib.rs` (the `clips` capability),
  `crates/bridge/src/ops/animate.rs`, `crates/bridge/src/ops/material.rs`, `crates/bridge/src/ops/mod.rs`,
  `crates/bridge/src/ops/io.rs` (the helper that removes a scratch import is shared), `crates/server/src/tools.rs`,
  `crates/server/src/instructions.md`, `crates/server/tests/e2e.rs` (capabilities), `README.md`.
- For weapons: `crates/proto/src/args.rs`, `crates/proto/src/lib.rs` (the `held` capability), `crates/geom/src/lib.rs`,
  `crates/server/src/tools.rs`, `crates/server/src/instructions.md`, `crates/server/tests/e2e.rs` (capabilities),
  `README.md`.
- For masks, surfaces and the weights view: `crates/proto/src/args.rs`, `crates/proto/src/lib.rs` (the `masks`
  capability), `crates/geom/src/lib.rs`, `crates/bridge/src/ops/look.rs`, `crates/server/src/tools.rs`,
  `crates/server/src/instructions.md`, `crates/server/tests/e2e.rs` (capabilities), `README.md`.
- For generated models and what hangs from a bone: `crates/proto/src/args.rs`, `crates/proto/src/lib.rs` (the `repair`
  capability), `crates/geom/src/lib.rs`, `crates/bridge/src/ops/mod.rs`, `crates/bridge/src/ops/check.rs`,
  `crates/bridge/src/ops/material.rs`, `crates/bridge/src/ops/mesh_edit.rs`, `crates/server/src/tools.rs`,
  `crates/server/src/instructions.md`, `crates/server/tests/e2e.rs` (capabilities), `README.md`.
- Version and address of the fork: `Cargo.toml`, `Cargo.lock`, `npm/pin-bridge.mjs`,
  `crates/server/extension/blender_manifest.toml`, `README.md`.
- `crates/server/src/sessions.rs`: a test that the fork never accepts upstream's bridge.
- `crates/bridge/src/guard.rs`, `crates/server/src/instructions.md`: guarded scripts cannot call the export operators.
- For the short definitions and `help`: `crates/server/src/main.rs` (`--definitions`), `crates/server/src/sessions.rs`,
  `crates/server/src/tools.rs`, `crates/server/src/instructions.md`, `crates/server/tests/e2e.rs` (number of tools),
  `README.md`.
