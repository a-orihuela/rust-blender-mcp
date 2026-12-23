# Repairing a generated model

What models made by AI (Meshy, for one) usually have wrong, and the calls that repair it. Added by this fork. Do it before
closing the hands, before the clips and before `fit`: a new generation is cheaper than repairs on top of a bad mesh.

1. `file action=import path=C:/raw/hero.glb`, and the rest pose if it has a skeleton:
   `set target=armature:Armature values={"pose_position": "REST"}`.
2. `measure action=check profile=generated`: lists the defects it can measure. `WARN` is to repair, and its line has the call
   to make; `look` is for you to judge; `info` needs nothing.
3. `look` at each model alone, from the front, from behind and with `crop` on the face and the hands: a check cannot see what
   was never made.
4. Repair, and check again.

| Defect | Seen by | Repair |
| --- | --- | --- |
| Hole in the face, by an eye, in the clothes | `check` | `mesh_edit op=fill_holes`, with the arguments that the check gives |
| Loose crumbs | `check` | `mesh_edit op=delete_pieces`, likewise |
| A weapon in two halves, with air between | `check` | generate it again |
| A part that was never made: a blade, a finger | eye | generate it again |
| Spikes or plates on a fist | eye | `mesh_edit op=delete_faces`, then `op=fill_holes` |
| Open hands without finger bones | `check` says there are no bones; the eye, that they are open | `rig action=curl`, in [`rig.md`](rig.md) |
| A face that a clip deforms | `check`, and `rig action=stretch` | the recipe in [`rig.md`](rig.md) |
| Vertices that stay behind | `check` | `rig action=assign select={"unweighted": true}` |
| No mouth, or a bad one | eye | `material action=paint` |
| A weapon on the wrong hand | `rig action=held` | `rig action=attach`, in [`weapon.md`](weapon.md) |

## Holes

- glTF cuts a mesh along its UV seams, so to Blender it is full of borders. With `distance` (0.0001) or `max_edges`,
  `fill_holes` takes vertices at the same place for one, and closes only real holes. Without them it is upstream's.
- An eye socket with its eye in it, and the bottom of a wig, are openings and not holes: the check tells them apart by what
  fills them and by their size. `max_edges` and `select` keep `fill_holes` away from them.
- The patch turns like the faces around it, and moves with its rim. If the rim crosses a UV seam it takes the most usual
  colour along it. If that is the wrong one, such as eyelash on a cheek, `undo` and give `uv_from=[x, y, z]`, a place with
  the right colour.

## Plates on a fist

`delete_faces` deletes the faces that `select` picks. With `{"domain": "vert", "bounds": [[...], [...]]}` those are the faces
with every corner in the box; without `domain`, the ones with their centre in it. For the other hand, call it again with the
box mirrored: `[-x1, y0, z0]` to `[-x0, y1, z1]`. Then `measure action=check profile=generated` gives the calls that close
the openings.

## Painting a mouth

`material action=paint objects=[Body] stroke={"points": [[-0.03, -1, 0.802], [-0.015, -1, 0.799], [0, -1, 0.798], [0.015, -1, 0.799], [0.03, -1, 0.802]], "color": [0.67, 0.38, 0.35], "width": 0.0035, "opacity": 0.9, "facing": [0, -1, 0]}`

- Points are places in the world, in the rest pose. With `facing` only their place seen from there counts: they are moved
  onto the surface, and nothing behind it is painted.
- `dry_run` says how many pixels it would take, and the colour that is there: the one to paint with, wide, to cover a wrong
  mouth before drawing another.
- A pixel is as big as the texture makes it: on a texture of 1024 for a whole character a mouth is some 200 pixels. Paint
  before `resize`.
- The picture is packed in the .blend, and the file on disk stays as it was.

## What the check does not know

- It measures in the rest pose and without modifiers. Parts nearer than a hundredth of the model count as joined.
- The weight at the height of the face counts anything that high, such as arms in a blob without a neck, or a hood:
  `rig action=stretch` tells whether it deforms.
- Whether hands are open cannot be measured well, so it only says that they have no finger bones.
