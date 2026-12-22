//! End-to-end tests of what tile boards need: the orthographic camera of
//! `stage` and `object action=fit`. Needs Blender installed, so they are
//! ignored by default; see e2e.rs.

mod support;

use serde_json::{Value, json};
use support::Mcp;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

/// The numbers a script returns.
fn numbers(m: &mut Mcp, code: &str) -> Vec<f64> {
    let (text, _) = m.ok("exec", json!({ "code": code }));
    let (from, to) = (text.find('[').expect(&text), text.rfind(']').expect(&text));
    serde_json::from_str(&text[from..=to]).expect(&text)
}

/// World box of the vertices of these meshes: min, then max.
fn extent(m: &mut Mcp, names: &str) -> Vec<f64> {
    numbers(
        m,
        &format!(
            r#"
pts = [D.objects[n].matrix_world @ v.co for n in {names} for v in D.objects[n].data.vertices]
[f(p[i] for p in pts) for f in (min, max) for i in range(3)]
"#
        ),
    )
}

const EMPTY: &str = "for o in list(D.objects):\n    D.objects.remove(o)\n";

#[test]
#[ignore = "needs Blender installed"]
fn ortho_iso_camera_has_a_fixed_angle_and_scale() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": format!("{EMPTY}bpy.ops.mesh.primitive_cube_add(size=1, location=(3, 2, 0.5))\nC.object.name = 'Tile'")}));
    let camera = r#"
c = C.scene.camera
back = c.matrix_world.to_3x3().col[2]
[back.x, back.y, back.z, c.data.ortho_scale]
"#;
    // Where the corners of the cube fall in the image, 0 to 1.
    let frame = r#"
from bpy_extras.object_utils import world_to_camera_view as view
o = D.objects["Tile"]
pts = [view(C.scene, C.scene.camera, o.matrix_world @ v.co) for v in o.data.vertices]
[min(p.x for p in pts), max(p.x for p in pts), min(p.y for p in pts), max(p.y for p in pts), min(p.z for p in pts)]
"#;

    let (text, data) = m.ok(
        "stage",
        json!({"camera": "iso", "ortho": true, "resolution": [400, 400]}),
    );
    assert_eq!(data["camera"]["type"], "ORTHO", "{text}");
    let c = numbers(&mut m, camera);
    let third = 3f64.sqrt().recip();
    assert!(
        close(c[0], third) && close(c[1], -third) && close(c[2], third),
        "a true isometric: {c:?}"
    );
    // The hexagon of a unit cube is 2 * sqrt(2/3) tall, with a 10% margin.
    assert!(close(c[3], 2.0 * (2f64 / 3.0).sqrt() * 1.1), "{c:?}");
    for size in [[400, 400], [800, 300], [300, 800]] {
        m.ok(
            "stage",
            json!({"camera": "iso", "ortho": true, "ground": "plane", "targets": ["Tile"], "resolution": size}),
        );
        let f = numbers(&mut m, frame);
        assert!(
            f[0] > 0.0 && f[1] < 1.0 && f[2] > 0.0 && f[3] < 1.0 && f[4] > 0.0,
            "{size:?} {f:?}"
        );
        assert!(
            close((f[1] - f[0]).max(f[3] - f[2]), 1.0 / 1.1),
            "{size:?} fills the frame: {f:?}"
        );
    }

    // iso-editor's camera: 35 degrees, a fixed size. Something bigger does
    // not change it, and is said to be cut.
    let args = json!({"camera": "iso", "ortho_scale": 3, "elevation": 35, "targets": ["Tile"], "ground": "plane", "resolution": [400, 400]});
    let (text, _) = m.ok("stage", args.clone());
    assert!(!text.contains("whole"), "{text}");
    let small = numbers(&mut m, camera);
    assert!(
        close(small[2], 35f64.to_radians().sin()) && close(small[3], 3.0),
        "{small:?}"
    );
    m.ok(
        "object",
        json!({"action": "transform", "objects": ["Tile"], "scale": [4, 4, 4]}),
    );
    let (text, _) = m.ok("stage", args);
    assert!(text.contains("does not show the targets whole"), "{text}");
    assert_eq!(numbers(&mut m, camera), small);
    // However low the camera, the whole frame starts above the ground.
    m.ok("stage", json!({"camera": "iso", "ortho_scale": 30, "elevation": 10, "ground": "plane", "targets": ["Tile"], "resolution": [300, 800]}));
    let low = numbers(
        &mut m,
        "c = C.scene.camera\n[min((c.matrix_world @ p).z for p in c.data.view_frame(scene=C.scene)) - D.objects['Stage_Ground'].location.z]",
    );
    assert!(low[0] > 0.0, "{low:?}");

    // A viewpoint keeps it, and a perspective stage is what it was.
    m.ok(
        "stage",
        json!({"viewpoint_action": "save", "viewpoint": "board"}),
    );
    let (text, _) = m.ok("stage", json!({"viewpoint_action": "list"}));
    assert!(text.contains("ortho scale 30"), "{text}");
    let (_, data) = m.ok("stage", json!({"camera": "iso"}));
    assert_eq!(data["camera"]["type"], "PERSP");
    let c = numbers(&mut m, camera);
    assert!(close(c[2], 0.75 / 2.5625f64.sqrt()), "{c:?}");
    m.ok("stage", json!({"camera": "front", "elevation": 30}));
    let c = numbers(&mut m, camera);
    assert!(
        close(c[0], 0.0) && close(c[1], -(0.75f64.sqrt())) && close(c[2], 0.5),
        "{c:?}"
    );
    m.ok("stage", json!({"camera": "top", "ortho": true}));
    let c = numbers(&mut m, camera);
    assert!(close(c[2], 1.0), "{c:?}");

    for (args, why) in [
        (json!({"ortho": true}), "give camera too"),
        (
            json!({"ortho": true, "lighting": "studio"}),
            "give camera too",
        ),
        (json!({"camera": "iso", "ortho": true, "lens": 50}), "lens"),
        (
            json!({"camera": "iso", "ortho": true, "two_point": true}),
            "two_point",
        ),
        (json!({"camera": "iso", "ortho_scale": 0}), "> 0"),
        (json!({"camera": "iso", "elevation": 90}), "-80 to 80"),
        (json!({"camera": "top", "elevation": 30}), "heading"),
    ] {
        let (failed, text, _) = m.call("stage", args.clone());
        assert!(failed && text.contains(why), "{args}: {text}");
    }
}

#[test]
#[ignore = "needs Blender installed"]
fn fit_scales_a_model_to_its_tile_with_the_origin_at_its_base() {
    let mut m = Mcp::launch();
    // An import's root with two boxes under it that share their mesh, one
    // hanging from the other, turned and away from the world origin; and an
    // object outside the model with the same mesh.
    m.ok(
        "exec",
        json!({"code": format!(r#"{EMPTY}
import math
root = D.objects.new("Root", None)
C.scene.collection.objects.link(root)
root.location = (5, 1, 2)
root.rotation_euler.z = math.radians(30)
bpy.ops.mesh.primitive_cube_add(size=2)
box = C.object
box.name = "Box"
box.parent = root
box.location = (1, 0, 0)
lid = D.objects.new("Lid", box.data)
other = D.objects.new("Other", box.data)
for o in (lid, other):
    C.scene.collection.objects.link(o)
lid.parent = box
lid.location = (0, 0, 3)
lid.scale = (0.5, 0.5, 0.5)
other.location = (-9, 0, 0)
"#)}),
    );
    let model = r#"["Box", "Lid"]"#;
    let before = extent(&mut m, model);
    let other = extent(&mut m, r#"["Other"]"#);
    let origins =
        r#"[c for n in ("Root", "Box", "Lid") for c in D.objects[n].matrix_world.translation]"#;

    // In place: the base stays, the tightest limit (4.5 tall to 0.9) wins.
    let (text, data) = m.ok(
        "object",
        json!({"action": "fit", "objects": ["Root"], "options": {"height": 0.9, "width": 1}}),
    );
    let k = 0.9 / 4.5;
    assert!(close(data["factor"].as_f64().unwrap(), k), "{text}");
    let after = extent(&mut m, model);
    for i in 0..3 {
        assert!(
            close(after[i + 3] - after[i], k * (before[i + 3] - before[i])),
            "{after:?}"
        );
    }
    let base = [
        (before[0] + before[3]) / 2.0,
        (before[1] + before[4]) / 2.0,
        before[2],
    ];
    assert!(close(after[2], base[2]) && close(after[0] + after[3], 2.0 * base[0]));
    for (i, v) in numbers(&mut m, origins).iter().enumerate() {
        assert!(close(*v, base[i % 3]), "origin {i}: {v} {base:?}");
    }
    assert_eq!(extent(&mut m, r#"["Other"]"#), other, "not part of it");

    // By width alone, to the world origin; naming a child too changes nothing.
    m.ok(
        "object",
        json!({"action": "fit", "objects": ["Lid", "Root", "Box"], "options": {"width": 1}, "location": [0, 0, 0]}),
    );
    let e = extent(&mut m, model);
    assert!(
        close((e[3] - e[0]).max(e[4] - e[1]), 1.0)
            && close(e[2], 0.0)
            && close(e[0], -e[3])
            && close(e[1], -e[4]),
        "{e:?}"
    );
    assert!(
        numbers(&mut m, origins).iter().all(|v| close(*v, 0.0)),
        "origins"
    );
    // The scale can go into the data afterwards without moving anything.
    m.ok(
        "object",
        json!({"action": "apply", "objects": ["Root", "Box", "Lid"]}),
    );
    let applied = extent(&mut m, model);
    assert!(
        e.iter().zip(&applied).all(|(a, b)| close(*a, *b)),
        "{applied:?}"
    );
    let scales =
        r#"[c for n in ("Root", "Box", "Lid") for c in D.objects[n].matrix_world.to_scale()]"#;
    let scales = numbers(&mut m, scales);
    assert!(scales.iter().all(|v| close(*v, 1.0)), "{scales:?}");

    // Modifiers count in the size.
    m.ok(
        "exec",
        json!({"code": "bpy.ops.mesh.primitive_cube_add(size=1)\nC.object.name = 'Tower'\na = C.object.modifiers.new('A', 'ARRAY')\na.count = 4\na.relative_offset_displace = (0, 0, 1)"}),
    );
    let (text, data) = m.ok(
        "object",
        json!({"action": "fit", "objects": ["Tower"], "options": {"height": 2}, "location": [1, 0, 0]}),
    );
    assert!(
        close(data["factor"].as_f64().unwrap(), 0.5) && data["origin"] == json!([1.0, 0.0, 0.0]),
        "{text}"
    );

    // Lights, cameras and attachment points keep their place in the model,
    // beside the mesh or under it.
    m.ok(
        "exec",
        json!({"code": r#"
bpy.ops.mesh.primitive_cube_add(size=1, location=(4, 0, 0.5))
C.object.name = "Post"
for name, data, up in (("Bulb", D.lights.new("Bulb", "POINT"), None), ("Hook", None, None), ("Socket", None, "Post")):
    o = D.objects.new(name, data)
    C.scene.collection.objects.link(o)
    o.location = (0, 0, 2.5) if up else (4, 0, 3)
    o.parent = D.objects[up] if up else None
"#}),
    );
    m.ok(
        "object",
        json!({"action": "fit", "objects": ["Post", "Bulb", "Hook"], "options": {"height": 0.5}, "location": [1, 0, 0]}),
    );
    let kept = numbers(
        &mut m,
        r#"[c for n in ("Post", "Bulb", "Hook", "Socket") for c in D.objects[n].matrix_world.translation]"#,
    );
    let want = [1.0, 0.0, 0.0, 1.0, 0.0, 1.5, 1.0, 0.0, 1.5, 1.0, 0.0, 1.5];
    assert!(kept.iter().zip(want).all(|(a, b)| close(*a, b)), "{kept:?}");
}

#[test]
#[ignore = "needs Blender installed"]
fn fit_refuses_what_it_would_break_and_leaves_it_as_it_was() {
    let mut m = Mcp::launch();
    m.ok(
        "exec",
        json!({"code": format!(r#"{EMPTY}
def cube(name):
    bpy.ops.mesh.primitive_cube_add(size=1, location=(2, 0, 0))
    C.object.name = name
    return C.object
cube("Plain")
D.objects["Plain"].copy().name = "Twin"
C.scene.collection.objects.link(D.objects["Twin"])
arm = D.objects.new("Rig", D.armatures.new("Rig"))
C.scene.collection.objects.link(arm)
cube("Body").modifiers.new("Armature", "ARMATURE").object = arm
cube("Moving").keyframe_insert("location", frame=1)
D.objects["Moving"].copy().name = "Lever"
C.scene.collection.objects.link(D.objects["Lever"])
cube("Machine")
D.objects["Lever"].parent = D.objects["Machine"]
cube("Strips").keyframe_insert("location", frame=1)
strips = D.objects["Strips"].animation_data
strips.nla_tracks.new().strips.new("Walk", 1, strips.action)
strips.action = None
cube("Pinned").constraints.new("LIMIT_SCALE").use_min_x = True
D.objects["Pinned"].constraints[0].min_x = 1
bpy.ops.mesh.primitive_plane_add()
C.object.name = "Flat"
C.scene.collection.objects.link(D.objects.new("Nothing", None))
"#)}),
    );
    let half = json!({"height": 0.5});
    let state = r#"[c for o in sorted(D.objects, key=lambda o: o.name) for row in o.matrix_world for c in row] + [len(D.meshes)]"#;
    let before = numbers(&mut m, state);
    for (objects, options, policy, why) in [
        ("Plain", &half, "reject", "shares mesh"),
        ("Plain", &half, "edit_shared", "cannot edit shared data"),
        ("Rig", &half, "make_single_user", "rigged"),
        ("Body", &half, "make_single_user", "rigged"),
        ("Moving", &half, "make_single_user", "animated"),
        ("Machine", &half, "make_single_user", "animated"),
        ("Strips", &half, "make_single_user", "animated"),
        ("Pinned", &half, "make_single_user", "constraint"),
        ("Flat", &half, "make_single_user", "no length"),
        ("Nothing", &half, "make_single_user", "no geometry"),
        ("Plain", &json!({}), "make_single_user", "needs options"),
        (
            "Plain",
            &json!({"depth": 1}),
            "make_single_user",
            "no option",
        ),
        ("Plain", &json!({"height": -1}), "make_single_user", "> 0"),
        ("Plain", &json!({"width": "1"}), "make_single_user", "> 0"),
    ] {
        let (failed, text, _): (bool, String, Value) = m.call(
            "object",
            json!({"action": "fit", "objects": [objects], "options": options, "shared_policy": policy}),
        );
        assert!(failed && text.contains(why), "{objects} {options}: {text}");
        assert_eq!(numbers(&mut m, state), before, "{objects} changed");
    }
}
