# mesh_edit op=fill_holes with distance, max_edges or uv_from. Takes E, DIST,
# MOST, PLACE (in object space), MATS and source; leaves `closed`, `left` and
# `long`, the holes with more than MOST edges.
root = weld(bm, DIST)
found, left = rims(bm, root, sides(bm, root))
left = 1 if left else 0
chosen = set(E)
layers = list(bm.loops.layers.uv.values())
closed, long = [], 0



def reader(slot):
    """What reads the colour of a slot's texture at a UV, or None."""
    found = source(MATS[slot]) if slot < len(MATS) else None
    if not isinstance(found, tuple) or len(found) != 2 or 0 in found[0].size:
        return None
    import numpy

    image = found[0]
    (w, h), n = image.size, image.channels
    pixels = numpy.empty(w * h * n, dtype=numpy.float32)
    image.pixels.foreach_get(pixels)
    pixels = pixels.reshape(h, w, n)[:, :, :3]
    return lambda p: pixels[min(int(p[1] % 1 * h), h - 1), min(int(p[0] % 1 * w), w - 1)].tolist()


readers = {}
near = None
if PLACE is not None:
    from mathutils import Vector

    spot = Vector(PLACE)
    near = min((v for v in bm.verts if v.link_loops), key=lambda v: (v.co - spot).length_squared).link_loops[0]


def texture(uv, rim, whole):
    if near is not None:
        return near[uv].uv.copy()
    if whole:
        return None
    # A mean of places in different pieces of the texture could be anywhere:
    # take the corner whose colour is the most usual along the rim.
    slot = rim[0].face.material_index
    if slot not in readers:
        readers[slot] = reader(slot)
    color = readers[slot]
    places = [l[uv].uv.copy() for l in rim]
    seen = [color(p) if color else p for p in places]
    apart = lambda a: sum(sum(abs(x - y) for x, y in zip(a, b)) for b in seen)
    return places[min(range(len(seen)), key=lambda i: apart(seen[i]))]


for rim in found:
    if any(l.edge not in chosen for l in rim):
        continue
    if MOST is not None and len(rim) > MOST:
        long += 1
        continue
    new = patch(rim, layers, texture)
    if new is None:
        left += 1
    else:
        closed.append((len(rim), len(new)))
