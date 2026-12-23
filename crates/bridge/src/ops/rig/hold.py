# rig action=attach and held. Runs after names.py. The caller plays the clip; this reads the pose.
import math

import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

# From the axes of Blender to those of glTF, which Godot, three.js and most
# engines share.
Y_UP = Matrix(((1, 0, 0, 0), (0, 0, 1, 0), (0, -1, 0, 0), (0, 0, 0, 1)))


def rest_of(arm, name):
    return arm.matrix_world @ arm.data.bones[name].matrix_local


def now_of(arm, name):
    b = arm.data.bones[name]
    if arm.data.pose_position == "REST":
        return arm.matrix_world @ b.matrix_local
    return arm.matrix_world @ arm.pose.bones[name].matrix


def size(m):
    return max(abs(s) for s in m.to_scale())


def moved_by(arm, name):
    b = arm.data.bones[name]
    return {name} | {c.name for c in b.children_recursive}


class Body:
    """The meshes bound to an armature, posed by its bones alone."""

    def __init__(self, arm, meshes):
        self.arm, self.names = arm, [b.name for b in arm.data.bones]
        at = {n: i for i, n in enumerate(self.names)}
        points, weights, tris, base = [], [], [], 0
        for o in meshes:
            own = o.find_armature() or arm
            world = arm.matrix_world @ own.matrix_world.inverted_safe() @ o.matrix_world
            slots = [at.get(g.name) if g.name in at and arm.data.bones[g.name].use_deform else None for g in o.vertex_groups]
            for v in o.data.vertices:
                points.append((*(world @ v.co), 1.0))
                row = {}
                for g in v.groups:
                    if g.group < len(slots) and slots[g.group] is not None and g.weight > 0:
                        row[slots[g.group]] = g.weight
                weights.append(row)
            o.data.calc_loop_triangles()
            tris += [[base + i for i in t.vertices] for t in o.data.loop_triangles]
            base += len(o.data.vertices)
        self.points = np.array(points).reshape(-1, 4)
        self.tris = np.array(tris, dtype=int).reshape(-1, 3)
        self.weights = np.zeros((len(points), len(self.names)))
        for i, row in enumerate(weights):
            for slot, w in row.items():
                self.weights[i, slot] = w
        total = self.weights.sum(1)
        self.free = total <= 0
        self.weights[~self.free] /= total[~self.free][:, None]
        self.rest = [np.array(rest_of(arm, n).inverted_safe()) for n in self.names]

    def posed(self):
        moves = np.array([np.array(now_of(self.arm, n)) @ r for n, r in zip(self.names, self.rest)])
        out = np.einsum("vb,bij,vj->vi", self.weights, moves, self.points)[:, :3]
        out[self.free] = self.points[self.free, :3]
        return out

    def share(self, bones):
        return self.weights[:, [i for i, n in enumerate(self.names) if n in bones]].sum(1)

    def grasp(self, name):
        """The middle of what a bone moves, in the axes of the bone, and how
        far it reaches from there; of the bone itself if it moves nothing."""
        mine = self.points[self.share(moved_by(self.arm, name)) > 0.5]
        if not len(mine):
            half = self.arm.data.bones[name].length / 2
            return Vector((0, half, 0)), half
        local = (np.array(rest_of(self.arm, name).inverted_safe()) @ mine.T).T[:, :3]
        lo, hi = local.min(0), local.max(0)
        scale = size(rest_of(self.arm, name))
        return Vector((lo + hi) / 2), float((hi - lo).max() / 2 * scale)


def target(arm, body, o, name, hold):
    """Where the hold puts an object, in the pose shown."""
    world = o.matrix_world
    axis = Vector(hold["axis"])
    turn = Matrix.Identity(3)
    if hold["aim"]:
        aim = Vector(hold["aim"]).normalized()
        turn = (world.to_3x3() @ axis).normalized().rotation_difference(aim).to_matrix()
    tip = (turn @ world.to_3x3() @ axis).normalized()
    turn = Matrix.Rotation(math.radians(hold["roll"]), 3, tip) @ turn
    middle, _ = body.grasp(name)
    place = now_of(arm, name) @ middle + Vector(hold["offset"])
    return Matrix.Translation(place) @ (turn @ world.to_3x3()).to_4x4()


def tie(arm, o, name, world):
    """Hangs an object from a bone so that it stands at `world` in this pose."""
    o.parent, o.parent_type, o.parent_bone = arm, "BONE", name
    o.matrix_parent_inverse = Matrix.Identity(4)
    tail = Matrix.Translation((0, arm.data.bones[name].length, 0))
    o.matrix_basis = (now_of(arm, name) @ tail).inverted_safe() @ world


def offset(arm, o, name):
    """The transform of the object under the node of its bone, as a glTF of
    the character has it."""
    place, turn, scale = (now_of(arm, name).inverted_safe() @ o.matrix_world @ Y_UP.inverted()).decompose()
    # Y, then X, then Z, with X within a quarter turn: how Godot has
    # rotation_degrees. Blender may give the other way to say the same turn.
    e = [math.degrees(a) for a in turn.to_euler("ZXY")]
    if abs(e[0]) > 90:
        e = [math.copysign(180, e[0]) - e[0], e[1] + 180, e[2] + 180]
    e = [(a + 180) % 360 - 180 for a in e]
    return {
        "bone": name,
        "position": list(place),
        "rotation_degrees": e,
        "quaternion": [turn.x, turn.y, turn.z, turn.w],
        "scale": list(scale),
    }


class Item:
    """What hangs from a bone, measured against the body pose by pose."""

    def __init__(self, arm, body, o, axis):
        self.arm, self.body, self.o = arm, body, o
        self.bone = o.parent_bone
        back = now_of(arm, self.bone).inverted_safe()
        points, faces = [], []
        for part in [o, *o.children_recursive]:
            if part.type != "MESH":
                continue
            local, base = back @ part.matrix_world, len(points)
            points += [local @ v.co for v in part.data.vertices]
            faces += [[base + i for i in p.vertices] for p in part.data.polygons]
        self.points = np.array([(*p, 1.0) for p in points]).reshape(-1, 4)
        self.tree = BVHTree.FromPolygons(points, faces) if faces else None
        self.origin = back @ o.matrix_world.translation
        self.tip = (back.to_3x3() @ o.matrix_world.to_3x3() @ Vector(axis)).normalized()
        self.hand = is_part(self.bone, "hand")
        # Not the control bones, such as ik_hand_r, which move no mesh.
        self.hands = [
            b.name
            for b in arm.data.bones
            if is_part(b.name, "hand") and b.name != self.bone and (body.share({b.name}) > 0.5).any()
        ] if self.hand else []
        self.grasps = {n: body.grasp(n) for n in [self.bone, *self.hands]}
        # The arm that carries it is meant to touch it.
        near = moved_by(arm, self.bone)
        above = arm.data.bones[self.bone].parent
        if above:
            near |= {above.name}
        apart = body.share(near) < 0.05
        self.others = body.tris[apart[body.tris].all(1)]
        self.shown = []

    def gap(self, name):
        """From the middle of a hand to the object, in metres."""
        at = now_of(self.arm, self.bone).inverted_safe() @ now_of(self.arm, name) @ self.grasps[name][0]
        d = self.tree.find_nearest(at)[3]
        return d * size(now_of(self.arm, self.bone))

    def look(self, frame, posed, ground):
        world = now_of(self.arm, self.bone)
        cut = 0
        lo, hi = self.points[:, :3].min(0), self.points[:, :3].max(0)
        back = np.array(world.inverted_safe())
        local = posed @ back[:3, :3].T + back[:3, 3]
        corners = local[self.others]
        close = self.others[(corners.max(1) >= lo).all(1) & (corners.min(1) <= hi).all(1)]
        if len(close):
            ids, faces = np.unique(close, return_inverse=True)
            tree = BVHTree.FromPolygons(local[ids].tolist(), faces.reshape(-1, 3).tolist())
            cut = len({a for a, _ in self.tree.overlap(tree)})
        self.shown.append({
            "frame": frame,
            "tip": list((world.to_3x3() @ self.tip).normalized()),
            "below": ground - float((np.array(world) @ self.points.T)[2].min()),
            "cut": cut,
            "gaps": {n: self.gap(n) for n in self.hands},
        })

    def result(self):
        middle, reach = self.grasps[self.bone]
        scale = size(now_of(self.arm, self.bone))
        return {
            "name": self.o.name,
            "hand": self.hand,
            "faces": len(self.tree_faces()) if self.tree else 0,
            "gap": self.gap(self.bone),
            "reach": reach,
            "origin": (self.origin - middle).length * scale,
            "others": {n: self.grasps[n][1] for n in self.hands},
            "offset": offset(self.arm, self.o, self.bone),
            "poses": self.shown,
        }

    def tree_faces(self):
        return [p for part in [self.o, *self.o.children_recursive] if part.type == "MESH" for p in part.data.polygons]
