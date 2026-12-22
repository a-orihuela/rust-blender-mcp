//! The clips of a character: the actions that move the bones of its armature.
//! List them, bring them from other files, rename them, hold bones at rest.

use super::need_target;
use crate::error::{OpErr, OpResult, describe, invalid};
use crate::kwargs;
use crate::lookup::{self, glob};
use crate::ops::io::{VERIFY, call_op};
use crate::ops::rig::{armature_of, curve_sets, players};
use crate::ops::util::{object_mode, pointer, update};
use crate::px::{Obj, Px, bpy, foreach_get_f32, foreach_set_f32, num};
use bmcp_proto::{AnimateArgs, ClipRef, Reply};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

/// The bone and the property an F-curve moves: `pose.bones["Head"].scale`.
fn bone_channel(path: &str) -> Option<(String, &str)> {
    let mut rest = path.strip_prefix("pose.bones[\"")?.char_indices();
    let start = path.len() - rest.as_str().len();
    let mut name = String::new();
    while let Some((i, c)) = rest.next() {
        match c {
            '\\' => name.push(rest.next()?.1),
            '"' => {
                let after = path[start + i + 1..].strip_prefix(']')?;
                return Some((name, after.strip_prefix('.').unwrap_or(after)));
            }
            c => name.push(c),
        }
    }
    None
}

/// The value of a transform channel in the rest pose; None for the others.
fn rest_value(property: &str, index: i64) -> Option<f32> {
    Some(match (property, index) {
        ("location" | "rotation_euler", _) => 0.0,
        ("scale", _) | ("rotation_quaternion", 0) => 1.0,
        // Angle, then the axis: Blender's own default is Y.
        ("rotation_axis_angle", 2) => 1.0,
        ("rotation_quaternion" | "rotation_axis_angle", _) => 0.0,
        _ => return None,
    })
}

/// Whether a channel moves the object itself rather than something in it.
fn places_object(path: &str) -> bool {
    let path = path.strip_prefix("delta_").unwrap_or(path);
    matches!(path, "location" | "scale") || path.starts_with("rotation_")
}

fn bone_names(arm: &Obj<'_>) -> PyResult<HashSet<String>> {
    arm.path("data.bones")?
        .each()?
        .iter()
        .map(|b| b.string("name"))
        .collect()
}

fn same(a: &Obj<'_>, b: &Obj<'_>) -> PyResult<bool> {
    Ok(pointer(a)? == pointer(b)?)
}

struct Clip<'py> {
    action: Obj<'py>,
    name: String,
    /// The curves that belong to the character.
    curves: Vec<(Obj<'py>, Obj<'py>)>,
    bones: BTreeSet<String>,
    /// Something else plays it too.
    shared: bool,
    /// Nobody plays it and another armature has bones with these names.
    unclear: bool,
}

/// The clips of an armature object: those it plays or keeps in the NLA, and
/// those nobody plays that move bones it has.
fn clips_of<'py>(py: Python<'py>, arm: &Obj<'py>) -> Result<Vec<Clip<'py>>, OpErr> {
    let bones = bone_names(arm)?;
    let mut others = HashSet::new();
    for o in bpy(py)?.path("data.objects")?.each()? {
        if o.string("type")? == "ARMATURE" && !same(&o, arm)? {
            others.extend(bone_names(&o)?);
        }
    }
    let mut out = Vec::new();
    for action in bpy(py)?.path("data.actions")?.each()? {
        let mut clip = Clip {
            name: action.string("name")?,
            action,
            curves: Vec::new(),
            bones: BTreeSet::new(),
            shared: false,
            unclear: false,
        };
        for (coll, users) in curve_sets(&clip.action)? {
            let curves = coll.each()?;
            let mut moved = BTreeSet::new();
            for f in &curves {
                if let Some((bone, _)) = bone_channel(&f.string("data_path")?)
                    && bones.contains(&bone)
                {
                    moved.insert(bone);
                }
            }
            if moved.is_empty() {
                continue;
            }
            let users = match users {
                Some(u) => u,
                None => players(py, &clip.action)?,
            };
            let mut mine = false;
            for u in &users {
                mine |= same(u, arm)?;
            }
            if !mine && !users.is_empty() {
                clip.shared = true;
                continue;
            }
            clip.shared |= users.len() > 1;
            clip.unclear |= users.is_empty() && moved.iter().any(|b| others.contains(b));
            clip.bones.extend(moved);
            clip.curves
                .extend(curves.into_iter().map(|f| (coll.clone(), f)));
        }
        if !clip.curves.is_empty() {
            out.push(clip);
        }
    }
    Ok(out)
}

/// The names of the actions that move this object as a whole.
pub(crate) fn placing_actions(py: Python<'_>, o: &Obj<'_>) -> Result<Vec<String>, OpErr> {
    let mut out = Vec::new();
    for action in bpy(py)?.path("data.actions")?.each()? {
        for (coll, users) in curve_sets(&action)? {
            let users = match users {
                Some(u) => u,
                None => players(py, &action)?,
            };
            let mut mine = false;
            for u in &users {
                mine |= same(u, o)?;
            }
            if !mine {
                continue;
            }
            let mut placing = false;
            for f in coll.each()? {
                placing |= places_object(&f.string("data_path")?);
            }
            if placing {
                out.push(action.string("name")?);
                break;
            }
        }
    }
    // A clip only stored in the file still plays on the armature it is for.
    if o.string("type")? == "ARMATURE" {
        for clip in clips_of(py, o)? {
            let mut placing = false;
            for (_, f) in &clip.curves {
                placing |= places_object(&f.string("data_path")?);
            }
            if placing && !clip.unclear && !out.contains(&clip.name) {
                out.push(clip.name);
            }
        }
    }
    Ok(out)
}

/// The armature the call is about: the target, or the one that moves it.
fn armature<'py>(py: Python<'py>, a: &AnimateArgs) -> Result<Obj<'py>, OpErr> {
    let target = need_target(py, a)?;
    let kind = target.getattr("type").and_then(|t| t.extract::<String>());
    let arm = match kind.as_deref() {
        Ok("ARMATURE") if target.hasattr("pose")? => Some(target.clone()),
        Ok("MESH") => armature_of(&target)?,
        _ => None,
    };
    arm.ok_or_else(|| {
        invalid(format!(
            "'{}' has no skeleton: target is the armature object of the character, e.g. \"object:Armature\", or one of its meshes",
            a.target.as_deref().unwrap_or_default()
        ))
    })
}

fn check_editable(clip: &Obj<'_>) -> Result<(), OpErr> {
    if clip.opt("library")?.is_some() {
        return Err(invalid(format!(
            "clip '{}' is linked from another .blend: change it there",
            clip.string("name")?
        )));
    }
    Ok(())
}

fn frames(action: &Obj<'_>) -> PyResult<[f64; 2]> {
    action
        .g("frame_range")?
        .call_method0("to_tuple")?
        .extract::<(f64, f64)>()
        .map(|(a, b)| [a, b])
}

pub(super) fn list(py: Python<'_>, a: &AnimateArgs) -> OpResult {
    let arm = armature(py, a)?;
    let name = arm.string("name")?;
    let ad = arm.opt("animation_data")?;
    let current = match &ad {
        Some(ad) => ad.opt("action")?,
        None => None,
    };
    let clips = clips_of(py, &arm)?;
    let mut lines = vec![format!("'{name}' has {} clip(s).", clips.len())];
    let mut data = Vec::new();
    for c in &clips {
        let [from, to] = frames(&c.action)?;
        let playing = current
            .as_ref()
            .is_some_and(|x| same(x, &c.action).unwrap_or(false));
        let mut placing = false;
        for (_, f) in &c.curves {
            placing |= places_object(&f.string("data_path")?);
        }
        lines.push(format!(
            "  {}: frames {}-{}, {} bone(s){}{}{}{}",
            c.name,
            num(from),
            num(to),
            c.bones.len(),
            if playing { ", current" } else { "" },
            if placing {
                ", also moves the object itself"
            } else {
                ""
            },
            if c.shared {
                ", another object plays it too"
            } else {
                ""
            },
            if c.unclear {
                ", nothing plays it and another armature has its bones too"
            } else {
                ""
            },
        ));
        data.push(json!({
            "name": c.name,
            "frames": [from, to],
            "bones": c.bones,
            "current": playing,
            "moves_object": placing,
            "shared": c.shared,
            "unclear": c.unclear,
        }));
    }
    Ok(Reply {
        text: lines.join("\n"),
        data: Some(json!({"armature": name, "clips": data})),
        blobs: Vec::new(),
    })
}

/// A field an action needs, not empty.
fn need<'a>(value: &'a Option<String>, what: &str) -> Result<&'a str, OpErr> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| invalid(what))
}

/// Gives an action a name exactly: Blender would add .001 or cut it.
fn set_name(action: &Obj<'_>, name: &str) -> Result<(), OpErr> {
    action.setattr("name", name)?;
    let got = action.string("name")?;
    if got != name {
        return Err(invalid(format!(
            "Blender does not take '{name}' as a clip name (it made it '{got}')"
        )));
    }
    Ok(())
}

pub(super) fn rename(py: Python<'_>, a: &AnimateArgs) -> OpResult {
    let actions = bpy(py)?.path("data.actions")?;
    if a.clips.is_empty() {
        return Err(invalid(
            "rename_clips needs clips: [{\"clip\": \"Walking\", \"name\": \"Walk\"}, ...]",
        ));
    }
    let own: Option<Vec<Clip<'_>>> = match a.target {
        Some(_) => Some(clips_of(py, &armature(py, a)?)?),
        None => None,
    };
    let mut jobs: Vec<(Obj<'_>, String, String)> = Vec::new();
    for c in &a.clips {
        let old = need(
            &c.clip,
            "rename_clips needs clip, the current name, in each of clips",
        )?;
        let new = need(
            &c.name,
            "rename_clips needs name, the new one, in each of clips",
        )?;
        if c.path.is_some() {
            return Err(invalid("path is for import_clips"));
        }
        let action = lookup::by_name(&actions, "clip", old)?;
        check_editable(&action)?;
        if let Some(own) = &own
            && !own.iter().any(|x| x.name == old)
        {
            return Err(invalid(format!("'{old}' is not a clip of the target")));
        }
        if jobs.iter().any(|(_, o, n)| o == old || n == new) {
            return Err(invalid(format!(
                "'{old}' to '{new}': a clip or a new name is given twice"
            )));
        }
        jobs.push((action, old.to_string(), new.to_string()));
    }
    for (_, _, new) in &jobs {
        let taken = !actions.call_method1("get", (new,))?.is_none();
        if taken && !jobs.iter().any(|(_, old, _)| old == new) {
            return Err(invalid(format!("there is already a clip named '{new}'")));
        }
    }
    // By way of free names, so that two clips can swap theirs.
    for (i, (action, _, _)) in jobs.iter().enumerate() {
        action.setattr("name", format!("_bmcp_rename_{i}"))?;
    }
    for (action, _, new) in &jobs {
        set_name(action, new)?;
    }
    // The tracks that hold a clip carry its name: other export modes use it.
    let mut holders = Vec::new();
    for kind in ["objects", "shape_keys"] {
        for id in bpy(py)?.path("data")?.g(kind)?.each()? {
            holders.extend(id.opt("animation_data")?);
        }
    }
    for ad in holders {
        for track in ad.g("nla_tracks")?.each()? {
            for strip in track.g("strips")?.each()? {
                let Some(playing) = strip.opt("action")? else {
                    continue;
                };
                for (action, old, new) in &jobs {
                    if !same(&playing, action)? {
                        continue;
                    }
                    for holder in [&track, &strip] {
                        if holder.string("name")? == *old {
                            holder.setattr("name", new)?;
                        }
                    }
                    break;
                }
            }
        }
    }
    Ok(Reply {
        text: format!(
            "Renamed {}.",
            jobs.iter()
                .map(|(_, old, new)| format!("'{old}' to '{new}'"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        data: Some(json!({
            "renamed": jobs.iter().map(|(_, old, new)| json!({"clip": old, "name": new})).collect::<Vec<_>>()
        })),
        blobs: Vec::new(),
    })
}

/// Sets every key of a curve, and its handles, to one value. Returns whether
/// anything was different.
fn flatten(curve: &Obj<'_>, value: f32) -> Result<bool, OpErr> {
    let keys = curve.g("keyframe_points")?;
    let n = keys.len()?;
    if n == 0 && curve.g("sampled_points")?.len()? > 0 {
        return Err(invalid(format!(
            "{} is baked to samples, without keys: turn it into keyframes first",
            curve.string("data_path")?
        )));
    }
    let mut changed = false;
    for attr in ["co", "handle_left", "handle_right"] {
        let mut points = foreach_get_f32(&keys, attr, n * 2)?;
        for p in points.as_chunks_mut::<2>().0 {
            changed |= attr == "co" && (p[1] - value).abs() > 1e-6;
            p[1] = value;
        }
        foreach_set_f32(&keys, attr, &points)?;
    }
    // Noise or cycles on top would still move it.
    let modifiers = curve.g("modifiers")?;
    for m in modifiers.each()? {
        modifiers.call_method1("remove", (m,))?;
        changed = true;
    }
    curve.call_method0("update")?;
    Ok(changed)
}

pub(super) fn rest_bones(py: Python<'_>, a: &AnimateArgs) -> OpResult {
    let arm = armature(py, a)?;
    let arm_name = arm.string("name")?;
    if a.bones.is_empty() {
        return Err(invalid(
            "rest_bones needs bones (names or globs), e.g. [\"*Neck\", \"*Head\"]",
        ));
    }
    let all = bone_names(&arm)?;
    let mut bones = BTreeSet::new();
    for pattern in &a.bones {
        let found: Vec<&String> = if all.contains(pattern) {
            vec![pattern]
        } else {
            all.iter().filter(|b| glob(pattern, b)).collect()
        };
        if found.is_empty() {
            let mut names: Vec<&str> = all.iter().map(String::as_str).collect();
            names.sort_unstable();
            return Err(invalid(format!(
                "no bone of '{arm_name}' matches '{pattern}': {}",
                names.join(", ")
            )));
        }
        bones.extend(found.into_iter().cloned());
    }
    let mut wanted = BTreeSet::new();
    for c in &a.clips {
        if c.path.is_some() || c.name.is_some() {
            return Err(invalid("rest_bones takes only clip in each of clips"));
        }
        wanted.insert(need(&c.clip, "rest_bones needs clip in each of clips")?);
    }
    let clips = clips_of(py, &arm)?;
    let known = || {
        let names: Vec<&str> = clips.iter().map(|c| c.name.as_str()).collect();
        if names.is_empty() {
            "it has none".to_string()
        } else {
            names.join(", ")
        }
    };
    if let Some(missing) = wanted.iter().find(|w| !clips.iter().any(|c| c.name == **w)) {
        return Err(invalid(format!(
            "'{missing}' is not a clip of '{arm_name}': {}",
            known()
        )));
    }
    if clips.is_empty() {
        return Err(invalid(format!("'{arm_name}' has no clips")));
    }
    let mut lines = Vec::new();
    let mut data = Vec::new();
    for c in &clips {
        if !wanted.is_empty() && !wanted.contains(c.name.as_str()) {
            continue;
        }
        if wanted.is_empty() && c.unclear {
            lines.push(format!(
                "  {}: skipped, nothing plays it and another armature has its bones too (name it in clips to include it)",
                c.name
            ));
            continue;
        }
        check_editable(&c.action)?;
        let (mut held, mut channels) = (BTreeSet::new(), 0);
        for (_, f) in &c.curves {
            let path = f.string("data_path")?;
            let Some((bone, property)) = bone_channel(&path) else {
                continue;
            };
            if bones.contains(&bone)
                && let Some(value) = rest_value(property, f.i("array_index")?)
                && flatten(f, value)?
            {
                held.insert(bone);
                channels += 1;
            }
        }
        lines.push(format!(
            "  {}: {}{}",
            c.name,
            if channels == 0 {
                "they were at rest already".to_string()
            } else {
                format!(
                    "{channels} channel(s) of {}",
                    held.iter().cloned().collect::<Vec<_>>().join(", ")
                )
            },
            if c.shared {
                " (another object plays it too)"
            } else {
                ""
            }
        ));
        data.push(json!({"clip": c.name, "bones": held, "channels": channels}));
    }
    // The pose on screen comes from the clip that has just changed.
    arm.call_method0("update_tag")?;
    update(py);
    Ok(Reply {
        text: format!(
            "Bones at rest in the clips of '{arm_name}': {}. They still follow their parents.\n{}",
            bones.iter().cloned().collect::<Vec<_>>().join(", "),
            lines.join("\n")
        ),
        data: Some(json!({"armature": arm_name, "bones": bones, "clips": data})),
        blobs: Vec::new(),
    })
}

/// Takes the clips off a character, and deletes those nothing else plays.
fn delete_clips(py: Python<'_>, arm: &Obj<'_>) -> Result<Vec<String>, OpErr> {
    let clips: Vec<Clip<'_>> = clips_of(py, arm)?
        .into_iter()
        .filter(|c| !c.unclear)
        .collect();
    let mut wanted = HashSet::new();
    for c in &clips {
        wanted.insert(pointer(&c.action)?);
    }
    if let Some(ad) = arm.opt("animation_data")? {
        if let Some(action) = ad.opt("action")?
            && wanted.contains(&pointer(&action)?)
        {
            ad.setattr("action", py.None())?;
        }
        let tracks = ad.g("nla_tracks")?;
        for track in tracks.each()? {
            let strips = track.g("strips")?;
            for strip in strips.each()? {
                if let Some(action) = strip.opt("action")?
                    && wanted.contains(&pointer(&action)?)
                {
                    strips.call_method1("remove", (strip,))?;
                }
            }
            if strips.len()? == 0 {
                tracks.call_method1("remove", (track,))?;
            }
        }
    }
    let actions = bpy(py)?.path("data.actions")?;
    let mut gone = Vec::new();
    for c in clips {
        if !c.shared && c.action.opt("library")?.is_none() {
            actions.call_method1("remove", (&c.action,))?;
            gone.push(c.name);
        }
    }
    Ok(gone)
}

/// A clip in an imported file: its name there, action, slot and armature.
struct Source<'py> {
    label: String,
    action: Obj<'py>,
    slot: Option<Obj<'py>>,
    arm: Obj<'py>,
}

/// The clips the importer has just stored on the armatures it made.
fn sources<'py>(py: Python<'py>, before: &Obj<'py>) -> Result<Vec<Source<'py>>, OpErr> {
    let mut out: Vec<Source<'py>> = Vec::new();
    for o in bpy(py)?.path("data.objects")?.each()? {
        if o.string("type")? != "ARMATURE" || before.contains(o.call_method0("as_pointer")?)? {
            continue;
        }
        let Some(ad) = o.opt("animation_data")? else {
            continue;
        };
        let mut found = Vec::new();
        for track in ad.g("nla_tracks")?.each()? {
            for strip in track.g("strips")?.each()? {
                if let Some(action) = strip.opt("action")? {
                    // The action's own name may carry a .001.
                    found.push((track.string("name")?, action, strip.opt("action_slot")));
                }
            }
        }
        if let Some(action) = ad.opt("action")? {
            found.push((action.string("name")?, action, ad.opt("action_slot")));
        }
        for (label, action, slot) in found {
            let mut known = false;
            for s in &out {
                known |= same(&s.action, &action)? && same(&s.arm, &o)?;
            }
            let mut moves = false;
            for f in own_curves(&action, &o)? {
                moves |= bone_channel(&f.1.string("data_path")?).is_some();
            }
            if moves && !known {
                out.push(Source {
                    label,
                    action,
                    // Blender before slotted actions has none.
                    slot: slot.ok().flatten(),
                    arm: o.clone(),
                });
            }
        }
    }
    Ok(out)
}

/// The curves of an action that move one object, with their collections.
fn own_curves<'py>(action: &Obj<'py>, o: &Obj<'py>) -> Result<Vec<(Obj<'py>, Obj<'py>)>, OpErr> {
    let mut out = Vec::new();
    for (coll, users) in curve_sets(action)? {
        let mut mine = users.is_none();
        for u in users.iter().flatten() {
            mine |= same(u, o)?;
        }
        if mine {
            out.extend(coll.each()?.into_iter().map(|f| (coll.clone(), f)));
        }
    }
    Ok(out)
}

/// Rest pose of each bone relative to its parent: (parent, rotation, place).
type Rest<'py> = BTreeMap<String, (Option<String>, Obj<'py>, [f64; 3])>;

fn rest_pose<'py>(arm: &Obj<'py>) -> Result<Rest<'py>, OpErr> {
    let mut out = BTreeMap::new();
    for b in arm.path("data.bones")?.each()? {
        let parent = b.opt("parent")?;
        let mut local = b.g("matrix_local")?;
        if let Some(p) = &parent {
            local = p
                .g("matrix_local")?
                .call_method0("inverted")?
                .call_method1("__matmul__", (local,))?;
        }
        out.insert(
            b.string("name")?,
            (
                parent.map(|p| p.string("name")).transpose()?,
                local.call_method0("to_quaternion")?,
                local
                    .g("translation")?
                    .call_method0("to_tuple")?
                    .extract()?,
            ),
        );
    }
    Ok(out)
}

/// The bones whose rest pose differs enough for a clip to look wrong: by
/// more than 2 degrees, or 2% of the size of the skeleton.
fn rest_differences(ours: &Rest<'_>, theirs: &Rest<'_>) -> Result<Vec<String>, OpErr> {
    let length = |p: &[f64; 3]| p.iter().map(|v| v * v).sum::<f64>().sqrt();
    // The hips are the root: how high they are is part of the size.
    let size = ours.values().map(|(_, _, p)| length(p)).fold(0.0, f64::max);
    let mut out = Vec::new();
    for (name, (parent, turn, place)) in ours {
        let Some((other_parent, other_turn, other_place)) = theirs.get(name) else {
            continue;
        };
        let angle: f64 = turn
            .call_method1("rotation_difference", (other_turn,))?
            .f("angle")?;
        let angle = angle.min(std::f64::consts::TAU - angle);
        let apart = length(&std::array::from_fn(|i| place[i] - other_place[i]));
        if parent != other_parent || angle > 2f64.to_radians() || apart > 0.02 * size + 1e-6 {
            out.push(name.clone());
        }
    }
    Ok(out)
}

fn some_of(names: &[String]) -> String {
    let shown = names.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > 5 {
        format!("{shown} and {} more", names.len() - 5)
    } else {
        shown
    }
}

/// Frame rates that clips are made at, the usual ones first.
const RATES: [f64; 10] = [30.0, 24.0, 60.0, 25.0, 50.0, 48.0, 15.0, 12.0, 20.0, 120.0];

/// A key this close to a whole frame, in frames, is meant to be on it.
const ROUNDING: f64 = 0.01;

/// The first usual rate at which every key falls on a whole frame.
fn fitting_rate(seconds: &[f64]) -> Option<f64> {
    RATES.into_iter().find(|rate| {
        seconds
            .iter()
            .all(|t| (t * rate - (t * rate).round()).abs() < ROUNDING)
    })
}

/// Files store seconds in single precision, so a key can arrive at frame
/// 30.99999 and the exporter, which drops fractions, would lose the last one.
/// Moves such keys to the whole frame, and returns the frame of every key.
fn settle_keys(curves: &[(Obj<'_>, Obj<'_>)]) -> Result<Vec<f64>, OpErr> {
    let mut out = Vec::new();
    for (_, f) in curves {
        let keys = f.g("keyframe_points")?;
        let n = keys.len()?;
        let mut co = foreach_get_f32(&keys, "co", n * 2)?;
        let mut shift = vec![0f32; n];
        for (k, by) in co.as_chunks_mut::<2>().0.iter_mut().zip(&mut shift) {
            let whole = k[0].round();
            if f64::from((k[0] - whole).abs()) < ROUNDING {
                *by = whole - k[0];
                k[0] = whole;
            }
            out.push(f64::from(k[0]));
        }
        if shift.iter().all(|by| *by == 0.0) {
            continue;
        }
        for attr in ["handle_left", "handle_right"] {
            let mut at = foreach_get_f32(&keys, attr, n * 2)?;
            for (h, by) in at.as_chunks_mut::<2>().0.iter_mut().zip(&shift) {
                h[0] += by;
            }
            foreach_set_f32(&keys, attr, &at)?;
        }
        foreach_set_f32(&keys, "co", &co)?;
        f.call_method0("update")?;
    }
    Ok(out)
}

/// What to say of a clip whose ends are not on whole frames of the scene.
fn rate_warning(py: Python<'_>, name: &str, keys: &[f64]) -> Result<Option<String>, OpErr> {
    let (from, to) = keys
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), k| (a.min(*k), b.max(*k)));
    if keys.is_empty() || (from.fract() == 0.0 && to.fract() == 0.0) {
        return Ok(None);
    }
    let render = bpy(py)?.path("context.scene.render")?;
    // The importer multiplies by both.
    let rate = render.f("fps")? * render.f("fps_base")?;
    let seconds: Vec<f64> = keys.iter().map(|k| k / rate).collect();
    Ok(Some(format!(
        "Warning: '{name}' goes from frame {} to {} at the {} fps of the scene, and an export cuts the fraction, so a loop jumps. {}",
        num(from),
        num(to),
        num(rate),
        match fitting_rate(&seconds) {
            Some(fits) => format!(
                "Its keys fit {fits} fps: undo, set animate action=range fps={fits} and import again."
            ),
            None => "Its keys fit no usual frame rate: check its end after exporting.".into(),
        }
    )))
}

/// Picks the clip of the imported file and leaves it on the character.
fn adopt<'py>(
    py: Python<'py>,
    arm: &Obj<'py>,
    entry: &ClipRef,
    path: &str,
    before: &Obj<'py>,
    notes: &mut Vec<String>,
) -> Result<Obj<'py>, OpErr> {
    let found = sources(py, before)?;
    let names = found
        .iter()
        .map(|s| s.label.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let source = match (&entry.clip, found.as_slice()) {
        (_, []) => return Err(invalid(format!("{path} has no clip that moves bones"))),
        (Some(want), all) => all
            .iter()
            .find(|s| s.label == want.trim())
            .ok_or_else(|| invalid(format!("{path} has no clip '{want}'. It has: {names}")))?,
        (None, [one]) => one,
        (None, _) => {
            return Err(invalid(format!(
                "{path} has several clips: say which with clip, one entry for each. It has: {names}"
            )));
        }
    };
    let name = clip_name(entry, path);
    let bones = bone_names(arm)?;
    let (mut moved, mut lost) = (BTreeSet::new(), BTreeSet::new());
    let (mut repeats, mut placing) = (Vec::new(), false);
    for (coll, f) in own_curves(&source.action, &source.arm)? {
        let channel = f.string("data_path")?;
        if let Some((bone, _)) = bone_channel(&channel) {
            if bones.contains(&bone) {
                moved.insert(bone);
            } else {
                lost.insert(bone);
                repeats.push((coll, f));
            }
        } else if places_object(&channel) {
            let keys = f.g("keyframe_points")?;
            let co = foreach_get_f32(&keys, "co", keys.len()? * 2)?;
            let values = co.as_chunks::<2>().0;
            if values.iter().all(|k| (k[1] - values[0][1]).abs() < 1e-5) {
                // Where the file had its armature, not a movement: it would
                // undo the place and scale of this one.
                repeats.push((coll, f));
            } else {
                placing = true;
            }
        }
    }
    if moved.is_empty() {
        return Err(invalid(format!(
            "clip '{}' of {path} moves none of the bones of '{}' (it moves {})",
            source.label,
            arm.string("name")?,
            some_of(&lost.into_iter().collect::<Vec<_>>())
        )));
    }
    for (coll, f) in repeats {
        coll.call_method1("remove", (f,))?;
    }
    let keys = settle_keys(&own_curves(&source.action, &source.arm)?)?;
    notes.extend(rate_warning(py, &name, &keys)?);
    if !lost.is_empty() {
        notes.push(format!(
            "'{name}': left out bones the character does not have: {}.",
            some_of(&lost.into_iter().collect::<Vec<_>>())
        ));
    }
    if placing {
        notes.push(format!(
            "'{name}' also moves the armature object itself, which replaces its place and scale while it plays."
        ));
    }
    let different = rest_differences(&rest_pose(arm)?, &rest_pose(&source.arm)?)?;
    if !different.is_empty() {
        notes.push(format!(
            "Warning: '{name}' was made for a skeleton with another rest pose or size, so it will look different. Bones: {}.",
            some_of(&different)
        ));
    }

    let action = source.action.clone();
    set_name(&action, &name)?;
    if let Some(slot) = &source.slot {
        // What it did to other objects of the file goes with them.
        let slots = action.g("slots")?;
        for s in slots.each()? {
            if s.i("handle")? != slot.i("handle")? {
                slots.call_method1("remove", (s,))?;
            }
        }
        slot.setattr("name_display", arm.string("name")?)?;
    }
    // Kept as the glTF importer keeps them: one muted track for each clip.
    let ad = match arm.opt("animation_data")? {
        Some(ad) => ad,
        None => arm.call_method0("animation_data_create")?,
    };
    let track = ad.g("nla_tracks")?.call_method0("new")?;
    track.setattr("name", &name)?;
    let start = bpy(py)?.path("context.scene")?.i("frame_start")?;
    let strip = track
        .g("strips")?
        .call_method1("new", (&name, start, &action))?;
    if let Some(slot) = &source.slot {
        strip.setattr("action_slot", slot)?;
    }
    let [from, to] = frames(&action)?;
    strip.setattr("action_frame_start", from)?;
    strip.setattr("action_frame_end", to)?;
    track.setattr("lock", true)?;
    track.setattr("mute", true)?;
    if ad.opt("action")?.is_none() {
        ad.setattr("action", &action)?;
        if let Some(slot) = &source.slot {
            ad.setattr("action_slot", slot)?;
        }
    }
    Ok(action)
}

fn clip_name(entry: &ClipRef, path: &str) -> String {
    let given = |v: &Option<String>| {
        v.as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    given(&entry.name)
        .or_else(|| given(&entry.clip))
        .unwrap_or_else(|| {
            Path::new(path)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        })
}

pub(super) fn import(py: Python<'_>, a: &AnimateArgs) -> OpResult {
    let arm = armature(py, a)?;
    let arm_name = arm.string("name")?;
    if a.clips.is_empty() {
        return Err(invalid(
            "import_clips needs clips: [{\"path\": \"C:/hero/walk.glb\", \"name\": \"walk\"}, ...]",
        ));
    }
    let mut names = HashSet::new();
    for c in &a.clips {
        let path = need(&c.path, "import_clips needs path in each of clips")?;
        let file = Path::new(path);
        let kind = file.extension().map(|e| e.to_string_lossy().to_lowercase());
        if !matches!(kind.as_deref(), Some("glb" | "gltf")) {
            return Err(invalid(format!(
                "import_clips reads .glb and .gltf, not {path}"
            )));
        }
        if !file.is_file() {
            return Err(invalid(format!("file not found: {path}")));
        }
        let name = clip_name(c, path);
        if !names.insert(name.clone()) {
            return Err(invalid(format!("two of clips would be named '{name}'")));
        }
    }
    object_mode(py)?;
    let gone = if a.replace {
        delete_clips(py, &arm)?
    } else {
        Vec::new()
    };
    let actions = bpy(py)?.path("data.actions")?;
    for name in &names {
        if !actions.call_method1("get", (name,))?.is_none() {
            return Err(invalid(format!(
                "there is already a clip named '{name}': give another name{}",
                if a.replace {
                    ""
                } else {
                    ", or replace=true to delete the ones the character has"
                }
            )));
        }
    }

    let helpers = PyDict::new(py);
    py.run(VERIFY, Some(&helpers), None)?;
    let helper = |name: &str| -> Result<Obj<'_>, OpErr> {
        helpers
            .get_item(name)?
            .ok_or_else(|| invalid("the import helper is missing"))
    };
    let mut notes = Vec::new();
    let mut added = Vec::new();
    for c in &a.clips {
        let path = need(&c.path, "import_clips needs path in each of clips")?;
        let state = helper("begin")?.call1(("_bmcp_import_clips",))?;
        let before = state.get_item("before")?;
        let kept =
            call_op(py, "import_scene.gltf", &kwargs!(py, "filepath" => path)).and_then(|_| {
                let action = adopt(py, &arm, c, path, &before, &mut notes)?;
                before.set_item(action.call_method0("as_pointer")?, &action)?;
                Ok(action)
            });
        // Everything else the file brought goes, also after an error.
        let cleaned = helper("finish")?.call1((state,));
        let action = kept?;
        let left: usize = cleaned
            .map_err(|e| {
                invalid(format!(
                    "could not remove what {path} brought: {}",
                    describe(py, &e)
                ))
            })?
            .extract()?;
        if left > 0 {
            notes.push(format!(
                "{left} datablock(s) of {path} could not be removed."
            ));
        }
        added.push(action);
    }
    update(py);
    let mut lines = Vec::new();
    let mut data: Vec<Value> = Vec::new();
    for (action, c) in added.iter().zip(&a.clips) {
        let (name, [from, to]) = (action.string("name")?, frames(action)?);
        lines.push(format!(
            "  {name}: frames {}-{}, from {}",
            num(from),
            num(to),
            c.path.as_deref().unwrap_or_default()
        ));
        data.push(json!({"name": name, "frames": [from, to], "path": c.path}));
    }
    lines.extend(notes.iter().cloned());
    Ok(Reply {
        text: format!(
            "Added {} clip(s) to '{arm_name}'{}.\n{}",
            added.len(),
            if a.replace {
                format!(" and deleted {} it had", gone.len())
            } else {
                String::new()
            },
            lines.join("\n")
        ),
        data: Some(json!({
            "armature": arm_name,
            "clips": data,
            "deleted": gone,
            "notes": notes,
        })),
        blobs: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_name_their_bone() {
        assert_eq!(
            bone_channel("pose.bones[\"mixamorig:Head\"].rotation_quaternion"),
            Some(("mixamorig:Head".into(), "rotation_quaternion"))
        );
        assert_eq!(
            bone_channel(r#"pose.bones["a\"]\\é"].scale"#),
            Some((r#"a"]\é"#.into(), "scale"))
        );
        assert_eq!(
            bone_channel("pose.bones[\"A\"][\"prop\"]"),
            Some(("A".into(), "[\"prop\"]"))
        );
        assert_eq!(bone_channel("location"), None);
        assert_eq!(bone_channel("pose.bones[\"open"), None);
    }

    #[test]
    fn the_rate_of_a_clip_is_found_from_its_keys() {
        let keys = |rate: f64, last: i32| -> Vec<f64> {
            (0..=last)
                .map(|f| f64::from((f64::from(f) / rate) as f32))
                .collect()
        };
        assert_eq!(fitting_rate(&keys(30.0, 31)), Some(30.0));
        assert_eq!(fitting_rate(&keys(24.0, 1000)), Some(24.0));
        assert_eq!(fitting_rate(&keys(60.0, 31)), Some(60.0));
        assert_eq!(fitting_rate(&[0.0, 0.123_4]), None);
    }

    #[test]
    fn rest_is_the_identity() {
        let of = |p: &str, n: i64| (0..n).map(|i| rest_value(p, i)).collect::<Vec<_>>();
        assert_eq!(of("location", 3), [Some(0.0); 3]);
        assert_eq!(of("rotation_euler", 3), [Some(0.0); 3]);
        assert_eq!(of("scale", 3), [Some(1.0); 3]);
        assert_eq!(
            of("rotation_quaternion", 4),
            [Some(1.0), Some(0.0), Some(0.0), Some(0.0)]
        );
        assert_eq!(rest_value("rotation_axis_angle", 0), Some(0.0));
        assert_eq!(rest_value("bbone_curveinx", 0), None);
    }

    #[test]
    fn object_channels_are_told_apart() {
        for path in ["location", "scale", "rotation_quaternion", "delta_location"] {
            assert!(places_object(path), "{path}");
        }
        for path in ["hide_render", "pose.bones[\"A\"].location", "color"] {
            assert!(!places_object(path), "{path}");
        }
    }
}
