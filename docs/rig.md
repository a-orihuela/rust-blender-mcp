# The `rig` tool

Skeletons, and the skin weights of the meshes bound to them. Added by this fork; the arguments are in
`crates/proto/src/rig.rs`.

## Making a skeleton and binding a mesh to it

1. `rig action=create armature=Rig new_bones=[{"name": "Root", "head": [0, 0, 0], "tail": [0, 0, 0.2], "deform": false}, {"name": "Spine", "parent": "Root", "tail": [0, 0, 1]}, {"name": "Arm", "parent": "Spine", "head": [0.2, 0, 0.9], "tail": [0.7, 0, 0.9]}]`
2. `rig action=bind objects=[Body] armature=Rig` weighs the mesh by its distance to the deforming bones (Blender's
   automatic weights). `to=Spine` gives all of it to one bone instead: a helmet, a machine part, a weapon.
3. `report`, and `limit` if the destination takes four bones per vertex. Then pose or animate it and look.

`add_bones objects=[Rig] new_bones=[...]` adds bones to an armature, given itself or by a mesh bound to it.

- Heads and tails are in world space, in the rest pose, wherever the armature is and whatever its scale. Parents can come
  in any order. A bone without `head` starts at the tail of its parent, connected to it.
- `create` puts the origin of the armature at the origin of the world: the place to stand a character on.
- Names in use, loops and bones without length are refused, never turned into `Spine.001` or dropped.
- New bones have no weight in the meshes already bound. `assign` gives them a region; `bind` with `replace=true` weighs
  the whole mesh again.
- `bind` leaves the mesh where it is, hanging from the armature. One that is already bound, or has weights for those
  bones, needs `replace=true`, because its weights are lost. Mask groups stay.
- A mesh that other objects use is copied first.
- Automatic weights miss vertices whose bones are hidden by another surface, such as armour around a body. The reply
  counts them; if they are all of the mesh, nothing changes and the error says so. Bind that piece on its own, with `to`
  or by `transfer` from the body.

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

## Closing hands that have no finger bones

`curl` bends the mesh of each hand around an arc in the rest pose, so every clip plays with closed hands. Distances are in
lengths of the hand bone from its head: the same values suit both hands and any size.

1. `rig action=curl bones=[*LeftHand, *RightHand] dry_run=true` says how far the vertices of each hand reach. A glob such
   as `*Hand*` also matches fingers and is refused.
2. The same without `dry_run` bends from 0.55 to the furthest vertex by 125 degrees towards `[0, 0, -1]`: a half-closed
   fist, for a T-pose with the palms down. In another pose give `curl.direction`, one hand at a time if they differ.
3. Look at it. Fingers that fold too close to the wrist or too far: move `start` and `end`. Knuckles that slant: `start_tilt`
   and `end_tilt`, with `toward` on the side of the little finger (`[0, 1, 0]` when the thumbs point to the front).
4. The thumb bends with the fingers unless `keep` (a region) or `keep_group` (a vertex group) leaves it still. To swing it
   too, do it first, in a call of its own with `select` on the thumb and a smaller `angle`; then the fingers with
   `keep_group`, because its place has changed.

`curl` starts from the mesh as it is, so a second call bends more: `undo` before trying other values. The reply gives the
edges stretched most; at a sharp angle the palm side is squeezed and the back of the hand opens.

## What to know

- Only groups of deforming bones count as weights. Mask groups are never touched.
- `deform` and `merge` change the bone for every mesh of the armature.
- `merge` reports, and does not fix, constraints, drivers and modifiers that named the bone.
- `stretch` measures the armature alone, without other modifiers or shape keys.
- `dry_run` of `bind` with automatic weights checks the call, but cannot tell the weights.
- `curl` changes the mesh, not the weights, and refuses a mesh with shape keys.
