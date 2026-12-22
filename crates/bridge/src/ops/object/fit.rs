//! `object action=fit`: scales a model to its tile and puts its origin at the
//! centre of its base. The arithmetic is in bmcp_geom::iso. With
//! options.length it prepares a weapon instead: see `held`.

use super::*;
use crate::ops::animate::clips::placing_actions;
use crate::ops::rig::armature_of;
use crate::ops::util::{pointer, translation};
use crate::px::Saved;
use bmcp_geom::iso::fit_factor;
use std::collections::HashSet;

mod held;

type V3 = [f64; 3];

/// Height and width limits from the options.
fn limits(a: &ObjectArgs) -> Result<[Option<f64>; 2], OpErr> {
    let mut out = [None; 2];
    for (key, value) in a.options.iter().filter(|(k, _)| *k != "pose") {
        let slot = match key.as_str() {
            "height" => 0,
            "width" => 1,
            other => {
                return Err(invalid(format!(
                    "fit has no option '{other}' (height, width, pose; or length, grip, axis, flip, roll)"
                )));
            }
        };
        let v = value.as_f64().filter(|v| *v > 0.0);
        out[slot] = Some(v.ok_or_else(|| invalid(format!("options.{key} must be > 0")))?);
    }
    if out == [None; 2] {
        return Err(invalid(
            "fit needs options.height, options.width or both, or options.length for a weapon; origin origin=bottom moves the origin without scaling",
        ));
    }
    Ok(out)
}

/// Whether options.pose asks to measure a character as it stands now instead
/// of in its rest pose.
fn as_it_stands(a: &ObjectArgs, rigged: bool) -> Result<bool, OpErr> {
    match a.options.get("pose") {
        None => Ok(false),
        Some(_) if !rigged => Err(invalid(
            "options.pose is for characters: this model has no skeleton",
        )),
        Some(v) => match v.as_str() {
            Some("rest") => Ok(false),
            Some("current") => Ok(true),
            _ => Err(invalid("options.pose is rest (default) or current")),
        },
    }
}

/// The objects and everything under them, each once, parents first, and the
/// ones among them that hang from no other.
fn family<'py>(objs: &[Obj<'py>]) -> Result<(Vec<Obj<'py>>, Vec<Obj<'py>>), OpErr> {
    let listed: HashSet<String> = objs
        .iter()
        .map(|o| o.string("name"))
        .collect::<PyResult<_>>()?;
    let mut tops: Vec<Obj<'py>> = Vec::new();
    let mut seen = HashSet::new();
    for o in objs {
        let mut up = o.opt("parent")?;
        let mut hangs = false;
        while let Some(p) = up {
            hangs |= listed.contains(&p.string("name")?);
            up = p.opt("parent")?;
        }
        if !hangs && seen.insert(o.string("name")?) {
            tops.push(o.clone());
        }
    }
    let mut all = tops.clone();
    let mut next = 0;
    while next < all.len() {
        let children = all[next].g("children")?.each()?;
        all.extend(children);
        next += 1;
    }
    Ok((tops, all))
}

/// The family with the armatures that move its meshes and the meshes those
/// armatures move, wherever they hang, and its armatures. A character is one
/// model whichever part of it is named.
type Model<'py> = (Vec<Obj<'py>>, Vec<Obj<'py>>, Vec<Obj<'py>>);

fn model<'py>(py: Python<'py>, objs: &[Obj<'py>]) -> Result<Model<'py>, OpErr> {
    let mut skins = Vec::new();
    for o in bpy(py)?.path("context.scene.objects")?.each()? {
        if o.string("type")? == "MESH"
            && let Some(arm) = armature_of(&o)?
        {
            skins.push((pointer(&o)?, o, arm));
        }
    }
    let mut listed = objs.to_vec();
    loop {
        let (tops, all) = family(&listed)?;
        let inside: HashSet<usize> = all.iter().map(pointer).collect::<PyResult<_>>()?;
        let known = listed.len();
        for (mesh_at, mesh, arm) in &skins {
            let arm_at = pointer(arm)?;
            match (inside.contains(mesh_at), inside.contains(&arm_at)) {
                (true, false) => listed.push(arm.clone()),
                (false, true) => listed.push(mesh.clone()),
                _ => {}
            }
        }
        if listed.len() == known {
            let mut rigs = Vec::new();
            for o in &all {
                if o.string("type")? == "ARMATURE" {
                    rigs.push(o.clone());
                }
            }
            return Ok((tops, all, rigs));
        }
    }
}

/// Refuses a character that something moves as a whole. Its bones, and what
/// hangs from it, are animated in its own space and scale with it.
fn check_rigged(py: Python<'_>, top: &Obj<'_>) -> Result<(), OpErr> {
    let name = top.string("name")?;
    let clips = placing_actions(py, top)?;
    let mut driven = false;
    if let Some(anim) = top.opt("animation_data")? {
        for d in anim.g("drivers")?.each()? {
            let path = d.string("data_path")?;
            driven |= !path.starts_with("pose.bones[");
        }
    }
    if !clips.is_empty() || driven {
        return Err(invalid(format!(
            "'{name}' is animated as a whole ({}), which would undo the fit: parent it to an empty and fit that",
            if clips.is_empty() {
                "drivers".to_string()
            } else {
                clips.join(", ")
            }
        )));
    }
    Ok(())
}

/// Refuses what a one-off scale would leave broken.
fn check_static(o: &Obj<'_>) -> Result<(), OpErr> {
    let name = o.string("name")?;
    if let Some(anim) = o.opt("animation_data")?
        && (anim.opt("action")?.is_some()
            || anim.g("drivers")?.len()? > 0
            || anim.g("nla_tracks")?.len()? > 0)
    {
        return Err(invalid(format!(
            "'{name}' is animated: its keys or drivers would undo the fit"
        )));
    }
    Ok(())
}

/// The evaluated vertices in world space.
fn points(py: Python<'_>, objs: &[Obj<'_>]) -> Result<Vec<V3>, OpErr> {
    let dg = depsgraph(py)?;
    let mut out = Vec::new();
    for o in objs {
        let ev = o.call_method1("evaluated_get", (&dg,))?;
        let m = matrix(&ev)?;
        let verts = ev.call_method0("to_mesh")?.g("vertices")?;
        let co = foreach_get_f32(&verts, "co", verts.len()? * 3);
        ev.call_method0("to_mesh_clear")?;
        out.extend(co?.as_chunks::<3>().0.iter().map(|p| -> V3 {
            std::array::from_fn(|i| (0..3).fold(m[i][3], |s, k| s + m[i][k] * f64::from(p[k])))
        }));
    }
    Ok(out)
}

fn bounding(points: impl IntoIterator<Item = V3>) -> Option<(V3, V3)> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in points {
        for i in 0..3 {
            lo[i] = lo[i].min(p[i]);
            hi[i] = hi[i].max(p[i]);
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// World box of the evaluated vertices, or None without any. Exact, where
/// the object's bound_box is loose once it is turned.
fn extent(py: Python<'_>, objs: &[Obj<'_>]) -> Result<Option<(V3, V3)>, OpErr> {
    Ok(bounding(points(py, objs)?))
}

/// The objects that have geometry.
fn with_geometry<'py>(py: Python<'py>, all: &[Obj<'py>]) -> Result<Vec<Obj<'py>>, OpErr> {
    let mut solid = Vec::new();
    for o in all {
        if matches!(
            o.string("type")?.as_str(),
            "MESH" | "CURVE" | "SURFACE" | "FONT" | "META"
        ) && extent(py, std::slice::from_ref(o))?.is_some()
        {
            solid.push(o.clone());
        }
    }
    Ok(solid)
}

fn base(lo: V3, hi: V3) -> V3 {
    [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]]
}

/// Moves the origin of an object without geometry, leaving its children.
fn move_empty(py: Python<'_>, o: &Obj<'_>, to: V3) -> Result<(), OpErr> {
    let mut children = Vec::new();
    for c in o.g("children")?.each()? {
        let world = c.g("matrix_world")?.call_method0("copy")?;
        children.push((c, world));
    }
    let world = o.g("matrix_world")?.call_method0("copy")?;
    world.setattr("translation", to.to_vec())?;
    o.setattr("matrix_world", world)?;
    update(py);
    for (c, world) in children {
        c.setattr("matrix_world", world)?;
    }
    update(py);
    Ok(())
}

pub(super) fn run(py: Python<'_>, a: &ObjectArgs, objs: &[Obj<'_>]) -> OpResult {
    if held::asked(a) {
        return held::run(py, a, objs);
    }
    let limits = limits(a)?;
    object_mode(py)?;
    update(py);
    let (tops, all, rigs) = model(py, objs)?;
    let standing = as_it_stands(a, !rigs.is_empty())?;
    if rigs.is_empty() {
        for o in &all {
            check_static(o)?;
        }
        return scale_model(py, a, limits, &tops, &all, false);
    }
    for o in &tops {
        check_rigged(py, o)?;
    }
    if standing {
        return scale_model(py, a, limits, &tops, &all, true);
    }
    // The size of a character is that of its rest pose: a clip would measure
    // one of its steps.
    let mut pose = Saved::default();
    let result = rigs
        .iter()
        .try_for_each(|r| pose.set(&r.g("data")?, "pose_position", "REST"))
        .map_err(OpErr::from)
        .and_then(|_| {
            update(py);
            scale_model(py, a, limits, &tops, &all, true)
        });
    pose.restore();
    update(py);
    result
}

/// A turn and a uniform scale about `from`, which goes to `to`: the new
/// origin of the model.
struct Change {
    linear: [[f64; 3]; 3],
    from: V3,
    to: V3,
}

/// Scales the model at its measured size.
fn scale_model(
    py: Python<'_>,
    a: &ObjectArgs,
    [height, width]: [Option<f64>; 2],
    tops: &[Obj<'_>],
    all: &[Obj<'_>],
    rigged: bool,
) -> OpResult {
    let solid = with_geometry(py, all)?;
    let (lo, hi) = extent(py, &solid)?
        .ok_or_else(|| invalid(format!("{} has no geometry to fit", names(tops))))?;
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let k = fit_factor(size, height, width).ok_or_else(|| {
        invalid(format!(
            "a model of {} has no length on a side that fit has to scale",
            v3(&size)
        ))
    })?;
    let from = base(lo, hi);
    let to = a.location.unwrap_or(from);
    let change = Change {
        linear: std::array::from_fn(|r| std::array::from_fn(|c| if r == c { k } else { 0.0 })),
        from,
        to,
    };
    let want = [lo, hi].map(|p| std::array::from_fn(|i| to[i] + k * (p[i] - from[i])));
    let (now, notes) = place_model(py, a, tops, &solid, &change, want, rigged)?;

    with_notes(
        notes,
        Ok(Reply {
            text: format!(
                "Fitted {}: scaled by {}, now {}, {} {}. {}",
                names(tops),
                num(k),
                v3(&now),
                if rigged {
                    "centre of the base at"
                } else {
                    "origin at the centre of the base"
                },
                v3(&to),
                if rigged {
                    "Weights and clips are as they were. The scale stays on the object: do not apply it, the clips would keep their old size."
                } else {
                    "The scale stays on the object; action=apply puts it into the data."
                }
            ),
            data: Some(json!({
                "objects": tops.iter().map(|o| o.string("name")).collect::<PyResult<Vec<_>>>()?,
                "factor": k,
                "size": now.map(r6),
                "origin": j3(&to),
                "rigged": rigged,
            })),
            blobs: Vec::new(),
        }),
    )
}

/// Makes the change and checks that the model fills the box `want`; its size
/// and what had to be copied. A rigged model keeps its origins and data:
/// weights and clips are relative to them.
fn place_model(
    py: Python<'_>,
    a: &ObjectArgs,
    tops: &[Obj<'_>],
    solid: &[Obj<'_>],
    change: &Change,
    want: [V3; 2],
    rigged: bool,
) -> Result<(V3, Vec<String>), OpErr> {
    // The origin moves inside the data, so data used elsewhere cannot be kept.
    let policy = match (a.shared_policy.as_deref(), shared_policy(a)?) {
        (None, _) | (_, Shared::Copy) => Shared::Copy,
        (_, Shared::Reject) => Shared::Reject,
        (_, Shared::Edit) => {
            return Err(invalid(
                "fit cannot edit shared data: it would move the other objects that use it. Use make_single_user (default) or reject",
            ));
        }
    };
    let notes = if rigged {
        Vec::new()
    } else {
        guard_shared(py, solid, policy, "fit")?
    };

    let Change { linear, from, to } = *change;
    let rows: Vec<Vec<f64>> = (0..4)
        .map(|r| {
            (0..4)
                .map(|c| match (r, c) {
                    (3, 3) => 1.0,
                    (3, _) => 0.0,
                    (r, 3) => (0..3).fold(to[r], |s, i| s - linear[r][i] * from[i]),
                    (r, c) => linear[r][c],
                })
                .collect()
        })
        .collect();
    let change = py.import("mathutils")?.getattr("Matrix")?.call1((rows,))?;
    for o in tops {
        let world = change.call_method1("__matmul__", (o.g("matrix_world")?,))?;
        o.setattr("matrix_world", world)?;
    }
    update(py);
    if !rigged {
        origin(
            py,
            &ObjectArgs {
                origin: Some(json!(to)),
                ..Default::default()
            },
            solid,
        )?;
    }
    let is_solid: HashSet<String> = solid
        .iter()
        .map(|o| o.string("name"))
        .collect::<PyResult<_>>()?;
    let mut placed = if rigged { Vec::new() } else { solid.to_vec() };
    // The root of an import goes to the base too. A light, a camera or an
    // attachment point keeps its place in the model: that is what it is for.
    for o in tops {
        if rigged || o.string("type")? != "EMPTY" {
            continue;
        }
        let mut carries = false;
        for under in family(std::slice::from_ref(o))?.1 {
            carries |= is_solid.contains(&under.string("name")?);
        }
        if carries {
            move_empty(py, o, to)?;
            placed.push(o.clone());
        }
    }

    // Constraints, locked or hidden objects and modifiers that depend on the
    // origin can all spoil it: an error here takes everything back.
    let (lo, hi) = extent(py, solid)?.ok_or_else(|| invalid("the model lost its geometry"))?;
    let size = |lo: V3, hi: V3| -> V3 { std::array::from_fn(|i| hi[i] - lo[i]) };
    let now = size(lo, hi);
    let reach = to.iter().chain(&now).fold(0.0f64, |m, v| m.max(v.abs()));
    let near = |p: V3, q: V3| (0..3).all(|i| (p[i] - q[i]).abs() <= reach * 1e-4);
    if !near(lo, want[0]) || !near(hi, want[1]) {
        return Err(invalid(format!(
            "the model came out as {} instead of {}: a constraint or a modifier that depends on the origin or on another object changes it. Apply it first",
            v3(&now),
            v3(&size(want[0], want[1]))
        )));
    }
    for o in &placed {
        if !near(translation(o)?, to) {
            return Err(invalid(format!(
                "the origin of '{}' could not be moved: is it hidden or constrained?",
                o.string("name")?
            )));
        }
    }
    Ok((now, notes))
}
