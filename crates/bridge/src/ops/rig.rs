//! Skeletons, and the skin weights of the meshes bound to them. The
//! arithmetic is in bmcp_geom::weights; this file reads and writes Blender.
//!
//! Only groups of deforming bones count as weights: groups used as masks and
//! groups of bones that do not deform are never touched.

use super::util::{matrix, mode_set, object_mode, pointer, select_only, update};
use crate::error::{OpErr, OpResult, invalid};
use crate::kwargs;
use crate::lookup;
use crate::px::{Obj, Px, Saved, bpy, foreach_get_f32, foreach_get_i32, num, vec3};
use bmcp_geom::weights::{self, Axis, M34, Removed, Row};
use bmcp_proto::{Reply, RigAction, RigArgs, RigSelect};
use pyo3::prelude::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

mod curl;
mod hold;
mod masks;
mod skeleton;
mod surface;

type V3 = [f64; 3];

const DEFAULT_INFLUENCES: usize = 4;
const DEFAULT_SAMPLES: usize = 24;
const MAX_SAMPLES: usize = 250;
/// Bones listed in the text of a reply; the structured data has them all.
const MAX_LISTED: usize = 40;

struct Bone {
    name: String,
    parent: Option<usize>,
    deform: bool,
    /// Rest position of the head in world space.
    head: V3,
    tail: V3,
}

struct Rig<'py> {
    arm: Obj<'py>,
    name: String,
    data: Obj<'py>,
    bones: Vec<Bone>,
}

fn m34(m: &[Vec<f64>]) -> M34 {
    std::array::from_fn(|r| std::array::from_fn(|c| m[r][c]))
}

impl<'py> Rig<'py> {
    fn read(arm: Obj<'py>) -> Result<Self, OpErr> {
        let data = arm.g("data")?;
        let world = m34(&matrix(&arm)?);
        let all = data.g("bones")?.each()?;
        let names: Vec<String> = all
            .iter()
            .map(|b| b.string("name"))
            .collect::<PyResult<_>>()?;
        let at: HashMap<&str, usize> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (n.as_str(), i))
            .collect();
        let mut bones = Vec::with_capacity(all.len());
        for (b, name) in all.iter().zip(&names) {
            let parent = b.opt("parent")?.map(|p| p.string("name")).transpose()?;
            bones.push(Bone {
                name: name.clone(),
                parent: parent.and_then(|p| at.get(p.as_str()).copied()),
                deform: b.b("use_deform")?,
                head: weights::transform(&world, b.g("head_local")?.extract::<V3>()?),
                tail: weights::transform(&world, b.g("tail_local")?.extract::<V3>()?),
            });
        }
        Ok(Self {
            name: arm.string("name")?,
            arm,
            data,
            bones,
        })
    }

    fn bone(&self, name: &str) -> Result<usize, OpErr> {
        match self.bones.iter().position(|b| b.name == name) {
            Some(i) => Ok(i),
            // Fails with the closest names.
            None => Err(lookup::by_name(&self.data.g("bones")?, "bone", name)
                .err()
                .unwrap_or_else(|| invalid(format!("no bone named '{name}'")))),
        }
    }

    /// Names and globs to bones, in order, without duplicates.
    fn find(&self, patterns: &[String]) -> Result<Vec<usize>, OpErr> {
        let mut out = Vec::new();
        for p in patterns {
            let exact = self.bones.iter().any(|b| b.name == *p);
            if exact || !p.contains(['*', '?']) {
                out.push(self.bone(p)?);
                continue;
            }
            let before = out.len();
            out.extend((0..self.bones.len()).filter(|&i| lookup::glob(p, &self.bones[i].name)));
            if out.len() == before {
                return Err(invalid(format!("no bone of '{}' matches '{p}'", self.name)));
            }
        }
        let mut seen = HashSet::new();
        out.retain(|i| seen.insert(*i));
        Ok(out)
    }

    /// The bone in `to`, which has to deform to hold weight.
    fn target(&self, to: Option<&str>) -> Result<Option<usize>, OpErr> {
        let Some(name) = to else { return Ok(None) };
        let i = self.bone(name)?;
        if !self.bones[i].deform {
            return Err(invalid(format!(
                "'{name}' does not deform, so weight on it does nothing; turn it on first (action=deform, enabled=true)"
            )));
        }
        Ok(Some(i))
    }

    /// Where the vertices of a dropped bone go when they have no other: the
    /// nearest deforming ancestor that is not dropped as well.
    fn heir(&self, lost: usize, dropped: &HashSet<usize>) -> Result<usize, OpErr> {
        let mut at = self.bones[lost].parent;
        while let Some(i) = at {
            if self.bones[i].deform && !dropped.contains(&i) {
                return Ok(i);
            }
            at = self.bones[i].parent;
        }
        Err(invalid(format!(
            "some vertices only have '{}', which has no deforming ancestor left: say with `to` which bone gets them",
            self.bones[lost].name
        )))
    }
}

/// The armature a mesh is bound to, by modifier or by parenting.
pub fn armature_of<'py>(o: &Obj<'py>) -> PyResult<Option<Obj<'py>>> {
    for m in o.g("modifiers")?.each()? {
        if m.string("type")? == "ARMATURE"
            && let Some(arm) = m.opt("object")?
        {
            return Ok(Some(arm));
        }
    }
    if o.string("parent_type")? == "ARMATURE"
        && let Some(p) = o.opt("parent")?
        && p.string("type")? == "ARMATURE"
    {
        return Ok(Some(p));
    }
    Ok(None)
}

/// Every mesh object bound to an armature object that uses this data.
pub(crate) fn bound_meshes<'py>(py: Python<'py>, data: &Obj<'py>) -> PyResult<Vec<Obj<'py>>> {
    let wanted = pointer(data)?;
    let mut out = Vec::new();
    for o in bpy(py)?.path("data.objects")?.each()? {
        if o.string("type")? == "MESH"
            && let Some(arm) = armature_of(&o)?
            && pointer(&arm.g("data")?)? == wanted
        {
            out.push(o);
        }
    }
    Ok(out)
}

/// The armature and the meshes the call is about.
fn scope<'py>(py: Python<'py>, a: &RigArgs) -> Result<(Rig<'py>, Vec<Skin<'py>>), OpErr> {
    let mut arm: Option<Obj<'py>> = None;
    let mut meshes = Vec::new();
    for o in lookup::objects(py, &a.objects)? {
        let name = o.string("name")?;
        let own = match o.string("type")?.as_str() {
            "ARMATURE" => {
                meshes.extend(bound_meshes(py, &o.g("data")?)?);
                o
            }
            "MESH" => {
                let own = armature_of(&o)?.ok_or_else(|| {
                    invalid(format!(
                        "'{name}' is not bound to an armature; rig works on skinned meshes (action=bind binds it)"
                    ))
                })?;
                meshes.push(o);
                own
            }
            kind => {
                return Err(invalid(format!(
                    "'{name}' is a {kind}: give a skinned mesh or its armature"
                )));
            }
        };
        match &arm {
            None => arm = Some(own),
            Some(first) if pointer(&first.g("data")?)? != pointer(&own.g("data")?)? => {
                return Err(invalid(format!(
                    "the objects use different armatures ('{}' and '{}'): call rig once for each",
                    first.string("name")?,
                    own.string("name")?
                )));
            }
            Some(_) => {}
        }
    }
    let arm = arm.ok_or_else(|| invalid("no skinned mesh given"))?;
    let rig = Rig::read(arm)?;
    // The bones are shared, so a change to them concerns every mesh.
    if matches!(a.action, RigAction::Deform | RigAction::Merge) {
        meshes = bound_meshes(py, &rig.data)?;
    }
    if meshes.is_empty() {
        return Err(invalid(format!("no mesh is bound to '{}'", rig.name)));
    }
    let mut seen = HashSet::new();
    let mut skins = Vec::new();
    for o in meshes {
        // Objects that share a mesh share its weights.
        if seen.insert(pointer(&o.g("data")?)?) {
            skins.push(Skin::read(o, &rig)?);
        }
    }
    let keep = a.curl.as_ref().and_then(|c| c.keep.as_ref());
    for s in a.select.iter().chain(keep) {
        if let Some(name) = &s.group {
            masks::exists(&skins, name)?;
        }
        // Each mesh has a face nearest to the seed, but only one is meant.
        if s.surface.is_some() && skins.len() > 1 {
            return Err(invalid(
                "select.surface needs a single mesh in objects, the one with the surface",
            ));
        }
    }
    Ok((rig, skins))
}

struct Skin<'py> {
    obj: Obj<'py>,
    mesh: Obj<'py>,
    name: String,
    /// Weights of deforming bones; the slot is the bone's index in the rig.
    rows: Vec<Row>,
    /// Rest positions in world space, as if bound to the armature object read.
    points: Vec<V3>,
    /// From the mesh to where `points` are.
    world: M34,
    /// Weighted groups that do not deform: (group, is a bone, vertices).
    inert: Vec<(String, bool, usize)>,
}

impl<'py> Skin<'py> {
    fn read(obj: Obj<'py>, rig: &Rig<'_>) -> Result<Self, OpErr> {
        let mesh = obj.g("data")?;
        let slots: HashMap<&str, usize> = rig
            .bones
            .iter()
            .enumerate()
            .map(|(i, b)| (b.name.as_str(), i))
            .collect();
        let groups: Vec<(String, Option<usize>)> = obj
            .g("vertex_groups")?
            .each()?
            .iter()
            .map(|g| {
                let name = g.string("name")?;
                let slot = slots.get(name.as_str()).copied();
                Ok((name, slot))
            })
            .collect::<PyResult<_>>()?;
        let verts = mesh.g("vertices")?;
        let n = verts.len()?;
        let co = foreach_get_f32(&verts, "co", n * 3)?;
        // Bound to another armature object with the same bones, the mesh stands
        // elsewhere: bring it to where the bones were read.
        let mut world = obj.g("matrix_world")?;
        if let Some(own) = armature_of(&obj)?
            && pointer(&own)? != pointer(&rig.arm)?
        {
            world = rig
                .arm
                .g("matrix_world")?
                .call_method1(
                    "__matmul__",
                    (own.g("matrix_world")?.call_method0("inverted")?,),
                )?
                .call_method1("__matmul__", (world,))?;
        }
        let world = m34(&world.extract::<Vec<Vec<f64>>>()?);
        let points = co
            .as_chunks::<3>()
            .0
            .iter()
            .map(|c| weights::transform(&world, c.map(f64::from)))
            .collect();
        let mut rows = Vec::with_capacity(n);
        let mut inert = vec![0usize; groups.len()];
        for v in verts.try_iter()? {
            let mut row = Row::new();
            for g in v?.g("groups")?.try_iter()? {
                let g = g?;
                let at = g.getattr("group")?.extract::<usize>()?;
                let w = g.getattr("weight")?.extract::<f32>()?;
                if w <= 0.0 || at >= groups.len() {
                    continue;
                }
                match groups[at].1 {
                    Some(slot) if rig.bones[slot].deform => row.push((slot as u32, w)),
                    _ => inert[at] += 1,
                }
            }
            rows.push(row);
        }
        Ok(Self {
            name: obj.string("name")?,
            obj,
            mesh,
            rows,
            points,
            world,
            inert: groups
                .into_iter()
                .zip(inert)
                .filter(|(_, n)| *n > 0)
                .map(|((name, slot), n)| (name, slot.is_some(), n))
                .collect(),
        })
    }

    /// Writes only the weights that differ from the ones read.
    fn write(&self, rig: &Rig<'_>, rows: &[Row]) -> Result<(), OpErr> {
        let groups = self.obj.g("vertex_groups")?;
        let mut open: HashMap<u32, Obj<'py>> = HashMap::new();
        for (i, (old, new)) in self.rows.iter().zip(rows).enumerate() {
            let slots: HashSet<u32> = old.iter().chain(new).map(|(b, _)| *b).collect();
            for slot in slots {
                let (was, now) = (weights::weight_of(old, slot), weights::weight_of(new, slot));
                if was == now {
                    continue;
                }
                let group = match open.get(&slot) {
                    Some(g) => g,
                    None => {
                        let name = rig.bones[slot as usize].name.as_str();
                        let mut g = groups.call_method1("get", (name,))?;
                        if g.is_none() {
                            g = groups.kw("new", &kwargs!(self.obj.py(), "name" => name))?;
                        }
                        if g.b("lock_weight")? {
                            return Err(invalid(format!(
                                "the vertex group '{name}' of '{}' is locked; unlock it (lock_weight) to change its weights",
                                self.name
                            )));
                        }
                        open.entry(slot).or_insert(g)
                    }
                };
                if now > 0.0 {
                    group.call_method1("add", ([i], now, "REPLACE"))?;
                } else {
                    group.call_method1("remove", ([i],))?;
                }
            }
        }
        Ok(())
    }

    fn drop_groups(&self, rig: &Rig<'_>, bones: &[usize]) -> PyResult<()> {
        let groups = self.obj.g("vertex_groups")?;
        for &b in bones {
            let g = groups.call_method1("get", (rig.bones[b].name.as_str(),))?;
            if !g.is_none() {
                groups.call_method1("remove", (g,))?;
            }
        }
        Ok(())
    }
}

/// Vertex indices mean something in one mesh only.
fn one_mesh(skins: &[Skin<'_>], select: Option<&RigSelect>) -> Result<(), OpErr> {
    if skins.len() > 1 && select.is_some_and(|s| s.indices.is_some()) {
        return Err(invalid("select.indices needs a single mesh in objects"));
    }
    Ok(())
}

/// The vertices an action works on, and how strongly.
#[derive(Default)]
struct Picked {
    /// (vertex, 0-1); 1 unless a falloff blends the edge of the region.
    verts: Vec<(usize, f64)>,
    /// What to say of how they were found.
    notes: Vec<String>,
}

fn pick(rig: &Rig<'_>, skin: &Skin<'_>, a: &RigArgs) -> Result<Picked, OpErr> {
    pick_by(rig, skin, a.select.as_ref(), a.falloff.unwrap_or(0.0))
}

fn pick_by(
    rig: &Rig<'_>,
    skin: &Skin<'_>,
    select: Option<&RigSelect>,
    falloff: f64,
) -> Result<Picked, OpErr> {
    let everything = RigSelect::default();
    let s = select.unwrap_or(&everything);
    let bones: HashSet<u32> = rig.find(&s.bones)?.iter().map(|b| *b as u32).collect();
    let least = s.min_weight.unwrap_or(0.0);
    let bounds = s.bounds.map(|[p, q]| -> [[f64; 2]; 3] {
        std::array::from_fn(|i| [p[i].min(q[i]), p[i].max(q[i])])
    });
    let indices: Option<HashSet<usize>> = s.indices.as_ref().map(|v| v.iter().copied().collect());
    if let Some(bad) = s.indices.iter().flatten().find(|i| **i >= skin.rows.len()) {
        return Err(invalid(format!(
            "vertex {bad} does not exist: '{}' has {}",
            skin.name,
            skin.rows.len()
        )));
    }
    let region = match &s.above {
        None => None,
        Some(r) => {
            let (from, to) = (rig.bone(&r.from)?, rig.bone(&r.to)?);
            let axis = Axis::new(rig.bones[from].head, rig.bones[to].head, r.direction)
                .ok_or_else(|| {
                    invalid(format!(
                        "'{}' is not beyond '{}' in that direction, so above has nothing to measure",
                        r.to, r.from
                    ))
                })?;
            Some((axis, r.at, r.until.unwrap_or(f64::INFINITY)))
        }
    };
    let group = s
        .group
        .as_deref()
        .map(|name| masks::members(skin, name))
        .transpose()?;
    let mut verts = Vec::new();
    for (i, (row, p)) in skin.rows.iter().zip(&skin.points).enumerate() {
        if s.unweighted && !row.is_empty()
            || indices.as_ref().is_some_and(|set| !set.contains(&i))
            || group.as_ref().is_some_and(|set| !set.contains(&i))
            || bounds.is_some_and(|b| (0..3).any(|k| p[k] < b[k][0] || p[k] > b[k][1]))
            || !bones.is_empty()
                && !row
                    .iter()
                    .any(|(b, w)| bones.contains(b) && f64::from(*w) >= least)
        {
            continue;
        }
        let mut blend = 1.0;
        if let Some((axis, at, until)) = &region {
            let f = axis.fraction(*p);
            if f <= *at || f > *until {
                continue;
            }
            if falloff > 0.0 {
                blend = ((f - at) / falloff).min(1.0);
            }
        }
        verts.push((i, blend));
    }
    match &s.surface {
        Some(surface) => surface::narrow(rig, skin, surface, &verts),
        None => Ok(Picked {
            verts,
            notes: Vec::new(),
        }),
    }
}

/// Rejects arguments that make no sense together instead of ignoring them.
fn check_args(a: &RigArgs) -> Result<(), OpErr> {
    use RigAction::*;
    let act = a.action;
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(invalid(msg)) };
    need(
        a.select.is_none() || !matches!(act, Deform | Merge),
        "deform and merge change the bone for the whole armature: they take no select (use remove or assign for a region)",
    )?;
    need(
        a.bones.is_empty() || matches!(act, Remove | Deform | Merge | Curl),
        "bones is for remove, deform, merge and curl; assign gives weight to `to`, select.bones picks vertices by bone, and bones to make go in new_bones",
    )?;
    need(
        a.keep.is_empty() || act == Remove,
        "keep is for remove only",
    )?;
    need(
        a.to.is_none() || matches!(act, Assign | Remove | Deform | Merge | Bind | Attach),
        "to is for assign, remove, deform, merge, bind and attach",
    )?;
    need(
        a.falloff.is_none() || act == Assign,
        "falloff is for assign only",
    )?;
    need(
        a.falloff
            .is_none_or(|f| f.is_finite() && f >= 0.0 && above(a)),
        "falloff needs select.above, and is a positive fraction of it",
    )?;
    need(
        a.weight.is_none_or(|w| (0.0..=1.0).contains(&w)),
        "weight goes from 0 to 1",
    )?;
    need(
        a.threshold.is_none_or(|t| (0.0..1.0).contains(&t)),
        "threshold goes from 0 to less than 1",
    )?;
    need(a.max_influences != Some(0), "max_influences is at least 1")?;
    need(
        a.weight.is_none() || act == Assign,
        "weight is for assign only",
    )?;
    need(
        a.threshold.is_none() || act == Limit,
        "threshold is for limit only",
    )?;
    need(
        a.max_influences.is_none() || matches!(act, Limit | Report),
        "max_influences is for limit and report",
    )?;
    need(
        a.source.is_none() || act == Transfer,
        "source is for transfer only",
    )?;
    need(
        a.enabled.is_none() || act == Deform,
        "enabled is for deform only",
    )?;
    need(
        a.clip.is_none() || matches!(act, Stretch | Held | Attach),
        "clip is for stretch, held and attach only",
    )?;
    need(
        a.samples.is_none() || matches!(act, Stretch | Held),
        "samples is for stretch and held only",
    )?;
    need(
        a.curl.is_none() || act == Curl,
        "curl is for action=curl only",
    )?;
    need(
        a.select
            .as_ref()
            .is_none_or(|s| s.min_weight.is_none() || !s.bones.is_empty()),
        "select.min_weight needs select.bones",
    )?;
    hold::check(a)?;
    masks::check(a)?;
    skeleton::check(a)?;
    match act {
        Remove => need(
            a.bones.is_empty() != a.keep.is_empty(),
            "remove needs bones (to take off) or keep (the only ones that stay), not both",
        ),
        Assign => need(
            a.to.is_some(),
            "assign needs `to`, the bone that gets the vertices",
        ),
        Merge => need(
            a.to.is_some() && !a.bones.is_empty(),
            "merge needs bones (to delete) and `to` (the bone that takes over)",
        ),
        Deform => need(
            a.enabled.is_some() && !a.bones.is_empty(),
            "deform needs bones and enabled (true or false)",
        ),
        Curl => need(
            !a.bones.is_empty(),
            "curl needs bones: the hand bones, whose vertices bend",
        ),
        Transfer => need(
            a.source.is_some(),
            "transfer needs source, the mesh to copy from",
        ),
        _ => Ok(()),
    }
}

fn above(a: &RigArgs) -> bool {
    a.select.as_ref().is_some_and(|s| s.above.is_some())
}

/// New weights for one mesh and what there is to say about them.
struct Edit {
    rows: Vec<Row>,
    selected: usize,
    notes: Vec<String>,
}

/// Vertices left with nothing, by the bone they lost and the one they got.
#[derive(Default)]
struct Orphans(BTreeMap<(usize, usize), usize>);

impl Orphans {
    fn notes(&self, rig: &Rig<'_>) -> Vec<String> {
        self.0
            .iter()
            .map(|((lost, got), n)| {
                format!(
                    "{n} vertices had only '{}' and went to '{}'",
                    rig.bones[*lost].name, rig.bones[*got].name
                )
            })
            .collect()
    }
}

/// Drops bones from the picked vertices.
fn drop_bones(
    rig: &Rig<'_>,
    skin: &Skin<'_>,
    picked: &Picked,
    dropped: &HashSet<usize>,
    to: Option<usize>,
) -> Result<Edit, OpErr> {
    let mut rows = skin.rows.clone();
    let mut orphans = Orphans::default();
    let mut adopted = 0;
    for (i, _) in &picked.verts {
        let row = &mut rows[*i];
        if row.is_empty()
            && let Some(to) = to
        {
            row.push((to as u32, 1.0));
            adopted += 1;
        } else if let Removed::Emptied(lost) =
            weights::remove(row, |b| dropped.contains(&(b as usize)))
        {
            let lost = lost as usize;
            let heir = match to {
                Some(to) => to,
                None => rig.heir(lost, dropped)?,
            };
            *row = vec![(heir as u32, 1.0)];
            *orphans.0.entry((lost, heir)).or_default() += 1;
        }
    }
    let mut notes = picked.notes.clone();
    notes.extend(orphans.notes(rig));
    if let (Some(to), 1..) = (to, adopted) {
        notes.push(format!(
            "{adopted} vertices had no weight at all and went to '{}'",
            rig.bones[to].name
        ));
    }
    Ok(Edit {
        rows,
        selected: picked.verts.len(),
        notes,
    })
}

fn edit_rows(
    py: Python<'_>,
    a: &RigArgs,
    rig: &Rig<'_>,
    skin: &Skin<'_>,
    source: Option<&Source<'_>>,
) -> Result<Edit, OpErr> {
    let picked = pick(rig, skin, a)?;
    let to = rig.target(a.to.as_deref())?;
    let mut rows = skin.rows.clone();
    let mut notes = picked.notes.clone();
    match (a.action, to) {
        (RigAction::Normalize, _) => {
            let mut empty = 0;
            for (i, _) in &picked.verts {
                empty += usize::from(!weights::normalize(&mut rows[*i]));
            }
            if empty > 0 {
                notes.push(format!(
                    "{empty} vertices have no weight to normalise (assign them with select.unweighted)"
                ));
            }
        }
        (RigAction::Limit, _) => {
            let max = a.max_influences.unwrap_or(DEFAULT_INFLUENCES);
            for (i, _) in &picked.verts {
                weights::limit(&mut rows[*i], max, a.threshold.unwrap_or(0.0));
            }
        }
        (RigAction::Assign, Some(to)) => {
            let weight = a.weight.unwrap_or(1.0);
            let mut alone = 0;
            for (i, blend) in &picked.verts {
                let row = &mut rows[*i];
                alone += usize::from(weight < 1.0 && !row.iter().any(|(b, _)| *b != to as u32));
                weights::assign(row, to as u32, weight, *blend);
            }
            if alone > 0 {
                notes.push(format!(
                    "{alone} vertices have no other bone, so '{}' keeps all of their weight",
                    rig.bones[to].name
                ));
            }
        }
        (RigAction::Remove, to) => {
            let named = rig.find(if a.keep.is_empty() { &a.bones } else { &a.keep })?;
            let dropped: HashSet<usize> = if a.keep.is_empty() {
                named.into_iter().collect()
            } else {
                (0..rig.bones.len())
                    .filter(|b| !named.contains(b))
                    .collect()
            };
            if let Some(t) = to.filter(|t| dropped.contains(t)) {
                return Err(invalid(format!(
                    "'{}' is one of the bones to remove, so it cannot be `to`",
                    rig.bones[t].name
                )));
            }
            return drop_bones(rig, skin, &picked, &dropped, to);
        }
        (RigAction::Transfer, _) => {
            let source = source.ok_or_else(|| invalid("transfer needs source"))?;
            if source.mesh == pointer(&skin.mesh)? {
                return Err(invalid(format!("'{}' is its own source", skin.name)));
            }
            let (mut missed, mut far) = (0, 0.0f64);
            for (i, _) in &picked.verts {
                let (row, distance) = source.at(py, skin.points[*i])?;
                far = far.max(distance);
                if row.is_empty() {
                    missed += 1;
                } else {
                    rows[*i] = row;
                }
            }
            notes.push(format!("farthest source point: {}", num(far)));
            if missed > 0 {
                notes.push(format!(
                    "{missed} vertices kept their weights: the source has none there"
                ));
            }
        }
        _ => return Err(invalid("this action does not edit weights")),
    }
    Ok(Edit {
        rows,
        selected: picked.verts.len(),
        notes,
    })
}

/// The surface weights are copied from.
struct Source<'py> {
    mesh: usize,
    tree: Obj<'py>,
    points: Vec<V3>,
    tris: Vec<i32>,
    /// Rows in the bone slots of the target rig.
    rows: Vec<Row>,
    /// Bones the target does not have, or that do not deform there.
    unknown: Vec<String>,
}

impl<'py> Source<'py> {
    fn read(py: Python<'py>, name: &str, rig: &Rig<'_>) -> Result<Self, OpErr> {
        let o = lookup::object(py, name)?;
        if o.string("type")? != "MESH" {
            return Err(invalid(format!("the source '{name}' is not a mesh")));
        }
        let arm = armature_of(&o)?
            .ok_or_else(|| invalid(format!("the source '{name}' is not bound to an armature")))?;
        let own = Rig::read(arm)?;
        let skin = Skin::read(o, &own)?;
        let map: Vec<Option<u32>> = own
            .bones
            .iter()
            .map(|b| {
                rig.bones
                    .iter()
                    .position(|t| t.name == b.name && t.deform)
                    .map(|i| i as u32)
            })
            .collect();
        let mut unknown = HashSet::new();
        let rows: Vec<Row> = skin
            .rows
            .iter()
            .map(|row| {
                row.iter()
                    .filter_map(|(b, w)| match map[*b as usize] {
                        Some(slot) => Some((slot, *w)),
                        None => {
                            unknown.insert(own.bones[*b as usize].name.clone());
                            None
                        }
                    })
                    .collect()
            })
            .collect();
        skin.mesh.call_method0("calc_loop_triangles")?;
        let list = skin.mesh.g("loop_triangles")?;
        let n = list.len()?;
        if n == 0 {
            return Err(invalid(format!("the source '{name}' has no faces")));
        }
        let tris = foreach_get_i32(&list, "vertices", n * 3)?;
        let faces: Vec<Vec<i32>> = tris.as_chunks::<3>().0.iter().map(|t| t.to_vec()).collect();
        let points: Vec<Vec<f64>> = skin.points.iter().map(|p| p.to_vec()).collect();
        let tree = py
            .import("mathutils.bvhtree")?
            .getattr("BVHTree")?
            .call_method(
                "FromPolygons",
                (points, faces),
                Some(&kwargs!(py, "all_triangles" => true)),
            )?;
        let mut unknown: Vec<String> = unknown.into_iter().collect();
        unknown.sort();
        Ok(Self {
            mesh: pointer(&skin.mesh)?,
            tree,
            points: skin.points,
            tris,
            rows,
            unknown,
        })
    }

    /// The weights of the nearest point of the surface, and its distance.
    fn at(&self, py: Python<'_>, p: V3) -> Result<(Row, f64), OpErr> {
        let hit = self.tree.call_method1("find_nearest", (p.to_vec(),))?;
        let index = hit.get_item(2)?;
        if index.is_none() {
            return Ok((Row::new(), 0.0));
        }
        let at = index.extract::<usize>()? * 3;
        let corners: [usize; 3] = std::array::from_fn(|k| self.tris[at + k] as usize);
        let place: V3 = hit
            .get_item(0)?
            .call_method0("to_tuple")?
            .extract()
            .map_err(|e: PyErr| OpErr::Py(e.clone_ref(py)))?;
        Ok((
            weights::blend_at(
                corners.map(|c| self.points[c]),
                corners.map(|c| &self.rows[c]),
                place,
            ),
            hit.get_item(3)?.extract()?,
        ))
    }
}

/// (vertices, total weight) of each bone.
fn usage(rig: &Rig<'_>, rows: &[Row]) -> Vec<(usize, f64)> {
    let mut out = vec![(0, 0.0); rig.bones.len()];
    for (b, w) in rows.iter().flatten() {
        let u = &mut out[*b as usize];
        u.0 += 1;
        u.1 += f64::from(*w);
    }
    out
}

/// Text and data of what an edit changed in one mesh.
fn describe_edit(rig: &Rig<'_>, skin: &Skin<'_>, e: &Edit) -> (String, Value) {
    let changed = skin
        .rows
        .iter()
        .zip(&e.rows)
        .filter(|(old, new)| !weights::same(old, new))
        .count();
    let (before, after) = (usage(rig, &skin.rows), usage(rig, &e.rows));
    let mut bones: Vec<(usize, f64)> = (0..rig.bones.len())
        .map(|i| (i, after[i].1 - before[i].1))
        .filter(|(i, d)| before[*i].0 != after[*i].0 || d.abs() > 5e-4)
        .collect();
    bones.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
    let mut lines = vec![format!(
        "{}: {changed} of {} selected vertices changed ({} in the mesh)",
        skin.name,
        e.selected,
        skin.rows.len()
    )];
    for (i, _) in bones.iter().take(MAX_LISTED) {
        lines.push(format!(
            "  {}: {} -> {} vertices, total weight {} -> {}",
            rig.bones[*i].name,
            before[*i].0,
            after[*i].0,
            num(before[*i].1),
            num(after[*i].1)
        ));
    }
    if bones.len() > MAX_LISTED {
        lines.push(format!("  ... {} more bones", bones.len() - MAX_LISTED));
    }
    lines.extend(e.notes.iter().map(|n| format!("  {n}")));
    let data = json!({
        "name": skin.name,
        "vertices": skin.rows.len(),
        "selected": e.selected,
        "changed": changed,
        "bones": bones.iter().map(|(i, _)| json!({
            "name": rig.bones[*i].name,
            "vertices": [before[*i].0, after[*i].0],
            "total": [before[*i].1, after[*i].1],
        })).collect::<Vec<_>>(),
        "notes": e.notes,
    });
    (lines.join("\n"), data)
}

fn finish(a: &RigArgs, rig: &Rig<'_>, parts: Vec<(String, Value)>, extra: Vec<String>) -> Reply {
    let action = json!(a.action).as_str().unwrap_or_default().to_owned();
    let (mut lines, meshes): (Vec<String>, Vec<Value>) = parts.into_iter().unzip();
    lines.insert(
        0,
        format!(
            "{action} on '{}'{}:",
            rig.name,
            if a.dry_run {
                " (dry run, nothing changed)"
            } else {
                ""
            }
        ),
    );
    lines.extend(extra.iter().cloned());
    Reply {
        text: lines.join("\n"),
        data: Some(json!({
            "action": action,
            "armature": rig.name,
            "dry_run": a.dry_run,
            "meshes": meshes,
            "notes": extra,
        })),
        ..Default::default()
    }
}

fn edit(py: Python<'_>, a: &RigArgs) -> OpResult {
    let (rig, skins) = scope(py, a)?;
    one_mesh(&skins, a.select.as_ref())?;
    let source = a
        .source
        .as_deref()
        .filter(|_| a.action == RigAction::Transfer)
        .map(|s| Source::read(py, s, &rig))
        .transpose()?;
    let mut parts = Vec::new();
    for skin in &skins {
        let e = edit_rows(py, a, &rig, skin, source.as_ref())?;
        if !a.dry_run {
            skin.write(&rig, &e.rows)?;
        }
        parts.push(describe_edit(&rig, skin, &e));
    }
    let unknown = source.map(|s| s.unknown).unwrap_or_default();
    let extra = (!unknown.is_empty()).then(|| {
        format!(
            "Ignored source bones that do not deform '{}': {}",
            rig.name,
            unknown.join(", ")
        )
    });
    if !a.dry_run {
        update(py);
    }
    Ok(finish(a, &rig, parts, extra.into_iter().collect()))
}

fn all_of(skin: &Skin<'_>) -> Picked {
    Picked {
        verts: (0..skin.rows.len()).map(|i| (i, 1.0)).collect(),
        notes: Vec::new(),
    }
}

fn deform(py: Python<'_>, a: &RigArgs) -> OpResult {
    let (rig, skins) = scope(py, a)?;
    let on = a.enabled == Some(true);
    let (change, already): (Vec<usize>, Vec<usize>) = rig
        .find(&a.bones)?
        .into_iter()
        .partition(|b| rig.bones[*b].deform != on);
    let names = |list: &[usize]| {
        list.iter()
            .map(|b| rig.bones[*b].name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut extra = Vec::new();
    if !already.is_empty() {
        extra.push(format!(
            "Already {}: {}",
            if on { "deforming" } else { "not deforming" },
            names(&already)
        ));
    }
    if !change.is_empty() {
        extra.push(format!(
            "Deform turned {}: {}",
            if on { "on" } else { "off" },
            names(&change)
        ));
    }
    let mut parts = Vec::new();
    if on {
        let weighted: Vec<String> = skins
            .iter()
            .flat_map(|s| &s.inert)
            .filter(|(name, _, _)| change.iter().any(|b| rig.bones[*b].name == *name))
            .map(|(name, _, n)| format!("{name} ({n} vertices)"))
            .collect();
        extra.push(if weighted.is_empty() {
            "They have no weight yet: give them some with assign or transfer.".into()
        } else {
            format!(
                "Weights that act again: {}. Run normalize so each vertex adds up to 1.",
                weighted.join(", ")
            )
        });
    } else {
        let dropped: HashSet<usize> = change.iter().copied().collect();
        let to = rig.target(a.to.as_deref())?;
        if to.is_some_and(|t| dropped.contains(&t)) {
            return Err(invalid("`to` cannot be one of the bones turned off"));
        }
        for skin in &skins {
            // Only the vertices that lose something: `to` is not for the rest.
            let mut picked = all_of(skin);
            picked.verts.retain(|(i, _)| {
                skin.rows[*i]
                    .iter()
                    .any(|(b, _)| dropped.contains(&(*b as usize)))
            });
            let e = drop_bones(&rig, skin, &picked, &dropped, to)?;
            if !a.dry_run {
                skin.write(&rig, &e.rows)?;
                skin.drop_groups(&rig, &change)?;
            }
            parts.push(describe_edit(&rig, skin, &e));
        }
    }
    if !a.dry_run {
        let bones = rig.data.g("bones")?;
        for b in &change {
            bones
                .get_item(rig.bones[*b].name.as_str())?
                .setattr("use_deform", on)?;
        }
        update(py);
    }
    Ok(finish(a, &rig, parts, extra))
}

/// The start of the data paths that animate a bone.
fn bone_path(name: &str) -> String {
    let escaped = name.replace('\\', "\\\\").replace('"', "\\\"");
    format!("pose.bones[\"{escaped}\"]")
}

/// The curve collections of an action with the datablocks that play each.
/// Blender before slotted actions has one flat list, whose users are unknown.
pub(crate) type Curves<'py> = (Obj<'py>, Option<Vec<Obj<'py>>>);

pub(crate) fn curve_sets<'py>(action: &Obj<'py>) -> PyResult<Vec<Curves<'py>>> {
    if !action.hasattr("layers")? {
        return Ok(vec![(action.g("fcurves")?, None)]);
    }
    let mut out = Vec::new();
    for layer in action.g("layers")?.each()? {
        for strip in layer.g("strips")?.each()? {
            let Ok(bags) = strip.getattr("channelbags") else {
                continue;
            };
            for bag in bags.each()? {
                let users = match bag.getattr("slot") {
                    Ok(slot) if !slot.is_none() => Some(slot.call_method0("users")?.each()?),
                    _ => None,
                };
                out.push((bag.g("fcurves")?, users));
            }
        }
    }
    Ok(out)
}

/// Objects that play an action, as their current one or in an NLA strip.
pub(crate) fn players<'py>(py: Python<'py>, action: &Obj<'py>) -> PyResult<Vec<Obj<'py>>> {
    let wanted = pointer(action)?;
    let mut out = Vec::new();
    for o in bpy(py)?.path("data.objects")?.each()? {
        let Some(ad) = o.opt("animation_data")? else {
            continue;
        };
        let mut used = Vec::from_iter(ad.opt("action")?);
        for track in ad.g("nla_tracks")?.each()? {
            for strip in track.g("strips")?.each()? {
                used.extend(strip.opt("action")?);
            }
        }
        if used.iter().any(|x| pointer(x).is_ok_and(|p| p == wanted)) {
            out.push(o);
        }
    }
    Ok(out)
}

/// Removes the animation of deleted bones, or only counts it. An action that
/// only other armatures play is left alone: their bone still exists.
fn drop_channels(
    py: Python<'_>,
    rig: &Rig<'_>,
    bones: &[usize],
    dry: bool,
) -> Result<Vec<String>, OpErr> {
    let ours = pointer(&rig.data)?;
    let paths: Vec<String> = bones
        .iter()
        .map(|b| bone_path(&rig.bones[*b].name))
        .collect();
    // A clip nobody plays may belong to any armature with these bones.
    let mut elsewhere = false;
    for data in bpy(py)?.path("data.armatures")?.each()? {
        if pointer(&data)? != ours {
            let theirs = data.g("bones")?;
            for b in bones {
                elsewhere |= theirs.contains(rig.bones[*b].name.as_str())?;
            }
        }
    }
    let mut notes = Vec::new();
    for action in bpy(py)?.path("data.actions")?.each()? {
        let name = action.string("name")?;
        let (mut gone, mut foreign, mut unclear, mut shared) = (0, 0, 0, false);
        for (curves, users) in curve_sets(&action)? {
            let hits: Vec<Obj<'_>> = curves
                .each()?
                .into_iter()
                .filter(|f| {
                    f.string("data_path")
                        .is_ok_and(|p| paths.iter().any(|b| p.starts_with(b.as_str())))
                })
                .collect();
            if hits.is_empty() {
                continue;
            }
            let users = match users {
                Some(u) => u,
                None => players(py, &action)?,
            };
            let mine = users
                .iter()
                .filter(|u| {
                    u.getattr("data")
                        .and_then(|d| pointer(&d))
                        .is_ok_and(|p| p == ours)
                })
                .count();
            if mine == 0 && !users.is_empty() {
                foreign += hits.len();
                continue;
            }
            if users.is_empty() && elsewhere {
                unclear += hits.len();
                continue;
            }
            shared |= mine < users.len();
            gone += hits.len();
            if !dry {
                for f in hits {
                    curves.call_method1("remove", (f,))?;
                }
            }
        }
        if gone > 0 {
            notes.push(format!(
                "Action '{name}': {gone} channels removed{}",
                if shared {
                    " (another armature plays it too)"
                } else {
                    ""
                }
            ));
        }
        if foreign > 0 {
            notes.push(format!(
                "Action '{name}': {foreign} channels kept, only another armature plays them"
            ));
        }
        if unclear > 0 {
            notes.push(format!(
                "Action '{name}': {unclear} channels kept, nothing plays it and another armature has the bone too"
            ));
        }
    }
    Ok(notes)
}

/// Things that name a bone and that merge does not rewrite.
fn references(py: Python<'_>, rig: &Rig<'_>, names: &HashSet<&str>) -> PyResult<Vec<String>> {
    let ours = pointer(&rig.data)?;
    let mut out = Vec::new();
    let mut constraints = |owner: &str, holder: &Obj<'_>| -> PyResult<()> {
        for c in holder.g("constraints")?.each()? {
            let sub = c.string("subtarget").unwrap_or_default();
            if names.contains(sub.as_str())
                && let Some(t) = c.opt("target").ok().flatten()
                && t.getattr("data")
                    .and_then(|d| pointer(&d))
                    .is_ok_and(|p| p == ours)
            {
                out.push(format!(
                    "Constraint '{}' of {owner} points at the deleted bone '{sub}'",
                    c.string("name")?
                ));
            }
        }
        Ok(())
    };
    for o in bpy(py)?.path("data.objects")?.each()? {
        let name = o.string("name")?;
        constraints(&format!("'{name}'"), &o)?;
        if let Some(pose) = o.opt("pose")? {
            for b in pose.g("bones")?.each()? {
                let bone = b.string("name")?;
                constraints(&format!("bone '{bone}' of '{name}'"), &b)?;
            }
        }
    }
    for o in bound_meshes(py, &rig.data)? {
        for m in o.g("modifiers")?.each()? {
            let group = m.string("vertex_group").unwrap_or_default();
            if names.contains(group.as_str()) {
                out.push(format!(
                    "Modifier '{}' of '{}' used the vertex group '{group}', which is gone",
                    m.string("name")?,
                    o.string("name")?
                ));
            }
        }
    }
    if let Some(ad) = rig.arm.opt("animation_data")? {
        for d in ad.g("drivers")?.each()? {
            let path = d.string("data_path")?;
            if names.iter().any(|n| path.starts_with(&bone_path(n))) {
                out.push(format!("A driver on {path} has lost its bone"));
            }
        }
    }
    Ok(out)
}

fn merge(py: Python<'_>, a: &RigArgs) -> OpResult {
    let (rig, skins) = scope(py, a)?;
    let gone = rig.find(&a.bones)?;
    let to = rig
        .target(a.to.as_deref())?
        .ok_or_else(|| invalid("merge needs `to`"))?;
    let set: HashSet<usize> = gone.iter().copied().collect();
    if set.contains(&to) {
        return Err(invalid(format!(
            "'{}' cannot be merged into itself",
            rig.bones[to].name
        )));
    }
    let names: HashSet<&str> = gone.iter().map(|b| rig.bones[*b].name.as_str()).collect();
    let target = rig.bones[to].name.as_str();
    let mut parts = Vec::new();
    let mut extra = Vec::new();
    for skin in &skins {
        let mut rows = skin.rows.clone();
        let mut selected = 0;
        for row in &mut rows {
            selected += usize::from(weights::merge(
                row,
                |b| set.contains(&(b as usize)),
                to as u32,
            ));
        }
        let notes = skin
            .inert
            .iter()
            .filter(|(n, bone, _)| *bone && names.contains(n.as_str()))
            .map(|(n, _, c)| {
                format!(
                    "'{n}' did not deform: its weight on {c} vertices had no effect and is dropped"
                )
            })
            .collect();
        let e = Edit {
            rows,
            selected,
            notes,
        };
        if !a.dry_run {
            skin.write(&rig, &e.rows)?;
            skin.drop_groups(&rig, &gone)?;
        }
        parts.push(describe_edit(&rig, skin, &e));
    }
    extra.extend(references(py, &rig, &names)?);
    extra.extend(drop_channels(py, &rig, &gone, a.dry_run)?);

    // The new parent of each bone that loses its own.
    let ancestors = |mut b: usize| {
        let mut out = vec![b];
        while let Some(p) = rig.bones[b].parent {
            out.push(p);
            b = p;
        }
        out
    };
    let above_target = ancestors(to);
    let mut moved: Vec<(usize, Option<usize>)> = Vec::new();
    for (i, b) in rig.bones.iter().enumerate() {
        if set.contains(&i) || !b.parent.is_some_and(|p| set.contains(&p)) {
            continue;
        }
        // A bone above the target cannot hang from it: it moves up instead.
        let parent = if above_target.contains(&i) {
            ancestors(i).into_iter().skip(1).find(|p| !set.contains(p))
        } else {
            Some(to)
        };
        moved.push((i, parent));
        extra.push(format!(
            "Bone '{}' now hangs from {}; check its animation, which was relative to the old parent",
            b.name,
            parent.map_or("nothing".into(), |p| format!("'{}'", rig.bones[p].name))
        ));
    }

    let mut attached = Vec::new();
    for o in bpy(py)?.path("data.objects")?.each()? {
        if o.string("parent_type")? == "BONE"
            && names.contains(o.string("parent_bone")?.as_str())
            && let Some(p) = o.opt("parent")?
            && let Some(d) = p.opt("data")?
            && pointer(&d)? == pointer(&rig.data)?
        {
            extra.push(format!(
                "Object '{}' is now attached to '{target}', in the same place",
                o.string("name")?
            ));
            let world = o.g("matrix_world")?.call_method0("copy")?;
            attached.push((o, world));
        }
    }

    if !a.dry_run {
        let selection = select_only(py, std::slice::from_ref(&rig.arm))?;
        mode_set(py, "EDIT")?;
        let edited = (|| -> PyResult<()> {
            let bones = rig.data.g("edit_bones")?;
            for (child, parent) in &moved {
                let child = bones.get_item(rig.bones[*child].name.as_str())?;
                child.setattr("use_connect", false)?;
                match parent {
                    Some(p) => {
                        child.setattr("parent", bones.get_item(rig.bones[*p].name.as_str())?)?
                    }
                    None => child.setattr("parent", py.None())?,
                }
            }
            for b in &gone {
                let bone = bones.get_item(rig.bones[*b].name.as_str())?;
                bones.call_method1("remove", (bone,))?;
            }
            Ok(())
        })();
        mode_set(py, "OBJECT")?;
        edited?;
        selection.restore();
        for (o, _) in &attached {
            o.setattr("parent_bone", target)?;
        }
        update(py);
        for (o, world) in &attached {
            o.setattr("matrix_world", world)?;
        }
        update(py);
    }
    extra.insert(
        0,
        format!(
            "{} {} into '{target}'",
            if a.dry_run { "Would merge" } else { "Merged" },
            gone.iter()
                .map(|b| format!("'{}'", rig.bones[*b].name))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    );
    Ok(finish(a, &rig, parts, extra))
}

fn report(py: Python<'_>, a: &RigArgs) -> OpResult {
    let (rig, skins) = scope(py, a)?;
    let max = a.max_influences.unwrap_or(DEFAULT_INFLUENCES);
    let mut parts = Vec::new();
    for skin in &skins {
        let picked = pick(&rig, skin, a)?;
        let rows: Vec<Row> = picked
            .verts
            .iter()
            .map(|(i, _)| skin.rows[*i].clone())
            .collect();
        let count = |f: &dyn Fn(&Row) -> bool| rows.iter().filter(|r| f(r)).count();
        let empty = count(&|r| r.is_empty());
        let uneven =
            count(&|r| !r.is_empty() && (weights::total(r) - 1.0).abs() > weights::SUM_TOLERANCE);
        let over = count(&|r| r.len() > max);
        let most = rows.iter().map(Vec::len).max().unwrap_or(0);
        let use_of = usage(&rig, &rows);
        let mut strongest = vec![0.0f32; rig.bones.len()];
        for (b, w) in rows.iter().flatten() {
            let s = &mut strongest[*b as usize];
            *s = s.max(*w);
        }
        let mut bones: Vec<usize> = (0..rig.bones.len()).filter(|i| use_of[*i].0 > 0).collect();
        bones.sort_by(|x, y| use_of[*y].1.total_cmp(&use_of[*x].1));
        let mut lines = vec![format!(
            "{}: {} of {} vertices; {empty} without weight, {uneven} not adding up to 1, {over} with more than {max} bones (most: {most})",
            skin.name,
            rows.len(),
            skin.rows.len()
        )];
        for i in bones.iter().take(MAX_LISTED) {
            lines.push(format!(
                "  {}: {} vertices, total {}, max {}",
                rig.bones[*i].name,
                use_of[*i].0,
                num(use_of[*i].1),
                num(f64::from(strongest[*i]))
            ));
        }
        if bones.len() > MAX_LISTED {
            lines.push(format!("  ... {} more bones", bones.len() - MAX_LISTED));
        }
        lines.extend(picked.notes.iter().map(|n| format!("  {n}")));
        for (name, bone, n) in &skin.inert {
            lines.push(format!(
                "  group '{name}': {n} vertices in the mesh, {}",
                if *bone {
                    "its bone does not deform"
                } else {
                    "no bone of that name"
                }
            ));
        }
        parts.push((
            lines.join("\n"),
            json!({
                "name": skin.name,
                "vertices": skin.rows.len(),
                "selected": rows.len(),
                "unweighted": empty,
                "not_normalized": uneven,
                "over_limit": over,
                "max_influences": most,
                "bones": bones.iter().map(|i| json!({
                    "name": rig.bones[*i].name,
                    "vertices": use_of[*i].0,
                    "total": use_of[*i].1,
                    "max": strongest[*i],
                })).collect::<Vec<_>>(),
                "other_groups": skin.inert.iter().map(|(name, bone, n)| json!({
                    "name": name, "vertices": n, "bone": bone,
                })).collect::<Vec<_>>(),
            }),
        ));
    }
    Ok(finish(a, &rig, parts, Vec::new()))
}

/// What `stretch` changes to play a clip, put back when it is done.
struct Playback<'py> {
    scene: Obj<'py>,
    frame: (i64, f64),
    arm: Obj<'py>,
    position: String,
    /// The pose, which a clip overwrites and which may not be keyed.
    pose: Saved<'py>,
    /// (animation data, action, slot, use_nla), and whether it was made here.
    anim: Option<(Obj<'py>, Obj<'py>, Option<Obj<'py>>, bool)>,
    created: bool,
}

impl<'py> Playback<'py> {
    fn start(
        py: Python<'py>,
        rig: &Rig<'py>,
        clip: Option<&str>,
    ) -> Result<(Self, Obj<'py>), OpErr> {
        let bpy = bpy(py)?;
        let scene = bpy.path("context.scene")?;
        let actions = bpy.path("data.actions")?;
        let ad = rig.arm.opt("animation_data")?;
        let current = ad.as_ref().map(|d| d.opt("action")).transpose()?.flatten();
        let action = match (clip, current) {
            (Some(name), _) => lookup::by_name(&actions, "action", name)?,
            (None, Some(action)) => action,
            (None, None) => {
                let names: Vec<String> = actions
                    .each()?
                    .iter()
                    .map(|x| x.string("name"))
                    .collect::<PyResult<_>>()?;
                return Err(invalid(format!(
                    "'{}' has no current action: name one in clip ({})",
                    rig.name,
                    if names.is_empty() {
                        "there are none".into()
                    } else {
                        names.join(", ")
                    }
                )));
            }
        };
        // By channel: the matrix alone would lose full turns.
        let mut pose = Saved::default();
        for b in rig.arm.path("pose.bones")?.each()? {
            for channel in [
                "location",
                "rotation_quaternion",
                "rotation_axis_angle",
                "rotation_euler",
                "scale",
            ] {
                pose.remember(&b, channel)?;
            }
        }
        let mut saved = Self {
            frame: (scene.i("frame_current")?, scene.f("frame_subframe")?),
            scene,
            arm: rig.arm.clone(),
            position: rig.data.string("pose_position")?,
            pose,
            anim: None,
            created: ad.is_none(),
        };
        let started = saved.play(rig, ad, &action);
        if let Err(e) = started {
            saved.restore();
            return Err(e);
        }
        Ok((saved, action))
    }

    fn play(
        &mut self,
        rig: &Rig<'py>,
        ad: Option<Obj<'py>>,
        action: &Obj<'py>,
    ) -> Result<(), OpErr> {
        let ad = match ad {
            Some(ad) => ad,
            None => self.arm.call_method0("animation_data_create")?,
        };
        let slotted = ad.hasattr("action_slot")?;
        self.anim = Some((
            ad.clone(),
            ad.g("action")?,
            slotted.then(|| ad.g("action_slot")).transpose()?,
            ad.b("use_nla")?,
        ));
        // Strips on the NLA would mix with the clip.
        ad.setattr("use_nla", false)?;
        let playing = ad.opt("action")?;
        if playing.is_none_or(|p| !p.eq(action).unwrap_or(false)) {
            ad.setattr("action", action)?;
        }
        if slotted && ad.opt("action_slot")?.is_none() {
            let slot = ad.g("action_suitable_slots")?.each()?.into_iter().next();
            let slot = slot.ok_or_else(|| {
                invalid(format!(
                    "the action '{}' does not animate an object like '{}'",
                    action.string("name").unwrap_or_default(),
                    rig.name
                ))
            })?;
            ad.setattr("action_slot", slot)?;
        }
        rig.data.setattr("pose_position", "POSE")?;
        // Bones the clip does not key play at rest, not in the current pose.
        let identity = self
            .arm
            .py()
            .import("mathutils")?
            .getattr("Matrix")?
            .call_method1("Identity", (4,))?;
        for b in self.arm.path("pose.bones")?.each()? {
            b.setattr("matrix_basis", &identity)?;
        }
        Ok(())
    }

    fn restore(self) {
        if let Some((ad, action, slot, nla)) = &self.anim {
            let _ = ad.setattr("action", action);
            if let Some(slot) = slot
                && !action.is_none()
            {
                let _ = ad.setattr("action_slot", slot);
            }
            let _ = ad.setattr("use_nla", nla);
            if self.created {
                let _ = self.arm.call_method0("animation_data_clear");
            }
        }
        let _ = self
            .arm
            .g("data")
            .and_then(|d| d.setattr("pose_position", &self.position));
        let _ = self
            .scene
            .call_method1("frame_set", (self.frame.0,))
            .and_then(|_| self.scene.setattr("frame_subframe", self.frame.1));
        // Last: changing the frame poses the keyed bones again.
        self.pose.restore();
        update(self.arm.py());
    }
}

/// Transforms from the rest pose to the current one, in world space.
fn bone_transforms(rig: &Rig<'_>, rest: &[Obj<'_>]) -> PyResult<Vec<M34>> {
    let world = rig.arm.g("matrix_world")?;
    let pose = rig.arm.path("pose.bones")?;
    rig.bones
        .iter()
        .zip(rest)
        .map(|(b, rest)| {
            let m = world
                .call_method1(
                    "__matmul__",
                    (pose.get_item(b.name.as_str())?.g("matrix")?,),
                )?
                .call_method1("__matmul__", (rest,))?;
            Ok(m34(&m.extract::<Vec<Vec<f64>>>()?))
        })
        .collect()
}

fn stretch(py: Python<'_>, a: &RigArgs) -> OpResult {
    let samples = a.samples.unwrap_or(DEFAULT_SAMPLES);
    if !(1..=MAX_SAMPLES).contains(&samples) {
        return Err(invalid(format!("samples goes from 1 to {MAX_SAMPLES}")));
    }
    let (rig, skins) = scope(py, a)?;
    let mut regions = Vec::new();
    let mut notes = Vec::new();
    for skin in &skins {
        let picked = pick(&rig, skin, a)?;
        notes.extend(picked.notes);
        let inside: HashSet<usize> = picked.verts.iter().map(|(i, _)| *i).collect();
        let list = skin.mesh.g("edges")?;
        let n = list.len()?;
        let edges: Vec<[usize; 2]> = foreach_get_i32(&list, "vertices", n * 2)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|e| e.map(|v| v as usize))
            .filter(|e| e.iter().all(|v| inside.contains(v)))
            .collect();
        regions.push((skin, inside, edges));
    }
    if regions.iter().all(|(_, _, e)| e.is_empty()) {
        return Err(invalid("the selection has no edges to measure"));
    }
    let world = rig.arm.g("matrix_world")?;
    let rest: Vec<Obj<'_>> = rig
        .data
        .g("bones")?
        .each()?
        .iter()
        .map(|b| {
            world
                .call_method1("__matmul__", (b.g("matrix_local")?,))?
                .call_method0("inverted")
        })
        .collect::<PyResult<_>>()?;
    let (playback, action) = Playback::start(py, &rig, a.clip.as_deref())?;
    let played = (|| -> Result<Vec<(f64, Vec<M34>)>, OpErr> {
        let [from, to]: [f64; 2] = action
            .g("frame_range")?
            .call_method0("to_tuple")?
            .extract()?;
        let mut poses = Vec::with_capacity(samples);
        for i in 0..samples {
            let t = if samples > 1 {
                i as f64 / (samples - 1) as f64
            } else {
                0.0
            };
            let frame = from + (to - from) * t;
            playback.scene.call_method(
                "frame_set",
                (frame.floor() as i64,),
                Some(&kwargs!(py, "subframe" => frame - frame.floor())),
            )?;
            poses.push((frame, bone_transforms(&rig, &rest)?));
        }
        Ok(poses)
    })();
    let clip = action.string("name")?;
    playback.restore();
    let poses = played?;

    let mut parts = Vec::new();
    for (skin, inside, edges) in &regions {
        let mut worst: Option<(f64, weights::Stretch)> = None;
        let (mut low, mut high, mut mean, mut off) = (f64::MAX, 0.0f64, 0.0, 0.0f64);
        let mut posed = skin.points.clone();
        for (frame, bones) in &poses {
            for &i in inside {
                posed[i] = weights::skin(skin.points[i], &skin.rows[i], bones);
            }
            let Some(s) = weights::stretch(&skin.points, &posed, edges) else {
                continue;
            };
            low = low.min(s.min);
            high = high.max(s.max);
            mean += s.mean / poses.len() as f64;
            off = off.max(s.off);
            if worst.is_none_or(|(_, w)| s.mean > w.mean) {
                worst = Some((*frame, s));
            }
        }
        let Some((frame, s)) = worst else {
            parts.push((
                format!("{}: no edges in the selection", skin.name),
                json!({"name": skin.name, "edges": 0}),
            ));
            continue;
        };
        let at = skin.points[edges[s.worst][0]];
        let mut pull: Vec<u32> = edges[s.worst]
            .iter()
            .flat_map(|v| skin.rows[*v].iter().map(|(b, _)| *b))
            .collect();
        pull.sort_unstable();
        pull.dedup();
        let pull: Vec<&str> = pull
            .iter()
            .map(|b| rig.bones[*b as usize].name.as_str())
            .collect();
        parts.push((
            format!(
                "{}: {} edges, length {} to {} times the rest pose; mean change {}%, up to {}% of the edges off by more than 5%\n  worst frame {}: mean change {}%, worst edge at {} (bones: {})",
                skin.name,
                edges.len(),
                num(low),
                num(high),
                num(mean * 100.0),
                num(off * 100.0),
                num(frame),
                num(s.mean * 100.0),
                vec3(at.map(|c| c as f32)),
                if pull.is_empty() { "none".into() } else { pull.join(", ") }
            ),
            json!({
                "name": skin.name,
                "vertices": inside.len(),
                "edges": edges.len(),
                "min": low,
                "max": high,
                "mean_change": mean,
                "edges_off": off,
                "worst_frame": frame,
                "worst_frame_mean_change": s.mean,
                "worst_edge": edges[s.worst],
                "worst_edge_bones": pull,
            }),
        ));
    }
    notes.push(format!(
        "Clip '{clip}', {samples} frame(s). Armature only: other modifiers and shape keys are not counted."
    ));
    Ok(finish(a, &rig, parts, notes))
}

pub fn run(py: Python<'_>, a: &RigArgs) -> OpResult {
    check_args(a)?;
    object_mode(py)?;
    update(py);
    match a.action {
        RigAction::Report => report(py, a),
        RigAction::Stretch => stretch(py, a),
        RigAction::Deform => deform(py, a),
        RigAction::Merge => merge(py, a),
        RigAction::Curl => curl::run(py, a),
        RigAction::Mask | RigAction::RemoveMask => masks::run(py, a),
        RigAction::Create => skeleton::create(py, a),
        RigAction::AddBones => skeleton::add(py, a),
        RigAction::Bind => skeleton::bind(py, a),
        RigAction::Attach => hold::attach(py, a),
        RigAction::Held => hold::held(py, a),
        _ => edit(py, a),
    }
}
