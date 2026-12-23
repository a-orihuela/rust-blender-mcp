//! `measure action=check profile=generated`: the usual defects of a model made
//! by AI, each with the call that repairs it. generated.py finds them.

use super::*;
use crate::error::OpResult;
use crate::ops::util::update;
use bmcp_proto::Reply;
use serde_json::{Value, json};

const FIND: &str = include_str!("generated.py");

type Found = Vec<(String, String, Vec<(String, String, String)>)>;

pub fn run(py: Python<'_>, objects: &[Obj<'_>]) -> OpResult {
    // The bone shapes that the importer leaves are no part of the model.
    let mut meshes = Vec::new();
    for o in objects {
        if o.string("type")? != "MESH" {
            return Err(invalid(format!(
                "'{}' is not a mesh: check takes meshes",
                o.string("name")?
            )));
        }
        meshes.push(o.clone());
    }
    if meshes.is_empty() {
        return Ok(Reply::text("No mesh objects to check."));
    }
    update(py);
    let scope = PyDict::new(py);
    scope.set_item("bmesh", py.import("bmesh")?)?;
    scope.set_item("OBJECTS", meshes)?;
    run_source(py, HOLES, &scope)?;
    run_source(py, NAMES, &scope)?;
    run_source(py, FIND, &scope)?;
    let found: Found = py
        .eval(
            c"[(n, s, [(l, t, __import__('json').dumps(d)) for l, t, d in f]) for n, s, f in report]",
            Some(&scope),
            None,
        )?
        .extract()?;
    let (mut out, mut data) = (String::new(), Vec::new());
    let mut warnings = 0;
    for (name, summary, defects) in &found {
        out.push_str(&format!("{name}: {summary}\n"));
        let mut list = Vec::new();
        for (level, text, more) in defects {
            warnings += usize::from(level == "WARN");
            out.push_str(&format!("  {level:<5} {text}\n"));
            let mut entry: Value = serde_json::from_str(more).unwrap_or_default();
            entry["level"] = json!(level.to_lowercase());
            entry["text"] = json!(text);
            list.push(entry);
        }
        if defects.is_empty() {
            out.push_str("  ok\n");
        }
        data.push(json!({"name": name, "defects": list}));
    }
    out.push_str(&format!(
        "{} object(s), {warnings} to repair. Measured in the rest pose; selections in the calls are too.\nNot measurable, so look at each model alone and from close: a part that was never made (a blade, a finger), a face painted wrong (material action=paint), plates on a fist. What hangs from a bone: rig action=held.\n",
        found.len()
    ));
    Ok(Reply {
        text: out,
        data: Some(json!({"objects": data, "warnings": warnings})),
        ..Default::default()
    })
}
