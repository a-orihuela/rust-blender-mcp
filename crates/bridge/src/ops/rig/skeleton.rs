//! `rig action=create`, `add_bones` and `bind`: makes a skeleton and ties
//! meshes to it. What a list of bones needs is checked in bmcp_geom::skeleton.

use super::*;
use crate::ops::util::{real_users, set_parent};
use bmcp_geom::skeleton::{MAX_NAME, Placed, Wanted, plan};

pub(super) fn check(a: &RigArgs) -> Result<(), OpErr> {
    use RigAction::*;
    let act = a.action;
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(invalid(msg)) };
    need(
        a.armature.is_none() || matches!(act, Create | Bind | RigAction::Attach),
        "armature is for create, bind and attach; the other actions take the armature in objects",
    )?;
    need(
        a.new_bones.is_empty() || matches!(act, Create | AddBones),
        "new_bones is for create and add_bones",
    )?;
    need(
        !a.replace || matches!(act, Bind | Mask),
        "replace is for bind and mask only",
    )?;
    if !act.is_skeleton() {
        return Ok(());
    }
    need(
        a.select.is_none(),
        "create, add_bones and bind take no select; assign gives a region to a bone afterwards",
    )?;
    need(
        a.objects.is_empty() || act != Create,
        "create takes no objects: name the new armature with armature, and bind meshes to it afterwards",
    )?;
    need(
        a.armature.as_deref().is_some_and(|n| !n.trim().is_empty()) || act == AddBones,
        "create and bind need armature: the name of the armature",
    )?;
    need(
        !a.new_bones.is_empty() || act == Bind,
        "create and add_bones need new_bones: [{name, head, tail, parent}, ...]",
    )
}

fn planned(existing: &[(&str, V3)], a: &RigArgs) -> Result<Vec<Placed>, OpErr> {
    let wanted: Vec<Wanted> = a
        .new_bones
        .iter()
        .map(|b| Wanted {
            name: b.name.clone(),
            parent: b.parent.clone(),
            head: b.head,
            tail: b.tail,
        })
        .collect();
    plan(existing, &wanted).map_err(invalid)
}

/// Makes the bones, which are in world space, in edit mode.
fn build(py: Python<'_>, arm: &Obj<'_>, a: &RigArgs, order: &[Placed]) -> Result<(), OpErr> {
    let name = arm.string("name")?;
    let inverse = arm
        .g("matrix_world")?
        .call_method0("inverted")
        .map_err(|_| {
            invalid(format!(
                "'{name}' has a scale of 0, so no place in the world is inside it"
            ))
        })?;
    let inverse = m34(&inverse.extract::<Vec<Vec<f64>>>()?);
    let data = arm.g("data")?;
    let selection = select_only(py, std::slice::from_ref(arm))?;
    mode_set(py, "EDIT")?;
    // With it on, placing a bone also moves the one on the other side.
    let mirror = data.b("use_mirror_x")?;
    data.setattr("use_mirror_x", false)?;
    let edited = (|| -> PyResult<()> {
        let bones = data.g("edit_bones")?;
        for p in order {
            let b = &a.new_bones[p.index];
            let bone = bones.call_method1("new", (b.name.as_str(),))?;
            bone.setattr("head", weights::transform(&inverse, p.head))?;
            bone.setattr("tail", weights::transform(&inverse, b.tail))?;
            bone.setattr("use_deform", b.deform.unwrap_or(true))?;
            if let Some(parent) = &b.parent {
                bone.setattr("parent", bones.get_item(parent.as_str())?)?;
                bone.setattr("use_connect", p.connected)?;
            }
        }
        Ok(())
    })();
    mode_set(py, "OBJECT")?;
    data.setattr("use_mirror_x", mirror)?;
    edited?;
    selection.restore();
    update(py);
    // Blender drops bones that are too short for it when edit mode ends.
    let made = data.g("bones")?;
    for b in &a.new_bones {
        if !made.contains(b.name.as_str())? {
            return Err(invalid(format!(
                "Blender did not keep the bone '{}': it is too short at the scale of '{name}'",
                b.name
            )));
        }
    }
    Ok(())
}

fn reply(a: &RigArgs, armature: &str, order: &[Placed], notes: Vec<String>) -> Reply {
    let (action, done) = match (a.action, a.dry_run) {
        (RigAction::Create, false) => ("create", "Created armature"),
        (RigAction::Create, true) => ("create", "Would create armature"),
        (_, false) => ("add_bones", "Added to"),
        (_, true) => ("add_bones", "Would add to"),
    };
    let mut lines = vec![format!("{done} '{armature}', {} bones:", order.len())];
    let mut bones = Vec::new();
    for (at, p) in order.iter().enumerate() {
        let b = &a.new_bones[p.index];
        let deform = b.deform.unwrap_or(true);
        if at < MAX_LISTED {
            let v = |p: V3| vec3(p.map(|c| c as f32));
            lines.push(format!(
                "  {}: {} to {}{}{}",
                b.name,
                v(p.head),
                v(b.tail),
                match &b.parent {
                    Some(parent) if p.connected => format!(", connected to {parent}"),
                    Some(parent) => format!(", child of {parent}"),
                    None => String::new(),
                },
                if deform { "" } else { ", does not deform" }
            ));
        }
        bones.push(json!({
            "name": b.name,
            "parent": b.parent,
            "head": p.head,
            "tail": b.tail,
            "connected": p.connected,
            "deform": deform,
        }));
    }
    if order.len() > MAX_LISTED {
        lines.push(format!("  ... {} more bones", order.len() - MAX_LISTED));
    }
    lines.extend(notes.iter().cloned());
    Reply {
        text: lines.join("\n"),
        data: Some(json!({
            "action": action,
            "armature": armature,
            "dry_run": a.dry_run,
            "bones": bones,
            "notes": notes,
        })),
        ..Default::default()
    }
}

pub(super) fn create(py: Python<'_>, a: &RigArgs) -> OpResult {
    let name = a.armature.as_deref().unwrap_or_default();
    if name.len() > MAX_NAME {
        return Err(invalid(format!(
            "the name '{name}' is too long: Blender keeps {MAX_NAME} bytes"
        )));
    }
    let order = planned(&[], a)?;
    let bpy = bpy(py)?;
    let objects = bpy.path("data.objects")?;
    if !objects.call_method1("get", (name,))?.is_none() {
        return Err(invalid(format!(
            "there is already an object named '{name}'; action=add_bones adds bones to an armature"
        )));
    }
    if !a.dry_run {
        let data = bpy.path("data.armatures")?.call_method1("new", (name,))?;
        let arm = objects.call_method1("new", (name, &data))?;
        // As the add operators do, except into a collection left out of the
        // view layer, where nothing can be edited.
        let coll = bpy.path("context.view_layer.active_layer_collection")?;
        let coll = if coll.b("exclude")? {
            bpy.path("context.scene.collection")?
        } else {
            coll.g("collection")?
        };
        coll.g("objects")?.call_method1("link", (&arm,))?;
        update(py);
        build(py, &arm, a, &order)?;
    }
    Ok(reply(a, name, &order, Vec::new()))
}

/// The one armature in `objects`, given itself or by a mesh bound to it.
fn armature_in<'py>(py: Python<'py>, a: &RigArgs) -> Result<Obj<'py>, OpErr> {
    let mut found: Option<Obj<'py>> = None;
    for o in lookup::objects(py, &a.objects)? {
        let name = o.string("name")?;
        let arm = match o.string("type")?.as_str() {
            "ARMATURE" => Some(o),
            "MESH" => armature_of(&o)?,
            _ => None,
        }
        .ok_or_else(|| {
            invalid(format!(
                "'{name}' is neither an armature nor a mesh bound to one"
            ))
        })?;
        match &found {
            Some(first) if pointer(first)? != pointer(&arm)? => {
                return Err(invalid(format!(
                    "add_bones takes one armature, and these are '{}' and '{}'",
                    first.string("name")?,
                    arm.string("name")?
                )));
            }
            _ => found = Some(arm),
        }
    }
    found.ok_or_else(|| invalid("no armature given"))
}

pub(super) fn add(py: Python<'_>, a: &RigArgs) -> OpResult {
    let rig = Rig::read(armature_in(py, a)?)?;
    let existing: Vec<(&str, V3)> = rig
        .bones
        .iter()
        .map(|b| (b.name.as_str(), b.tail))
        .collect();
    let order = planned(&existing, a)?;
    let bound = bound_meshes(py, &rig.data)?;
    let mut notes = Vec::new();
    for o in &bound {
        let groups = o.g("vertex_groups")?;
        for b in &a.new_bones {
            if b.deform.unwrap_or(true) && groups.contains(b.name.as_str())? {
                notes.push(format!(
                    "'{}' already has a vertex group '{}': it acts as the weight of the new bone. Run normalize, or give the bone another name if it is a mask.",
                    o.string("name")?,
                    b.name
                ));
            }
        }
    }
    if !a.dry_run {
        build(py, &rig.arm, a, &order)?;
    }
    if notes.is_empty() && !bound.is_empty() && a.new_bones.iter().any(|b| b.deform.unwrap_or(true))
    {
        notes.push(
            "The meshes already bound give these bones no weight yet: use assign, or bind with replace=true to weigh everything again.".into(),
        );
    }
    Ok(reply(a, &rig.name, &order, notes))
}

/// Takes away the groups of the deforming bones of an armature.
fn clear(o: &Obj<'_>, rig: &Rig<'_>) -> Result<(), OpErr> {
    let groups = o.g("vertex_groups")?;
    for b in rig.bones.iter().filter(|b| b.deform) {
        let g = groups.call_method1("get", (b.name.as_str(),))?;
        if g.is_none() {
            continue;
        }
        if g.b("lock_weight")? {
            return Err(invalid(format!(
                "the vertex group '{}' of '{}' is locked; unlock it (lock_weight) to replace its weights",
                b.name,
                o.string("name")?
            )));
        }
        groups.call_method1("remove", (g,))?;
    }
    Ok(())
}

/// Leaves the mesh without weights, deformed by this armature alone and
/// hanging from it, where it was.
fn attach(o: &Obj<'_>, rig: &Rig<'_>, old: Option<Obj<'_>>) -> Result<Vec<String>, OpErr> {
    let py = o.py();
    let mut notes = Vec::new();
    let mesh = o.g("data")?;
    if real_users(&mesh)? > 1 {
        o.setattr("data", mesh.call_method0("copy")?)?;
        notes.push(format!(
            "other objects use the mesh '{}': this one has its own copy now",
            mesh.string("name")?
        ));
    }
    if let Some(old) = old
        && pointer(&old.g("data")?)? != pointer(&rig.data)?
    {
        let old = Rig::read(old)?;
        clear(o, &old)?;
        notes.push(format!("no longer bound to '{}'", old.name));
    }
    clear(o, rig)?;

    let modifiers = o.g("modifiers")?;
    let mut own = None;
    for m in modifiers.each()? {
        if m.string("type")? != "ARMATURE" {
            continue;
        }
        if own.is_none() {
            own = Some(m);
        } else {
            notes.push(format!(
                "removed the second armature modifier '{}'",
                m.string("name")?
            ));
            modifiers.call_method1("remove", (m,))?;
        }
    }
    let modifier = match own {
        Some(m) => m,
        None => modifiers.call_method1("new", ("Armature", "ARMATURE"))?,
    };
    modifier.setattr("object", &rig.arm)?;
    // One it already had may be limited to a part of the mesh.
    modifier.setattr("use_vertex_groups", true)?;
    modifier.setattr("use_bone_envelopes", false)?;
    modifier.setattr("vertex_group", "")?;
    modifier.setattr("invert_vertex_group", false)?;

    if let Some(parent) = o.opt("parent")?
        && pointer(&parent)? != pointer(&rig.arm)?
    {
        notes.push(format!(
            "hung from '{}', now from '{}'",
            parent.string("name")?,
            rig.name
        ));
    }
    let world = o.g("matrix_world")?.call_method0("copy")?;
    o.setattr("parent_type", "OBJECT")?;
    set_parent(o, Some(&rig.arm))?;
    o.setattr("matrix_world", world)?;
    update(py);
    Ok(notes)
}

/// Blender's automatic weights ("bone heat"), on meshes already attached.
fn automatic(py: Python<'_>, rig: &Rig<'_>, meshes: &[Obj<'_>]) -> Result<(), OpErr> {
    let mut chosen = vec![rig.arm.clone()];
    chosen.extend(meshes.iter().cloned());
    let selection = select_only(py, &chosen)?;
    let done = bpy(py)?.path("ops.object.parent_set")?.call(
        (),
        Some(&kwargs!(py, "type" => "ARMATURE_AUTO", "keep_transform" => true)),
    );
    selection.restore();
    done.map_err(|e| {
        invalid(format!(
            "Blender could not work out automatic weights: {}",
            crate::error::describe(py, &e)
        ))
    })?;
    update(py);
    Ok(())
}

pub(super) fn bind(py: Python<'_>, a: &RigArgs) -> OpResult {
    let name = a.armature.as_deref().unwrap_or_default();
    let arm = lookup::object(py, name)?;
    let kind = arm.string("type")?;
    if kind != "ARMATURE" {
        return Err(invalid(format!("'{name}' is a {kind}, not an armature")));
    }
    let meshes = lookup::meshes(py, &a.objects)?;
    let rig = Rig::read(arm)?;
    let to = rig.target(a.to.as_deref())?;
    if !rig.bones.iter().any(|b| b.deform) {
        return Err(invalid(format!(
            "'{name}' has no deforming bone to bind to; action=add_bones adds some"
        )));
    }

    let mut before = Vec::new();
    for o in &meshes {
        let own = o.string("name")?;
        let old = armature_of(o)?;
        let skin = Skin::read(o.clone(), &rig)?;
        if !a.replace {
            let why = match &old {
                Some(old) => format!("is already bound to '{}'", old.string("name")?),
                None if skin.rows.iter().any(|r| !r.is_empty()) => {
                    format!("already has weights for bones of '{name}'")
                }
                None => String::new(),
            };
            if !why.is_empty() {
                return Err(invalid(format!(
                    "'{own}' {why}; replace=true binds it anew and drops its weights, and assign, remove or transfer change them"
                )));
            }
        }
        before.push((skin, old));
    }

    let rigid = |skin: &Skin<'_>, to: usize| vec![vec![(to as u32, 1.0)]; skin.rows.len()];
    let mut parts = Vec::new();
    let mut extra = Vec::new();
    if a.dry_run {
        for (skin, _) in &before {
            parts.push(match to {
                Some(to) => describe_edit(
                    &rig,
                    skin,
                    &Edit {
                        rows: rigid(skin, to),
                        selected: skin.rows.len(),
                        notes: Vec::new(),
                    },
                ),
                None => (
                    format!("{}: {} vertices", skin.name, skin.rows.len()),
                    json!({"name": skin.name, "vertices": skin.rows.len()}),
                ),
            });
        }
        if to.is_none() {
            extra.push("Automatic weights are only known once they are made.".into());
        }
        return Ok(finish(a, &rig, parts, extra));
    }

    let mut notes = Vec::new();
    let mut old_skins = Vec::new();
    for (skin, old) in before {
        notes.push(attach(&skin.obj, &rig, old)?);
        old_skins.push(skin);
    }
    if to.is_none() {
        automatic(py, &rig, &meshes)?;
    }
    let mut used = HashSet::new();
    for ((o, old), mut notes) in meshes.iter().zip(&old_skins).zip(notes) {
        let now = Skin::read(o.clone(), &rig)?;
        let rows = match to {
            Some(to) => rigid(&now, to),
            None => {
                let mut rows = now.rows.clone();
                let missed = rows
                    .iter_mut()
                    .map(weights::normalize)
                    .filter(|weighted| !weighted)
                    .count();
                if missed == rows.len() {
                    return Err(invalid(format!(
                        "automatic weights found no solution for '{}': every bone is out of its reach or hidden by another surface. For a rigid part give `to`, one bone for all of it",
                        old.name
                    )));
                }
                if missed > 0 {
                    notes.push(format!(
                        "{missed} vertices got no weight and will stay behind, because another surface hides the bones from them or they are out of reach: give them a bone with assign and select.unweighted, or bind that piece on its own with `to`"
                    ));
                }
                rows
            }
        };
        now.write(&rig, &rows)?;
        used.extend(rows.iter().flatten().map(|(b, _)| *b as usize));
        let e = Edit {
            selected: rows.len(),
            rows,
            notes,
        };
        parts.push(describe_edit(&rig, old, &e));
    }
    update(py);
    if to.is_none() {
        let idle: Vec<&str> = (0..rig.bones.len())
            .filter(|i| rig.bones[*i].deform && !used.contains(i))
            .map(|i| rig.bones[i].name.as_str())
            .collect();
        if !idle.is_empty() {
            extra.push(format!(
                "Deforming bones that got no vertex: {}",
                idle.join(", ")
            ));
        }
    }
    Ok(finish(a, &rig, parts, extra))
}
