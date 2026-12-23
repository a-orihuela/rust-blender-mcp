//! `select.surface`: reads what bmcp_geom::surface needs to follow the surface
//! of a mesh, with its UVs and base colours.

use super::*;
use crate::ops::repair::{BASE_COLOR, Picture};
use bmcp_geom::surface::{Faces, Limits, follow};
use bmcp_proto::RigSurface;
use pyo3::types::PyDict;
use std::collections::hash_map::Entry;

pub(super) fn check(s: &RigSurface) -> Result<(), OpErr> {
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(invalid(msg)) };
    need(
        s.point.is_some() != s.bone.is_some(),
        "select.surface needs point or bone, one of them, to start from",
    )?;
    need(
        s.max_angle.is_none_or(|v| (0.0..=180.0).contains(&v)),
        "select.surface.max_angle goes from 0 to 180 degrees",
    )?;
    need(
        s.color.is_none_or(|v| (0.0..=1.0).contains(&v)),
        "select.surface.color goes from 0 to 1",
    )
}

fn ints(list: Vec<i32>) -> Vec<usize> {
    list.into_iter().map(|v| v as usize).collect()
}

fn uvs(layer: &Obj<'_>, corners: usize) -> PyResult<Vec<[f32; 2]>> {
    let all = foreach_get_f32(&layer.g("uv")?, "vector", corners * 2)?;
    Ok(all.as_chunks::<2>().0.to_vec())
}

/// The UV map that a picture uses when its node names none.
fn shown_uvs<'py>(mesh: &Obj<'py>) -> PyResult<Option<Obj<'py>>> {
    let layers = mesh.g("uv_layers")?.each()?;
    for l in &layers {
        if l.b("active_render")? {
            return Ok(Some(l.clone()));
        }
    }
    Ok(layers.into_iter().next())
}

impl Picture {
    /// The mean of a few places of a face, so that one speck does not count.
    fn mean(&self, face: &[[f32; 2]]) -> [f32; 3] {
        let mut middle = [0.0f32; 2];
        for uv in face {
            for k in 0..2 {
                middle[k] += uv[k] / face.len() as f32;
            }
        }
        let mut sum = self.at(middle);
        for uv in face {
            let c = self.at(std::array::from_fn(|k| (uv[k] + middle[k]) / 2.0));
            sum = std::array::from_fn(|k| sum[k] + c[k]);
        }
        sum.map(|c| c / (face.len() + 1) as f32)
    }
}

enum Paint {
    Flat([f32; 3]),
    Image(Picture, Vec<[f32; 2]>),
}

fn paint(skin: &Skin<'_>, source: &Obj<'_>, mat: &Obj<'_>, corners: usize) -> Result<Paint, OpErr> {
    let found = source.call1((mat,))?;
    let refuse = |why: &str| {
        let name = mat.string("name").unwrap_or_default();
        invalid(format!(
            "select.surface.color cannot read the material '{name}': it {why}"
        ))
    };
    if let Ok(why) = found.extract::<String>() {
        return Err(refuse(&why));
    }
    if let Ok(flat) = found.extract::<[f32; 3]>() {
        return Ok(Paint::Flat(flat));
    }
    let layer = match found.get_item(1)?.extract::<Option<String>>()? {
        Some(name) => {
            let l = skin.mesh.g("uv_layers")?.call_method1("get", (name,))?;
            (!l.is_none()).then_some(l)
        }
        None => shown_uvs(&skin.mesh)?,
    }
    .ok_or_else(|| refuse("has an image, and the mesh lacks its UV map"))?;
    Ok(Paint::Image(
        Picture::read(&found.get_item(0)?)?,
        uvs(&layer, corners)?,
    ))
}

/// The base colour of each face.
fn colors(skin: &Skin<'_>, faces: &Faces, used: &[usize]) -> Result<Vec<[f32; 3]>, OpErr> {
    let py = skin.obj.py();
    let scope = PyDict::new(py);
    py.run(BASE_COLOR, Some(&scope), None)?;
    let source = scope
        .get_item("source")?
        .ok_or_else(|| invalid("the colour helper is missing"))?;
    let slots = skin.obj.g("material_slots")?.each()?;
    let mut paints: HashMap<usize, Paint> = HashMap::new();
    let mut out = Vec::with_capacity(faces.count());
    for (f, slot) in used.iter().enumerate() {
        // As Blender does with an index beyond the slots.
        let slot = (*slot).min(slots.len().saturating_sub(1));
        let paint = match paints.entry(slot) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                let mat = match slots.get(slot) {
                    Some(s) => s.g("material")?,
                    None => py.None().into_bound(py),
                };
                new.insert(paint(skin, &source, &mat, faces.corners.len())?)
            }
        };
        out.push(match paint {
            Paint::Flat(c) => *c,
            Paint::Image(picture, uvs) => picture.mean(&uvs[faces.range(f)]),
        });
    }
    Ok(out)
}

/// Keeps of the vertices that pass only those of the surface, together with
/// the ones at the same place, and says where it started.
pub(super) fn narrow(
    rig: &Rig<'_>,
    skin: &Skin<'_>,
    s: &RigSurface,
    verts: &[(usize, f64)],
) -> Result<Picked, OpErr> {
    check(s)?;
    let seed = match (&s.point, &s.bone) {
        (Some(p), _) => *p,
        (None, Some(b)) => {
            let bone = &rig.bones[rig.bone(b)?];
            std::array::from_fn(|k| (bone.head[k] + bone.tail[k]) / 2.0)
        }
        (None, None) => return Err(invalid("select.surface needs point or bone")),
    };
    let polygons = skin.mesh.g("polygons")?;
    let n = polygons.len()?;
    let loops = skin.mesh.g("loops")?;
    let corners = loops.len()?;
    let mut faces = Faces {
        starts: ints(foreach_get_i32(&polygons, "loop_start", n)?),
        corners: ints(foreach_get_i32(&loops, "vertex_index", corners)?),
        ..Default::default()
    };
    faces.starts.push(corners);
    if s.seams {
        let layer = shown_uvs(&skin.mesh)?.ok_or_else(|| {
            invalid(format!(
                "select.surface.seams needs a UV map, and '{}' has none",
                skin.name
            ))
        })?;
        faces.uvs = Some(uvs(&layer, corners)?);
    }
    if s.color.is_some() {
        let used = ints(foreach_get_i32(&polygons, "material_index", n)?);
        faces.colors = Some(colors(skin, &faces, &used)?);
    }
    let mut blend: Vec<Option<f64>> = vec![None; skin.points.len()];
    for (i, b) in verts {
        blend[*i] = Some(*b);
    }
    let passes: Vec<bool> = blend.iter().map(Option::is_some).collect();
    let limits = Limits {
        max_angle: s.max_angle.map(f64::to_radians),
        seams: s.seams,
        color: s.color,
    };
    let Some(r) = follow(&skin.points, &faces, &passes, seed, &limits) else {
        return Err(invalid(format!(
            "no face of '{}' has a vertex that matches the other criteria, so select.surface has nowhere to start",
            skin.name
        )));
    };
    Ok(Picked {
        verts: r
            .verts
            .iter()
            .map(|(i, by)| (*i, blend[*by].unwrap_or(1.0)))
            .collect(),
        notes: vec![format!(
            "surface from {}, {} from the {}: {} of {n} faces, {} vertices",
            vec3(r.start.map(|c| c as f32)),
            num(r.distance),
            if s.point.is_some() {
                "point"
            } else {
                "middle of the bone"
            },
            r.faces,
            r.verts.len()
        )],
    })
}
