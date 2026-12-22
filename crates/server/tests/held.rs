//! End-to-end tests of `object action=fit options.length`, which prepares a
//! weapon for a hand. Needs Blender installed, so they are ignored by
//! default; see e2e.rs.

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

/// A hatchet 4 long under an import's root, tilted and away from the origin:
/// a shaft, a wide head at its tip whose edge looks to its local +X, and an
/// attachment point at the very tip.
const HATCHET: &str = r#"
import math
for o in list(D.objects):
    D.objects.remove(o)
def add(name, data, parent=None):
    o = D.objects.new(name, data)
    C.scene.collection.objects.link(o)
    o.parent = parent
    return o
def box(name, lo, hi):
    me = D.meshes.new(name)
    v = [(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
    me.from_pydata(v, [], [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)])
    return me
root = add("Root", None)
shaft = add("Shaft", box("Shaft", (-.1, -.1, 0), (.1, .1, 4)), root)
head = add("Head", box("Head", (-.5, -.1, -.4), (.5, .1, .4)), shaft)
head.location.z = 3.5
add("Spark", None, shaft).location.z = 4
root.location = (5, 1, 2)
root.rotation_euler = (math.radians(70), math.radians(20), math.radians(130))
"#;

/// Where the shaft's own points (butt, tip, and one beside the grip towards
/// the edge) are in the world, then the origins of the four objects.
const POINTS: &str = r#"
from mathutils import Vector
s = D.objects["Shaft"]
me = s.data
c = lambda a, b: s.matrix_world @ ((me.vertices[a].co + me.vertices[b].co) / 2)
h = D.objects["Head"]
edge = (h.matrix_world @ h.data.vertices[4].co) - (h.matrix_world @ h.data.vertices[0].co)
[x for v in (c(0, 6), c(1, 7), edge.normalized(), *(D.objects[n].matrix_world.translation for n in ("Root", "Shaft", "Head", "Spark"))) for x in v]
"#;

fn at(values: &[f64], i: usize) -> [f64; 3] {
    values[i * 3..i * 3 + 3].try_into().unwrap()
}

fn same(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| close(a[i], b[i]))
}

#[test]
#[ignore = "needs Blender installed"]
fn a_weapon_points_its_tip_along_the_axis_with_the_origin_at_the_grip() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({ "code": HATCHET }));
    let before = numbers(&mut m, POINTS);
    let (butt, tip) = (at(&before, 0), at(&before, 1));

    // In place: the grip stays where it was.
    let (text, data) = m.ok(
        "object",
        json!({"action": "fit", "objects": ["Root"], "options": {"length": 0.5, "grip": 0.25}}),
    );
    assert!(
        close(data["factor"].as_f64().unwrap(), 0.125) && text.contains("wider end"),
        "{text}"
    );
    let grip: [f64; 3] = std::array::from_fn(|i| butt[i] + 0.25 * (tip[i] - butt[i]));
    let p = numbers(&mut m, POINTS);
    assert!(
        same(at(&p, 0), [grip[0], grip[1], grip[2] - 0.125]),
        "{p:?}"
    );
    assert!(
        same(at(&p, 1), [grip[0], grip[1], grip[2] + 0.375]),
        "{p:?}"
    );
    for i in 3..6 {
        assert!(same(at(&p, i), grip), "origin {i}: {p:?}");
    }
    // The attachment point keeps its place in the model.
    assert!(same(at(&p, 6), at(&p, 1)), "{p:?}");

    // To the world origin along each axis. The roll turns the edge about it.
    for (axis, d) in [
        ("x", [1.0, 0.0, 0.0]),
        ("-x", [-1.0, 0.0, 0.0]),
        ("y", [0.0, 1.0, 0.0]),
        ("-y", [0.0, -1.0, 0.0]),
        ("-Z", [0.0, 0.0, -1.0]),
        ("z", [0.0, 0.0, 1.0]),
    ] {
        let fit = |roll: f64| json!({"action": "fit", "objects": ["Root"], "options": {"length": 2, "grip": 0.5, "axis": axis, "roll": roll}, "location": [0, 0, 0]});
        m.ok("object", fit(0.0));
        let p = numbers(&mut m, POINTS);
        assert!(
            same(at(&p, 0), d.map(|v| -v)) && same(at(&p, 1), d),
            "{axis}: {p:?}"
        );
        assert!((3..6).all(|i| same(at(&p, i), [0.0; 3])), "{axis}: {p:?}");
        let e = at(&p, 2);
        m.ok("object", fit(90.0));
        let turned = numbers(&mut m, POINTS);
        let quarter = [
            d[1] * e[2] - d[2] * e[1],
            d[2] * e[0] - d[0] * e[2],
            d[0] * e[1] - d[1] * e[0],
        ];
        assert!(same(at(&turned, 2), quarter), "{axis}: {p:?} {turned:?}");
        assert!(same(at(&turned, 1), d), "{axis}: {turned:?}");
    }

    // The other end, and the grip counts from it.
    m.ok(
        "object",
        json!({"action": "fit", "objects": ["Root"], "options": {"length": 2, "grip": 0.25, "flip": true}, "location": [0, 0, 0]}),
    );
    let p = numbers(&mut m, POINTS);
    assert!(
        same(at(&p, 1), [0.0, 0.0, -0.5]) && same(at(&p, 0), [0.0, 0.0, 1.5]),
        "{p:?}"
    );
    // Rotation and scale can go into the data without moving anything.
    m.ok(
        "object",
        json!({"action": "apply", "objects": ["Root", "Shaft", "Head"]}),
    );
    let applied = numbers(&mut m, POINTS);
    assert!(
        p.iter().zip(&applied).all(|(a, b)| close(*a, *b)),
        "{applied:?}"
    );
    let turns = numbers(
        &mut m,
        r#"[c for n in ("Root", "Shaft", "Head") for row in D.objects[n].matrix_world.to_3x3() for c in row]"#,
    );
    assert!(
        turns
            .iter()
            .enumerate()
            .all(|(i, v)| close(*v, f64::from(u8::from(i % 9 % 4 == 0)))),
        "{turns:?}"
    );

    // Without a wider end, flip turns over what is there, and says so.
    m.ok(
        "exec",
        json!({"code": r#"
me = D.meshes.new("Pole")
v = [(x, y, z) for x in (-.1, .1) for y in (-.1, .1) for z in (0, 4)]
me.from_pydata(v, [], [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)])
C.scene.collection.objects.link(D.objects.new("Pole", me))
"#}),
    );
    let up = "o = D.objects['Pole']\n[(o.matrix_world @ o.data.vertices[1].co).z]";
    for want in [0.75, -0.25, 0.75] {
        let flip = want != 0.75 || numbers(&mut m, up)[0] < 0.0;
        let (text, _) = m.ok(
            "object",
            json!({"action": "fit", "objects": ["Pole"], "options": {"length": 1, "grip": 0.25, "flip": flip}, "location": [0, 0, 0]}),
        );
        assert!(
            text.contains("Both ends") && text.contains("options.flip=true"),
            "{text}"
        );
        assert!(close(numbers(&mut m, up)[0], want), "{want}: {text}");
    }

    // In a batch too.
    let (text, _) = m.ok(
        "batch",
        json!({"steps": [{"op": "object", "args": {"action": "fit", "objects": ["Root"], "options": {"length": 1, "grip": 0}, "location": [0, 0, 0]}}]}),
    );
    let p = numbers(&mut m, POINTS);
    assert!(same(at(&p, 1), [0.0, 0.0, 1.0]), "{text} {p:?}");
}

#[test]
#[ignore = "needs Blender installed"]
fn a_weapon_is_refused_with_the_reason_and_left_as_it_was() {
    let mut m = Mcp::launch();
    m.ok(
        "exec",
        json!({"code": format!(r#"{HATCHET}
bpy.ops.mesh.primitive_cube_add(size=1)
C.object.name = "Block"
add("Nothing", None)
bpy.ops.object.armature_add()
C.object.name = "Bones"
skin = add("Skin", shaft.data.copy())
skin.modifiers.new("A", "ARMATURE").object = D.objects["Bones"]
add("Moving", shaft.data).keyframe_insert("location", frame=1)
pinned = add("Pinned", shaft.data).constraints.new("LIMIT_ROTATION")
pinned.use_limit_x = True
pinned.min_x = pinned.max_x = 1
"#)}),
    );
    let state = r#"[c for o in sorted(D.objects, key=lambda o: o.name) for row in o.matrix_world for c in row] + [len(D.meshes)]"#;
    let before = numbers(&mut m, state);
    let good = json!({"length": 1, "grip": 0.5});
    for (object, options, why) in [
        ("Block", &good, "not longer in one direction"),
        ("Nothing", &good, "no geometry"),
        ("Bones", &good, "skeleton"),
        ("Skin", &good, "skeleton"),
        ("Moving", &good, "animated"),
        ("Pinned", &good, "constraint"),
        ("Root", &json!({"length": 1}), "options.grip"),
        ("Root", &json!({"grip": 0.5}), "options.length"),
        ("Root", &json!({"length": 0, "grip": 0.5}), "> 0"),
        ("Root", &json!({"length": 1, "grip": 1.5}), "0 (butt)"),
        (
            "Root",
            &json!({"length": 1, "grip": 0.5, "height": 1}),
            "options.height does not go",
        ),
        (
            "Root",
            &json!({"length": 1, "grip": 0.5, "axis": "up"}),
            "options.axis",
        ),
        (
            "Root",
            &json!({"length": 1, "grip": 0.5, "flip": 1}),
            "options.flip",
        ),
        (
            "Root",
            &json!({"length": 1, "grip": 0.5, "roll": "90"}),
            "options.roll",
        ),
    ] {
        let (failed, text, _): (bool, String, Value) = m.call(
            "object",
            json!({"action": "fit", "objects": [object], "options": options}),
        );
        assert!(failed && text.contains(why), "{object} {options}: {text}");
        assert_eq!(numbers(&mut m, state), before, "{object} changed");
    }
}
