//! End-to-end tests of what this fork changes in upstream's tools. Needs
//! Blender installed, so they are ignored by default; see e2e.rs.

mod support;

use serde_json::json;
use support::Mcp;

/// A skinned box with a clip, and a small piece like an eyebrow beside it.
const SKINNED: &str = r#"
for o in list(D.objects):
    D.objects.remove(o)
arm = D.objects.new("Rig", D.armatures.new("Rig"))
C.scene.collection.objects.link(arm)
C.view_layer.objects.active = arm
bpy.ops.object.mode_set(mode="EDIT")
b = arm.data.edit_bones.new("Root")
b.head, b.tail = (0, 0, 0), (0, 0, 1)
bpy.ops.object.mode_set(mode="OBJECT")
bpy.ops.mesh.primitive_cube_add(size=1)
body = C.object
body.name = "Body"
body.data.materials.append(D.materials.new("Skin"))
body.parent = arm
body.modifiers.new("Armature", "ARMATURE").object = arm
body.vertex_groups.new(name="Root").add(range(8), 1.0, "REPLACE")
arm.animation_data_create().action = D.actions.new("Nod")
for f in (1, 10):
    arm.pose.bones["Root"].location.x = f / 10
    arm.pose.bones["Root"].keyframe_insert("location", frame=f)
"#;

#[test]
#[ignore = "needs Blender installed"]
fn a_rigged_export_is_verified_and_a_missing_armature_named() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": SKINNED}));
    let dir = std::env::temp_dir().join(format!("bmcp_fixes_{}", std::process::id()));
    let path = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");

    // The importer's bone shape is not part of the file (it is there after an
    // import, too, where the exporter leaves it out).
    let (text, data) = m.ok(
        "file",
        json!({"action": "export", "path": path("whole.glb"), "verify_reimport": true}),
    );
    assert_eq!(data["verify"]["parity"], true, "{text}");
    assert_eq!(data["missing_armatures"], json!([]), "{text}");
    assert!(!text.contains("Warning"), "{text}");
    m.ok(
        "file",
        json!({"action": "import", "path": path("whole.glb")}),
    );
    let (text, data) = m.ok(
        "file",
        json!({"action": "export", "path": path("again.glb"), "verify_reimport": true}),
    );
    assert_eq!(data["verify"]["parity"], true, "{text}");

    let (text, data) = m.ok(
        "file",
        json!({"action": "export", "objects": ["Body"], "path": path("alone.glb")}),
    );
    assert!(
        text.contains("'Body' is bound to 'Rig', which was not exported"),
        "{text}"
    );
    assert_eq!(data["missing_armatures"], json!(["Rig"]), "{text}");
    // A format without rigs has nothing to warn about.
    let (text, _) = m.ok(
        "file",
        json!({"action": "export", "objects": ["Body"], "path": path("alone.stl")}),
    );
    assert!(!text.contains("Warning"), "{text}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "needs Blender installed"]
fn small_pieces_go_and_seams_do_not_count_as_pieces() {
    let mut m = Mcp::launch();
    // A cube whose faces are split like an import's, an eyebrow of two faces
    // at x 3 and crumbs at x 5 and 6.
    m.ok(
        "exec",
        json!({"code": r#"
import bmesh
bm = bmesh.new()
bmesh.ops.create_cube(bm, size=1)
bmesh.ops.split_edges(bm, edges=bm.edges[:])
def strip(x, n):
    top = [(bm.verts.new((x + i / 10, 0, 0)), bm.verts.new((x + i / 10, 0, 0.1))) for i in range(n + 1)]
    for (a, b), (c, d) in zip(top, top[1:]):
        bm.faces.new((a, c, d, b))
strip(3, 2)
strip(5, 1)
strip(6, 1)
me = D.meshes.new("Split")
bm.to_mesh(me)
C.scene.collection.objects.link(D.objects.new("Split", me))
"#}),
    );
    let (text, _) = m.ok(
        "measure",
        json!({"action": "islands", "objects": ["Split"]}),
    );
    assert!(
        text.contains("Split: 9 island(s)") && text.contains("only 4 if vertices"),
        "{text}"
    );
    let edit = |more: serde_json::Value| {
        let mut args = json!({"objects": ["Split"], "op": "delete_pieces"});
        args.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        args
    };
    for (args, why) in [
        (edit(json!({})), "needs max_faces"),
        (edit(json!({"max_faces": 100})), "leave it empty"),
        (edit(json!({"op": "merge", "max_faces": 1})), "no other op"),
    ] {
        let (failed, text, _) = m.call("mesh_edit", args);
        assert!(failed && text.contains(why), "{text}");
    }
    // Only the crumb in the box, though the eyebrow is as small as asked.
    let (text, data) = m.ok(
        "mesh_edit",
        edit(json!({"max_faces": 2, "select": {"bounds": [[4.9, -1, -1], [5.5, 1, 1]]}})),
    );
    assert!(
        text.contains("1 of 4 pieces deleted (1 faces)") && text.contains("-> 34v 9f"),
        "{text}"
    );
    assert_eq!(data["objects"][0]["deleted_pieces"], json!([1]));
    // Half of the eyebrow is not the whole piece.
    let (text, _) = m.ok(
        "mesh_edit",
        edit(json!({"max_faces": 2, "select": {"bounds": [[3.0, -1, -1], [3.1, 1, 1]]}})),
    );
    assert!(text.contains("0 of 3 pieces deleted"), "{text}");
    // The cube's faces are pieces of one only through its seams: it stays.
    let (text, _) = m.ok("mesh_edit", edit(json!({"max_faces": 1})));
    assert!(text.contains("1 of 3 pieces deleted"), "{text}");
    let (text, _) = m.ok("mesh_edit", json!({"objects": ["Split"], "op": "merge"}));
    assert!(text.contains("14v 8f"), "{text}");
    let (text, _) = m.ok(
        "measure",
        json!({"action": "islands", "objects": ["Split"]}),
    );
    assert!(
        text.contains("2 island(s)") && !text.contains("only"),
        "{text}"
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn holes_blender_gives_up_on_are_filled_or_reported() {
    let mut m = Mcp::launch();
    // The hole 0-1-2-3 of a creased mesh: both of its diagonals are edges.
    m.ok(
        "exec",
        json!({"code": r#"
import bmesh
co = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (0.5, -1, 0), (-1, 0.5, 0), (0.6, 0.4, 1), (0.4, 0.6, 1), (0.5, 0.5, -1)]
faces = [(1, 0, 4), (3, 1, 2), (0, 3, 5), (1, 3, 6), (0, 2, 7), (2, 0, 8)]
me = D.meshes.new("Crease")
me.from_pydata(co, [], faces)
me.polygons.foreach_set("material_index", [1] * 6)
C.scene.collection.objects.link(D.objects.new("Crease", me))
bm = bmesh.new()
bm.from_mesh(me)
rim = [bm.edges.get([bm.verts[a], bm.verts[b]]) for a, b in ((0, 1), (1, 2), (2, 3), (3, 0))] if not bm.verts.ensure_lookup_table() else []
assert all(e.is_boundary for e in rim)
me["rim"] = [e.index for e in rim]
bmesh.ops.holes_fill(bm, edges=rim, sides=0)
assert len(bm.faces) == 6, "Blender fills this by itself: nothing is tested"
"#}),
    );
    let (text, _) = m.ok(
        "exec",
        json!({"code": "list(D.meshes['Crease']['rim'])", "read_only": true}),
    );
    let rim: Vec<usize> =
        serde_json::from_str(text.trim().trim_start_matches("=> ")).expect("edge indices");
    let (text, data) = m.ok(
        "mesh_edit",
        json!({"objects": ["Crease"], "op": "fill_holes", "select": {"domain": "edge", "indices": rim}}),
    );
    assert_eq!(data["objects"][0]["open_borders"], 0, "{text}");
    m.ok(
        "exec",
        json!({"read_only": true, "code": r#"
me = D.meshes["Crease"]
assert len(me.polygons) == 7
assert set(me.polygons[6].vertices) == {0, 1, 2, 3} and me.polygons[6].material_index == 1
"#}),
    );
    // Part of a border is no hole.
    m.ok(
        "exec",
        json!({"code": "bpy.ops.mesh.primitive_grid_add(x_subdivisions=4, y_subdivisions=4, size=2)"}),
    );
    let (text, data) = m.ok(
        "mesh_edit",
        json!({"objects": ["Grid"], "op": "fill_holes", "select": {"indices": [0]}}),
    );
    assert_eq!(data["objects"][0]["open_borders"], 1, "{text}");
    assert!(
        text.contains("counts unchanged") && text.contains("1 open border(s) left"),
        "{text}"
    );
}

#[test]
#[ignore = "needs Blender installed"]
fn filling_holes_does_not_give_lone_faces_a_second_skin() {
    let mut m = Mcp::launch();
    // Hair cards: one alone, and two that touch at a corner.
    m.ok(
        "exec",
        json!({"code": r#"
def add(name, co, faces):
    me = D.meshes.new(name)
    me.from_pydata(co, [], faces)
    C.scene.collection.objects.link(D.objects.new(name, me))
add("Card", [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)], [(0, 1, 2, 3)])
add("Cards", [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0), (2, 1, 0), (2, 2, 0), (1, 2, 0)], [(0, 1, 2, 3), (2, 4, 5, 6)])
"#}),
    );
    for name in ["Card", "Cards"] {
        let (text, data) = m.ok("mesh_edit", json!({"objects": [name], "op": "fill_holes"}));
        assert!(text.contains("counts unchanged"), "{text}");
        assert_eq!(data["objects"][0]["open_borders"], 1, "{text}");
    }
}

#[test]
#[ignore = "needs Blender installed"]
fn exec_tells_groups_and_bones_and_does_not_export() {
    let mut m = Mcp::launch();
    m.ok("exec", json!({"code": SKINNED}));
    let (text, _) = m.ok(
        "exec",
        json!({"code": "D.objects['Body'].vertex_groups.new(name='Extra')\nC.view_layer.objects.active = D.objects['Rig']\nbpy.ops.object.mode_set(mode='EDIT')\nb = D.objects['Rig'].data.edit_bones.new('Tip')\nb.tail = (0, 0, 2)\nbpy.ops.object.mode_set(mode='OBJECT')"}),
    );
    assert!(
        text.contains("+vertex group Extra") && text.contains("bones 1 -> 2"),
        "{text}"
    );
    let (text, _) = m.ok(
        "exec",
        json!({"code": "D.objects['Body'].vertex_groups['Root'].add([0], 0.5, 'REPLACE')"}),
    );
    assert!(
        text.contains("weights and vertex positions are not compared"),
        "{text}"
    );
    let path = std::env::temp_dir().join(format!("bmcp_guard_{}.glb", std::process::id()));
    let literal = json!(path.to_string_lossy());
    for code in [
        format!("bpy.ops.export_scene.gltf(filepath={literal})"),
        format!("bpy.ops.wm.obj_export(filepath={literal})"),
        format!("getattr(bpy.ops, 'export_' + 'scene').gltf(filepath={literal})"),
    ] {
        let (failed, text, _) = m.call("exec", json!({"code": code}));
        assert!(failed && text.contains("not allowed"), "{text}");
    }
    assert!(!path.exists());
}
