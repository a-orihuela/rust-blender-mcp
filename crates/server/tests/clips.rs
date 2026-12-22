//! End-to-end tests of what an animated character needs: `object action=fit`
//! on a rig, the clip actions of `animate`, and `material action=textures
//! mode=resize`. The character is built here. Needs Blender installed, so they
//! are ignored by default; see e2e.rs.

mod support;

use serde_json::{Value, json};
use std::path::PathBuf;
use support::Mcp;

/// A column of three bones away from the origin and turned, with a mesh, a hat
/// bound only by its modifier and a sword held by a bone, and a clip that bends
/// the body and nods the head.
const CHARACTER: &str = r#"
import math
for o in list(D.objects):
    D.objects.remove(o)
for a in [*D.actions, *D.armatures]:
    D.batch_remove([a])
arm = D.objects.new("Rig", D.armatures.new("Rig"))
C.scene.collection.objects.link(arm)
C.view_layer.objects.active = arm
bpy.ops.object.mode_set(mode="EDIT")
for name, parent, z in [("Hips", None, 0.2), ("Neck", "Hips", 1.0), ("Head", "Neck", 1.4)]:
    b = arm.data.edit_bones.new(name)
    b.head, b.tail = (0, 0, z), (0, 0, z + 0.4)
    b.parent = arm.data.edit_bones[parent] if parent else None
bpy.ops.object.mode_set(mode="OBJECT")
arm.location, arm.scale = (3, 1, 0.5), (1.5, 1.5, 1.5)
arm.rotation_euler.z = math.radians(30)
C.view_layer.update()

def box(name, lo, hi, bone):
    x, y, z = zip(lo, hi)
    me = D.meshes.new(name)
    me.from_pydata([(i, j, k) for i in x for j in y for k in z], [],
        [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)])
    o = D.objects.new(name, me)
    C.scene.collection.objects.link(o)
    if bone:
        o.vertex_groups.new(name=bone).add(range(8), 1.0, "REPLACE")
        o.modifiers.new("Armature", "ARMATURE").object = arm
    return o
body = box("Body", (-0.3, -0.2, 0), (0.3, 0.2, 1.4), "Hips")
body.parent = arm
head = body.vertex_groups.new(name="Head")
top = [v.index for v in body.data.vertices if v.co.z > 1]
body.vertex_groups["Hips"].add(top, 0.25, "REPLACE")
head.add(top, 0.75, "REPLACE")
hat = box("Hat", (-0.2, -0.2, 1.4), (0.2, 0.2, 2.0), "Head")
hat.matrix_world = arm.matrix_world
sword = box("Sword", (0.3, 0, 0.5), (0.4, 0.1, 1.2), None)
sword.parent, sword.parent_type, sword.parent_bone = arm, "BONE", "Hips"

def clip(name, size, last):
    arm.animation_data_create().action = D.actions.new(name)
    for bone, axis, turn in [("Hips", 0, size), ("Neck", 1, size), ("Head", 0, size * 2)]:
        b = arm.pose.bones[bone]
        b.rotation_mode = "QUATERNION"
        for frame, t in [(1, 0), (last // 2, 1), (last, 0)]:
            b.rotation_quaternion = (math.cos(turn * t), *[math.sin(turn * t) if i == axis else 0 for i in range(3)])
            b.keyframe_insert("rotation_quaternion", frame=frame)
            b.location = (0, 0.1 * t, 0)
            b.keyframe_insert("location", frame=frame)
    return arm.animation_data.action
clip("Walking", 0.3, 20)
C.scene.frame_set(10)
"#;

/// Where every vertex is, in the rest pose or as the clip leaves it.
const POINTS: &str = r#"
def points(position):
    old, rig = D.armatures["Rig"].pose_position, D.armatures["Rig"]
    rig.pose_position = position
    dg = C.evaluated_depsgraph_get()
    dg.update()
    out = []
    for n in ("Body", "Hat", "Sword"):
        e = D.objects[n].evaluated_get(dg)
        out += [c for v in e.to_mesh().vertices for c in e.matrix_world @ v.co]
        e.to_mesh_clear()
    rig.pose_position = old
    dg.update()
    return out
"#;

/// Weights, keys and rest pose: what fit must not touch.
const CONTENT: &str = r#"
[g.weight for n in ("Body", "Hat") for v in D.objects[n].data.vertices for g in v.groups] + [
 c for a in D.actions for l in a.layers for s in l.strips for bag in s.channelbags for f in bag.fcurves
 for k in f.keyframe_points for c in k.co] + [c for b in D.armatures["Rig"].bones for r in b.matrix_local for c in r]
"#;

fn numbers(m: &mut Mcp, code: &str) -> Vec<f64> {
    let (text, _) = m.ok("exec", json!({"code": code}));
    let (from, to) = (text.find('[').expect(&text), text.rfind(']').expect(&text));
    serde_json::from_str(&text[from..=to]).expect(&text)
}

/// Rounded in the script: a long list of long floats would be cut.
fn points(m: &mut Mcp, position: &str) -> Vec<f64> {
    numbers(
        m,
        &format!("{POINTS}\n[round(c, 5) for c in points('{position}')]"),
    )
}

fn close(a: &[f64], b: &[f64], within: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < within)
}

/// Lowest and highest value of each axis.
fn extent(points: &[f64]) -> [[f64; 3]; 2] {
    let mut out = [[f64::MAX; 3], [f64::MIN; 3]];
    for p in points.as_chunks::<3>().0 {
        for i in 0..3 {
            out[0][i] = out[0][i].min(p[i]);
            out[1][i] = out[1][i].max(p[i]);
        }
    }
    out
}

/// A folder of its own for the files of a test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rbmcp-clips-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn path(dir: &std::path::Path, file: &str) -> String {
    dir.join(file).to_string_lossy().replace('\\', "/")
}

fn names(data: &Value) -> Vec<&str> {
    let list = data["clips"].as_array().unwrap();
    let mut out: Vec<&str> = list.iter().filter_map(|c| c["name"].as_str()).collect();
    out.sort_unstable();
    out
}

fn refused(m: &mut Mcp, tool: &str, args: Value, why: &str) {
    let (failed, text, _) = m.call(tool, args.clone());
    assert!(
        failed && text.contains(why),
        "{args}\nexpected '{why}': {text}"
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn fit_scales_a_character_with_its_clips() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": CHARACTER}));
    let (rest, posed) = (points(&mut m, "REST"), points(&mut m, "POSE"));
    assert!(!close(&rest, &posed, 0.05), "the clip moves it");
    let content = numbers(&mut m, CONTENT);
    let [lo, hi] = extent(&rest);
    let from = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]];

    // Naming one mesh takes the whole character; the tightest limit wins.
    let k = 1.2 / (hi[2] - lo[2]);
    let (text, data) = m.ok(
        "object",
        json!({"action": "fit", "objects": ["Body"], "options": {"height": 1.2, "width": 5}, "location": [1, 2, 0]}),
    );
    assert!(
        (data["factor"].as_f64().unwrap() - k).abs() < 1e-5 && data["rigged"] == true,
        "{text}"
    );
    let moved = |p: &[f64]| -> Vec<f64> {
        let to = [1.0, 2.0, 0.0];
        p.iter()
            .enumerate()
            .map(|(i, v)| (v - from[i % 3]) * k + to[i % 3])
            .collect()
    };
    let (now, now_posed) = (points(&mut m, "REST"), points(&mut m, "POSE"));
    assert!(close(&now, &moved(&rest), 1e-4), "{now:?}");
    // The same step of the clip, at the new size.
    assert!(close(&now_posed, &moved(&posed), 1e-4), "{now_posed:?}");
    assert_eq!(
        numbers(&mut m, CONTENT),
        content,
        "weights, keys, rest pose"
    );

    // By width, in place.
    let (text, _) = m.ok(
        "object",
        json!({"action": "fit", "objects": ["Rig"], "options": {"width": 2}}),
    );
    let [lo, hi] = extent(&points(&mut m, "REST"));
    assert!(
        ((hi[0] - lo[0]).max(hi[1] - lo[1]) - 2.0).abs() < 1e-4
            && (lo[0] + hi[0] - 2.0).abs() < 1e-4
            && (lo[1] + hi[1] - 4.0).abs() < 1e-4
            && lo[2].abs() < 1e-4,
        "{text} {lo:?} {hi:?}"
    );

    // As the clip leaves it at this frame, not in the rest pose.
    let stand = |pose: &str| json!({"action": "fit", "objects": ["Hat"], "options": {"height": 1.2, "pose": pose}, "location": [0, 0, 0]});
    m.ok("object", stand("current"));
    let [lo, hi] = extent(&points(&mut m, "POSE"));
    assert!(
        (hi[2] - 1.2).abs() < 1e-4 && lo[2].abs() < 1e-4,
        "{lo:?} {hi:?}"
    );
    assert_eq!(numbers(&mut m, CONTENT), content);
    refused(
        &mut m,
        "object",
        stand("walking"),
        "rest (default) or current",
    );

    // A clip that moves the armature object would undo it.
    m.ok(
        "exec",
        json!({"code": "D.objects['Rig'].keyframe_insert('location', frame=1)"}),
    );
    let fit = |name: &str| json!({"action": "fit", "objects": [name], "options": {"height": 1}, "location": [0, 0, 0]});
    let before = points(&mut m, "REST");
    refused(&mut m, "object", fit("Body"), "Walking");
    assert_eq!(points(&mut m, "REST"), before);
    // The way out that the refusal gives.
    m.ok("exec", json!({"code": "e = D.objects.new('Root', None)\nC.scene.collection.objects.link(e)\nD.objects['Rig'].parent = e\nD.objects['Hat'].parent = e"}));
    m.ok("object", fit("Root"));
    let [lo, hi] = extent(&points(&mut m, "REST"));
    assert!(
        (hi[2] - 1.0).abs() < 1e-4 && lo[2].abs() < 1e-4,
        "{lo:?} {hi:?}"
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn clips_of_several_files_end_in_one() {
    let dir = folder("import");
    let mut m = Mcp::launch();
    // One file with a clip, one with two, one of another skeleton.
    m.ok("exec", json!({"code": CHARACTER}));
    let export = |m: &mut Mcp, file: &str| {
        m.ok(
            "file",
            json!({"action": "export", "path": path(&dir, file)}),
        );
    };
    export(&mut m, "base.glb");
    m.ok("exec", json!({"code": format!("{CHARACTER}\nclip('Kick', 0.5, 30)\nclip('Spin', 0.1, 40)\nD.actions.remove(D.actions['Walking'])\nC.scene.frame_set(15)")}));
    export(&mut m, "fight.glb");
    m.ok("exec", json!({"code": format!("{CHARACTER}\nD.objects['Rig'].data.bones['Head'].name = 'Skull'\nD.objects['Rig'].data.bones['Hips'].name = 'Pelvis'\nD.actions['Walking'].name = 'Wave'")}));
    export(&mut m, "other.glb");
    m.ok("exec", json!({"code": CHARACTER}));
    let state = r#"[len(D.objects), len(D.meshes), len(D.armatures), len(D.materials), len(D.collections), len(D.actions), C.scene.frame_end, C.scene.frame_current, C.scene.render.fps]"#;
    let before = numbers(&mut m, state);

    let import =
        |clips: Value| json!({"action": "import_clips", "target": "object:Rig", "clips": clips});
    let fight = path(&dir, "fight.glb");
    for (args, why) in [
        (import(json!([])), "needs clips"),
        (import(json!([{"name": "x"}])), "needs path"),
        (import(json!([{"path": path(&dir, "no.glb")}])), "not found"),
        (import(json!([{"path": path(&dir, "no.fbx")}])), ".glb"),
        (import(json!([{"path": fight}])), "Kick"),
        (
            import(json!([{"path": fight, "clip": "Jump"}])),
            "no clip 'Jump'",
        ),
        (
            import(json!([{"path": fight, "clip": "Kick", "name": "Walking"}])),
            "already a clip named 'Walking'",
        ),
        (
            import(json!([{"path": fight, "clip": "Kick"}, {"path": fight, "clip": "Kick"}])),
            "two of clips",
        ),
        (
            json!({"action": "import_clips", "target": "scene", "clips": [{"path": fight}]}),
            "no skeleton",
        ),
    ] {
        refused(&mut m, "animate", args, why);
        assert_eq!(numbers(&mut m, state), before, "{why}: nothing stays");
    }

    // Together with the clip it has, whose name in the file is also taken.
    let (text, data) = m.ok(
        "animate",
        import(json!([
            {"path": path(&dir, "base.glb"), "name": "walk"},
            {"path": fight, "clip": "Kick", "name": "kick"},
            {"path": fight, "clip": "Spin"},
        ])),
    );
    assert!(!text.contains("Warning"), "{text}");
    assert_eq!(names(&data), ["Spin", "kick", "walk"]);
    let mut after = before.clone();
    after[5] += 3.0;
    assert_eq!(numbers(&mut m, state), after, "only the clips stay");
    let (_, data) = m.ok(
        "animate",
        json!({"action": "clips", "target": "object:Body"}),
    );
    assert_eq!(names(&data), ["Spin", "Walking", "kick", "walk"]);

    // replace leaves only the new ones, and the first plays.
    let (text, data) = m.ok(
        "animate",
        json!({"action": "import_clips", "target": "object:Rig", "replace": true, "clips": [
            {"path": path(&dir, "base.glb"), "name": "walk"},
            {"path": fight, "clip": "Kick", "name": "attack"},
        ]}),
    );
    assert_eq!(data["deleted"].as_array().unwrap().len(), 4, "{text}");
    let (text, data) = m.ok(
        "animate",
        json!({"action": "clips", "target": "object:Rig"}),
    );
    assert_eq!(names(&data), ["attack", "walk"], "{text}");
    assert!(
        text.contains("walk: frames 1-20, 3 bone(s), current"),
        "{text}"
    );
    // It moves the character as the clip of the file did.
    let steps = "import math\nout = []\nfor f in (1, 10, 20):\n    C.scene.frame_set(f)\n    out += [round(c, 4) for b in ('Hips', 'Neck', 'Head') for r in D.objects['Rig'].pose.bones[b].matrix for c in r]\nout";
    let played = numbers(&mut m, steps);
    m.ok("exec", json!({"code": CHARACTER}));
    let made = numbers(&mut m, steps);
    assert!(close(&played, &made, 2e-3), "{played:?}\n{made:?}");

    // One GLB with all of them.
    m.ok("animate", json!({"action": "import_clips", "target": "object:Rig", "replace": true, "clips": [
        {"path": path(&dir, "base.glb"), "name": "walk"}, {"path": fight, "clip": "Kick", "name": "attack"},
    ]}));
    // Any of them can be played, as docs/character.md says.
    m.ok(
        "set",
        json!({"target": "object:Rig", "values": {"animation_data.action": "attack"}}),
    );
    let (_, data) = m.ok(
        "animate",
        json!({"action": "clips", "target": "object:Rig"}),
    );
    for c in data["clips"].as_array().unwrap() {
        assert_eq!(c["current"] == true, c["name"] == "attack", "{c}");
    }
    m.ok("exec", json!({"code": "C.scene.frame_set(15)\nassert D.objects['Rig'].pose.bones['Head'].rotation_quaternion.x > 0.5", "read_only": true}));
    export(&mut m, "all.glb");
    let (text, _) = m.ok("exec", json!({"code": format!("{EMPTY}\nbpy.ops.import_scene.gltf(filepath={:?})\nsorted((a.name, len({{f.data_path.split('\"')[1] for f in a.layers[0].strips[0].channelbags[0].fcurves}})) for a in D.actions)", path(&dir, "all.glb"))}));
    assert!(text.contains("attack") && text.contains("walk"), "{text}");
    assert!(
        !text.contains("Walking") && !text.contains("Spin"),
        "{text}"
    );

    // Another skeleton: what does not match is left out and said.
    m.ok("exec", json!({"code": CHARACTER}));
    let (text, _) = m.ok(
        "animate",
        import(json!([{"path": path(&dir, "other.glb")}])),
    );
    assert!(
        text.contains("left out") && text.contains("Skull"),
        "{text}"
    );
    m.ok("exec", json!({"code": format!("{CHARACTER}\nfor b in D.armatures['Rig'].bones:\n    b.name = 'x' + b.name")}));
    refused(
        &mut m,
        "animate",
        import(json!([{"path": path(&dir, "base.glb"), "name": "walk"}])),
        "moves none of the bones",
    );
    let _ = std::fs::remove_dir_all(dir);
}

const EMPTY: &str = "for kind in (D.objects, D.actions, D.images):\n    for x in list(kind):\n        kind.remove(x)";

#[test]
#[ignore = "needs Blender installed"]
fn clips_are_renamed_and_bones_held_at_rest() {
    let mut m = Mcp::launch();
    // A second clip kept in a track, as an import leaves them, and another
    // character with the same bones and a clip of its own.
    m.ok(
        "exec",
        json!({"code": format!(r#"{CHARACTER}
run = clip("Running", 0.4, 12)
ad = arm.animation_data
t = ad.nla_tracks.new()
t.name = "Running"
t.strips.new("Running", 1, run)
t.mute = True
ad.action = D.actions["Walking"]
twin = D.objects.new("Twin", arm.data.copy())
C.scene.collection.objects.link(twin)
twin.animation_data_create().action = D.actions["Walking"].copy()
twin.animation_data.action.name = "TwinWalk"
twin.animation_data.action_slot = twin.animation_data.action.slots[0]
"#)}),
    );
    let (text, data) = m.ok(
        "animate",
        json!({"action": "clips", "target": "object:Rig"}),
    );
    assert_eq!(names(&data), ["Running", "Walking"], "{text}");

    let rename = |clips: Value| json!({"action": "rename_clips", "clips": clips});
    for (args, why) in [
        (rename(json!([])), "needs clips"),
        (rename(json!([{"clip": "Walking"}])), "needs name"),
        (
            rename(json!([{"clip": "Jump", "name": "x"}])),
            "no clip named 'Jump'",
        ),
        (
            rename(json!([{"clip": "Walking", "name": "Running"}])),
            "already a clip",
        ),
        (
            json!({"action": "rename_clips", "target": "object:Rig", "clips": [{"clip": "TwinWalk", "name": "x"}]}),
            "not a clip of the target",
        ),
    ] {
        refused(&mut m, "animate", args, why);
    }
    // They can swap names, and the track goes with its clip.
    m.ok(
        "animate",
        rename(
            json!([{"clip": "Walking", "name": "Running"}, {"clip": "Running", "name": "Walk"}]),
        ),
    );
    m.ok("exec", json!({"code": r#"
ad = D.objects["Rig"].animation_data
assert ad.action.name == "Running" and ad.nla_tracks[0].name == "Walk"
assert ad.nla_tracks[0].strips[0].name == "Walk" and ad.nla_tracks[0].strips[0].action.name == "Walk"
"#, "read_only": true}));

    // How far each bone is from rest over the clips, by clip and bone.
    let motion = r#"
out = []
for owner, name in (("Rig", "Running"), ("Rig", "Walk"), ("Twin", "TwinWalk")):
    for bone in ("Hips", "Neck", "Head"):
        far = 0
        for bag in D.actions[name].layers[0].strips[0].channelbags:
            for f in bag.fcurves:
                if f'"{bone}"' in f.data_path:
                    rest = 1 if f.data_path.endswith("quaternion") and f.array_index == 0 else 0
                    far = max([far] + [abs(f.evaluate(x / 4) - rest) for x in range(4, 80)])
        out.append(round(far, 4))
out
"#;
    let moving = numbers(&mut m, motion);
    assert!(moving.iter().all(|v| *v > 0.05), "{moving:?}");
    let hold = |extra: Value| {
        let mut args =
            json!({"action": "rest_bones", "target": "object:Rig", "bones": ["Neck", "He*"]});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        args
    };
    refused(&mut m, "animate", hold(json!({"bones": []})), "needs bones");
    refused(&mut m, "animate", hold(json!({"bones": ["Tail*"]})), "Hips");
    refused(
        &mut m,
        "animate",
        hold(json!({"clips": [{"clip": "TwinWalk"}]})),
        "not a clip",
    );
    // Only the clip asked for.
    m.ok("animate", hold(json!({"clips": [{"clip": "Walk"}]})));
    let one = numbers(&mut m, motion);
    assert_eq!(one[..3], moving[..3]);
    assert!(
        one[3] == moving[3] && one[4] == 0.0 && one[5] == 0.0,
        "{one:?}"
    );
    // Then all: the hips and the other character go on, the pose follows.
    m.ok("animate", hold(json!({})));
    let all = numbers(&mut m, motion);
    assert!(
        all[0] == moving[0] && all[1] == 0.0 && all[2] == 0.0,
        "{all:?}"
    );
    assert_eq!(all[6..], moving[6..], "the other character");
    let basis = numbers(
        &mut m,
        "[c for r in D.objects['Rig'].pose.bones['Head'].matrix_basis for c in r]",
    );
    let identity: Vec<f64> = (0..16).map(|i| f64::from(i % 5 == 0)).collect();
    assert!(close(&basis, &identity, 1e-6), "{basis:?}");
    let (text, _) = m.ok("animate", hold(json!({})));
    assert!(text.contains("at rest already"), "{text}");
}

#[test]
#[ignore = "needs Blender installed"]
fn textures_are_cut_to_a_size_and_stay_so() {
    let dir = folder("resize");
    let file = path(&dir, "wide.png");
    let mut m = Mcp::launch();
    m.ok(
        "exec",
        json!({"code": format!(r#"{EMPTY}
def image(name, w, h):
    i = D.images.new(name, w, h)
    i.pixels = [0.8, 0.2, 0.1, 1.0] * (w * h)
    return i
image("Small", 32, 16).pack()
image("Square", 256, 256).pack()
bpy.ops.mesh.primitive_plane_add()
mat = D.materials.new("M")
mat.use_nodes = True
C.object.data.materials.append(mat)
"#)}),
    );
    m.ok("exec", json!({"code": "D.images.new('Wide', 256, 64)"}));
    // An image that lives in a file, which must stay as it is.
    let png = include_bytes!("../../../docs/logo.png");
    std::fs::write(&file, png).unwrap();
    m.ok(
        "material",
        json!({"name": "M", "textures": {"base_color": file}}),
    );
    let sizes = "[x for i in sorted(D.images, key=lambda i: i.name) for x in i.size]";
    let before = numbers(&mut m, sizes);

    let resize = |max: Value| json!({"action": "textures", "mode": "resize", "max_size": max});
    refused(
        &mut m,
        "material",
        json!({"action": "textures", "mode": "resize"}),
        "max_size",
    );
    refused(&mut m, "material", resize(json!(0)), "max_size");
    let (text, data) = m.ok("material", resize(json!(64)));
    assert_eq!(data["changed"].as_array().unwrap().len(), 3, "{text}");
    let after = numbers(&mut m, sizes);
    for (b, a) in before
        .as_chunks::<2>()
        .0
        .iter()
        .zip(after.as_chunks::<2>().0)
    {
        let k = (64.0 / b[0].max(b[1])).min(1.0);
        assert!(
            (a[0] - b[0] * k).abs() <= 0.5 && (a[1] - b[1] * k).abs() <= 0.5,
            "{b:?} {a:?}"
        );
    }
    assert_eq!(std::fs::read(&file).unwrap(), png, "the file on disk");
    // Edits that are only in memory: undo could not bring them back.
    m.ok(
        "exec",
        json!({"code": "i = D.images.new('Baked', 100, 100)\ni.pixels = [0.5] * 40000"}),
    );
    let mut baked = resize(json!(64));
    let (text, data) = m.ok("material", baked.clone());
    assert!(
        data["changed"] == json!([]) && text.contains("Baked (unsaved"),
        "{text}"
    );
    baked["discard_changes"] = json!(true);
    let (text, _) = m.ok("material", baked);
    assert!(text.contains("Baked: 100x100 to 64x64"), "{text}");
    m.ok(
        "exec",
        json!({"code": "D.images.remove(D.images['Baked'])"}),
    );
    // Packed, so that they are saved, and still used where they were.
    m.ok("exec", json!({"code": "for i in D.images:\n    assert i.packed_file and not i.is_dirty, i.name\n    if not i.filepath:\n        i.reload()\nassert [n.image.size[0] for n in D.materials['M'].node_tree.nodes if n.type == 'TEX_IMAGE'] == [64]"}));
    assert_eq!(numbers(&mut m, sizes), after);
    let glb = path(&dir, "small.glb");
    m.ok("file", json!({"action": "export", "path": glb, "options": {"export_image_format": "JPEG", "export_jpeg_quality": 80}}));
    let bytes = std::fs::read(&glb).unwrap();
    assert!(bytes.windows(10).any(|w| w == b"image/jpeg"));
    m.ok(
        "exec",
        json!({"code": format!("{EMPTY}\nbpy.ops.import_scene.gltf(filepath={glb:?})")}),
    );
    let exported = numbers(&mut m, sizes);
    assert_eq!(exported.iter().fold(0.0f64, |a, b| a.max(*b)), 64.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
#[ignore = "needs Blender installed"]
fn undo_brings_the_big_texture_back() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": format!("{EMPTY}\ni = D.images.new('Big', 128, 128)\ni.use_fake_user = True\ni.pixels = [0.8, 0.2, 0.1, 1.0] * (128 * 128)\ni.pack()")}));
    // Without a step of its own, which undo would take instead.
    let look = |m: &mut Mcp| {
        let size = "[*D.images['Big'].size, round(D.images['Big'].pixels[0], 1)]";
        let (text, _) = m.ok("exec", json!({"code": size, "read_only": true}));
        text.split_once(']').expect(&text).0.to_string()
    };
    m.ok(
        "material",
        json!({"action": "textures", "mode": "resize", "max_size": 32}),
    );
    let small = look(&mut m);
    assert!(small.contains("32, 32, 0.8"), "{small}");
    m.ok("undo", json!({}));
    let big = look(&mut m);
    assert!(big.contains("128, 128, 0.8"), "{big}");
}

/// A loop of 31 frames at 30 fps, as automatic riggers write them: its end is
/// at 1.033333 s, a little before frame 31.
#[test]
#[ignore = "needs Blender installed"]
fn an_imported_loop_keeps_its_last_frame() {
    let dir = folder("loop");
    let mut m = Mcp::launch();
    let walk = path(&dir, "walk.glb");
    m.ok("exec", json!({"code": format!("{CHARACTER}\nC.scene.render.fps = 30\nD.actions.remove(D.actions['Walking'])\nclip('Walk', 0.3, 32)")}));
    // From frame 0, as those files do.
    m.ok("exec", json!({"code": "for f in D.actions['Walk'].layers[0].strips[0].channelbags[0].fcurves:\n    for k in f.keyframe_points:\n        k.co.x -= 1\n    f.update()"}));
    m.ok("file", json!({"action": "export", "path": walk}));
    // Blender writes the exact time; the riggers add up steps and fall short.
    let (exact, short) = ((31.0f32 / 30.0).to_le_bytes(), 1.033_332_9f32.to_le_bytes());
    let mut glb = std::fs::read(&walk).unwrap();
    let ends: Vec<usize> = (0..glb.len() - 3)
        .filter(|i| glb[*i..*i + 4] == exact)
        .collect();
    assert!(!ends.is_empty(), "the end of the clip is in the file");
    for i in ends {
        glb[i..i + 4].copy_from_slice(&short);
    }
    std::fs::write(&walk, glb).unwrap();

    let import = json!({"action": "import_clips", "target": "object:Rig", "replace": true, "clips": [{"path": walk}]});
    let out = path(&dir, "out.glb");
    let export = json!({"action": "export", "path": out, "verify_reimport": true});

    // At 24 fps the end falls between two frames: said twice.
    m.ok(
        "exec",
        json!({"code": format!("{CHARACTER}\nC.scene.render.fps = 24")}),
    );
    let (text, _) = m.ok("animate", import.clone());
    assert!(
        text.contains("Warning") && text.contains("fps=30"),
        "{text}"
    );
    let (text, data) = m.ok("file", export.clone());
    assert_eq!(data["verify"]["parity"], false, "{text}");
    assert_eq!(data["verify"]["match"]["clips"], false, "{text}");
    assert_eq!(data["verify"]["match"]["triangles"], true, "{text}");
    assert!(text.contains("'walk' lasts 24 frames"), "{text}");

    // With the rate it names, the whole loop is there and closes.
    m.ok("exec", json!({"code": CHARACTER}));
    m.ok("animate", json!({"action": "range", "fps": 30}));
    let (text, data) = m.ok("animate", import);
    assert!(!text.contains("Warning"), "{text}");
    assert_eq!(data["clips"][0]["frames"], json!([0.0, 31.0]), "{text}");
    let (text, data) = m.ok("file", export);
    assert_eq!(data["verify"]["parity"], true, "{text}");
    assert_eq!(data["verify"]["match"]["clips"], true, "{text}");
    let (_, listed) = m.ok(
        "animate",
        json!({"action": "clips", "target": "object:Rig"}),
    );
    assert_eq!(names(&listed), ["walk"], "the check leaves nothing");
    m.ok(
        "exec",
        json!({"code": format!(r#"{EMPTY}
bpy.ops.import_scene.gltf(filepath={out:?})
arm = next(o for o in D.objects if o.type == "ARMATURE")
arm.animation_data.action = D.actions["walk"]
arm.animation_data.action_slot = D.actions["walk"].slots[0]
def pose(f):
    C.scene.frame_set(f)
    return [c for b in arm.pose.bones for r in b.matrix for c in r]
first, last, before = pose(0), pose(31), pose(28)
end = D.actions["walk"].frame_range[1] / C.scene.render.fps
assert abs(end - 31 / 30) < 1e-4, end
assert max(abs(a - b) for a, b in zip(first, last)) < 1e-4
assert max(abs(a - b) for a, b in zip(first, before)) > 1e-2
"#)}),
    );
    let _ = std::fs::remove_dir_all(dir);
}
