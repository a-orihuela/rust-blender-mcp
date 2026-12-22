//! End-to-end tests of the actions of `rig` that make bones and bind meshes.
//! They need Blender installed, so they are ignored by default; see e2e.rs.

mod support;

use serde_json::{Value, json};
use support::Mcp;

impl Mcp {
    fn start(code: &str) -> Self {
        let mut mcp = Self::launch();
        mcp.ok(
            "exec",
            json!({"code": format!("for o in list(D.objects):\n    D.objects.remove(o)\n{code}")}),
        );
        mcp
    }

    fn check(&mut self, code: &str) {
        self.ok(
            "exec",
            json!({"code": format!("{HELPERS}\n{code}"), "read_only": true}),
        );
    }

    fn refused(&mut self, args: Value, why: &str) {
        let (failed, text, _) = self.call("rig", args);
        assert!(failed && text.contains(why), "expected '{why}': {text}");
    }
}

const HELPERS: &str = r#"
from mathutils import Vector
def close(a, b, eps=1e-5):
    return (Vector(a) - Vector(b)).length < eps
def bone(name, arm="Rig"):
    arm = D.objects[arm]
    b = arm.data.bones[name]
    return arm.matrix_world @ b.head_local, arm.matrix_world @ b.tail_local
def weights(o):
    o = D.objects[o]
    return [{o.vertex_groups[g.group].name: g.weight for g in v.groups if g.weight > 0} for v in o.data.vertices]
def posed(o):
    o = D.objects[o].evaluated_get(C.evaluated_depsgraph_get())
    return [o.matrix_world @ v.co for v in o.data.vertices]
"#;

/// A trunk with two halves and, in any order, what hangs from it.
fn trunk() -> Value {
    json!([
        {"name": "Hand", "parent": "Upper", "head": [0.3, 0, 1.5], "tail": [0.6, 0, 1.5], "deform": false},
        {"name": "Upper", "parent": "Lower", "tail": [0, 0, 2]},
        {"name": "Lower", "head": [0, 0, 0], "tail": [0, 0, 1]},
    ])
}

/// A column from z 0 to 2, moved, turned, scaled and hung from an empty: none
/// of it may show after binding.
const COLUMN: &str = r#"
import math
SEGMENTS, RINGS = 12, 21
def column(name):
    verts = [(0.2 * math.cos(a), 0.2 * math.sin(a), 2 * r / (RINGS - 1))
             for r in range(RINGS) for a in [2 * math.pi * s / SEGMENTS for s in range(SEGMENTS)]]
    faces = [(r * SEGMENTS + s, r * SEGMENTS + (s + 1) % SEGMENTS,
              (r + 1) * SEGMENTS + (s + 1) % SEGMENTS, (r + 1) * SEGMENTS + s)
             for r in range(RINGS - 1) for s in range(SEGMENTS)]
    faces += [tuple(reversed(range(SEGMENTS))), tuple(range((RINGS - 1) * SEGMENTS, RINGS * SEGMENTS))]
    me = D.meshes.new(name)
    me.from_pydata(verts, [], faces)
    o = D.objects.new(name, me)
    C.scene.collection.objects.link(o)
    return o
body = column("Body")
holder = D.objects.new("Holder", None)
C.scene.collection.objects.link(holder)
holder.location, holder.rotation_euler, holder.scale = (1, 2, 3), (0.3, 0, 0.5), (2, 2, 2)
C.view_layer.update()
from mathutils import Matrix
body.data.transform((Matrix.Translation((0, 0, 1)) @ Matrix.Scale(0.5, 4)).inverted())
body.parent = holder
body.matrix_world = Matrix.Translation((0, 0, 1)) @ Matrix.Scale(0.5, 4)
D.meshes.new("Spare")
C.view_layer.update()
"#;

#[test]
#[ignore = "needs Blender installed"]
fn create_makes_the_bones_it_is_told() {
    let mut m = Mcp::start("");
    let call = json!({"action": "create", "armature": "Rig", "new_bones": trunk()});
    let mut dry = call.clone();
    dry["dry_run"] = json!(true);
    let (text, planned) = m.ok("rig", dry);
    assert!(
        text.contains("Would create armature 'Rig', 3 bones"),
        "{text}"
    );
    m.check("assert not D.objects and not D.armatures");

    let (text, done) = m.ok("rig", call.clone());
    assert_eq!(planned["bones"], done["bones"]);
    assert!(
        text.contains("Upper: ") && text.contains("connected to Lower"),
        "{text}"
    );
    m.check(
        r#"
arm = D.objects["Rig"]
assert C.mode == "OBJECT" and arm.name in C.view_layer.objects
assert arm.data.name == "Rig" and arm.matrix_world.is_identity
b = arm.data.bones
assert {x.name: x.parent and x.parent.name for x in b} == {"Lower": None, "Upper": "Lower", "Hand": "Upper"}
assert {x.name: x.use_connect for x in b} == {"Lower": False, "Upper": True, "Hand": False}
assert {x.name: x.use_deform for x in b} == {"Lower": True, "Upper": True, "Hand": False}
for name, head, tail in [("Lower", (0, 0, 0), (0, 0, 1)), ("Upper", (0, 0, 1), (0, 0, 2)), ("Hand", (0.3, 0, 1.5), (0.6, 0, 1.5))]:
    assert close(bone(name)[0], head) and close(bone(name)[1], tail), (name, bone(name))
"#,
    );
    m.refused(call, "already an object named 'Rig'");
    m.ok("undo", json!({}));
    m.check("assert not D.objects");

    for (args, why) in [
        (json!({"new_bones": trunk()}), "need armature"),
        (json!({"armature": "Rig"}), "need new_bones"),
        (
            json!({"armature": "Rig", "new_bones": trunk(), "objects": ["Rig"]}),
            "takes no objects",
        ),
        (
            json!({"armature": "Rig", "new_bones": [{"name": "A", "head": [0, 0, 0], "tail": [0, 0, 1], "parent": "B"}]}),
            "neither a new bone",
        ),
        (
            json!({"armature": "Rig", "new_bones": trunk(), "to": "Lower"}),
            "to is for",
        ),
    ] {
        let mut call = json!({"action": "create"});
        for (k, v) in args.as_object().unwrap() {
            call[k] = v.clone();
        }
        m.refused(call, why);
    }
    m.refused(
        json!({"action": "report", "objects": ["Rig"], "new_bones": trunk()}),
        "for create and add_bones",
    );
    m.check("assert not D.objects");
}

#[test]
#[ignore = "needs Blender installed"]
fn add_bones_places_them_in_the_world() {
    let mut m = Mcp::start(COLUMN);
    m.ok(
        "rig",
        json!({"action": "create", "armature": "Rig", "new_bones": trunk()}),
    );
    // Neither the place, the turn nor the size of the armature is that of the world.
    m.ok(
        "exec",
        json!({"code": "arm = D.objects['Rig']\narm.location, arm.rotation_euler, arm.scale = (3, 1, 0), (0, 0, 1.2), (0.5, 0.5, 0.5)\nD.objects['Body'].modifiers.new('Armature', 'ARMATURE').object = arm\nC.view_layer.objects.active = D.objects['Holder']\nD.objects['Holder'].select_set(True)"}),
    );
    let new = json!([
        {"name": "Tip", "parent": "Thumb", "tail": [3, 1, 2]},
        {"name": "Thumb", "parent": "Upper", "head": [3, 1, 1.2], "tail": [3.2, 1, 1.5]},
    ]);
    // Through the mesh that is bound to it.
    let (text, _) = m.ok(
        "rig",
        json!({"action": "add_bones", "objects": ["Body"], "new_bones": new}),
    );
    assert!(
        text.contains("Added to 'Rig', 2 bones") && text.contains("no weight yet"),
        "{text}"
    );
    m.check(
        r#"
b = D.objects["Rig"].data.bones
assert len(b) == 5 and b["Tip"].parent == b["Thumb"] and b["Thumb"].parent == b["Upper"]
assert b["Tip"].use_connect and not b["Thumb"].use_connect
assert close(bone("Thumb")[0], (3, 1, 1.2)) and close(bone("Thumb")[1], (3.2, 1, 1.5)), bone("Thumb")
assert close(bone("Tip")[0], (3.2, 1, 1.5)) and close(bone("Tip")[1], (3, 1, 2)), bone("Tip")
assert close(b["Upper"].tail_local, (0, 0, 2)), "the bones it had stay"
assert C.view_layer.objects.active.name == "Holder" and [o.name for o in C.selected_objects] == ["Holder"]
"#,
    );
    m.refused(
        json!({"action": "add_bones", "objects": ["Rig"], "new_bones": new}),
        "already a bone named 'Tip'",
    );
    m.refused(
        json!({"action": "add_bones", "objects": ["Holder"], "new_bones": new}),
        "neither an armature",
    );
    m.ok("undo", json!({}));
    m.check("assert len(D.objects['Rig'].data.bones) == 3");

    // A mask with the name of a new bone turns into its weight: that is told.
    m.ok(
        "exec",
        json!({"code": "D.objects['Body'].vertex_groups.new(name='Thumb').add([0], 0.3, 'REPLACE')"}),
    );
    let (text, _) = m.ok(
        "rig",
        json!({"action": "add_bones", "objects": ["Rig"], "new_bones": new, "dry_run": true}),
    );
    assert!(
        text.contains("'Body' already has a vertex group 'Thumb'")
            && !text.contains("no weight yet"),
        "{text}"
    );
    m.check("assert len(D.objects['Rig'].data.bones) == 3");
}

#[test]
#[ignore = "needs Blender installed"]
fn bind_weighs_by_distance_or_to_one_bone() {
    let mut m = Mcp::start(COLUMN);
    m.ok(
        "rig",
        json!({"action": "create", "armature": "Rig", "new_bones": trunk()}),
    );
    m.ok(
        "exec",
        json!({"code": "body = D.objects['Body']\nbody['before'] = [c for v in body.data.vertices for c in body.matrix_world @ v.co]\nD.objects['Rig'].scale = (0.5, 0.5, 0.5)\nfrom mathutils import Matrix\nD.objects['Rig'].data.transform(Matrix.Scale(2, 4))\nmask = body.vertex_groups.new(name='Mask')\nmask.add([0, 1], 0.3, 'REPLACE')"}),
    );
    let still = r#"
was = D.objects["Body"]["before"]
assert all(close(p, was[i * 3:i * 3 + 3]) for i, p in enumerate(posed("Body")))
"#;
    let auto = json!({"action": "bind", "objects": ["Body"], "armature": "Rig"});
    let (text, done) = m.ok("rig", auto.clone());
    assert!(
        text.contains("hung from 'Holder', now from 'Rig'"),
        "{text}"
    );
    assert_eq!(done["meshes"][0]["changed"], done["meshes"][0]["vertices"]);
    m.check(still);
    m.check(
        r#"
body = D.objects["Body"]
assert body.parent.name == "Rig" and [x.object.name for x in body.modifiers if x.type == "ARMATURE"] == ["Rig"]
assert "Hand" not in body.vertex_groups, "it does not deform"
for p, row in zip(posed("Body"), weights("Body")):
    mask = row.pop("Mask", None)
    assert abs(sum(row.values()) - 1) < 1e-4, row
    if p.z < 0.5:
        assert row.get("Lower", 0) > 0.8, (p, row)
    if p.z > 1.5:
        assert row.get("Upper", 0) > 0.8, (p, row)
assert abs(weights("Body")[0]["Mask"] - 0.3) < 1e-6
"#,
    );
    // It follows the bones: the top swings and the base stays.
    m.ok(
        "exec",
        json!({"code": "b = D.objects['Rig'].pose.bones['Upper']\nb.rotation_mode = 'XYZ'\nb.rotation_euler = (1.0, 0, 0)"}),
    );
    m.check(
        r#"
was = D.objects["Body"]["before"]
moved = [(Vector(was[i * 3:i * 3 + 3]) - p).length for i, p in enumerate(posed("Body"))]
assert min(moved[-12:]) > 0.5 and max(moved[:12]) < 0.1, (moved[:12], moved[-12:])
"#,
    );
    m.ok(
        "exec",
        json!({"code": "D.objects['Rig'].pose.bones['Upper'].rotation_euler = (0, 0, 0)"}),
    );

    // Again, and to one bone: only when told that the weights go.
    m.refused(auto.clone(), "already bound to 'Rig'");
    let rigid = json!({"action": "bind", "objects": ["Body"], "armature": "Rig", "to": "Upper", "replace": true});
    let mut dry = rigid.clone();
    dry["dry_run"] = json!(true);
    let (_, planned) = m.ok("rig", dry);
    m.check("assert any('Lower' in row for row in weights('Body'))");
    let (_, done) = m.ok("rig", rigid);
    assert_eq!(planned["meshes"], done["meshes"]);
    m.check(still);
    m.check(
        r#"
for row in weights("Body"):
    row.pop("Mask", None)
    assert row == {"Upper": 1.0}, row
assert len(D.objects["Body"].modifiers) == 1
"#,
    );
    m.ok("undo", json!({}));
    m.check("assert any('Lower' in row for row in weights('Body'))");

    for (args, why) in [
        (json!({"armature": "Rig", "to": "Hand"}), "does not deform"),
        (json!({"armature": "Rig", "to": "Uper"}), "no bone named"),
        (json!({"armature": "Holder"}), "not an armature"),
        (json!({}), "need armature"),
        (json!({"armature": "Rig", "select": {}}), "take no select"),
        (
            json!({"armature": "Rig", "objects": ["Holder"]}),
            "not a mesh",
        ),
    ] {
        let mut call = json!({"action": "bind", "objects": ["Body"]});
        for (k, v) in args.as_object().unwrap() {
            call[k] = v.clone();
        }
        m.refused(call, why);
    }
}

#[test]
#[ignore = "needs Blender installed"]
fn bind_to_another_armature_and_what_heat_cannot_solve() {
    let mut m = Mcp::start(COLUMN);
    let other = json!([{"name": "Lower", "head": [0, 0, 0], "tail": [0, 0, 1]}, {"name": "Old", "parent": "Lower", "tail": [0, 0, 2]}]);
    // In one round trip and one undo step.
    m.ok(
        "batch",
        json!({"steps": [
            {"op": "rig", "args": {"action": "create", "armature": "Rig", "new_bones": trunk()}},
            {"op": "rig", "args": {"action": "create", "armature": "Other", "new_bones": other}},
            {"op": "rig", "args": {"action": "bind", "objects": ["Body"], "armature": "Other"}},
        ]}),
    );
    m.ok(
        "exec",
        json!({"code": "twin = D.objects['Body'].copy()\ntwin.name = 'Twin'\nC.scene.collection.objects.link(twin)\nimport bmesh\nbm = bmesh.new()\nbmesh.ops.create_cone(bm, cap_ends=True, segments=12, radius1=0.2, radius2=0.2, depth=2)\nfar = D.meshes.new('Far')\nbm.to_mesh(far)\no = D.objects.new('Far', far)\no.location.z = 1001\nC.scene.collection.objects.link(o)"}),
    );
    let (text, _) = m.ok("rig", json!({"action": "bind", "objects": ["Body"], "armature": "Rig", "to": "Upper", "replace": true}));
    assert!(
        text.contains("no longer bound to 'Other'") && text.contains("its own copy"),
        "{text}"
    );
    m.check(
        r#"
body, twin = D.objects["Body"], D.objects["Twin"]
assert [g.name for g in body.vertex_groups] == ["Upper"], body.vertex_groups.keys()
assert [x.object.name for x in body.modifiers] == ["Rig"] and body.parent.name == "Rig"
assert [x.object.name for x in twin.modifiers] == ["Other"]
assert body.data != twin.data and all("Upper" not in row and row for row in weights("Twin"))
"#,
    );

    // Too far from every bone: nothing is left half done.
    m.refused(
        json!({"action": "bind", "objects": ["Far"], "armature": "Rig"}),
        "no solution for 'Far'",
    );
    m.check(
        "o = D.objects['Far']\nassert not o.modifiers and o.parent is None and not o.vertex_groups",
    );
    m.ok(
        "rig",
        json!({"action": "bind", "objects": ["Far"], "armature": "Rig", "to": "Lower"}),
    );
    m.check(
        "assert weights('Far') == [{'Lower': 1.0}] * 24 and all(1000 - 1e-3 < p.z < 1002.001 for p in posed('Far'))",
    );

    // The body hides the bones from the shell around it: that is told.
    m.ok(
        "exec",
        json!({"code": "import bmesh\nbm = bmesh.new()\nbm.from_mesh(D.objects['Twin'].data)\nbmesh.ops.scale(bm, vec=(1, 1, 1.5), verts=bm.verts)\nshell = bmesh.ops.duplicate(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:])['geom']\nbmesh.ops.scale(bm, vec=(2, 2, 1.1), verts=[v for v in shell if isinstance(v, bmesh.types.BMVert)])\nbm.to_mesh(D.objects['Twin'].data)"}),
    );
    let (text, _) = m.ok(
        "rig",
        json!({"action": "bind", "objects": ["Twin"], "armature": "Rig", "replace": true}),
    );
    let (_, report) = m.ok("rig", json!({"objects": ["Twin"]}));
    let missed = report["meshes"][0]["unweighted"].as_u64().unwrap();
    assert!(
        missed > 0 && text.contains(&format!("{missed} vertices got no weight")),
        "{missed}: {text}"
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn old_settings_do_not_spoil_new_bones_or_bindings() {
    let mut m = Mcp::start(COLUMN);
    m.ok(
        "rig",
        json!({"action": "create", "armature": "Rig", "new_bones": [
            {"name": "Arm.L", "head": [1, 0, 0], "tail": [2, 0, 0]},
        ]}),
    );
    m.ok(
        "exec",
        json!({"code": "D.objects['Rig'].data.use_mirror_x = True\nbody = D.objects['Body']\nbody.vertex_groups.new(name='Mask').add([0], 1, 'REPLACE')\nmod = body.modifiers.new('Armature', 'ARMATURE')\nmod.object = D.objects['Rig']\nmod.vertex_group, mod.invert_vertex_group, mod.use_bone_envelopes = 'Mask', True, True"}),
    );
    // Blender's X mirror would move Arm.L as well.
    m.ok(
        "rig",
        json!({"action": "add_bones", "objects": ["Rig"], "new_bones": [
            {"name": "Arm.R", "head": [-1, 0, 5], "tail": [-3, 0, 5]},
        ]}),
    );
    m.check(
        r#"
assert close(bone("Arm.L")[0], (1, 0, 0)) and close(bone("Arm.L")[1], (2, 0, 0)), bone("Arm.L")
assert close(bone("Arm.R")[0], (-1, 0, 5)) and close(bone("Arm.R")[1], (-3, 0, 5)), bone("Arm.R")
assert D.objects["Rig"].data.use_mirror_x
"#,
    );
    // The modifier it had was limited to a mask: now all of the mesh follows.
    m.ok(
        "rig",
        json!({"action": "bind", "objects": ["Body"], "armature": "Rig", "to": "Arm.L", "replace": true}),
    );
    m.ok(
        "exec",
        json!({"code": "D.objects['Body']['before'] = [c for v in D.objects['Body'].data.vertices for c in D.objects['Body'].matrix_world @ v.co]\nD.objects['Rig'].pose.bones['Arm.L'].location = (0, 1, 0)"}),
    );
    m.check(
        r#"
was = D.objects["Body"]["before"]
moved = [(Vector(was[i * 3:i * 3 + 3]) - p).length for i, p in enumerate(posed("Body"))]
assert all(abs(d - 1) < 1e-4 for d in moved), (min(moved), max(moved))
"#,
    );
}
