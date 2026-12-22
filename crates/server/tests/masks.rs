//! End-to-end tests of the masks of `rig`, its selections that follow a
//! surface and `look shading=weights`. Needs Blender installed, so they are
//! ignored by default; see e2e.rs.

mod support;

use serde_json::{Value, json};
use support::Mcp;

impl Mcp {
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
}

/// Runs in a scratch scene: `mesh(name, verts, faces)` and `rig(bones)`.
const TOOLS: &str = r#"
import math
for o in list(D.objects):
    D.objects.remove(o)
for a in list(D.armatures):
    D.armatures.remove(a)
arm = D.objects.new("Rig", D.armatures.new("Rig"))
C.scene.collection.objects.link(arm)
def rig(bones):
    C.view_layer.objects.active = arm
    bpy.ops.object.mode_set(mode="EDIT")
    for name, parent, head, tail in bones:
        b = arm.data.edit_bones.new(name)
        b.head, b.tail = head, tail
        b.parent = arm.data.edit_bones[parent] if parent else None
    bpy.ops.object.mode_set(mode="OBJECT")
def mesh(name, verts, faces, weights):
    me = D.meshes.new(name)
    me.from_pydata(verts, [], faces)
    o = D.objects.new(name, me)
    C.scene.collection.objects.link(o)
    o.parent = arm
    o.modifiers.new("Armature", "ARMATURE").object = arm
    for v in me.vertices:
        for bone, w in weights(v.co).items():
            (o.vertex_groups.get(bone) or o.vertex_groups.new(name=bone)).add([v.index], w, "REPLACE")
    return o
"#;

/// A flat hand with a thumb at its front, whose place is y < -0.06.
const HAND: &str = r#"
rig([("Arm", None, (0.2, 0, 1), (0.5, 0, 1)), ("Hand", "Arm", (0.5, 0, 1), (0.6, 0, 1))])
verts, faces = [], []
def slab(y0, y1, x0, n):
    base = len(verts)
    for i in range(n):
        for y, z in ((y0, -0.01), (y1, -0.01), (y1, 0.01), (y0, 0.01)):
            verts.append((x0 + 0.01 * i, y, 1 + z))
    faces.extend((base + i * 4 + k, base + i * 4 + (k + 1) % 4, base + i * 4 + 4 + (k + 1) % 4, base + i * 4 + 4 + k)
                 for i in range(n - 1) for k in range(4))
slab(-0.05, 0.05, 0.45, 26)
slab(-0.09, -0.07, 0.5, 16)
body = mesh("Body", verts, faces, lambda co: {"Hand": 1.0} if co.x > 0.495 else {"Arm": 1.0})
"#;

/// A head on a neck inside a collar that is part of the same mesh, does not
/// touch it and reaches as high as the jaw. The head pulls the collar a bit,
/// and the shoulder pulls the jaw, as automatic weights do.
const COLLAR: &str = r#"
rig([("Neck", None, (0, 0, 1.0), (0, 0, 1.2)), ("Head", "Neck", (0, 0, 1.2), (0, 0, 1.6)),
     ("Shoulder", "Neck", (0.05, 0, 0.95), (0.4, 0, 0.95))])
verts, faces = [], []
def tube(radius, z0, z1, rings):
    base, n = len(verts), 16
    for r in range(rings):
        for s in range(n):
            a = 2 * math.pi * s / n
            verts.append((radius * math.cos(a), radius * math.sin(a), z0 + (z1 - z0) * r / (rings - 1)))
    faces.extend((base + r * n + s, base + r * n + (s + 1) % n, base + (r + 1) * n + (s + 1) % n, base + (r + 1) * n + s)
                 for r in range(rings - 1) for s in range(n))
tube(0.15, 1.0, 1.6, 25)
tube(0.18, 1.0, 1.35, 15)
def weights(co):
    if math.hypot(co.x, co.y) > 0.165:
        return {"Shoulder": 0.6, "Head": 0.4}
    if co.z < 1.2:
        return {"Neck": 1.0}
    return {"Head": 0.7, "Shoulder": 0.3} if co.z < 1.4 else {"Head": 1.0}
body = mesh("Body", verts, faces, weights)
arm.animation_data_create().action = D.actions.new("Walk")
b = arm.pose.bones["Shoulder"]
b.rotation_mode = "XYZ"
for f, v in ((1, 0), (10, 0.6)):
    b.rotation_euler[2] = v
    b.keyframe_insert("rotation_euler", frame=f)
C.view_layer.update()
"#;

const HELPERS: &str = r#"
import json, math
def weights(o="Body"):
    o = D.objects[o]
    return [{o.vertex_groups[g.group].name: round(g.weight, 5) for g in v.groups if g.weight > 0} for v in o.data.vertices]
def held(name, o="Body"):
    return {i for i, row in enumerate(weights(o)) if row.get(name) == 1.0}
def near(a, b, eps=1e-5):
    return abs(a - b) <= eps
"#;

#[test]
#[ignore = "needs Blender installed"]
fn a_masked_thumb_stays_while_the_fingers_bend() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": format!("{TOOLS}\n{HAND}")}));
    let thumb = json!({"bounds": [[0, -1, 0], [1, -0.06, 2]]});
    let mask = json!({"action": "mask", "objects": ["Rig"], "group": "Thumbs", "select": thumb});

    let mut dry = mask.clone();
    dry["dry_run"] = json!(true);
    let (_, planned) = m.ok("rig", dry);
    assert_eq!(planned["meshes"][0]["selected"], 64, "{planned}");
    m.check("assert 'Thumbs' not in D.objects['Body'].vertex_groups");
    let (text, done) = m.ok("rig", mask.clone());
    assert_eq!(done["meshes"], planned["meshes"], "{text}");
    m.check("assert held('Thumbs') == {v.index for v in D.objects['Body'].data.vertices if v.co.y < -0.06}");

    // It is not a weight.
    let (text, report) = m.ok("rig", json!({"objects": ["Body"]}));
    assert_eq!(report["meshes"][0]["not_normalized"], 0, "{text}");
    assert_eq!(
        report["meshes"][0]["other_groups"][0]["name"], "Thumbs",
        "{text}"
    );

    // Swing the thumb, then bend the fingers without it.
    const PLACES: &str = "[tuple(v.co) for v in D.objects['Body'].data.vertices]";
    m.ok(
        "exec",
        json!({"code": format!("import json\nC.scene['a'] = json.dumps({PLACES})")}),
    );
    let (_, swung) = m.ok("rig", json!({"action": "curl", "objects": ["Body"], "bones": ["Hand"],
        "select": {"group": "Thumbs"}, "curl": {"angle": 28, "start": 0.2, "direction": [0, 1, 0]}}));
    assert_eq!(swung["meshes"][0]["hands"][0]["vertices"], 64, "{swung}");
    m.ok(
        "exec",
        json!({"code": format!("import json\nC.scene['b'] = json.dumps({PLACES})")}),
    );
    let (_, bent) = m.ok("rig", json!({"action": "curl", "objects": ["Body"], "bones": ["Hand"], "curl": {"keep_group": "Thumbs"}}));
    assert_eq!(bent["meshes"][0]["hands"][0]["kept"], 64, "{bent}");
    m.check(&format!(
        r#"
a, b, c = json.loads(C.scene['a']), json.loads(C.scene['b']), {PLACES}
moved = lambda x, y: {{i for i, (p, q) in enumerate(zip(x, y)) if math.dist(p, q) > 1e-6}}
thumb = held("Thumbs")
assert moved(a, b) and moved(a, b) <= thumb, "only the thumb swings"
assert moved(b, c) and not moved(b, c) & thumb, "the thumb stays"
"#
    ));

    // A mask does not reach the file.
    let out = std::env::temp_dir().join(format!("bmcp_masks_{}.glb", std::process::id()));
    let out = out.to_string_lossy().replace('\\', "/");
    m.ok(
        "file",
        json!({"action": "export", "path": out, "verify_reimport": true}),
    );
    m.ok(
        "exec",
        json!({"code": format!(r#"
old = set(D.objects)
bpy.ops.import_scene.gltf(filepath={out:?})
new = [o for o in D.objects if o not in old]
names = {{g.name for o in new if o.type == "MESH" for g in o.vertex_groups}}
assert "Hand" in names and "Thumbs" not in names, names
for o in new:
    D.objects.remove(o)
"#)}),
    );
    let _ = std::fs::remove_file(&out);

    let of =
        |action: &str, group: &str| json!({"action": action, "objects": ["Body"], "group": group});
    let with = |mut a: Value, k: &str, v: Value| {
        a[k] = v;
        a
    };
    for (args, why) in [
        (mask.clone(), "replace=true"),
        (with(mask.clone(), "group", json!("Hand")), "is a bone"),
        (of("remove_mask", "Hand"), "is a bone"),
        (of("remove_mask", "Tumb"), "named 'Tumb'"),
        (of("mask", "Other"), "needs select"),
        (
            json!({"action": "mask", "objects": ["Body"], "select": thumb}),
            "need group",
        ),
        (of("report", "Thumbs"), "select.group"),
        (
            json!({"objects": ["Body"], "select": {"group": "Tumb"}}),
            "named 'Tumb'",
        ),
        (
            with(
                of("mask", "Other"),
                "select",
                json!({"bounds": [[5, 5, 5], [6, 6, 6]]}),
            ),
            "no vertices",
        ),
    ] {
        m.refused("rig", args, why);
    }
    // The new mask may be a part of the one it replaces.
    let part = json!({"group": "Thumbs", "indices": [0, 104, 105]});
    m.ok(
        "rig",
        with(with(mask, "select", part.clone()), "replace", json!(true)),
    );
    m.check("assert held('Thumbs') == {104, 105}, held('Thumbs')");
    m.ok("rig", of("remove_mask", "Thumbs"));
    m.check("assert 'Thumbs' not in D.objects['Body'].vertex_groups\nassert all(len(r) == 1 for r in weights())");
    m.ok("undo", json!({}));
    m.check("assert held('Thumbs') == {104, 105}");
}

#[test]
#[ignore = "needs Blender installed"]
fn a_head_inside_a_collar_becomes_rigid_and_the_collar_stays() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": format!("{TOOLS}\n{COLLAR}")}));
    m.ok(
        "exec",
        json!({"code": format!("{HELPERS}\nC.scene['before'] = json.dumps(weights())")}),
    );
    let above = json!({"from": "Neck", "to": "Head", "at": 0.99, "direction": [0, 0, 1]});
    let stretch = json!({"action": "stretch", "objects": ["Body"], "clip": "Walk",
        "select": {"above": above, "surface": {"bone": "Head"}}});
    let (_, spoiled) = m.ok("rig", stretch.clone());
    assert!(
        spoiled["meshes"][0]["max"].as_f64().unwrap() > 1.02,
        "{spoiled}"
    );

    // By height and weight alone the collar would go with the head.
    let head = |surface: Value| {
        let mut s = json!({"action": "assign", "objects": ["Body"], "to": "Head",
            "select": {"bones": ["Head"], "min_weight": 0.2, "above": above}});
        if !surface.is_null() {
            s["select"]["surface"] = surface;
        }
        s
    };
    let mut dry = head(Value::Null);
    dry["dry_run"] = json!(true);
    let (_, both) = m.ok("rig", dry);
    let (text, done) = m.ok("rig", head(json!({"bone": "Head"})));
    assert!(text.contains("from the middle of the bone"), "{text}");
    let selected = |d: &Value| d["meshes"][0]["selected"].as_u64().unwrap();
    assert_eq!(selected(&done), 17 * 16, "{text}");
    assert!(selected(&both) > selected(&done), "{both}");
    m.check(
        r#"
before = json.loads(C.scene["before"])
for v, old, new in zip(D.objects["Body"].data.vertices, before, weights()):
    if math.hypot(v.co.x, v.co.y) > 0.165:
        assert old == new, ("the collar stays", v.index, old, new)
    elif v.co.z > 1.199:
        assert new == {"Head": 1.0}, (v.index, new)
"#,
    );
    let (text, rigid) = m.ok("rig", stretch);
    let of = |k: &str| rigid["meshes"][0][k].as_f64().unwrap();
    assert!(
        (of("min") - 1.0).abs() < 1e-4 && (of("max") - 1.0).abs() < 1e-4,
        "{text}"
    );

    for (surface, why) in [
        (json!({}), "one of them"),
        (json!({"point": [0, 0, 0], "bone": "Head"}), "one of them"),
        (json!({"bone": "Heat"}), "Head"),
        (json!({"bone": "Head", "max_angle": 200}), "180"),
        (json!({"bone": "Head", "color": 2}), "0 to 1"),
        (json!({"bone": "Head", "seams": true}), "needs a UV map"),
    ] {
        m.refused("rig", head(surface), why);
    }
    m.refused(
        "rig",
        json!({"objects": ["Body"], "select": {"bounds": [[5, 5, 5], [6, 6, 6]], "surface": {"bone": "Head"}}}),
        "nowhere to start",
    );
    m.ok(
        "exec",
        json!({"code": "o = D.objects['Body'].copy()\no.data = o.data.copy()\nC.scene.collection.objects.link(o)"}),
    );
    m.refused(
        "rig",
        json!({"objects": ["Rig"], "select": {"surface": {"bone": "Head"}}}),
        "single mesh",
    );
}

/// A strip of eight squares along x, in one piece: it folds at x 6, its UV map
/// is cut at x 4 and its texture changes at x 2. The importer's split vertices
/// are there too: the squares share none at x 1.
const STRIP: &str = r#"
rig([("Bone", None, (0, 0, 0), (0, 0, 1))])
verts = [(min(i, 6), y, max(i - 6, 0)) for i in range(9) for y in (0, 1)] + [(1, 0, 0), (1, 1, 0)]
faces = [(2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1) for i in range(8)]
faces[1] = (18, 4, 5, 19)
body = mesh("Body", verts, faces, lambda co: {"Bone": 1.0})
uv = body.data.uv_layers.new(name="Map").data
for f in body.data.polygons:
    for c in f.loop_indices:
        x, y, z = body.data.vertices[body.data.loops[c].vertex_index].co
        uv[c].uv = ((x + z) / 8, y / 4 + (0.5 if f.index >= 4 else 0))
img = D.images.new("Paint", 64, 8)
img.pixels = [c for y in range(8) for x in range(64) for c in ((0.8, 0.2, 0.2, 1) if x < 16 else (0.2, 0.2, 0.8, 1))]
mat = D.materials.new("Paint")
mat.use_nodes = True
tex = mat.node_tree.nodes.new("ShaderNodeTexImage")
tex.image = img
mat.node_tree.links.new(tex.outputs["Color"], mat.node_tree.nodes["Principled BSDF"].inputs["Base Color"])
body.data.materials.append(mat)
"#;

#[test]
#[ignore = "needs Blender installed"]
fn each_limit_of_a_surface_stops_in_one_piece() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": format!("{TOOLS}\n{STRIP}")}));
    for (limit, vertices) in [
        (json!({}), 20),
        (json!({"max_angle": 45}), 16),
        (json!({"seams": true}), 12),
        (json!({"color": 0.3}), 8),
        (json!({"color": 0.7}), 20),
        (json!({"color": 0.3, "seams": true, "max_angle": 45}), 8),
    ] {
        let mut surface = limit.clone();
        surface["point"] = json!([0.5, 0.5, 0.2]);
        let (text, _) = m.ok("rig", json!({"action": "mask", "objects": ["Body"], "group": "Part", "replace": true, "select": {"surface": surface}}));
        m.check(&format!(
            "part = held('Part')\nassert len(part) == {vertices}, (len(part), {text:?})\nassert {{2, 3, 18, 19}} <= part, 'the split vertices go together'"
        ));
    }
    m.ok(
        "exec",
        json!({"code": "t = D.materials['Paint'].node_tree\nt.links.new(t.nodes.new('ShaderNodeTexCoord').outputs['Object'], t.nodes['Image Texture'].inputs['Vector'])"}),
    );
    m.refused(
        "rig",
        json!({"objects": ["Body"], "select": {"surface": {"point": [0, 0, 0], "color": 0.3}}}),
        "'Paint'",
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn look_shows_the_weights_of_a_group() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": format!(r#"{TOOLS}
rig([("Low", None, (0, 0, 0), (0, 0, 1)), ("High", "Low", (0, 0, 1), (0, 0, 2))])
verts = [(x, 0, z) for z in (0, 0.9, 1.1, 2) for x in (-1, 1)]
mesh("Body", verts, [(2 * i, 2 * i + 1, 2 * i + 3, 2 * i + 2) for i in range(3)], lambda co: {{"High": 1.0}} if co.z > 1 else {{"Low": 1.0}})
mesh("Bare", [(3, 0, 0), (4, 0, 0), (4, 0, 1)], [(0, 1, 2)], lambda co: {{"Low": 1.0}})
"#)}));
    let look = |group: &str| {
        json!({"view": "angles", "angles": ["front"], "targets": ["Body"], "isolate": true,
            "shading": "weights", "group": group, "size": 128})
    };
    let materials = "C.scene['m'] = str([o.name for o in D.materials])";
    m.ok("exec", json!({"code": materials}));
    let shot = |m: &mut Mcp, group: &str| {
        let r = m.request(
            "tools/call",
            json!({"name": "look", "arguments": look(group)}),
        );
        assert_ne!(r["isError"], true, "{r}");
        let content = r["content"].as_array().unwrap();
        let data = content.iter().find_map(|c| c["data"].as_str()).unwrap();
        let text = content.iter().find_map(|c| c["text"].as_str()).unwrap();
        (data.to_owned(), text.to_owned())
    };
    // The colours of the upper and the lower half, read by Blender.
    for (group, upper, lower) in [("High", 0, 2), ("Low", 2, 0)] {
        let (picture, text) = shot(&mut m, group);
        assert_eq!(text.contains("Bare"), group == "High", "{text}");
        m.ok(
            "exec",
            json!({"code": format!(r#"
import base64
img = D.images.new("Shot", 8, 8)
img.pack(data=base64.b64decode({picture:?}), data_len=len(base64.b64decode({picture:?})))
img.source = "FILE"
w, h = img.size
px = img.pixels[:]
def strongest(y):
    at = (int(h * y) * w + w // 2) * 4
    c = px[at:at + 3]
    assert max(c) > 0.4 and sorted(c)[1] < 0.35, c
    return c.index(max(c))
assert (strongest(0.7), strongest(0.3)) == ({upper}, {lower}), (w, h)
D.images.remove(img)
"#)}),
        );
    }
    m.check("assert C.scene['m'] == str([o.name for o in D.materials])\nassert C.view_layer.material_override is None");
    m.refused("look", look("Middle"), "High, Low");
    m.refused("look", json!({"shading": "weights"}), "needs group");
    let mut viewport = look("High");
    viewport["view"] = json!("viewport");
    m.refused("look", viewport, "shading=weights works with");
    m.refused("look", json!({"group": "High"}), "shading=weights only");
}
