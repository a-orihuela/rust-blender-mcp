# Spoils the skin weights of a head on purpose, the way automatic rigging
# tends to: cheeks and chin pulled by the shoulders and the neck, an extra
# animated bone that owns part of the face, and a few vertices without weight.
# The geometry is not touched and the result is always the same.
#
# Runs in Blender after a prelude that defines
#   MESH, ARM: object names
#   BONES: {"neck": ..., "head": ..., "left": ..., "right": ...} (the shoulders)
import math

mesh, arm = D.objects[MESH], D.objects[ARM]
rest = {k: arm.matrix_world @ arm.data.bones[n].head_local for k, n in BONES.items()}
base, height = rest["neck"].z, 3.0 * (rest["head"].z - rest["neck"].z)

# The extra bone, child of the head, that opens and closes during every clip.
C.view_layer.objects.active = arm
bpy.ops.object.mode_set(mode="EDIT")
bones = arm.data.edit_bones
head = bones[BONES["head"]]
extra = bones.new("headfront")
extra.parent = head
extra.head = head.head
extra.tail = head.head + (head.tail - head.head) * 0.5
bpy.ops.object.mode_set(mode="OBJECT")
arm.pose.bones["headfront"].rotation_mode = "XYZ"
if arm.animation_data is None:
    arm.animation_data_create()
for action in D.actions:
    arm.animation_data.action = action
    first, last = action.frame_range
    for i in range(9):
        arm.pose.bones["headfront"].rotation_euler.x = 0.25 * math.sin(i * math.pi / 2)
        arm.pose.bones["headfront"].keyframe_insert("rotation_euler", frame=first + (last - first) * i / 8)

groups = mesh.vertex_groups
for name in ["headfront", *BONES.values()]:
    if name not in groups:
        groups.new(name=name)
index = {k: groups[n].index for k, n in BONES.items()}
index["extra"] = groups["headfront"].index
spoiled = 0
for v in mesh.data.vertices:
    p = mesh.matrix_world @ v.co
    t = (p.z - base) / height
    if not 0.2 < t < 1.0 or p.y > rest["head"].y:
        continue
    old = {g.group: g.weight for g in v.groups if groups[g.group].name in arm.data.bones}
    # Only what belongs to the head: armour at the same height stays as it is.
    if old.get(index["head"], 0.0) < 0.5:
        continue
    spoiled += 1
    if spoiled % 40 == 0:
        for g in old:
            groups[g].remove([v.index])
        continue
    # Strongest at the jaw, nothing at the top.
    pull = (1.0 - t) * 0.9
    side = "left" if p.x > rest["head"].x else "right"
    share = {index[side]: pull * 0.55, index["neck"]: pull * 0.2, index["extra"]: pull * 0.25}
    for g in {*old, *share}:
        groups[g].add([v.index], old.get(g, 0.0) * (1.0 - pull) + share.get(g, 0.0), "REPLACE")
C.view_layer.update()
spoiled
