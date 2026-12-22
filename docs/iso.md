# Models for an isometric board

Two additions of this fork: `object action=fit` prepares a static model for its tile, and `stage ortho` shows it as the
board will.

## Fitting a model to its tile

`object action=fit objects=[Chest] options={"height": 1.5, "width": 1} location=[0, 0, 0]`

- The objects and their children are one model: they keep their places relative to each other. For an import, naming its
  root is enough.
- The scale is uniform. `height` is Z, `width` the wider side seen from above; with both, the tightest wins. A smaller
  model grows.
- The origin of every mesh, and of a root empty that carries them, goes to the centre of the base, at the lowest point.
  Lights, cameras and attachment points keep their place in the model. Without `location` the base stays where it is;
  use `[0, 0, 0]` before exporting.
- Sizes are those of the vertices with modifiers applied, exact for turned objects too.
- The scale stays on the object (on its root). `object action=apply` puts it into the data; do it after `fit`, naming the
  meshes, if the destination needs scale 1. Modifiers measured in metres, such as a bevel, change when it is applied.
- Data shared with other objects is copied first (`shared_policy=reject` fails instead), and so is data shared inside the
  model.
- A character with a skeleton is another matter: see [`character.md`](character.md). Animated models without one are
  refused. A weapon for a hand is in [`weapon.md`](weapon.md). If a constraint or a
  modifier spoils the result, nothing changes and the error says so.

## Seeing it as the board does

`stage camera=iso ortho=true ortho_scale=3 resolution=[512, 512]`, then `render` (or `look view=camera`).

- `iso` and `iso_back` look along the diagonal of the tiles, from the right of the front and from the left of the back.
  For the other two corners give `camera=[-1, -1, 1]` or `[1, 1, 1]`.
- With `ortho` they are a true isometric, 35.26 degrees above the horizon (the perspective `iso` is 27.9). `elevation`
  sets another: 35 for iso-editor's camera, 30 for tiles drawn 2:1. With `camera=[x, y, z]` the direction decides, unless
  `elevation` is given.
- `ortho_scale` is the world units across the **longer** side of the image. Without it the targets fill the frame. Keep it
  fixed to compare the size of several models. Godot's `Camera3D.size` is the height of the image: in a landscape image
  multiply it by width / height.
- `lens` and `two_point` do not apply to it; `clip` and `shift` do.
