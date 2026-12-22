//! `rig action=mask` and `remove_mask`: selections stored as vertex groups
//! that are not bones, so that they are not weights and are not exported.

use super::*;
use bmcp_geom::skeleton::MAX_NAME;

pub(super) fn check(a: &RigArgs) -> Result<(), OpErr> {
    use RigAction::{Mask, RemoveMask};
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(invalid(msg)) };
    let act = a.action;
    need(
        a.group.is_none() || matches!(act, Mask | RemoveMask),
        "group is for mask and remove_mask; the other actions take select.group",
    )?;
    if !matches!(act, Mask | RemoveMask) {
        return Ok(());
    }
    let name = a.group.as_deref().unwrap_or_default();
    need(
        !name.trim().is_empty(),
        "mask and remove_mask need group: the name of the mask",
    )?;
    need(
        name.len() <= MAX_NAME,
        "the name of a group has at most 63 bytes",
    )?;
    need(
        a.select.is_some() == (act == Mask),
        "mask needs select, the vertices to store; remove_mask takes none",
    )
}

/// The vertices with a weight over 0.5 in a group; none if it is not there.
pub(super) fn members(skin: &Skin<'_>, name: &str) -> Result<HashSet<usize>, OpErr> {
    let mut out = HashSet::new();
    let group = skin.obj.g("vertex_groups")?.call_method1("get", (name,))?;
    if group.is_none() {
        return Ok(out);
    }
    let wanted = group.g("index")?.extract::<usize>()?;
    for (i, v) in skin.mesh.g("vertices")?.try_iter()?.enumerate() {
        for g in v?.g("groups")?.try_iter()? {
            let g = g?;
            if g.g("group")?.extract::<usize>()? == wanted && g.g("weight")?.extract::<f32>()? > 0.5
            {
                out.insert(i);
            }
        }
    }
    Ok(out)
}

/// Refuses a group that no mesh has, which would select nothing.
pub(super) fn exists(skins: &[Skin<'_>], name: &str) -> Result<(), OpErr> {
    for skin in skins {
        if skin.obj.g("vertex_groups")?.contains(name)? {
            return Ok(());
        }
    }
    Err(invalid(format!(
        "no mesh here has a vertex group named '{name}'"
    )))
}

/// The group in the way or to delete, which must not be locked.
fn old<'py>(skin: &Skin<'py>, name: &str) -> Result<Option<Obj<'py>>, OpErr> {
    let group = skin.obj.g("vertex_groups")?.call_method1("get", (name,))?;
    if group.is_none() {
        return Ok(None);
    }
    if group.b("lock_weight")? {
        return Err(invalid(format!(
            "the vertex group '{name}' of '{}' is locked; unlock it (lock_weight) to change it",
            skin.name
        )));
    }
    Ok(Some(group))
}

pub(super) fn run(py: Python<'_>, a: &RigArgs) -> OpResult {
    let (rig, skins) = scope(py, a)?;
    let name = a.group.as_deref().unwrap_or_default();
    if rig.bones.iter().any(|b| b.name == name) {
        return Err(invalid(format!(
            "'{name}' is a bone of '{}', so its group holds weights: {}",
            rig.name,
            if a.action == RigAction::Mask {
                "give the mask another name"
            } else {
                "remove takes a bone off its vertices"
            }
        )));
    }
    let store = a.action == RigAction::Mask;
    if !store {
        exists(&skins, name)?;
    }
    one_mesh(&skins, a.select.as_ref())?;
    // Every selection is read first: it may name the group it replaces.
    let mut work = Vec::new();
    for skin in &skins {
        let picked = if store {
            pick(&rig, skin, a)?
        } else {
            Picked::default()
        };
        let old = old(skin, name)?;
        if store && old.is_some() && !a.replace {
            return Err(invalid(format!(
                "'{}' already has a vertex group named '{name}': pass replace=true to store the new one in its place",
                skin.name
            )));
        }
        work.push((skin, picked, old));
    }
    if store && work.iter().all(|(_, p, _)| p.verts.is_empty()) {
        return Err(invalid("the selection has no vertices to store"));
    }
    let mut parts = Vec::new();
    for (skin, picked, old) in work {
        let had = old.is_some();
        let n = picked.verts.len();
        if !a.dry_run {
            let groups = skin.obj.g("vertex_groups")?;
            if let Some(old) = old {
                groups.call_method1("remove", (old,))?;
            }
            if n > 0 {
                let all: Vec<usize> = picked.verts.iter().map(|(i, _)| *i).collect();
                groups
                    .kw("new", &kwargs!(py, "name" => name))?
                    .call_method1("add", (all, 1.0, "REPLACE"))?;
            }
        }
        let mut lines = vec![format!(
            "{}: {}",
            skin.name,
            match (store, had) {
                (true, true) => format!("{n} vertices in '{name}', which was there before"),
                (true, false) => format!("{n} vertices in '{name}'"),
                (false, true) => format!("without '{name}'"),
                (false, false) => format!("had no '{name}'"),
            }
        )];
        lines.extend(picked.notes.iter().map(|n| format!("  {n}")));
        parts.push((
            lines.join("\n"),
            json!({
                "name": skin.name,
                "vertices": skin.rows.len(),
                "selected": n,
                "replaced": had && store,
                "removed": had && !store,
                "notes": picked.notes,
            }),
        ));
    }
    if !a.dry_run {
        update(py);
    }
    Ok(finish(a, &rig, parts, Vec::new()))
}
