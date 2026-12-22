# The `rig` tool

Skin weights and bones of meshes that are already bound to an armature. Added by this fork; the arguments are in
`crates/proto/src/rig.rs`.

## Repairing a face that automatic weights deform

Automatic rigging (Meshy, for one) lets the shoulders, the neck, the spine and an extra animated `headfront` bone pull
the cheeks and the chin. The bone names below are Mixamo's; `Z` is `[0, 0, 1]`.

1. See it: `stretch` with `clip` and `select.above` `{from: Head, to: HeadTop_End, at: 0.15, direction: Z}`. A rigid face
   gives 1 to 1. `report` with the same `select` names the bones that pull.
2. `merge` `bones: [headfront]`, `to: Head`.
3. `assign` `to: Head`, `select: {unweighted: true, above: {from: Neck, to: Head, at: 0.25, direction: Z}}`.
4. `remove` `bones: [*Shoulder, *Arm, Spine*]`, `to: Head`, `select: {bones: [Head], min_weight: 0.2, above: <as in 3>}`.
5. `assign` `to: Head`, `falloff: 0.15`, `select: {bones: [Head], min_weight: 0.2, above: {from: Head, to: HeadTop_End, direction: Z}}`.
6. `stretch` again, and look at the shoulders too.

On a body without a neck (a blob whose head runs into the arms) leave out step 4: it cuts too sharply and folds the
armpits. Steps 2 and 5 alone make the face rigid; a small notch may remain where the arm meets the head.

`select.bones` keeps armour that sits as high as the chin out of it. Selecting by height alone, with
`deform enabled: false` on the shoulders and `remove keep: [Neck, Head]`, gives the same weights as `rigid_head`,
`no_deform` and `drop_bone` of iso-editor's `prepare_character.py`, and like them drags high shoulder pads along.

## What to know

- Only groups of deforming bones count as weights. Mask groups are never touched.
- `deform` and `merge` change the bone for every mesh of the armature.
- `merge` reports, and does not fix, constraints, drivers and modifiers that named the bone.
- `stretch` measures the armature alone, without other modifiers or shape keys.
- Open hands without finger bones are a matter of geometry, not of weights: this tool does not close them.
