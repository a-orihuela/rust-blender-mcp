# Real holes of a mesh that an importer cut along its UV seams: vertices at the
# same place count as one, so a seam is no border. Needs bm and bmesh.


def weld(bm, dist):
    """For each vertex index, the index that stands for its place."""
    bm.verts.ensure_lookup_table()
    bm.verts.index_update()
    root = list(range(len(bm.verts)))

    def find(i):
        while root[i] != i:
            root[i] = root[root[i]]
            i = root[i]
        return i

    for a, b in bmesh.ops.find_doubles(bm, verts=bm.verts[:], dist=dist)["targetmap"].items():
        root[find(a.index)] = find(b.index)
    return [find(i) for i in range(len(root))]


def sides(bm, root):
    """The corners that run along each edge, by the places of its ends."""
    out = {}
    for f in bm.faces:
        for l in f.loops:
            a, b = root[l.vert.index], root[l.link_loop_next.vert.index]
            if a != b:
                out.setdefault((min(a, b), max(a, b)), []).append(l)
    return out


def rims(bm, root, by):
    """The closed borders, each as the corners along it in the order of their
    faces, and how many border edges belong to none. It turns around each
    vertex over the faces there, so holes that touch at a corner stay apart."""

    def key(l):
        a, b = root[l.vert.index], root[l.link_loop_next.vert.index]
        return (min(a, b), max(a, b))

    def after(l):
        c = l.link_loop_next
        for _ in range(1000):
            beside = by.get(key(c))
            if beside is None:
                c = c.link_loop_next
                continue
            if len(beside) == 1:
                return c
            if len(beside) != 2:
                return None
            other = beside[0] if beside[1] == c else beside[1]
            if root[other.vert.index] == root[c.vert.index]:
                return None
            c = other.link_loop_next
        return None

    todo = {ls[0]: None for ls in by.values() if len(ls) == 1}
    out, lost = [], 0
    while todo:
        first = next(iter(todo))
        rim, at = [], first
        while at is not None and at in todo:
            del todo[at]
            rim.append(at)
            at = after(at)
        if at == first and len(rim) > 2:
            out.append(rim)
        else:
            lost += len(rim)
    return out, lost


def patch(rim, layers, texture):
    """Closes one rim with triangles that turn like the faces around it.
    `texture` gives, for a UV layer, the one place the patch takes its colour
    from when the rim runs over several pieces of the texture. None when the
    rim is no simple loop."""
    verts = [l.vert for l in rim]
    if len(set(verts)) < len(verts):
        return None
    try:
        face = bm.faces.new(verts[::-1])
    except ValueError:
        return None
    beside = rim[0].face
    face.material_index, face.smooth = beside.material_index, beside.smooth
    at = {l.vert: l for l in rim}
    for uv in layers:
        n = len(rim)
        ends = [(rim[i].link_loop_next[uv].uv, rim[(i + 1) % n][uv].uv) for i in range(n)]
        whole = all((a - b).length < 1e-5 for a, b in ends)
        flat = texture(uv, rim, whole)
        for l in face.loops:
            l[uv].uv = at[l.vert][uv].uv if flat is None else flat
    return bmesh.ops.triangulate(bm, faces=[face], ngon_method="BEAUTY")["faces"]
