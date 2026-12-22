//! End-to-end test of the `rig` tool on a small character built here. Needs
//! Blender installed, so it is ignored by default; see e2e.rs.

mod support;

use serde_json::{Value, json};
use support::Mcp;

impl Mcp {
    /// With the test character in the scene.
    fn start() -> Self {
        let mut mcp = Self::launch();
        mcp.ok("exec", json!({"code": CHARACTER}));
        mcp
    }

    /// Runs `rig` on the body and returns the data of that mesh.
    fn rig(&mut self, mut args: Value) -> (String, Value) {
        args["objects"] = json!(["Body"]);
        let (text, data) = self.ok("rig", args);
        (text, data["meshes"][0].clone())
    }

    fn refused(&mut self, mut args: Value, why: &str) {
        args["objects"] = json!(["Body"]);
        let (failed, text, _) = self.call("rig", args);
        assert!(failed && text.contains(why), "expected '{why}': {text}");
    }

    /// Runs a script of assertions.
    fn check(&mut self, code: &str) {
        self.ok(
            "exec",
            json!({"code": format!("{HELPERS}\n{code}"), "read_only": true}),
        );
    }

    fn damage(&mut self) {
        let code = format!(
            "MESH, ARM = 'Body', 'Rig'\nBONES = {{'neck': 'Neck', 'head': 'Head', 'left': 'LeftShoulder', 'right': 'RightShoulder'}}\n{}",
            include_str!("rig_damage.py")
        );
        self.ok("exec", json!({"code": code}));
    }
}

/// A column with a spine, a head and shoulders, and a clip that moves them.
/// Neck starts at z 1.0, Head at 1.2 and its end at 1.6.
const CHARACTER: &str = r#"
import math
for o in list(D.objects):
    D.objects.remove(o)
arm = D.objects.new("Rig", D.armatures.new("Rig"))
C.scene.collection.objects.link(arm)
C.view_layer.objects.active = arm
bpy.ops.object.mode_set(mode="EDIT")
for name, parent, head, tail in [
    ("Hips", None, (0, 0, 0), (0, 0, 0.5)),
    ("Spine", "Hips", (0, 0, 0.5), (0, 0, 1.0)),
    ("Neck", "Spine", (0, 0, 1.0), (0, 0, 1.2)),
    ("Head", "Neck", (0, 0, 1.2), (0, 0, 1.6)),
    ("HeadTop", "Head", (0, 0, 1.6), (0, 0, 1.7)),
    ("LeftShoulder", "Spine", (0.05, 0, 0.95), (0.3, 0, 0.95)),
    ("RightShoulder", "Spine", (-0.05, 0, 0.95), (-0.3, 0, 0.95)),
]:
    b = arm.data.edit_bones.new(name)
    b.head, b.tail = head, tail
    b.parent = arm.data.edit_bones[parent] if parent else None
bpy.ops.object.mode_set(mode="OBJECT")

SEGMENTS, RINGS = 16, 41
verts = [(0.15 * math.cos(a), 0.15 * math.sin(a), 1.6 * r / (RINGS - 1))
         for r in range(RINGS) for a in [2 * math.pi * s / SEGMENTS for s in range(SEGMENTS)]]
faces = [(r * SEGMENTS + s, r * SEGMENTS + (s + 1) % SEGMENTS,
          (r + 1) * SEGMENTS + (s + 1) % SEGMENTS, (r + 1) * SEGMENTS + s)
         for r in range(RINGS - 1) for s in range(SEGMENTS)]
me = D.meshes.new("Body")
me.from_pydata(verts, [], faces)
body = D.objects.new("Body", me)
C.scene.collection.objects.link(body)
body.parent = arm
body.modifiers.new("Armature", "ARMATURE").object = arm
chain = [("Hips", 0.25), ("Spine", 0.75), ("Neck", 1.1), ("Head", 1.4)]
for name in arm.data.bones.keys() + ["Mask"]:
    body.vertex_groups.new(name=name)
for v in me.vertices:
    z = v.co.z
    for (a, za), (b, zb) in zip(chain, chain[1:]):
        if za < z < zb:
            t = (z - za) / (zb - za)
            body.vertex_groups[a].add([v.index], 1 - t, "REPLACE")
            body.vertex_groups[b].add([v.index], t, "REPLACE")
            break
    else:
        body.vertex_groups["Hips" if z <= 0.25 else "Head"].add([v.index], 1.0, "REPLACE")
    body.vertex_groups["Mask"].add([v.index], 0.3, "REPLACE")

arm.animation_data_create().action = D.actions.new("Walk")
for name, axis, size in [("Spine", 0, 0.3), ("Head", 2, 0.4), ("LeftShoulder", 1, 0.5), ("RightShoulder", 1, 0.5)]:
    b = arm.pose.bones[name]
    b.rotation_mode = "XYZ"
    for i in range(5):
        b.rotation_euler[axis] = size * math.sin(i * math.pi / 2)
        b.keyframe_insert("rotation_euler", frame=1 + i * 6)
C.scene.frame_set(4)
"#;

const HELPERS: &str = r#"
def weights(o="Body"):
    o = D.objects[o]
    return [{o.vertex_groups[g.group].name: g.weight for g in v.groups if g.weight > 0} for v in o.data.vertices]
def bones(row):
    return {k: w for k, w in row.items() if k != "Mask"}
def near(a, b, eps=1e-5):
    return abs(a - b) <= eps
"#;

/// Everything above the middle of the neck.
fn head() -> Value {
    json!({"above": {"from": "Neck", "to": "Head", "at": 0.25, "direction": [0, 0, 1]}})
}

fn face() -> Value {
    json!({"above": {"from": "Head", "to": "HeadTop", "at": 0.15}})
}

#[test]
#[ignore = "needs Blender installed"]
fn a_spoiled_face_becomes_rigid_again() {
    let mut m = Mcp::start();
    let measure = json!({"action": "stretch", "select": face()});
    let (_, healthy) = m.rig(measure.clone());
    m.damage();
    let (text, spoiled) = m.rig(measure.clone());
    assert!(text.contains("Clip 'Walk'"), "{text}");
    let mean = |d: &Value| d["mean_change"].as_f64().unwrap();
    assert!(
        mean(&spoiled) > 0.02 && mean(&spoiled) > 3.0 * mean(&healthy),
        "{healthy}\n{spoiled}"
    );

    // The culprits are named.
    let (text, report) = m.rig(json!({"action": "report", "select": face()}));
    assert!(report["unweighted"].as_u64().unwrap() > 0, "{text}");
    let pulls: Vec<&str> = report["bones"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["name"].as_str())
        .collect();
    for bone in ["headfront", "LeftShoulder", "RightShoulder", "Neck"] {
        assert!(pulls.contains(&bone), "{text}");
    }
    assert!(text.contains("group 'Mask'"), "{text}");

    let (text, _) = m.rig(json!({"action": "merge", "bones": ["headfront"], "to": "Head"}));
    assert!(text.contains("Action 'Walk': 3 channels removed"), "{text}");
    m.rig(json!({"action": "deform", "bones": ["*Shoulder"], "enabled": false}));
    m.rig(json!({"action": "remove", "keep": ["Neck", "Head"], "to": "Head", "select": head()}));
    let mut soft = face();
    soft["above"]["at"] = json!(0.0);
    let (text, _) =
        m.rig(json!({"action": "assign", "to": "Head", "falloff": 0.15, "select": soft}));
    assert!(text.contains("changed"), "{text}");

    let (text, repaired) = m.rig(measure);
    assert!(
        (repaired["max"].as_f64().unwrap() - 1.0).abs() < 1e-4
            && (repaired["min"].as_f64().unwrap() - 1.0).abs() < 1e-4,
        "{text}"
    );
    m.check(
        r#"
arm, body = D.objects["Rig"], D.objects["Body"]
assert "headfront" not in arm.data.bones and "headfront" not in body.vertex_groups
assert not arm.data.bones["LeftShoulder"].use_deform and arm.data.bones["Head"].use_deform
assert "LeftShoulder" not in body.vertex_groups
for v, row in zip(body.data.vertices, weights()):
    assert near(row["Mask"], 0.3), "masks stay"
    assert near(sum(bones(row).values()), 1.0), (v.index, row)
    if v.co.z > 1.27:
        assert set(bones(row)) == {"Head"}, (v.co.z, row)
    if v.co.z > 1.06:
        assert set(bones(row)) <= {"Neck", "Head"}, (v.co.z, row)
"#,
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn stretch_agrees_with_blender_and_leaves_no_trace() {
    let mut m = Mcp::start();
    m.damage();
    m.ok(
        "exec",
        json!({"code": "D.objects['Rig'].animation_data.action = None\nD.objects['Rig'].pose.bones['Hips'].location.x = 0.2\nD.objects['Rig'].data.pose_position = 'REST'\nC.scene.frame_set(4)\nD.objects['Rig'].pose.bones['Spine'].rotation_euler.x = 7.0"}),
    );
    m.refused(json!({"action": "stretch"}), "name one in clip (Walk)");
    m.refused(json!({"action": "stretch", "clip": "Run"}), "Walk");
    let (_, d) = m.rig(json!({"action": "stretch", "clip": "Walk", "samples": 1}));
    m.check(
        r#"
arm = D.objects["Rig"]
assert arm.animation_data.action is None and arm.data.pose_position == "REST"
assert C.scene.frame_current == 4
assert near(arm.pose.bones["Spine"].rotation_euler.x, 7.0) and near(arm.pose.bones["Hips"].location.x, 0.2)
"#,
    );
    // The same frame, deformed by Blender itself.
    let (min, max) = (d["min"].as_f64().unwrap(), d["max"].as_f64().unwrap());
    let (_, d7) = {
        m.ok("exec", json!({"code": "D.objects['Rig'].pose.bones['Hips'].location.x = 0\nD.objects['Rig'].data.pose_position = 'POSE'\nD.actions['Walk'].use_frame_range = True\nD.actions['Walk'].frame_start = 7\nD.actions['Walk'].frame_end = 8"}));
        m.rig(json!({"action": "stretch", "clip": "Walk", "samples": 1}))
    };
    let (min7, max7) = (d7["min"].as_f64().unwrap(), d7["max"].as_f64().unwrap());
    assert!(max7 > max + 0.01, "{max7} {max}");
    m.ok("exec", json!({"code": format!(r#"
arm, body = D.objects["Rig"], D.objects["Body"]
arm.animation_data.action = D.actions["Walk"]
for frame, low, high in [(1, {min}, {max}), (7, {min7}, {max7})]:
    C.scene.frame_set(frame)
    posed = body.evaluated_get(C.evaluated_depsgraph_get()).data.vertices
    rest = body.data.vertices
    ratios = [(posed[a].co - posed[b].co).length / (rest[a].co - rest[b].co).length for a, b in (e.vertices for e in body.data.edges)]
    assert abs(min(ratios) - low) < 1e-3 and abs(max(ratios) - high) < 1e-3, (frame, min(ratios), low, max(ratios), high)
"#)}));
}

#[test]
#[ignore = "needs Blender installed"]
fn weight_edits_report_undo_and_refuse() {
    let mut m = Mcp::start();
    m.ok(
        "exec",
        json!({"code": r#"
g = D.objects["Body"].vertex_groups
g["Spine"].add([0], 0.4, "REPLACE")
g["Neck"].add([0], 0.2, "REPLACE")
g["Head"].add([0], 0.1, "REPLACE")
g["Hips"].remove([1])
"#}),
    );
    let (_, d) = m.rig(json!({"max_influences": 3}));
    assert_eq!(
        (&d["unweighted"], &d["not_normalized"], &d["over_limit"]),
        (&json!(1), &json!(1), &json!(1)),
        "{d}"
    );

    // A dry run says the same as the edit, and changes nothing.
    let limit = json!({"action": "limit", "max_influences": 2, "select": {"indices": [0]}});
    let mut dry = limit.clone();
    dry["dry_run"] = json!(true);
    let (text, planned) = m.rig(dry);
    assert!(text.contains("dry run"), "{text}");
    m.check("assert len(bones(weights()[0])) == 4");
    let (_, done) = m.rig(limit);
    assert_eq!(planned, done);
    m.check("r = bones(weights()[0])\nassert set(r) == {'Hips', 'Spine'} and near(r['Hips'], 1 / 1.4), r");
    m.ok("undo", json!({}));
    m.check("assert len(bones(weights()[0])) == 4");
    let (text, d) = m.rig(json!({"action": "normalize"}));
    assert!(
        d["changed"] == 1 && text.contains("1 vertices have no weight"),
        "{text}"
    );
    let (_, d) = m.rig(json!({"action": "assign", "to": "Hips", "select": {"unweighted": true}}));
    assert_eq!(d["changed"], 1);
    m.check(
        "w = weights()\nassert bones(w[1]) == {'Hips': 1.0} and near(sum(bones(w[0]).values()), 1)",
    );

    // Part of the weight, and the rest shared as before.
    m.rig(json!({"action": "assign", "to": "HeadTop", "weight": 0.5, "select": {"bones": ["Head"], "min_weight": 0.999}}));
    m.check(
        "assert all(near(r['HeadTop'], 0.5) and near(r['Head'], 0.5) for r in weights()[-16:])",
    );

    m.refused(
        json!({"action": "assign", "to": "Nose"}),
        "no bone named 'Nose'",
    );
    m.refused(json!({"action": "remove"}), "remove needs bones");
    m.refused(
        json!({"action": "remove", "bones": ["Head"], "weight": 0.5}),
        "weight is for assign",
    );
    m.refused(json!({"select": {"min_weight": 0.5}}), "needs select.bones");
    m.refused(
        json!({"action": "remove", "bones": ["Hips"]}),
        "no deforming ancestor",
    );
    m.refused(
        json!({"action": "assign", "to": "Head", "falloff": 0.1}),
        "falloff needs select.above",
    );
    m.refused(
        json!({"action": "merge", "bones": ["Head"], "to": "Head"}),
        "into itself",
    );
    m.refused(
        json!({"action": "limit", "select": {"indices": [99999]}}),
        "does not exist",
    );
    m.ok(
        "exec",
        json!({"code": "D.objects['Body'].vertex_groups['Head'].lock_weight = True"}),
    );
    m.refused(json!({"action": "remove", "bones": ["Head"]}), "is locked");
    let (failed, text, _) = m.call(
        "rig",
        json!({"objects": ["Rig"], "action": "report", "wieght": 1}),
    );
    assert!(failed && text.contains("wieght"), "{text}");
}

#[test]
#[ignore = "needs Blender installed"]
fn a_twin_with_the_same_bones_is_measured_in_place() {
    let mut m = Mcp::start();
    let head = |m: &mut Mcp, name: &str| {
        let (_, d) = m.ok("rig", json!({"objects": ["Rig", name], "select": face()}));
        d["meshes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x["selected"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    let alone = head(&mut m, "Body")[0];
    m.ok(
        "exec",
        json!({"code": r#"
twin = D.objects["Rig"].copy()
twin.name, twin.location.z = "Twin", 5
C.scene.collection.objects.link(twin)
body = D.objects["Body"].copy()
body.data = body.data.copy()
body.name, body.parent = "TwinBody", twin
body.modifiers[0].object = twin
C.scene.collection.objects.link(body)
C.view_layer.update()
"#}),
    );
    assert_eq!(head(&mut m, "TwinBody"), [alone, alone]);
}

#[test]
#[ignore = "needs Blender installed"]
fn merge_keeps_children_and_attachments() {
    let mut m = Mcp::start();
    m.ok(
        "exec",
        json!({"code": r#"
arm = D.objects["Rig"]
hat = D.objects.new("Hat", None)
C.scene.collection.objects.link(hat)
hat.parent, hat.parent_type, hat.parent_bone = arm, "BONE", "Neck"
hat.location = (0.1, 0.2, 0.3)
arm.pose.bones["Head"].constraints.new("COPY_ROTATION").target = arm
arm.pose.bones["Head"].constraints[0].subtarget = "Neck"
# Another armature with its own clip and a bone of the same name.
other = D.objects.new("Other", arm.data.copy())
C.scene.collection.objects.link(other)
C.view_layer.update()
other.animation_data_create().action = D.actions.new("OtherWalk")
other.pose.bones["Neck"].keyframe_insert("location", frame=1)
arm.pose.bones["Neck"].keyframe_insert("location", frame=1)
loose = D.actions.new("Loose")
other.animation_data.action = loose
other.pose.bones["Neck"].keyframe_insert("location", frame=1)
other.animation_data.action = D.actions["OtherWalk"]
C.view_layer.update()
hat["was"] = [x for r in hat.matrix_world for x in r]
"#}),
    );
    let (text, _) =
        m.rig(json!({"action": "merge", "bones": ["Neck"], "to": "Spine", "dry_run": true}));
    assert!(text.contains("Would merge 'Neck' into 'Spine'"), "{text}");
    m.check("assert 'Neck' in D.objects['Rig'].data.bones and 'Neck' in D.objects['Body'].vertex_groups");
    let (text, _) = m.rig(json!({"action": "merge", "bones": ["Neck"], "to": "Spine"}));
    for said in [
        "Bone 'Head' now hangs from 'Spine'",
        "Object 'Hat' is now attached to 'Spine'",
        "Constraint 'Copy Rotation' of bone 'Head' of 'Rig'",
        "Action 'Walk': 3 channels removed",
        "Action 'OtherWalk': 3 channels kept",
        "Action 'Loose': 3 channels kept, nothing plays it",
    ] {
        assert!(text.contains(said), "missing '{said}': {text}");
    }
    m.check(
        r#"
arm, hat = D.objects["Rig"], D.objects["Hat"]
assert "Neck" not in arm.data.bones and "Neck" in D.objects["Other"].data.bones
assert arm.data.bones["Head"].parent.name == "Spine" and near(arm.data.bones["Head"].head_local.z, 1.2)
assert hat.parent_bone == "Spine"
assert all(near(a, b, 1e-4) for a, b in zip(hat["was"], [x for r in hat.matrix_world for x in r])), hat.matrix_world
assert all(near(sum(bones(r).values()), 1) for r in weights())
assert C.mode == "OBJECT"
"#,
    );
    // Merging a parent into its child moves the child up.
    m.rig(json!({"action": "merge", "bones": ["Hips"], "to": "Spine"}));
    m.check("assert D.objects['Rig'].data.bones['Spine'].parent is None");
}

#[test]
#[ignore = "needs Blender installed"]
fn transfer_and_deform_switches() {
    let mut m = Mcp::start();
    m.ok(
        "exec",
        json!({"code": r#"
body = D.objects["Body"]
good = body.copy()
good.data = body.data.copy()
good.name = "Good"
C.scene.collection.objects.link(good)
for v in body.data.vertices:
    if v.co.z > 1.0:
        for g in list(v.groups):
            if body.vertex_groups[g.group].name != "Mask":
                body.vertex_groups[g.group].remove([v.index])
"#}),
    );
    let (text, d) = m.rig(json!({"action": "transfer", "source": "Good"}));
    assert!(d["changed"].as_u64().unwrap() > 200, "{text}");
    m.check(
        "for a, b in zip(weights('Body'), weights('Good')):\n    assert all(near(a.get(k, 0), b.get(k, 0), 1e-3) for k in {*a, *b}), (a, b)",
    );
    m.refused(
        json!({"action": "transfer", "source": "Body"}),
        "its own source",
    );

    // deform reaches every mesh of the armature, named or not.
    let (_, data) = m.ok(
        "rig",
        json!({"objects": ["Body"], "action": "deform", "bones": ["Head"], "enabled": false}),
    );
    assert_eq!(data["meshes"].as_array().unwrap().len(), 2, "{data}");
    assert!(
        data["meshes"][0]["notes"][0]
            .as_str()
            .unwrap()
            .contains("went to 'Neck'"),
        "{data}"
    );
    m.check("assert all('Head' not in r and near(sum(bones(r).values()), 1) for n in ('Body', 'Good') for r in weights(n))");
    m.refused(json!({"action": "assign", "to": "Head"}), "does not deform");
    let (text, _) = m.rig(json!({"action": "deform", "bones": ["Head"], "enabled": true}));
    assert!(text.contains("no weight yet"), "{text}");
    m.rig(json!({"action": "assign", "to": "Head", "select": face()}));
}

/// Two flat hands in a T-pose, thumbs to the front, with a body and gloves of
/// another scale. The bone of a hand is 0.1 long; its fingers reach 2.0.
const HANDS: &str = r#"
import math
for o in list(D.objects):
    D.objects.remove(o)
arm = D.objects.new("Rig", D.armatures.new("Rig"))
C.scene.collection.objects.link(arm)
C.view_layer.objects.active = arm
bpy.ops.object.mode_set(mode="EDIT")
for side, s in (("Left", 1), ("Right", -1)):
    last = None
    for name, a, b in (("Arm", 0.2, 0.5), ("Hand", 0.5, 0.6), ("HandMiddle4", 0.65, 0.7)):
        bone = arm.data.edit_bones.new(side + name)
        bone.head, bone.tail, bone.parent = (s * a, 0, 1), (s * b, 0, 1), last
        last = bone
bpy.ops.object.mode_set(mode="OBJECT")

def skin(name, thick, scale):
    verts, faces = [], []
    for s in (1, -1):
        base = len(verts)
        for i in range(31):
            for y, z in ((-1, -1), (0, -1), (1, -1), (1, 1), (0, 1), (-1, 1)):
                verts.append((s * (0.4 + 0.01 * i) / scale, 0.05 * y / scale, (1 + thick * z) / scale))
        faces += [(base + i * 6 + k, base + i * 6 + (k + 1) % 6, base + i * 6 + 6 + (k + 1) % 6, base + i * 6 + 6 + k)
                  for i in range(30) for k in range(6)]
    me = D.meshes.new(name)
    me.from_pydata(verts, [], faces)
    o = D.objects.new(name, me)
    C.scene.collection.objects.link(o)
    o.scale = (scale,) * 3
    o.modifiers.new("Armature", "ARMATURE").object = arm
    for v in me.vertices:
        x = abs(v.co.x) * scale
        bone = "Arm" if x < 0.495 else "Hand" if x < 0.655 else "HandMiddle4"
        g = ("Left" if v.co.x > 0 else "Right") + bone
        (o.vertex_groups.get(g) or o.vertex_groups.new(name=g)).add([v.index], 1.0, "REPLACE")
        if v.co.y < -0.01 / scale:
            (o.vertex_groups.get("Thumb") or o.vertex_groups.new(name="Thumb")).add([v.index], 0.9, "REPLACE")
    o["rest"] = [c for v in me.vertices for c in v.co]
skin("Body", 0.01, 1.0)
skin("Gloves", 0.015, 0.01)
C.view_layer.update()
"#;

const PLACES: &str = r#"
from mathutils import Vector
def places(name, rest=False):
    o = D.objects[name]
    co = [Vector(o["rest"][i:i + 3]) for i in range(0, len(o["rest"]), 3)] if rest else [v.co for v in o.data.vertices]
    return [o.matrix_world @ c for c in co]
"#;

#[test]
#[ignore = "needs Blender installed"]
fn curl_closes_hands_without_finger_bones() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": HANDS}));
    let curl = json!({"objects": ["Rig"], "action": "curl", "bones": ["*Hand"]});
    let still = format!(
        "{PLACES}\nassert all((a - b).length < 1e-6 for n in ('Body', 'Gloves') for a, b in zip(places(n), places(n, True)))"
    );

    let mut dry = curl.clone();
    dry["dry_run"] = json!(true);
    let (text, planned) = m.ok("rig", dry);
    assert!(
        text.contains("dry run") && text.contains("LeftHand: its vertices go from 0 to 2 times"),
        "{text}"
    );
    m.check(&still);
    let (_, done) = m.ok("rig", curl.clone());
    assert_eq!(planned["meshes"], done["meshes"]);
    let hands = done["meshes"][0]["hands"].as_array().unwrap();
    assert_eq!(hands.len(), 2, "{done}");
    // Nothing tears, and both hands do the same.
    assert_eq!(hands[0]["moved"], hands[1]["moved"]);
    assert!(hands[0]["max"].as_f64().unwrap() < 1.6, "{done}");
    m.check(
        &format!(
            r#"{PLACES}
for name in ("Body", "Gloves"):
    old, new = places(name, True), places(name)
    half = len(old) // 2
    for a, b in zip(old, new):
        assert (abs(a.x) > 0.5551) == ((a - b).length > 1e-5), (name, a, b)
    for a, b in zip(new[:half], new[half:]):
        assert (Vector((-a.x, a.y, a.z)) - b).length < 1e-5, (name, a, b)
    # The last ring has turned by the whole angle: its palm side faces the wrist.
    turn = (new[half - 6] - new[half - 1]).normalized()
    angle = math.radians(125)
    assert (turn - Vector((-math.sin(angle), 0, -math.cos(angle)))).length < 1e-3, turn
    assert new[half - 1].z < 0.96
# The gloves stay as far from the hands as they were.
assert all(near((a - b).length, 0.005, 1e-4) for a, b in zip(places("Body"), places("Gloves")))
assert all(len(row) <= 2 and 1.0 in row.values() for row in weights())
"#
        )
        .replacen('\n', "\nimport math\n", 1),
    );
    m.ok("undo", json!({}));
    m.check(&still);

    // The thumb side stays, and the tilted start comes earlier on the other.
    let mut some = curl.clone();
    some["curl"] =
        json!({"keep_group": "Thumb", "start_tilt": 30, "toward": [0, 1, 0], "start": 1, "end": 2});
    let (text, _) = m.ok("rig", some);
    assert!(text.contains("kept still"), "{text}");
    m.check(&format!(
        r#"{PLACES}
first = {{}}
for a, b in zip(places("Body", True), places("Body")):
    if (a - b).length > 1e-6:
        key = (a.x > 0, round(a.y, 2))
        first[key] = min(first.get(key, 9), abs(a.x))
assert set(first) == {{(s, y) for s in (True, False) for y in (0.0, 0.05)}}, first
for s in (True, False):
    assert first[s, 0.05] < 0.6 < first[s, 0.0] < 0.63, first
"#
    ));
    m.ok("undo", json!({}));

    // A region of one mesh that stays, and one that is all that bends.
    let front = json!({"bounds": [[-9, -9, -9], [9, -0.01, 9]]});
    let (_, kept) = m.ok("rig", json!({"objects": ["Body"], "action": "curl", "bones": ["LeftHand"], "curl": {"keep": front}, "dry_run": true}));
    let (_, only) = m.ok("rig", json!({"objects": ["Body"], "action": "curl", "bones": ["LeftHand"], "select": front, "dry_run": true}));
    let of = |d: &Value, k: &str| d["meshes"][0]["hands"][0][k].as_u64().unwrap();
    assert_eq!(of(&kept, "kept"), of(&only, "vertices"));
    assert_eq!(of(&kept, "moved"), 2 * of(&only, "moved"));

    for (args, why) in [
        (json!({}), "needs bones"),
        (json!({"bones": ["LeftHand*"]}), "hangs from 'LeftHand'"),
        (
            json!({"bones": ["LeftHand"], "curl": {"start": 3}}),
            "from 0 to 2",
        ),
        (
            json!({"bones": ["LeftHand"], "curl": {"start": 1, "end": 0.5}}),
            "beyond curl.start",
        ),
        (
            json!({"bones": ["LeftHand"], "curl": {"direction": [1, 0, 0]}}),
            "runs along",
        ),
        (
            json!({"bones": ["LeftHand"], "curl": {"start_tilt": 20}}),
            "need curl.toward",
        ),
        (
            json!({"bones": ["LeftHand"], "curl": {"end_tilt": 20, "toward": [0, 0, 1]}}),
            "to one side",
        ),
        (
            json!({"bones": ["LeftHand"], "curl": {"keep_group": "Tumb"}}),
            "named 'Tumb'",
        ),
        (json!({"action": "report", "curl": {}}), "action=curl only"),
    ] {
        let mut call = json!({"action": "curl"});
        for (k, v) in args.as_object().unwrap() {
            call[k] = v.clone();
        }
        m.refused(call, why);
    }
    m.ok(
        "exec",
        json!({"code": "D.objects['Body'].shape_key_add(name='Basis')"}),
    );
    m.refused(
        json!({"action": "curl", "bones": ["LeftHand"]}),
        "shape keys",
    );
}
