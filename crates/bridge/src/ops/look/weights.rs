//! `look shading=weights`: a vertex group, a bone or a mask, as colours.

use crate::error::{OpErr, invalid};
use crate::px::{Obj, Px};
use bmcp_proto::{LookArgs, Shading};
use pyo3::types::PyAnyMethods;
use std::collections::BTreeSet;

/// Groups named when the one asked for does not exist.
const MAX_NAMED: usize = 30;

/// `framed` views are drawn by this tool, so its shadings apply to them.
pub(super) fn check(a: &LookArgs, framed: bool) -> Result<(), OpErr> {
    if a.shading == Shading::Weights && !framed {
        return Err(invalid(
            "shading=weights works with view=camera, angles, frames, viewpoints, cameras, pose or section",
        ));
    }
    match (a.shading == Shading::Weights, &a.group) {
        (true, None) => Err(invalid(
            "shading=weights needs group: the bone or the mask to show",
        )),
        (false, Some(_)) => Err(invalid("group is for shading=weights only")),
        _ => Ok(()),
    }
}

/// The visible meshes that lack the group; an error if all of them do.
pub(super) fn without_group(
    scene: &Obj<'_>,
    a: &LookArgs,
    major: u32,
) -> Result<Vec<String>, OpErr> {
    if major < 5 {
        return Err(invalid(
            "shading=weights needs Blender 5: the engine used for it in Blender 4 does not read vertex groups",
        ));
    }
    let wanted = a.group.as_deref().unwrap_or_default();
    let (mut without, mut others) = (Vec::new(), BTreeSet::new());
    let mut found = false;
    for o in scene.g("objects")?.each()? {
        if o.string("type")? != "MESH" || o.b("hide_render")? {
            continue;
        }
        let groups = o.g("vertex_groups")?;
        if groups.contains(wanted)? {
            found = true;
            continue;
        }
        for g in groups.each()? {
            others.insert(g.string("name")?);
        }
        without.push(o.string("name")?);
    }
    if found {
        return Ok(without);
    }
    let shown: Vec<&str> = others.iter().map(String::as_str).take(MAX_NAMED).collect();
    Err(invalid(format!(
        "no visible mesh has a vertex group named '{wanted}'; there are: {}{}",
        if shown.is_empty() {
            "none".into()
        } else {
            shown.join(", ")
        },
        if others.len() > shown.len() {
            ", ..."
        } else {
            ""
        }
    )))
}
