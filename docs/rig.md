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

In many files they carry a prefix, as in `mixamorig:Head`; `report` lists them. `bones`, `select.bones` and `keep` take
globs, so those below work with it or without it. `to`, `above.from`, `above.to` and `surface.bone` take one exact name:
write the prefix there.

1. See it: `stretch` with `clip` and `select.above` `{from: Head, to: HeadTop_End, at: 0.15, direction: Z}`. A rigid face
   gives 1 to 1. `report` with the same `select` names the bones that pull. Note the stretch of the whole mesh as well,
   without `select`.
2. `merge` `bones: [*headfront]`, `to: Head`.
3. `assign` `to: Head`, `select: {unweighted: true, above: {from: Neck, to: Head, at: 0.25, direction: Z}}`.
4. `remove` `bones: [*Shoulder, *Arm, *Spine*]`, `to: Head`, `select: {bones: [*Head], min_weight: 0.2, above: <as in 3>}`.
5. `assign` `to: Head`, `falloff: 0.15`, `select: {bones: [*Head], min_weight: 0.2, above: {from: Head, to: HeadTop_End, direction: Z}}`.
6. `stretch` again, on the face and then without `select`, on the whole mesh: the second must not be higher than in
   step 1. Look at the shoulders too.

On a body without a neck (a blob whose head runs into the arms) leave out step 4: it cuts too sharply and folds the
armpits. Steps 2 and 5 alone make the face rigid; a small notch may remain where the arm meets the head.

`select.bones` keeps armour that sits as high as the chin out of it. Selecting by height alone, with
`deform enabled: false` on the shoulders and `remove keep: [Neck, Head]`, gives the same weights as `rigid_head`,
`no_deform` and `drop_bone` of iso-editor's `prepare_character.py`, and like them drags high shoulder pads along.

### With a hood, a collar or a scarf

They are as high as the jaw and the head pulls them too, so the recipe makes part of them rigid and tears them. The
stretch of the face does not show it; that of the whole mesh does.

1. Look first: `look shading=weights group=Head` shows what the bone pulls.
2. Store the face as a mask: `mask` `group: Face`, `select: {bones: [*Head], min_weight: 0.2, above: <as in 3>, surface: {bone: Head}}`.
   `surface` takes only the connected faces around the bone, so a hood that is not joined to the head stays out. The reply
   says where it started. If that is inside the hood, give `surface.point` on the nose instead of `bone`.
3. See it: `look shading=weights group=Face`. If the hood is in, they are one surface: add a limit where they meet
   (`max_angle` for a crease, `seams` for a cut in the UV map, `color` for another colour of the texture), one at a time.
4. If no limit tells them apart, raise `min_weight` to 0.5: the hood usually has less of the head than the face has. Check
   the underside of the jaw, which may be left behind.
5. Repeat steps 4 and 5 of the recipe with `group: Face` in `select`, then `stretch` on the whole mesh, and `remove_mask`.

## Masks and surfaces

- `mask` stores the vertices of `select` as the vertex group `group`, and `select.group` picks them again, together with the
  other criteria. It is for places that move or that are long to describe. It is not a bone, so it is not a weight, and a
  glTF export leaves it out. `replace=true` stores another in its place; the new selection may name the old one.
- `select.group` and `curl.keep_group` take the vertices with more than 0.5 in the group. Falloff is not stored.
- `surface` starts at the face nearest to `point` (world, rest pose) or to the middle of `bone`, among the faces that the
  other criteria leave, and goes on over connected faces up to the border or a limit. It does not cross what the other
  criteria leave out. Vertices at the same place count as one, so the cuts that importers make do not stop it; two
  surfaces welded or touching vertex to vertex are one.
- `color` compares each face with the first one, not with its neighbour: 0.1 to 0.2 for flat colours. It reads the
  image of the Principled BSDF's base colour, or its plain colour; other materials are refused by name.
- `surface` needs a single mesh in `objects`: the mesh, not the armature, if it has several.
- `look shading=weights group=<bone or mask>`: 0 is blue, 0.5 green, 1 red. Meshes without the group are blue too, and
  the reply names them. It needs Blender 5. Colours are interpolated between vertices, on the current pose.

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
   too, store it first, because its place changes:
   1. `mask` `group: Thumbs`, `select: {bounds: [[-2, -1, 0], [2, -0.06, 2]]}`: a box with both thumbs, or `surface` with
      limits. Check it with `look shading=weights group=Thumbs`.
   2. `curl` with the same `bones`, `select: {group: Thumbs}`, `curl: {angle: 28, start: 0.2, direction: [0, 1, 0]}`: only the thumbs swing.
   3. `curl` with the same `bones`, `curl: {keep_group: Thumbs}`: the fingers bend and the thumbs stay.
   4. `remove_mask` `group: Thumbs`.

`curl` starts from the mesh as it is, so a second call bends more: `undo` before trying other values. The reply gives the
edges stretched most; at a sharp angle the palm side is squeezed and the back of the hand opens.

## What hangs from a bone

`attach` hangs a weapon, a shield or a hat from a bone, and `held` checks it through a clip: the recipe is in
[`weapon.md`](weapon.md).

- `attach` without `hold` leaves the object where it is in the pose shown, and only ties it. With `hold={}` its origin goes to
  the middle of what the bone moves (the fist), in the rest pose or in `hold.frame` of `clip`.
- `objects` that hang from others of the list come along. A mesh with a skeleton of its own is refused.
- `held` takes the armature, for all that hangs from it, or the objects. It changes nothing.

## What to know

- Only groups of deforming bones count as weights. Mask groups are never touched.
- `deform` and `merge` change the bone for every mesh of the armature.
- `merge` reports, and does not fix, constraints, drivers and modifiers that named the bone.
- `stretch` measures the armature alone, without other modifiers or shape keys.
- `dry_run` of `bind` with automatic weights checks the call, but cannot tell the weights.
- `curl` changes the mesh, not the weights, and refuses a mesh with shape keys.
