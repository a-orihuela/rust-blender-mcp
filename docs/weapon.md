# Preparing a weapon

From a generated model, lying at any angle and of any size, to a GLB that goes straight into the hand of a character.
Added by this fork. Models for a tile are in [`iso.md`](iso.md), characters in [`character.md`](character.md).

1. `file action=import path=C:/raw/axe.glb`
2. `object action=fit objects=[Axe] options={"length": 0.475, "grip": 0.46, "roll": 90} location=[0, 0, 0]`
3. `look`, and repeat with `"flip": true` if it is upside down. A new `roll` adds to the one it has.
4. `object action=apply objects=[Axe]`, naming the root too and every mesh if there are several.
5. `material action=textures mode=resize max_size=512`
6. `file action=export path=C:/out/axe.glb`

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
