//! `material action=paint`: a line drawn on the base colour image of a model,
//! by its place in the rest pose. The arithmetic is in bmcp_geom::paint.

use super::*;
use crate::error::OpResult;
use crate::lookup;
use crate::ops::material::resize::renew;
use crate::ops::util::{matrix, update};
use crate::px::{foreach_get_f32, foreach_get_i32, num};
use bmcp_geom::paint::{Line, Tri};
use bmcp_proto::{MaterialArgs, PaintStroke, Reply};
use serde_json::json;
use std::collections::BTreeMap;

fn line(s: &PaintStroke) -> Result<Line, OpErr> {
    let need = |ok: bool, msg: &str| if ok { Ok(()) } else { Err(invalid(msg)) };
    let share = 0.0..=1.0;
    need(
        !s.points.is_empty(),
        "stroke.points needs at least one place",
    )?;
    need(
        s.width.is_finite() && s.width > 0.0,
        "stroke.width is in metres, more than 0",
    )?;
    need(
        s.feather.is_none_or(|f| f.is_finite() && f >= 0.0),
        "stroke.feather is in metres, 0 or more",
    )?;
    need(
        s.color.iter().all(|c| share.contains(c)),
        "stroke.color goes from 0 to 1",
    )?;
    need(
        s.opacity.is_none_or(|o| share.contains(&o)),
        "stroke.opacity goes from 0 to 1",
    )?;
    let facing = match s.facing {
        None => None,
        Some(f) => {
            let l = f.iter().map(|v| v * v).sum::<f64>().sqrt();
            need(l > 1e-9, "stroke.facing has no direction")?;
            Some(f.map(|v| v / l))
        }
    };
    Ok(Line {
        points: s.points.clone(),
        width: s.width,
        feather: s.feather.unwrap_or(s.width / 4.0),
        facing,
    })
}

/// The triangles that show one image.
struct Sheet<'py> {
    image: Obj<'py>,
    tris: Vec<Tri>,
}

/// Why an image is not for painting. As in resize: a still in its place would
/// lose what it is.
fn unfit(image: &Obj<'_>) -> PyResult<Option<String>> {
    let kind = image.string("source")?;
    Ok(if image.opt("library")?.is_some() {
        Some("linked from another .blend".into())
    } else if !matches!(kind.as_str(), "FILE" | "GENERATED") {
        Some(format!("of the kind {}", kind.to_lowercase()))
    } else if image.string("type")? == "MULTILAYER" {
        Some("of the kind multilayer".into())
    } else if image.g("size")?.extract::<Vec<i64>>()?.contains(&0) {
        Some("whose file is missing".into())
    } else {
        None
    })
}

/// The triangles of a mesh in world space, by the image they show; those that
/// show none count for where the line lands.
fn read<'py>(
    o: &Obj<'py>,
    source: &Obj<'py>,
    sheets: &mut BTreeMap<String, Sheet<'py>>,
    all: &mut Vec<[[f64; 3]; 3]>,
    without: &mut Vec<String>,
) -> Result<(), OpErr> {
    let mesh = o.g("data")?;
    let world = matrix(o)?;
    // A mirrored object shows its faces the other way round.
    let mirrored = o
        .g("matrix_world")?
        .call_method0("determinant")?
        .extract::<f64>()?
        < 0.0;
    let turn = |k: usize| if mirrored { 2 - k } else { k };
    let verts = mesh.g("vertices")?;
    let co = foreach_get_f32(&verts, "co", verts.len()? * 3)?;
    let points: Vec<[f64; 3]> = co
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| {
            std::array::from_fn(|r| {
                (0..3).map(|k| world[r][k] * f64::from(c[k])).sum::<f64>() + world[r][3]
            })
        })
        .collect();
    mesh.call_method0("calc_loop_triangles")?;
    let list = mesh.g("loop_triangles")?;
    let n = list.len()?;
    let corners = foreach_get_i32(&list, "vertices", n * 3)?;
    let loops = foreach_get_i32(&list, "loops", n * 3)?;
    let slots = foreach_get_i32(&list, "material_index", n)?;
    let mats = o.g("material_slots")?.each()?;
    let count = mesh.g("loops")?.len()?;
    for slot in 0..mats.len().max(1) {
        let mine: Vec<usize> = (0..n)
            .filter(|t| (slots[*t] as usize).min(mats.len().saturating_sub(1)) == slot)
            .collect();
        if mine.is_empty() {
            continue;
        }
        let places = |t: usize| -> [[f64; 3]; 3] {
            std::array::from_fn(|k| points[corners[t * 3 + turn(k)] as usize])
        };
        all.extend(mine.iter().map(|t| places(*t)));
        let mat = match mats.get(slot) {
            Some(s) => s.g("material")?,
            None => o.py().None().into_bound(o.py()),
        };
        let found = source.call1((&mat,))?;
        let name = || mat.string("name").unwrap_or_else(|_| "no material".into());
        let Ok((image, map)) = found.extract::<(Obj<'py>, Option<String>)>() else {
            let why = found
                .extract::<String>()
                .unwrap_or_else(|_| "has a plain colour (set base_color instead)".into());
            without.push(format!("'{}' {why}", name()));
            continue;
        };
        if let Some(why) = unfit(&image)? {
            without.push(format!("'{}' has an image {why}", name()));
            continue;
        }
        let layers = mesh.g("uv_layers")?;
        let layer = match map {
            Some(m) => layers.call_method1("get", (m,))?,
            None => layers
                .each()?
                .into_iter()
                .find(|l| l.b("active_render").unwrap_or(false))
                .unwrap_or_else(|| o.py().None().into_bound(o.py())),
        };
        if layer.is_none() {
            without.push(format!("'{}' has an image but no UV map", name()));
            continue;
        }
        let uv = foreach_get_f32(&layer.g("uv")?, "vector", count * 2)?;
        let size: Vec<f64> = image
            .g("size")?
            .extract::<Vec<i64>>()?
            .iter()
            .map(|s| *s as f64)
            .collect();
        let sheet = sheets
            .entry(image.string("name")?)
            .or_insert_with(|| Sheet {
                image: image.clone(),
                tris: Vec::new(),
            });
        sheet.tris.extend(mine.iter().map(|t| Tri {
            at: places(*t),
            px: std::array::from_fn(|k| {
                let l = loops[t * 3 + turn(k)] as usize * 2;
                [f64::from(uv[l]) * size[0], f64::from(uv[l + 1]) * size[1]]
            }),
        }));
    }
    Ok(())
}

fn store(image: &Obj<'_>, picture: &Picture) -> Result<(), OpErr> {
    let py = image.py();
    let bytes: Vec<u8> = picture
        .pixels
        .iter()
        .flat_map(|v| v.to_ne_bytes())
        .collect();
    let view = py
        .import("builtins")?
        .getattr("memoryview")?
        .call1((PyByteArray::new(py, &bytes),))?
        .call_method1("cast", ("f",))?;
    image.g("pixels")?.call_method1("foreach_set", (&view,))?;
    image.call_method0("update")?;
    // Packed at once: they are only in memory, where a save would lose them.
    image.call_method0("pack")?;
    let name = image.string("name")?;
    renew(py, image, &name)?;
    Ok(())
}

pub fn run(py: Python<'_>, a: &MaterialArgs) -> OpResult {
    let stroke = a
        .stroke
        .as_ref()
        .ok_or_else(|| invalid("paint needs stroke: points, color and width"))?;
    let mut line = line(stroke)?;
    update(py);
    let scope = PyDict::new(py);
    py.run(BASE_COLOR, Some(&scope), None)?;
    let source = scope
        .get_item("source")?
        .ok_or_else(|| invalid("the colour helper is missing"))?;
    let (mut sheets, mut all, mut without) = (BTreeMap::new(), Vec::new(), Vec::new());
    for o in lookup::meshes(py, &a.objects)? {
        read(&o, &source, &mut sheets, &mut all, &mut without)?;
    }
    line.land(&all).map_err(|i| {
        invalid(format!(
            "stroke.points[{i}] has no surface in front or behind that looks along facing (places are in the rest pose: set target=armature:Name values={{\"pose_position\": \"REST\"}} to see it)"
        ))
    })?;
    let opacity = stroke.opacity.unwrap_or(1.0);
    let (mut lines, mut report) = (Vec::new(), Vec::new());
    for (name, sheet) in &sheets {
        let (pixels, faces) = line.pixels(&sheet.tris);
        if pixels.is_empty() {
            continue;
        }
        if sheet.image.b("is_float")? {
            return Err(invalid(format!(
                "'{name}' is a float image, which paint does not do"
            )));
        }
        if sheet.image.b("is_dirty")? && !a.discard_changes {
            return Err(invalid(format!(
                "'{name}' has unsaved edits, which undo could not bring back: material action=textures mode=pack first, or discard_changes=true"
            )));
        }
        let mut picture = Picture::read(&sheet.image)?;
        let [w, h] = picture.size;
        let mut before = [0.0f64; 3];
        let mut total = 0.0;
        let colors = picture.channels.min(3);
        for ([x, y], share) in &pixels {
            let (x, y) = (
                x.rem_euclid(w as i64) as usize,
                y.rem_euclid(h as i64) as usize,
            );
            let at = (y * w + x) * picture.channels;
            for (k, sum) in before.iter_mut().enumerate().take(colors) {
                let old = f64::from(picture.pixels[at + k]);
                *sum += old * share;
                let mix = share * opacity;
                picture.pixels[at + k] = (old * (1.0 - mix) + stroke.color[k] * mix) as f32;
            }
            total += share;
        }
        let before = before.map(|v| (v / total * 1000.0).round() / 1000.0);
        if !a.dry_run {
            store(&sheet.image, &picture)?;
        }
        lines.push(format!(
            "{name} ({w}x{h}): {} pixels on {faces} triangle(s); the colour there was [{}]",
            pixels.len(),
            before.map(num).join(", ")
        ));
        report.push(
            json!({"image": name, "pixels": pixels.len(), "triangles": faces, "before": before}),
        );
    }
    if report.is_empty() {
        let mut why = String::from(
            "the stroke touches no face with an image. Its points are places on the surface, in world space and in the rest pose; with facing they are moved onto it",
        );
        if !without.is_empty() {
            why.push_str(&format!(
                ". Materials without an image to paint: {}",
                without.join("; ")
            ));
        }
        return Err(invalid(why));
    }
    let end = if a.dry_run {
        "Dry run, nothing changed."
    } else {
        "Packed in the .blend; the file on disk is as it was. Look at it: faces that share a piece of the texture, such as mirrored ones, show it too."
    };
    Ok(Reply {
        text: format!("Painted:\n{}\n{end}", lines.join("\n")),
        data: Some(json!({
            "images": report,
            "points": line.points,
            "dry_run": a.dry_run,
        })),
        blobs: Vec::new(),
    })
}
