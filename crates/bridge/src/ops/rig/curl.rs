//! `rig action=curl`: closes hands that have no finger bones by bending the
//! mesh in the rest pose. The arithmetic is in bmcp_geom::curl.

use super::*;
use crate::px::foreach_set_f32;
use bmcp_geom::curl::{Bend, Frame, invert};
use bmcp_proto::RigCurl;

const DEFAULT_ANGLE: f64 = 125.0;
const DEFAULT_START: f64 = 0.55;
const PALM_DOWN: V3 = [0.0, 0.0, -1.0];
/// A tilted plane this steep would hardly cross the hand.
const MAX_TILT: f64 = 80.0;

fn check(c: &RigCurl) -> Result<(), OpErr> {
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(invalid(msg)) };
    need(
        c.angle.is_none_or(|v| v.abs() <= 360.0),
        "curl.angle goes from -360 to 360 degrees",
    )?;
    need(
        c.start.is_none_or(f64::is_finite) && c.end.is_none_or(f64::is_finite),
        "curl.start and curl.end are lengths of the bone",
    )?;
    need(
        [c.start_tilt, c.end_tilt]
            .iter()
            .all(|t| t.abs() <= MAX_TILT),
        "the tilts of curl go from -80 to 80 degrees",
    )?;
    need(
        c.toward.is_some() == (c.start_tilt != 0.0 || c.end_tilt != 0.0),
        "curl.start_tilt and curl.end_tilt need curl.toward, the side that bends earlier, and it is only for them",
    )?;
    need(
        c.keep
            .as_ref()
            .is_none_or(|s| s.min_weight.is_none() || !s.bones.is_empty()),
        "curl.keep.min_weight needs curl.keep.bones",
    )
}

/// The bone and everything that hangs from it.
fn family(rig: &Rig<'_>, hand: usize) -> HashSet<u32> {
    let under = |mut b: usize| {
        while b != hand {
            match rig.bones[b].parent {
                Some(p) => b = p,
                None => return false,
            }
        }
        true
    };
    (0..rig.bones.len())
        .filter(|b| under(*b))
        .map(|b| b as u32)
        .collect()
}

fn strongest(row: &Row) -> Option<u32> {
    let mut best: Option<(u32, f32)> = None;
    for (b, w) in row {
        if best.is_none_or(|(_, top)| *w > top) {
            best = Some((*b, *w));
        }
    }
    best.map(|(b, _)| b)
}

/// Vertices that must not move: `keep` and `keep_group`.
fn kept(rig: &Rig<'_>, skin: &Skin<'_>, c: &RigCurl) -> Result<HashSet<usize>, OpErr> {
    let mut out = HashSet::new();
    if let Some(s) = &c.keep {
        let picked = pick_by(rig, skin, Some(s), 0.0)?;
        out.extend(picked.verts.iter().map(|(i, _)| *i));
    }
    if let Some(name) = &c.keep_group {
        let group = skin.obj.g("vertex_groups")?.call_method1("get", (name,))?;
        if !group.is_none() {
            let wanted = group.g("index")?.extract::<usize>()?;
            for (i, v) in skin.mesh.g("vertices")?.try_iter()?.enumerate() {
                for g in v?.g("groups")?.try_iter()? {
                    let g = g?;
                    if g.g("group")?.extract::<usize>()? == wanted
                        && g.g("weight")?.extract::<f32>()? > 0.5
                    {
                        out.insert(i);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// What bending one hand did to one mesh.
struct Part {
    bone: usize,
    vertices: usize,
    kept: usize,
    moved: Vec<usize>,
}

pub(super) fn run(py: Python<'_>, a: &RigArgs) -> OpResult {
    let plain = RigCurl::default();
    let c = a.curl.as_ref().unwrap_or(&plain);
    check(c)?;
    let (rig, skins) = scope(py, a)?;
    let by_index = |s: &Option<RigSelect>| s.as_ref().is_some_and(|s| s.indices.is_some());
    if skins.len() > 1 && (by_index(&a.select) || by_index(&c.keep)) {
        return Err(invalid(
            "select.indices and curl.keep.indices need a single mesh in objects",
        ));
    }
    if let Some(name) = &c.keep_group {
        let mut found = false;
        for skin in &skins {
            found |= skin.obj.g("vertex_groups")?.contains(name)?;
        }
        if !found {
            return Err(invalid(format!(
                "no mesh here has a vertex group named '{name}'"
            )));
        }
    }
    let hands = rig.find(&a.bones)?;
    let families: Vec<HashSet<u32>> = hands.iter().map(|h| family(&rig, *h)).collect();
    for (h, own) in hands.iter().zip(&families) {
        if let Some(inner) = hands
            .iter()
            .find(|x| *x != h && own.contains(&(**x as u32)))
        {
            return Err(invalid(format!(
                "'{}' hangs from '{}', so its vertices would bend twice: name only the hands",
                rig.bones[*inner].name, rig.bones[*h].name
            )));
        }
    }

    // The hands share no vertex, so each one bends the untouched positions.
    let mut picked = Vec::new();
    for skin in &skins {
        let chosen = pick(&rig, skin, a)?;
        picked.push((chosen, kept(&rig, skin, c)?));
    }
    let mut points: Vec<Vec<V3>> = skins.iter().map(|s| s.points.clone()).collect();
    let mut parts: Vec<Vec<Part>> = skins.iter().map(|_| Vec::new()).collect();
    let mut notes = Vec::new();
    for (hand, own) in hands.iter().zip(&families) {
        let bone = &rig.bones[*hand];
        let direction = c.direction.unwrap_or(PALM_DOWN);
        let frame = Frame::new(bone.head, bone.tail, direction).ok_or_else(|| {
            invalid(format!(
                "'{}' cannot bend towards {direction:?}: that runs along the bone, or one of them has no length",
                bone.name
            ))
        })?;
        // (mesh, vertex, place in the frame of the hand)
        let (mut free, mut still) = (Vec::new(), vec![0usize; skins.len()]);
        for (m, (skin, (chosen, keep))) in skins.iter().zip(&picked).enumerate() {
            for (i, _) in &chosen.verts {
                if !strongest(&skin.rows[*i]).is_some_and(|b| own.contains(&b)) {
                    continue;
                }
                if keep.contains(i) {
                    still[m] += 1;
                } else {
                    free.push((m, *i, frame.local(skin.points[*i])));
                }
            }
        }
        if free.is_empty() {
            return Err(invalid(format!(
                "no vertex to bend follows '{}' more than any other bone",
                bone.name
            )));
        }
        let (low, high) = free.iter().fold((f64::MAX, f64::MIN), |(l, h), (_, _, q)| {
            (l.min(q[0]), h.max(q[0]))
        });
        let start = c.start.unwrap_or(DEFAULT_START);
        let end = c.end.unwrap_or(high.max(start + 1e-4));
        if end <= start {
            return Err(invalid("curl.end has to be beyond curl.start"));
        }
        let side = match c.toward {
            None => 0.0,
            Some(toward) => frame.side(toward).ok_or_else(|| {
                invalid(format!(
                    "curl.toward has to point to one side of '{}', across the bone and the bend",
                    bone.name
                ))
            })?,
        };
        let mut bend = Bend {
            start,
            end,
            angle: c.angle.unwrap_or(DEFAULT_ANGLE).to_radians(),
            start_slope: side * c.start_tilt.to_radians().tan(),
            end_slope: side * c.end_tilt.to_radians().tan(),
            pivot: free.iter().map(|(_, _, q)| q[2]).sum::<f64>() / free.len() as f64,
            neutral: 0.0,
        };
        let beyond: Vec<f64> = free
            .iter()
            .filter(|(_, _, q)| bend.reaches(*q))
            .map(|(_, _, q)| q[1])
            .collect();
        if beyond.is_empty() {
            return Err(invalid(format!(
                "nothing of '{}' is beyond curl.start {}: its vertices go from {} to {} lengths of the bone",
                bone.name,
                num(start),
                num(low),
                num(high)
            )));
        }
        // One line for every mesh of the hand, so a glove stays on it.
        bend.neutral = beyond.iter().sum::<f64>() / beyond.len() as f64;
        for (m, count) in still.iter().enumerate() {
            let mine = || free.iter().filter(|(of, _, _)| *of == m);
            let part = Part {
                bone: *hand,
                vertices: mine().count() + count,
                kept: *count,
                moved: mine()
                    .filter(|(_, _, q)| bend.angle != 0.0 && bend.reaches(*q))
                    .map(|(_, i, _)| *i)
                    .collect(),
            };
            if part.vertices > 0 {
                parts[m].push(part);
            }
        }
        for (m, i, q) in &free {
            if bend.angle != 0.0 && bend.reaches(*q) {
                points[*m][*i] = frame.world(bend.apply(*q));
            }
        }
        notes.push(format!(
            "{}: its vertices go from {} to {} times the bone, which is {} long; bent from {} to {}",
            bone.name,
            num(low),
            num(high),
            num(bone_length(bone)),
            num(start),
            num(end)
        ));
    }

    let mut told = Vec::new();
    for ((skin, new), parts) in skins.iter().zip(&points).zip(&parts) {
        let moved: Vec<usize> = parts.iter().flat_map(|p| p.moved.iter().copied()).collect();
        if !moved.is_empty() {
            write(skin, new, &moved, a.dry_run)?;
        }
        told.push(describe(&rig, skin, new, parts)?);
    }
    if !a.dry_run {
        update(py);
    }
    Ok(finish(a, &rig, told, notes))
}

fn bone_length(bone: &Bone) -> f64 {
    (0..3)
        .map(|i| (bone.tail[i] - bone.head[i]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// Puts the moved vertices in the mesh; a dry run stops at what would refuse.
fn write(skin: &Skin<'_>, new: &[V3], moved: &[usize], dry: bool) -> Result<(), OpErr> {
    if skin.mesh.opt("shape_keys")?.is_some() {
        return Err(invalid(format!(
            "'{}' has shape keys, which would keep the hand open: apply or remove them first",
            skin.name
        )));
    }
    let back = invert(&skin.world).ok_or_else(|| {
        invalid(format!(
            "'{}' is scaled to nothing along an axis",
            skin.name
        ))
    })?;
    if dry {
        return Ok(());
    }
    let verts = skin.mesh.g("vertices")?;
    let mut co = foreach_get_f32(&verts, "co", new.len() * 3)?;
    for i in moved {
        let p = weights::transform(&back, new[*i]);
        co[i * 3..i * 3 + 3].copy_from_slice(&p.map(|c| c as f32));
    }
    foreach_set_f32(&verts, "co", &co)?;
    skin.mesh.call_method0("update")?;
    Ok(())
}

fn describe(
    rig: &Rig<'_>,
    skin: &Skin<'_>,
    new: &[V3],
    parts: &[Part],
) -> Result<(String, Value), OpErr> {
    let list = skin.mesh.g("edges")?;
    let n = list.len()?;
    let edges: Vec<[usize; 2]> = foreach_get_i32(&list, "vertices", n * 2)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|e| e.map(|v| v as usize))
        .collect();
    let mut lines = vec![format!("{}:", skin.name)];
    let mut hands = Vec::new();
    let mut changed = 0;
    for p in parts {
        let moved: HashSet<usize> = p.moved.iter().copied().collect();
        changed += moved.len();
        let far = moved
            .iter()
            .map(|i| {
                let (a, b) = (skin.points[*i], new[*i]);
                (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt()
            })
            .fold(0.0, f64::max);
        // Also the edges that join the bent part to the rest: they show a tear.
        let near: Vec<[usize; 2]> = edges
            .iter()
            .filter(|e| e.iter().any(|v| moved.contains(v)))
            .copied()
            .collect();
        let s = weights::stretch(&skin.points, new, &near);
        let name = &rig.bones[p.bone].name;
        lines.push(format!(
            "  {name}: {} of {} vertices moved, by up to {}{}{}",
            moved.len(),
            p.vertices,
            num(far),
            s.map_or(String::new(), |s| format!(
                "; edges {} to {} times as long, worst at {}",
                num(s.min),
                num(s.max),
                vec3(skin.points[near[s.worst][0]].map(|c| c as f32))
            )),
            if p.kept > 0 {
                format!("; {} kept still", p.kept)
            } else {
                String::new()
            }
        ));
        hands.push(json!({
            "bone": name,
            "vertices": p.vertices,
            "kept": p.kept,
            "moved": moved.len(),
            "farthest": far,
            "min": s.map(|s| s.min),
            "max": s.map(|s| s.max),
        }));
    }
    if parts.is_empty() {
        lines.push("  nothing of these hands".into());
    }
    Ok((
        lines.join("\n"),
        json!({
            "name": skin.name,
            "vertices": skin.points.len(),
            "changed": changed,
            "hands": hands,
        }),
    ))
}
