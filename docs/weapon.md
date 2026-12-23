# Preparing a weapon

From a generated model, lying at any angle and of any size, to a GLB that goes straight into the hand of a character.
Added by this fork. Models for a tile are in [`iso.md`](iso.md), characters in [`character.md`](character.md).

1. `file action=import path=C:/raw/axe.glb`
2. `object action=fit objects=[Axe] options={"length": 0.475, "grip": 0.46, "roll": 90} location=[0, 0, 0]`
3. `look`, and repeat with `"flip": true` if it is upside down. A new `roll` adds to the one it has.
4. `object action=apply objects=[Axe]`, naming the root too and every mesh if there are several.
5. `material action=textures mode=resize max_size=512`
6. `file action=export path=C:/out/axe.glb`

To put it in the hand and check it there, go on with [In the hand](#in-the-hand-from-a-sheet).

## Options

- `length` (needed): metres from end to end along the long axis.
- `grip` (needed): where the hand closes, from 0 (butt) to 1 (tip). The origin goes there, on the long axis, and `location`
  says where that point is in the world. Without it the grip stays where it is.
- `axis`: where the tip points, `z` by default (Y in the exported glTF), or `x`, `-x`, `y`, `-y`, `-z`.
- `flip`: the tip is the wider end, which is right for axes, hammers, spears and staffs. A sword is often wider at its
  guard, so it needs `true`. The reply says how wide each end is; if they are the same, the tip is the end that already
  pointed that way.
- `roll`: degrees about `axis` after that, counterclockwise seen from the tip: the edge of an axe, the belly of a bow.

## Good to know

- The long axis is the main direction of all the vertices, so dense parts weigh more, and it passes through their centre.
  On a curved weapon such as a bow that can be beside the grip: move it afterwards with
  `object action=origin origin=[x, y, z]`.
- The turn is the shortest one, so `roll` starts from how the weapon is now: look before choosing it. On a second call
  only the difference is needed.
- `flip` is about the wider end, so keep it when repeating the call. Only when both ends are the same does it turn over
  what is there now. To go back to the start, `undo`.
- The objects and their children are one model, as in the rest of `fit`; what it refuses, and what it does with shared data
  and with constraints, is in [`iso.md`](iso.md). A model with a skeleton, or without a direction longer than the others
  such as a round shield, is refused.
- `length` does not go with `height`, `width` or `pose`.
- Rotation and scale stay on the object until `apply`. A game that sets the transform of the weapon would lose them.

## In the hand, from a sheet

When the design says how long the weapon is, where it is held, how it is turned and in which hand:

| The sheet says | Goes in |
| --- | --- |
| length, in metres of the finished character | `fit`: `options.length` |
| where it is held, from the butt | `fit`: `options.grip` = that distance / length |
| which way the edge looks | `attach`: `hold.roll` |
| the hand | `attach`: `to`, its bone: `mixamorig:RightHand` |
| how it is carried: upright, forwards | `attach`: `hold.aim`, `clip` and `hold.frame` |

1. The character, at its final size and with its clips and closed fists ([`character.md`](character.md)), and the weapon
   prepared with steps 1 to 5 above, `apply` included. `measure action=check profile=generated` on the weapon first: a
   blade in two halves is generated again ([`generated.md`](generated.md)).
2. `rig action=attach objects=[Sword] armature=Armature to=mixamorig:RightHand clip=walk hold={"aim": [0, 0, 1], "frame": 12}`
   puts the grip in the middle of the fist, with the tip up in that frame of the walk. Without `clip` it is placed in the rest
   pose, where the arms of a T-pose are not as in the game. `[0, -1, 1]` leans it to the front.
3. `rig action=held objects=[Armature] clip=walk`, and once for each clip that matters.
4. `set target=object:Armature values={"animation_data.action": "walk"}`, `look view=frames`, and judge the grip: a fist that
   the handle does not go through, a guard inside the wrist. Correct with `hold.offset` (world metres) and `hold.roll`, calling
   `attach` again: it starts afresh in the hand, but with the turn that the weapon has.
5. Export the character with it, and it hangs from the node of the hand; or, if the game attaches weapons itself, copy the
   offset that `attach` and `held` give and export the weapon alone.

`held` says, of each thing that hangs from a bone:

- `WARN` on the wrong hand: it is in one hand and hangs from the other. The line has the call that moves it.
- `WARN` it floats: no part of it is within reach of the hand.
- `WARN` it goes below the ground (the lowest point of the character at rest), and in which frame most.
- `look` it cuts into the body, apart from the limb that carries it. A cape or wide trousers touch it in most walks, so look
  at that frame.
- How far its tip leans from straight up (`hold.axis` if it is not Z), and how far its origin is from the middle of the hand.

The offset is the transform under the node of the bone in a glTF file of the character: metres, and degrees in the order YXZ,
which is what `rotation_degrees` has in Godot. It is for a weapon exported as it is here, with its rotation and scale applied.
In an engine that turns or scales the skeleton on import, the numbers change.
