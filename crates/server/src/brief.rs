//! Short tool definitions, and the full ones on request.
//!
//! The list of tools travels in every session of every project. This layer
//! runs after `schema::compact_tool` and shortens only prose: names, types,
//! limits, enums and defaults stay, because the same schemas check the
//! arguments. A text it cuts ends in "…", the notes on the values of an enum
//! go, and the `help` tool returns all of it whole.

use rmcp::model::Tool;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;
use std::sync::Arc;

/// How much of each definition `tools/list` sends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Definitions {
    #[default]
    Brief,
    Full,
}

impl FromStr for Definitions {
    type Err = String;

    /// An empty BMCP_DEFINITIONS is an unset one.
    fn from_str(value: &str) -> Result<Self, String> {
        match value.trim() {
            "" | "brief" => Ok(Self::Brief),
            "full" => Ok(Self::Full),
            other => Err(format!("'{other}' is neither brief nor full")),
        }
    }
}

/// What a model needs to choose the tool. One that is not here, such as a new
/// one from upstream, keeps its own description.
const SUMMARIES: &[(&str, &str)] = &[
    (
        "animate",
        "Keyframes on any property: insert, read, clear, frame range and rate, camera_path (orbit, fly-through); clips of a character: list, import from other GLBs, rename, hold bones at rest. Check the motion with look view=frames.",
    ),
    (
        "assets",
        "Search and import free assets: Poly Haven (HDRIs, textures, models; CC0), Sketchfab and Poly Pizza (models; licence varies, needs a key).",
    ),
    (
        "bake",
        "Bake textures with Cycles (normal, AO, diffuse, roughness, emission, combined...), from high-poly to low-poly or from an object's own shading, and wire them into the material.",
    ),
    (
        "batch",
        "Several tool calls in one round trip, checked before any runs. Atomic by default: one undo step, rolled back whole if a step fails. dry_run only checks; expected_revision refuses to run on a scene that changed.",
    ),
    (
        "exec",
        "Run Python in Blender as one transaction, for what the dedicated tools do not cover. Returns output, the value of a trailing expression and a diff of the scene; an exception rolls back. read_only=true for scripts that only read.",
    ),
    (
        "file",
        "The .blend (info, open, save, save_as, save_copy, new, deps, relink, purge, dedupe, validate, diff) and 3D exchange (export with presets for unity, unreal, godot, web and print; import). Exports the given objects, else the selection with selected=true, else the whole scene; verify_reimport checks the file.",
    ),
    (
        "inspect",
        "Read only. datablock: every property of one datablock (target). docs: the Python API of the running Blender, by name or query; use it before guessing. mesh: geometry in bulk (object).",
    ),
    (
        "look",
        "See the scene as an image without changing it: angles on a sheet (default), scene camera, viewport, frames, free view, section, image files or a comparison. Shadings such as face_orientation, material_id, uv_checker and wireframe expose defects, and weights shows a bone's weights or a mask (group); labels, crop and clip help to see a detail.",
    ),
    (
        "material",
        "Principled materials from plain values and image textures: set (create or update, and assign), assign, list, replace, textures (also shrink them), repair (imported FBX and OBJ), manifest, paint (a line on the texture, by its place on the model). For anything more elaborate use nodes.",
    ),
    (
        "measure",
        "Spatial facts in world space: bounds, distance, raycast, overlaps, islands, nearest, camera_pick, surface_sample, section, placement. check validates meshes or the scene for a destination (profile general, game, print, scene, heavy); profile generated lists the usual defects of an AI-made model with their repair; mesh_edit fixes what it reports.",
    ),
    (
        "mesh_edit",
        "Process meshes: cleanup (merge, normals, fill_holes (on an imported model with distance or max_edges, or its UV seams count as holes), delete_faces, delete_loose, delete_pieces, degenerate, dissolve), decimate, subdivide, remesh, shading, boolean, symmetrize, separate, extrude, inset, bevel; set_geometry makes a mesh from verts and faces. select restricts it to part of the mesh. Reports counts.",
    ),
    (
        "modifier",
        "The modifier stack: list, add with properties, change, toggle, apply, remove, reorder. Geometry Nodes inputs go by socket name.",
    ),
    (
        "nodes",
        "Node trees as JSON (materials, worlds, geometry nodes, compositor): get, apply (build or edit), describe a node type, search types. Prefer it to node code by hand.",
    ),
    (
        "object",
        "Objects: create (primitives, lights, cameras, empties, text, curves, instances), transform, duplicate, delete, parent, join, apply, origin, fit (scale to a tile, origin at the base; or a weapon to its length, origin at the grip), collections, select, visibility, rename, convert, drop and drape onto surfaces, scatter copies, custom properties, proxy. Names or globs.",
    ),
    (
        "render",
        "Final render: run (still or animation), start in the background (then status, image, cancel), cameras or viewpoints as cells, passes. settings reads and configure sets the render settings; post denoises and grades saved images. For quick checks use look.",
    ),
    (
        "rig",
        "Skeletons and skin weights: create an armature with named bones, add_bones, bind meshes to it (automatic weights, or one bone). On bound meshes, named in objects (always needed, also by report): report, stretch (how much a clip deforms a region), normalize, limit, assign, remove, transfer, deform on or off, merge bones; curl closes hands that have no finger bones by bending the mesh; mask and remove_mask keep a selection as a vertex group; attach hangs a weapon from a hand and held checks it through a clip. select picks vertices in the rest pose, also by connected surface; dry_run only reports. Before repairing a face that deforms, read help tool=rig.",
    ),
    (
        "scene",
        "Overview of the scene, one line per object, filtered by name, type, collection or selection. Start here. view_layer_action manages view layers.",
    ),
    (
        "set",
        "Set properties of any datablock by name, the write side of inspect. Wrong names or values come back with the valid ones.",
    ),
    (
        "stage",
        "Set up a scene for a good render in one call: camera framing the targets (perspective, or ortho isometric), lighting, world, ground, colour management, engine and resolution. Its Stage_* objects are replaced when called again. viewpoint_action saves and loads viewpoints.",
    ),
    (
        "uv",
        "UVs: smart project, unwrap, cube, cylinder, sphere, lightmap, repack, planar, transform, transfer, align, and a read-only audit. Needed before textures and baking.",
    ),
];

/// A sentence that ends before this is kept, even if the next one is not.
const SHORTEST: usize = 12;

/// Shortens the prose of a definition in place.
pub fn shorten(tool: &mut Tool) {
    if let Some((_, text)) = SUMMARIES.iter().find(|(name, _)| *name == tool.name) {
        tool.description = Some(Cow::Borrowed(text));
    }
    let mut schema = tool.input_schema.as_ref().clone();
    walk(&mut schema);
    tool.input_schema = Arc::new(schema);
}

fn walk(map: &mut Map<String, Value>) {
    let choices = map.contains_key("enum");
    if let Some(Value::String(text)) = map.get("description") {
        // The docs of an enum's variants repeat its names, listed beside them.
        let short = if choices { None } else { first_sentence(text) };
        match (choices, short) {
            (true, _) => {
                map.remove("description");
            }
            (false, Some(short)) => {
                map.insert("description".into(), Value::String(short));
            }
            (false, None) => {}
        }
    }
    for (key, child) in map.iter_mut() {
        // `properties` maps names to schemas: a property may be called
        // "description" or "enum" itself.
        if matches!(key.as_str(), "properties" | "$defs") {
            for schema in child.as_object_mut().into_iter().flat_map(Map::values_mut) {
                schema.as_object_mut().into_iter().for_each(walk);
            }
        } else {
            descend(child);
        }
    }
}

fn descend(v: &mut Value) {
    match v {
        Value::Object(map) => walk(map),
        Value::Array(items) => items.iter_mut().for_each(descend),
        _ => {}
    }
}

/// The first sentence and a mark, or None when there is no more than that.
fn first_sentence(text: &str) -> Option<String> {
    let end = text
        .match_indices(". ")
        .map(|(i, _)| i)
        // Not after "e.g." or "i.e.", and a default is worth its few words.
        .find(|i| {
            *i >= SHORTEST
                && !text[..*i].ends_with("e.g")
                && !text[..*i].ends_with("i.e")
                && !text[i + 2..].starts_with("Default")
        })?;
    // A warning that something goes away is not left for `help`.
    if text[end..].contains("deleted") {
        return None;
    }
    Some(format!("{}…", &text[..end]))
}

/// The full definitions, kept for `help`.
#[derive(Default)]
pub struct Manual(BTreeMap<String, Tool>);

impl Manual {
    pub fn add(&mut self, tool: &Tool) {
        self.0.insert(tool.name.to_string(), tool.clone());
    }

    /// The whole text of a tool, or of some of its arguments.
    pub fn page(&self, name: &str, args: &[String]) -> Result<String, String> {
        let tool = self.0.get(name).ok_or_else(|| {
            let known: Vec<&str> = self.0.keys().map(String::as_str).collect();
            format!("no tool '{name}'; there are: {}", known.join(", "))
        })?;
        let schema = tool.input_schema.as_ref();
        let empty = Map::new();
        let object = |key: &str| schema.get(key).and_then(Value::as_object).unwrap_or(&empty);
        let (all, defs) = (object("properties"), object("$defs"));
        let mut lines = Vec::new();
        let mut used = BTreeSet::new();
        if args.is_empty() {
            lines.push(tool.description.as_deref().unwrap_or_default().to_string());
        } else if let Some(bad) = args.iter().find(|a| !all.contains_key(*a)) {
            let known: Vec<&str> = all.keys().map(String::as_str).collect();
            return Err(format!(
                "{name} has no argument '{bad}'; it takes: {}",
                known.join(", ")
            ));
        }
        for (key, value) in all {
            if args.is_empty() || args.contains(key) {
                lines.push(format!("- {key}: {value}"));
                references(value, defs, &mut used);
            }
        }
        for def in used {
            lines.push(format!("$defs/{def}: {}", defs[&def]));
        }
        Ok(lines.join("\n"))
    }
}

/// Names of the shared definitions a schema uses, directly or through others.
fn references(v: &Value, defs: &Map<String, Value>, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(map) => {
            if let Some(def) = map
                .get("$ref")
                .and_then(Value::as_str)
                .and_then(|r| r.strip_prefix("#/$defs/"))
                && let Some(next) = defs.get(def)
                && out.insert(def.to_string())
            {
                references(next, defs, out);
            }
            map.values().for_each(|v| references(v, defs, out));
        }
        Value::Array(items) => items.iter().for_each(|v| references(v, defs, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tool() -> Tool {
        let schema = json!({
            "type": "object",
            "required": ["mode"],
            "properties": {
                "mode": {"$ref": "#/$defs/Mode", "default": "a"},
                "size": {"description": "Longer side in pixels. Large ones are slow. Ask first.", "type": "integer", "maximum": 9},
                "path": {"description": "Where, e.g. C:/x.png. Overwritten.", "type": "string"},
                "tool": {"description": "The cutter object. It is deleted afterwards.", "type": "string"},
                "gap": {"description": "Space left. Default: none. In metres.", "type": "number"},
                "description": {"description": "A name. And more.", "type": "string"},
                "deep": {"type": "array", "items": {"$ref": "#/$defs/Outer"}}
            },
            "$defs": {
                "Mode": {"type": "string", "enum": ["a", "b"], "description": "a: First. | b: Second."},
                "Outer": {"type": "object", "properties": {"in": {"$ref": "#/$defs/Mode"}}}
            }
        });
        let Value::Object(schema) = schema else {
            unreachable!()
        };
        Tool::new("sample", "Does it. All of it.", Arc::new(schema))
    }

    #[test]
    fn only_prose_is_cut() {
        let mut short = tool();
        shorten(&mut short);
        // No summary of its own: the description stays.
        assert_eq!(short.description.as_deref(), Some("Does it. All of it."));
        let s = Value::Object(short.input_schema.as_ref().clone());
        let p = &s["properties"];
        assert_eq!(
            p["size"],
            json!({"description": "Longer side in pixels…", "type": "integer", "maximum": 9})
        );
        assert_eq!(p["path"]["description"], "Where, e.g. C:/x.png…");
        assert_eq!(
            p["tool"]["description"],
            "The cutter object. It is deleted afterwards."
        );
        assert_eq!(p["gap"]["description"], "Space left. Default: none…");
        assert_eq!(p["description"]["type"], "string");
        assert_eq!(p["mode"], json!({"$ref": "#/$defs/Mode", "default": "a"}));
        assert_eq!(
            s["$defs"]["Mode"],
            json!({"type": "string", "enum": ["a", "b"]})
        );
        assert_eq!(s["required"], json!(["mode"]));
    }

    #[test]
    fn the_manual_has_it_all() {
        let mut manual = Manual::default();
        manual.add(&tool());
        let page = manual.page("sample", &[]).unwrap();
        for said in ["All of it.", "Ask first.", "b: Second."] {
            assert!(page.contains(said), "{page}");
        }
        let one = manual.page("sample", &["deep".into()]).unwrap();
        assert!(
            one.contains("b: Second.") && one.contains("$defs/Outer") && !one.contains("size"),
            "{one}"
        );
        assert!(manual.page("samples", &[]).unwrap_err().contains("sample"));
        assert!(
            manual
                .page("sample", &["sise".into()])
                .unwrap_err()
                .contains("size")
        );
    }
}
