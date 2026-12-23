# measure action=check profile=generated. Runs after holes.py, with OBJECTS, bm
# and bmesh; leaves `report`, one entry for each object:
# (name, summary, [(level, text, data)]).
import math

import bpy
import numpy as np
from mathutils import Vector
from mathutils.bvhtree import BVHTree

DIST = 1e-4
report = []


def r(p):
    return "[" + ", ".join("%g" % round(x, 3) for x in p) + "]"


def box(lo, hi, room):
    return "[%s, %s]" % (r(lo - Vector([room] * 3)), r(hi + Vector([room] * 3)))


def span(points):
    lo = Vector([min(p[i] for p in points) for i in range(3)])
    hi = Vector([max(p[i] for p in points) for i in range(3)])
    return lo, hi


def pieces_of(faces, root):
    up = {}

    def find(i):
        up.setdefault(i, i)
        while up[i] != i:
            up[i] = up[up[i]]
            i = up[i]
        return i

    for f in faces:
        ends = [root[v.index] for v in f.verts]
        for e in ends[1:]:
            up[find(e)] = find(ends[0])
    out = {}
    for f in faces:
        out.setdefault(find(root[f.verts[0].index]), []).append(f)
    return sorted(out.values(), key=len, reverse=True)


def tree_of(faces, places):
    at, points, polygons = {}, [], []
    for f in faces:
        polygon = []
        for v in f.verts:
            if v.index not in at:
                at[v.index] = len(points)
                points.append(places[v.index])
            polygon.append(at[v.index])
        polygons.append(polygon)
    return BVHTree.FromPolygons(points, polygons), points


def nearest(tree, points):
    return min((d for p in points for d in [tree.find_nearest(p)[3]] if d is not None), default=math.inf)


def afloat(parts, size):
    """The groups of pieces that touch nothing of the largest group, with the
    gap to it. Pieces nearer than a hundredth of the model count as touching."""
    trees = [tree_of(faces, places) for faces, places in parts]
    boxes = [span(points) for _, points in trees]
    near = size / 100
    group = list(range(len(parts)))

    def find(i):
        while group[i] != i:
            i = group[i]
        return i

    def apart(i, j):
        (a, b), (c, d) = boxes[i], boxes[j]
        return math.sqrt(sum(max(c[k] - b[k], a[k] - d[k], 0) ** 2 for k in range(3)))

    def gap(i, j):
        (s, p), (t, q) = trees[i], trees[j]
        return 0.0 if s.overlap(t) else min(nearest(t, p), nearest(s, q))

    for i in range(len(parts)):
        for j in range(i):
            if find(i) == find(j) or apart(i, j) > near:
                continue
            (a, b), (c, d) = boxes[i], boxes[j]
            inside = all(a[k] >= c[k] and b[k] <= d[k] for k in range(3)) or all(
                c[k] >= a[k] and d[k] <= b[k] for k in range(3)
            )
            if inside or gap(i, j) <= near:
                group[find(i)] = find(j)
    count = {}
    for i in range(len(parts)):
        count[find(i)] = count.get(find(i), 0) + len(parts[i][0])
    main = max(count, key=count.get)
    out = {}
    for i in range(len(parts)):
        if find(i) != main:
            out.setdefault(find(i), []).append(i)
    rest = [i for i in range(len(parts)) if find(i) == main]
    return [(g, min(gap(i, j) for i in g for j in rest)) for g in out.values()]


def bone(arm, end):
    """The bone whose name ends so, whatever its prefix."""
    return next((b for b in arm.data.bones if b.name.lower().endswith(end)), None)


def skin(o, arm, places, say):
    bones = {b.name: b for b in arm.data.bones if b.use_deform}
    names = [g.name for g in o.vertex_groups]
    n = len(o.data.vertices)
    weights = np.zeros((n, max(len(names), 1)))
    for v in o.data.vertices:
        for g in v.groups:
            if g.group < len(names) and names[g.group] in bones:
                weights[v.index, g.group] = g.weight
    total = weights.sum(1)
    none = int((total <= 0).sum())
    if none:
        say("WARN", "%d vertices have no weight and stay behind when the character moves: rig action=assign objects=[%s] to=<bone> select={\"unweighted\": true}" % (none, o.name), {"defect": "unweighted", "vertices": none})
    most = int((weights > 0).sum(1).max()) if n else 0
    if most > 4:
        say("WARN", "up to %d bones move one vertex, and most engines take 4: rig action=limit objects=[%s]" % (most, o.name), {"defect": "influences", "most": most})
    head = bone(arm, "head")
    if head is not None and head.name in names and n:
        world = arm.matrix_world
        base = (world @ head.head_local).z
        end = next((b for b in arm.data.bones if "headtop" in b.name.lower()), None)
        top = (world @ end.head_local).z if end else max(p.z for p in places)
        region = np.array([p.z > base + 0.15 * (top - base) for p in places])
        own = {head.name} | {b.name for b in arm.data.bones if b.name.lower().endswith("neck")}
        sums = weights[region].sum(0)
        whole = sums.sum()
        pull = sorted(((sums[i] / whole, names[i]) for i in range(len(names)) if names[i] not in own and sums[i] > 0), reverse=True) if whole > 0 else []
        share = sum(s for s, _ in pull)
        if share > 0.05:
            who = ", ".join("%s %d%%" % (b, round(s * 100)) for s, b in pull[:4] if s >= 0.005)
            say("WARN", "%d%% of the weight at the height of the face is not of '%s' (%s), so a clip deforms it, unless arms or a collar are as high: prove it with rig action=stretch and follow \"Repairing a face\" in docs/rig.md (help tool=rig)" % (round(share * 100), head.name, who), {"defect": "face", "share": round(share, 4), "bones": [b for _, b in pull[:4]]})
    hands = []
    for b in arm.data.bones:
        if not b.name.lower().endswith("hand") or b.name not in names:
            continue
        fingers = [c for c in b.children_recursive if c.name in names and weights[:, names.index(c.name)].any()]
        if not fingers and (weights[:, names.index(b.name)] > 0.5).any():
            hands.append(b.name)
    if hands:
        say("look", "the hands have no finger bones: if they are open, close them with rig action=curl objects=[%s] bones=[%s]; spikes or plates left on a fist go with mesh_edit op=delete_faces and then op=fill_holes" % (o.name, ", ".join(hands)), {"defect": "hands", "bones": hands})


for o in OBJECTS:
    found = []

    def say(level, text, data):
        found.append((level, text, data))

    bm = bmesh.new()
    bm.from_mesh(o.data)
    world = o.matrix_world
    scale = max(world.to_scale()) or 1.0
    if not bm.faces:
        bm.free()
        report.append((o.name, "no faces", []))
        continue
    root = weld(bm, DIST / scale)
    by = sides(bm, root)
    found_rims, lost = rims(bm, root, by)
    places = {v.index: world @ v.co for v in bm.verts}
    lo, hi = span(list(places.values()))
    size = (hi - lo).length or 1.0
    parts = pieces_of(bm.faces, root)
    used = {v.index for f in bm.faces for v in f.verts}
    of = {root[v.index]: i for i, faces in enumerate(parts) for f in faces for v in f.verts}

    near_all = tree_of(bm.faces, places)[0]
    face_piece = {f.index: i for i, faces in enumerate(parts) for f in faces}
    order = [face_piece[f.index] for f in bm.faces]
    for rim in sorted(found_rims, key=len, reverse=True):
        points = [places[l.vert.index] for l in rim]
        a, b = span(points)
        middle = sum(points, Vector()) / len(points)
        wide = (b - a).length
        data = {"edges": len(rim), "at": [round(x, 4) for x in middle], "size": round(wide, 4)}
        mine = of[root[rim[0].vert.index]]
        # What fills an eye socket is a piece of its own, near its middle.
        filled = any(order[i] != mine for _, _, i, _ in near_all.find_nearest_range(middle, wide / 4))
        if filled:
            say("info", "opening of %d edges at %s with another piece in it, such as an eye: no hole to fill" % (len(rim), r(middle)), dict(data, defect="filled_opening"))
        elif wide > size / 4:
            say("look", "opening of %d edges, %g wide, at %s: meant for the inside of a wig, a sleeve or a cape; if not, mesh_edit op=fill_holes objects=[%s] distance=0.0001" % (len(rim), round(wide, 3), r(middle), o.name), dict(data, defect="opening"))
        else:
            say("WARN", "hole of %d edges, %g wide, at %s: mesh_edit op=fill_holes objects=[%s] max_edges=%d select={\"domain\": \"vert\", \"bounds\": %s}" % (len(rim), round(wide, 3), r(middle), o.name, len(rim), box(a, b, max(wide / 100, 0.001))), dict(data, defect="hole"))
    if lost:
        say("info", "%d border edges that form no simple hole (slits, or borders where surfaces cross)" % lost, {"defect": "slits", "edges": lost})
    crossed = sum(len(ls) > 2 for ls in by.values())
    turned = sum(len(ls) == 2 and root[ls[0].vert.index] == root[ls[1].vert.index] for ls in by.values())
    if crossed:
        say("info", "%d edges shared by three or more faces" % crossed, {"defect": "nonmanifold", "edges": crossed})
    if turned:
        say("WARN", "%d edges between faces that point opposite ways: look shading=face_orientation, then mesh_edit op=flip with select on the ones in red" % turned, {"defect": "flipped", "edges": turned})
    if len(parts) > 1:
        groups = afloat([(faces, places) for faces in parts], size)
        for group, gap in sorted(groups, key=lambda g: -g[1]):
            faces = [f for i in group for f in parts[i]]
            a, b = span([places[v.index] for f in faces for v in f.verts])
            most = max(len(parts[i]) for i in group)
            data = {"faces": len(faces), "gap": round(gap, 4), "at": [round(x, 4) for x in (a + b) / 2]}
            text = "%d faces at %s touch nothing: %g away from the rest. " % (len(faces), r((a + b) / 2), round(gap, 3))
            if len(faces) * 50 < len(bm.faces):
                text += "A crumb: mesh_edit op=delete_pieces objects=[%s] max_faces=%d select={\"bounds\": %s}" % (o.name, most, box(a, b, 0.001))
            else:
                text += "What joined them is missing: generate the model again (the picture may be right)"
            say("WARN", text, dict(data, defect="floating"))
    arm = o.find_armature()
    summary = "%d faces in %d piece(s), %d hole(s) or opening(s)" % (len(bm.faces), len(parts), len(found_rims))
    if arm:
        # The rest pose, wherever the mesh hangs.
        skin(o, arm, [places[i] for i in range(len(places))], say)
    else:
        summary += ", %g x %g x %g" % tuple(round(x, 3) for x in hi - lo)
    bm.free()
    report.append((o.name, summary, found))
