//! End-to-end tests of the repairs of generated models (`measure
//! profile=generated`, `mesh_edit` fill_holes on a mesh cut along its seams
//! and delete_faces, `material action=paint`) and of what a character carries
//! (`rig` attach and held). They need Blender installed, so they are ignored
//! by default; see e2e.rs.

mod support;

use serde_json::{Value, json};
use support::Mcp;

const HELPERS: &str = r#"
import math
from mathutils import Matrix, Vector
def add(name, data):
    o = D.objects.new(name, data)
    C.scene.collection.objects.link(o)
    return o
def grid(lo, hi, n):
    """The faces of a box, n to each side of each face, turned outwards."""
    out = []
    for axis in range(3):
        for end in (0, 1):
            u, v = (axis + 1) % 3, (axis + 2) % 3
            for i in range(n):
                for j in range(n):
                    q = []
                    for a, b in ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)):
                        p = [0, 0, 0]
                        p[axis] = (lo, hi)[end][axis]
                        p[u] = lo[u] + (hi[u] - lo[u]) * a / n
                        p[v] = lo[v] + (hi[v] - lo[v]) * b / n
                        q.append(tuple(p))
                    out.append(q if end else q[::-1])
    return out
def split(name, quads):
    """Each face with vertices of its own and a small UV square of its own, as
    an importer leaves a mesh cut along its seams."""
    me = D.meshes.new(name)
    me.from_pydata([p for q in quads for p in q], [], [tuple(range(i * 4, i * 4 + 4)) for i in range(len(quads))])
    uv = me.uv_layers.new(name="UVMap")
    for i in range(len(quads)):
        for k, (x, y) in enumerate(((0, 0), (1, 0), (1, 1), (0, 1))):
            uv.data[i * 4 + k].uv = ((i % 16 + .1 + .8 * x) / 16, (i // 16 + .1 + .8 * y) / 16)
    return add(name, me)
def middle(q):
    return sum((Vector(p) for p in q), Vector()) / len(q)
def near(a, b, eps=1e-4):
    return (Vector(a) - Vector(b)).length < eps
"#;

impl Mcp {
    fn start(code: &str) -> Self {
        let mut mcp = Self::launch();
        mcp.ok(
            "exec",
            json!({"code": format!("for o in list(D.objects):\n    D.objects.remove(o)\n{HELPERS}\n{code}")}),
        );
        mcp
    }

    fn check(&mut self, code: &str) {
        self.ok(
            "exec",
            json!({"code": format!("{HELPERS}\n{code}"), "read_only": true}),
        );
    }

    fn refused(&mut self, tool: &str, args: Value, why: &str) {
        let (failed, text, _) = self.call(tool, args);
        assert!(failed && text.contains(why), "expected '{why}': {text}");
    }

    /// The defects of an object, and the text of the reply.
    fn defects(&mut self, name: &str) -> (Vec<Value>, String) {
        let (text, data) = self.ok(
            "measure",
            json!({"action": "check", "profile": "generated", "objects": [name]}),
        );
        let list = data["objects"][0]["defects"].as_array().expect(&text);
        (list.clone(), text)
    }
}

fn kinds(defects: &[Value]) -> Vec<&str> {
    defects
        .iter()
        .map(|d| d["defect"].as_str().unwrap())
        .collect()
}

/// The arguments of the mesh_edit call that a defect proposes.
fn proposed(defect: &Value) -> Value {
    let text = defect["text"].as_str().unwrap();
    let call = &text[text.find("mesh_edit ").expect(text) + 10..];
    let (head, select) = call.split_once(" select=").expect(text);
    let mut args = json!({"select": serde_json::from_str::<Value>(select).expect(text)});
    for part in head.split_whitespace() {
        let (k, v) = part.split_once('=').expect(text);
        args[k] = match k {
            "objects" => json!([v.trim_matches(['[', ']'])]),
            "op" => json!(v),
            _ => serde_json::from_str(v).expect(text),
        };
    }
    args
}

/// A box of 8 x 8 squares a side without one square on top and two in front,
/// all of it moved by one bone's group.
const HOLED: &str = r#"
quads = grid((-1, -1, 0), (1, 1, 2), 8)
gone = [(.125, .125, 2), (-.125, -1, 1.125), (.125, -1, 1.125)]
o = split("Box", [q for q in quads if not any(near(middle(q), g) for g in gone)])
o.vertex_groups.new(name="Bone").add(range(len(o.data.vertices)), 1, "REPLACE")
"#;

#[test]
#[ignore = "needs Blender installed"]
fn holes_are_closed_and_seams_are_not() {
    let mut m = Mcp::start(HOLED);
    let (found, text) = m.defects("Box");
    assert_eq!(kinds(&found), ["hole", "hole"], "{text}");
    assert_eq!(
        (&found[0]["edges"], &found[1]["edges"]),
        (&json!(6), &json!(4))
    );

    // Only the short one, with the texture of the corner under the other.
    let (text, data) = m.ok(
        "mesh_edit",
        json!({"op": "fill_holes", "objects": ["Box"], "max_edges": 5, "uv_from": [-1, -1, 0]}),
    );
    let done = &data["objects"][0];
    assert_eq!(done["closed_holes"], json!([[4, 2]]), "{text}");
    assert_eq!(done["longer_holes"], 1, "{text}");
    m.check(
        r#"
me = D.objects["Box"].data
new = [p for p in me.polygons if len(p.vertices) == 3]
assert len(new) == 2 and all(near(p.normal, (0, 0, 1)) for p in new), [p.normal[:] for p in new]
uv = me.uv_layers[0].uv
want = {tuple(round(x, 5) for x in uv[l].vector) for p in me.polygons if len(p.vertices) == 4 for l in p.loop_indices if near(me.vertices[me.loops[l].vertex_index].co, (-1, -1, 0))}
got = {tuple(round(x, 5) for x in uv[l].vector) for p in new for l in p.loop_indices}
assert len(got) == 1 and got <= want, (got, want)
"#,
    );

    // The call that the check proposes closes the other.
    let (found, text) = m.defects("Box");
    assert_eq!(kinds(&found), ["hole"], "{text}");
    let (text, data) = m.ok("mesh_edit", proposed(&found[0]));
    assert_eq!(
        data["objects"][0]["closed_holes"],
        json!([[6, 4]]),
        "{text}"
    );
    m.check(
        r#"
o = D.objects["Box"]
new = [p for p in o.data.polygons if len(p.vertices) == 3]
assert len(new) == 6 and sum(near(p.normal, (0, -1, 0)) for p in new) == 4
assert len(o.data.polygons) == 381 + 6
assert all([g.weight for g in v.groups] == [1.0] for v in o.data.vertices)
"#,
    );
    let (found, text) = m.defects("Box");
    assert!(
        found.is_empty() && text.contains("0 hole(s)") && text.contains("  ok"),
        "{text}"
    );
    m.refused(
        "mesh_edit",
        json!({"op": "normals", "objects": ["Box"], "max_edges": 4}),
        "for fill_holes only",
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn delete_faces_takes_what_is_wholly_inside() {
    let mut m = Mcp::start("split('Box', grid((-1, -1, 0), (1, 1, 2), 4))");
    // The upper quarter on the right: faces that only reach into it stay.
    let inside = json!({"domain": "vert", "bounds": [[0.2, -1.1, 1.4], [1.1, 1.1, 2.1]]});
    m.ok(
        "mesh_edit",
        json!({"op": "delete_faces", "objects": ["Box"], "select": inside}),
    );
    m.check(
        r#"
me = D.objects["Box"].data
left = [[tuple(me.vertices[i].co) for i in p.vertices] for p in me.polygons]
gone = lambda q: all(p[0] > .2 and p[2] > 1.4 for p in q)
want = [q for q in grid((-1, -1, 0), (1, 1, 2), 4) if not gone(q)]
assert len(left) == len(want) < 96 and not any(gone(q) for q in left), (len(left), len(want))
assert len(me.vertices) == 4 * len(left)
"#,
    );
    m.refused(
        "mesh_edit",
        json!({"op": "delete_faces", "objects": ["Box"]}),
        "needs select",
    );
    m.refused(
        "mesh_edit",
        json!({"op": "delete_faces", "objects": ["Box"], "select": {"bounds": [[-9, -9, -9], [9, 9, 9]]}}),
        "every face",
    );
}

/// Two walls that look to -Y, one behind the other, on the left and the right
/// half of one white picture.
const WALLS: &str = r#"
image = D.images.new("Skin", 128, 64)
image.pixels.foreach_set([1.0] * (128 * 64 * 4))
image.pack()
mat = D.materials.new("Skin")
mat.use_nodes = True
tree = mat.node_tree
tex = tree.nodes.new("ShaderNodeTexImage")
tex.image = image
tree.links.new(tex.outputs["Color"], next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED").inputs["Base Color"])
me = D.meshes.new("Walls")
me.from_pydata([(x, y, z) for y in (0, .5) for x, z in ((0, 0), (1, 0), (1, 1), (0, 1))], [], [(0, 1, 2, 3), (4, 5, 6, 7)])
uv = me.uv_layers.new(name="UVMap")
for i, (u, v) in enumerate([(a + x, y) for a in (0, .5) for x, y in ((0, 0), (.5, 0), (.5, 1), (0, 1))]):
    uv.data[i].uv = (u, v)
me.materials.append(mat)
add("Walls", me)
D.materials.new("Plain")
bare = add("Bare", me.copy())
bare.data.materials.clear()
bare.data.materials.append(D.materials["Plain"])
"#;

/// The picture that the material shows, as rows of colours from the bottom.
const PICTURE: &str = r#"
image = next(n.image for n in D.materials["Skin"].node_tree.nodes if n.type == "TEX_IMAGE")
flat = list(image.pixels)
at = lambda x, y: [round(c, 2) for c in flat[(y * 128 + x) * 4:(y * 128 + x) * 4 + 3]]
marked = [(x, y) for y in range(64) for x in range(128) if at(x, y) != [1, 1, 1]]
"#;

#[test]
#[ignore = "needs Blender installed"]
fn a_line_is_painted_where_it_lies_on_the_model() {
    let mut m = Mcp::start(WALLS);
    let call = |name: &str, dry: bool| json!({"action": "paint", "objects": [name], "dry_run": dry, "stroke": {"points": [[0.25, -3, 0.5], [0.75, -3, 0.5]], "color": [1, 0, 0], "width": 0.125, "feather": 0, "facing": [0, -1, 0]}});
    let (text, _) = m.ok("material", call("Walls", true));
    assert!(text.contains("Dry run"), "{text}");
    m.check(&format!("{PICTURE}\nassert not marked, marked[:5]"));

    let (text, data) = m.ok("material", call("Walls", false));
    assert_eq!(data["images"][0]["triangles"], 2, "{text}");
    assert_eq!(data["images"][0]["before"], json!([1.0, 1.0, 1.0]));
    // On the wall in front only, and in the picture itself, not beside it.
    m.check(&format!(
        "{PICTURE}
assert at(32, 32) == [1, 0, 0] and at(17, 32) == [1, 0, 0] and at(47, 31) == [1, 0, 0]
assert all(12 <= x < 52 and 28 <= y < 36 for x, y in marked), (min(marked), max(marked))
assert 32 * 8 <= len(marked) <= 40 * 8, len(marked)
assert image.packed_file and not image.is_dirty"
    ));
    m.ok("undo", json!({}));
    m.check(&format!("{PICTURE}\nassert not marked, marked[:5]"));

    m.refused(
        "material",
        call("Bare", false),
        "Materials without an image",
    );
    // Mirrored, the wall in front still looks to the front.
    m.ok(
        "exec",
        json!({"code": "o = D.objects['Walls']\no.scale = (-1, 1, 1)\no.location.x = 1"}),
    );
    m.ok("material", call("Walls", false));
    m.check(&format!(
        "{PICTURE}\nassert at(32, 32) == [1, 0, 0] and max(x for x, y in marked) < 52"
    ));
    m.ok("undo", json!({}));
    m.ok(
        "exec",
        json!({"code": "D.images['Skin'].source = 'SEQUENCE'"}),
    );
    m.refused("material", call("Walls", false), "of the kind sequence");
    m.ok("undo", json!({}));
    let mut off = call("Walls", false);
    off["stroke"]["points"] = json!([[5, 0, 0.5]]);
    m.refused("material", off, "stroke.points[0] has no surface");
    m.refused(
        "material",
        json!({"action": "paint", "objects": ["Walls"]}),
        "needs stroke",
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn the_defects_of_a_generated_model_are_listed_with_their_repair() {
    let mut m = Mcp::start(
        r#"
body = grid((-1, -1, 0), (1, 1, 2), 4)
split("Clean", body)
split("Inside", body).scale = (-1, -1, -1)
split("Crumbs", grid((-1, -1, 0), (1, 1, 2), 8) + grid((1.5, 0, 1), (1.6, .1, 1.1), 1))
split("Broken", grid((-.1, -.1, 0), (.1, .1, 1), 4) + grid((-.1, -.1, 1.2), (.1, .1, 2), 4))
split("Turned", [q[::-1] if near(middle(q), (.25, .25, 2)) else q for q in body])
# An eye that fills its socket, and a wig open below.
split("Eye", [q for q in body if not near(middle(q), (.25, -1, 1.25))] + grid((.05, -.95, 1.05), (.45, -.8, 1.45), 1))
split("Wig", [q for q in body if middle(q).z > 0])
"#,
    );
    for (name, want, says) in [
        ("Clean", vec![], "  ok"),
        ("Inside", vec![], "  ok"),
        ("Broken", vec!["floating"], "generate the model again"),
        ("Turned", vec!["flipped"], "face_orientation"),
        ("Eye", vec!["filled_opening"], "no hole to fill"),
        ("Wig", vec!["opening"], "a wig"),
    ] {
        let (found, text) = m.defects(name);
        assert_eq!(kinds(&found), want, "{text}");
        assert!(text.contains(says), "{text}");
    }
    let (found, text) = m.defects("Crumbs");
    assert_eq!(kinds(&found), ["floating"], "{text}");
    m.ok("mesh_edit", proposed(&found[0]));
    let (found, text) = m.defects("Crumbs");
    assert!(found.is_empty() && text.contains("384 faces"), "{text}");
    m.refused(
        "measure",
        json!({"action": "check", "profile": "generated", "objects": ["Nobody"]}),
        "Nobody",
    );
}

/// A figure of boxes, one bone each, whose right forearm rises to the front
/// in the clip Raise, and a blade 0.6 long with its origin 0.1 from the butt.
const FIGURE: &str = r#"
arm = add("Rig", D.armatures.new("Rig"))
C.view_layer.objects.active = arm
bpy.ops.object.mode_set(mode="EDIT")
def bone(name, head, tail, parent=None):
    b = arm.data.edit_bones.new(name)
    b.head, b.tail, b.parent = head, tail, arm.data.edit_bones[parent] if parent else None
bone("Spine", (0, 0, .4), (0, 0, 1.4))
bone("Head", (0, 0, 1.4), (0, 0, 1.8), "Spine")
bone("ik_hand_r", (-.4, 0, .9), (-.4, 0, .7), "Spine")
for side, s in (("Left", 1), ("Right", -1)):
    bone(side + "ForeArm", (.4 * s, 0, 1.2), (.4 * s, 0, .9), "Spine")
    bone(side + "Hand", (.4 * s, 0, .9), (.4 * s, 0, .7), side + "ForeArm")
bpy.ops.object.mode_set(mode="OBJECT")
parts = {"Spine": ((-.35, -.15, 0), (.35, .15, 1.4)), "Head": ((-.2, -.2, 1.4), (.2, .2, 1.8))}
for side, x in (("Left", .4), ("Right", -.4)):
    parts[side + "ForeArm"] = ((x - .05, -.05, .9), (x + .05, .05, 1.2))
    parts[side + "Hand"] = ((x - .06, -.06, .7), (x + .06, .06, .9))
quads, spans = [], {}
for name, (lo, hi) in parts.items():
    new = grid(lo, hi, 2)
    spans[name] = range(len(quads) * 4, (len(quads) + len(new)) * 4)
    quads += new
body = split("Body", quads)
for name, span in spans.items():
    body.vertex_groups.new(name=name).add(span, 1, "REPLACE")
body.parent = arm
body.modifiers.new("Armature", "ARMATURE").object = arm
bend = arm.pose.bones["RightForeArm"]
bend.rotation_mode = "XYZ"
arm.animation_data_create().action = D.actions.new("Raise")
turn = arm.matrix_world @ bend.bone.matrix_local
for frame, angle in ((1, 0), (21, 90)):
    world = Matrix.Rotation(math.radians(-angle), 3, "X")
    local = turn.to_3x3().inverted() @ world @ turn.to_3x3()
    bend.rotation_euler = local.to_euler("XYZ")
    bend.keyframe_insert("rotation_euler", frame=frame)
C.scene.frame_set(1)
blade = split("Blade", grid((-.02, -.02, -.1), (.02, .02, .5), 2))
blade.location = (3, 3, 3)
"#;

/// Where the blade's origin is and where its tip points, in a frame.
const BLADE: &str = r#"
def blade(frame):
    C.scene.frame_set(frame)
    w = D.objects["Blade"].evaluated_get(C.evaluated_depsgraph_get()).matrix_world
    return w.translation.copy(), (w.to_3x3() @ Vector((0, 0, 1))).normalized()
"#;

fn floats(v: &Value) -> Vec<f64> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}

#[test]
#[ignore = "needs Blender installed"]
fn a_weapon_goes_into_the_fist_and_keeps_its_place_in_the_game() {
    let mut m = Mcp::start(FIGURE);
    let attach = |more: Value| {
        let mut args =
            json!({"action": "attach", "objects": ["Blade"], "armature": "Rig", "to": "RightHand"});
        for (k, v) in more.as_object().unwrap() {
            args[k] = v.clone();
        }
        args
    };
    m.ok("rig", attach(json!({"hold": {}, "dry_run": true})));
    m.check(
        "assert D.objects['Blade'].parent is None and near(D.objects['Blade'].location, (3, 3, 3))",
    );

    // In the rest pose: the origin in the middle of the hand, as it is turned.
    m.ok("rig", attach(json!({"hold": {}})));
    m.check(&format!("{BLADE}\nat, tip = blade(1)\nassert near(at, (-.4, 0, .8)) and near(tip, (0, 0, 1)), (at, tip)"));

    // Aimed in the last frame of the clip, where the hand is out in front.
    let (text, data) = m.ok(
        "rig",
        attach(json!({"clip": "Raise", "hold": {"aim": [0, 0, 2], "frame": 21, "offset": [0, 0, 0.01]}})),
    );
    m.check(&format!(
        "assert C.scene.frame_current == 1 and D.objects['Rig'].animation_data.action.name == 'Raise'
assert D.objects['Blade'].parent_bone == 'RightHand'
{BLADE}
at, tip = blade(21)
assert near(at, (-.4, -.4, 1.21), 1e-3) and near(tip, (0, 0, 1), 1e-3), (at, tip)
at, tip = blade(1)
assert abs(tip.z) < 1e-3, tip"
    ));

    // The offset is what the exported character has under its bone.
    let path = std::env::temp_dir().join(format!("rbmcp-held-{}.glb", std::process::id()));
    m.ok(
        "file",
        json!({"action": "export", "path": path.to_str().unwrap()}),
    );
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&bytes[20..20 + length]).unwrap();
    let nodes = gltf["nodes"].as_array().unwrap();
    let named = |name: &str| nodes.iter().position(|n| n["name"] == name).expect(name);
    let hand = &nodes[named("RightHand")];
    assert!(
        hand["children"]
            .as_array()
            .is_some_and(|c| c.contains(&json!(named("Blade")))),
        "{hand}"
    );
    let node = &nodes[named("Blade")];
    let offset = &data["objects"][0]["offset"];
    let (a, b) = (floats(&offset["position"]), floats(&node["translation"]));
    assert!(
        a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-4),
        "{text}\n{node}"
    );
    let (a, b) = (floats(&offset["quaternion"]), floats(&node["rotation"]));
    let same = a.iter().zip(&b).map(|(x, y)| x * y).sum::<f64>().abs();
    assert!(same > 0.999_99, "{text}\n{node}");

    // Without hold it stays where it is.
    m.ok(
        "exec",
        json!({"code": "from mathutils import Matrix\no = D.objects['Blade']\no.parent = None\no.matrix_world = Matrix.Translation((.4, .1, .8))"}),
    );
    m.ok("rig", attach(json!({"to": "LeftHand"})));
    m.check(&format!(
        "{BLADE}\nassert near(blade(1)[0], (.4, .1, .8)) and near(blade(21)[0], (.4, .1, .8))"
    ));

    for (args, why) in [
        (attach(json!({"clip": "Raise"})), "clip goes with hold"),
        (attach(json!({"hold": {"frame": 3}})), "needs clip"),
        (
            attach(json!({"clip": "Raise", "hold": {"frame": 99}})),
            "outside 'Raise'",
        ),
        (attach(json!({"to": "Tail"})), "Tail"),
        (attach(json!({"objects": ["Body"]})), "bound to an armature"),
        (attach(json!({"hold": {"aim": [0, 0, 0]}})), "no direction"),
    ] {
        m.refused("rig", args, why);
    }
}

#[test]
#[ignore = "needs Blender installed"]
fn held_tells_the_wrong_hand_and_the_ground() {
    let mut m = Mcp::start(FIGURE);
    let held = json!({"action": "held", "objects": ["Rig"], "clip": "Raise", "samples": 5});
    m.refused("rig", held.clone(), "nothing hangs from a bone");
    let attach = |to: &str, hold: Option<Value>| {
        let mut args =
            json!({"action": "attach", "objects": ["Blade"], "armature": "Rig", "to": to});
        if let Some(h) = hold {
            args["hold"] = h;
        }
        args
    };
    let faults = |m: &mut Mcp| {
        let (text, data) = m.ok("rig", held.clone());
        let list: Vec<String> = data["objects"][0]["faults"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["fault"].as_str().unwrap().to_owned())
            .collect();
        (list, text)
    };

    m.ok("rig", attach("RightHand", Some(json!({}))));
    let (list, text) = faults(&mut m);
    assert!(
        list.is_empty() && text.contains("Blade on 'RightHand': ok"),
        "{text}"
    );
    assert!(
        text.contains("0 degrees from straight up in the rest pose, 0 to 90 in the clip"),
        "{text}"
    );

    // Still in the right hand, but it hangs from the left one.
    m.ok("rig", attach("LeftHand", None));
    let (list, text) = faults(&mut m);
    assert_eq!(list, ["wrong_hand"], "{text}");
    assert!(text.contains("to=RightHand hold={}"), "{text}");

    // Whatever stands after "hand" in the names.
    let rename = |a: &str, b: &str, c: &str, d: &str| json!({"code": format!("b = D.objects['Rig'].data.bones\nb['{a}'].name = '{b}'\nb['{c}'].name = '{d}'")});
    m.ok("exec", rename("LeftHand", "hand.L", "RightHand", "hand.R"));
    let (list, text) = faults(&mut m);
    assert_eq!(list, ["wrong_hand"], "{text}");
    m.ok("exec", rename("hand.L", "LeftHand", "hand.R", "RightHand"));

    // In no hand at all.
    m.ok(
        "rig",
        attach("LeftHand", Some(json!({"offset": [0.5, 0, 0]}))),
    );
    let (list, text) = faults(&mut m);
    assert_eq!(list, ["floating"], "{text}");

    // Twice as long and pointing down, it reaches 0.2 under the feet.
    m.ok(
        "set",
        json!({"target": "object:Blade", "values": {"scale": [2, 2, 2]}}),
    );
    m.ok("rig", attach("LeftHand", Some(json!({"aim": [0, 0, -1]}))));
    let (list, text) = faults(&mut m);
    assert_eq!(list, ["ground"], "{text}");
    assert!(text.contains("goes 0.2 below the ground"), "{text}");

    // Across the chest it cuts into the body, which is for the eye to judge.
    m.ok("rig", attach("LeftHand", Some(json!({"aim": [-1, 0, 0]}))));
    let (list, text) = faults(&mut m);
    assert!(
        list.is_empty() && text.contains("cut into the body"),
        "{text}"
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn a_character_is_checked_for_what_its_clips_break() {
    let mut m = Mcp::start(FIGURE);
    let (found, text) = m.defects("Body");
    // Boxes one inside the reach of the next, hands without fingers.
    assert_eq!(kinds(&found), ["hands"], "{text}");
    m.ok(
        "exec",
        json!({"code": r#"
o = D.objects["Body"]
g = o.vertex_groups
high = [v.index for v in o.data.vertices if v.co.z > 1.45 and abs(v.co.x) < .3]
g["Head"].add(high, .6, "REPLACE")
g["LeftForeArm"].add(high, .4, "REPLACE")
low = [v.index for v in o.data.vertices if v.co.z < .1]
for x in g:
    x.remove(low)
belt = [v.index for v in o.data.vertices if .5 < v.co.z < .8 and abs(v.co.x) < .3]
for x in g:
    x.add(belt, .2, "REPLACE")
"#}),
    );
    let (found, text) = m.defects("Body");
    assert_eq!(
        kinds(&found),
        ["unweighted", "influences", "face", "hands"],
        "{text}"
    );
    assert_eq!(found[2]["bones"], json!(["LeftForeArm"]), "{text}");
    assert_eq!(found[1]["most"], 6, "{text}");
}

#[test]
#[ignore = "needs Blender installed"]
fn the_repairs_run_in_a_batch() {
    let mut m = Mcp::start(&format!("{FIGURE}\n{HOLED}\n{WALLS}"));
    let (text, _) = m.ok(
        "batch",
        json!({"steps": [
            {"op": "mesh_edit", "args": {"op": "fill_holes", "objects": ["Box"], "distance": 0.0001}},
            {"op": "mesh_edit", "args": {"op": "delete_faces", "objects": ["Box"], "select": {"bounds": [[-2, -2, 1.9], [2, 2, 2.1]]}}},
            {"op": "material", "args": {"action": "paint", "objects": ["Walls"], "stroke": {"points": [[0.5, 0, 0.5]], "color": [0, 0, 1], "width": 0.2}}},
            {"op": "rig", "args": {"action": "attach", "objects": ["Blade"], "armature": "Rig", "to": "RightHand", "hold": {}}},
            {"op": "rig", "args": {"action": "held", "objects": ["Blade"]}},
            {"op": "measure", "args": {"action": "check", "profile": "generated", "objects": ["Box"]}},
        ]}),
    );
    assert!(text.contains("Blade on 'RightHand': ok"), "{text}");
    m.check(&format!(
        "{PICTURE}\nassert at(32, 32) == [0, 0, 1] and D.objects['Blade'].parent_bone == 'RightHand'"
    ));
}
