# Preparing an animated character

From the files of an automatic rigger (Meshy, for one) to a single GLB for the game, without scripts. Added by this fork.
Skin weights and hands are in [`rig.md`](rig.md); models without a skeleton, in [`iso.md`](iso.md); weapons, in
[`weapon.md`](weapon.md).

1. `file action=import path=C:/hero/base.glb`
2. `animate action=import_clips target=object:Armature replace=true clips=[{"path": "C:/hero/walk.glb"}, {"path": "C:/hero/hit_01.glb", "name": "hit"}]`
3. `animate action=rest_bones target=object:Armature bones=["*Neck", "*Head"]`, if the head must not nod.
4. `object action=fit objects=[Armature] options={"height": 1.2, "width": 1.4} location=[0, 0, 0]`
5. `material action=textures mode=resize max_size=1024`
6. `file action=export path=C:/out/hero.glb options={"export_image_format": "JPEG", "export_jpeg_quality": 88}`

Every clip of the character goes into the file, by its name. Check them with `rig action=stretch clip=walk` and by looking
at them: `set target=object:Armature values={"animation_data.action": "walk"}`, then `look view=frames`.

## Clips

- A clip is an action that moves bones. Those of a character are the ones its armature plays or keeps in the NLA, and
  the ones nobody plays that move bones it has. If another armature has those bones too, `clips` says so, and
  `rest_bones` and `replace` leave the clip alone unless it is named.
- `target` is the armature object or one of its skinned meshes.
- `import_clips` reads GLB and glTF. A file with one clip needs only `path`: the clip takes `name`, or the name of the
  file. With several, one entry for each, with `clip`. Nothing else of the file stays: no objects, materials or images.
- The files must have the same skeleton. Bones that the character lacks are left out, and a rest pose or a size that
  differs is a warning: that clip will look different.
- Channels that only repeat where the file had its armature are dropped, because they would undo `fit`. If they really
  move it, they stay and the reply says so.
- Without `replace`, the clips that the character has stay. A name in use is refused, never turned into `walk.001`.
- `rename_clips` also renames the NLA track of the clip, and can swap two names. `target` is optional.
- `rest_bones` keeps the keys and gives them the rest value; bones still follow their parents. `clips` limits it.
- In a scene with several armatures the exporter takes only clips held by each one. `import_clips` leaves them so.

## Scale and place

- `fit` takes the whole character, whichever part is named: the armature, the meshes bound to it and what hangs from it.
  A weapon in its hand counts in the size.
- The scale is uniform, on the armature (or its root). Weights, bones, clips and origins are as they were. Do not `apply`
  it: the clips would keep their old size.
- It is measured in the rest pose. In a T-pose `width` is the span of the arms; `"pose": "current"` in `options` measures
  the character as it stands at the current frame.
- An armature that a clip moves as a whole, or its root, is refused: parent it to an empty and `fit` that.

## Textures

- `mode=resize` shrinks the images whose longer side is over `max_size`, in proportion, and never enlarges. `images`
  limits it (names or globs). It works for any model, not only characters.
- The small images are packed in the .blend, as PNG so as not to lose quality twice. The files on disk stay as they were.
- glTF export does not limit the size by itself, and it copies a packed image as it is if the format is the same: its
  JPEG quality counts only for images that it has to encode, such as those that `resize` has changed. Without
  `export_image_format` they are written as PNG, which is bigger.
- An image with unsaved edits, such as a fresh bake, is left alone too, because undo could not bring it back: `mode=pack`
  first, or `discard_changes=true`.
- UDIM sets, sequences, movies, multilayer images and images linked from another .blend are left alone, and listed.
