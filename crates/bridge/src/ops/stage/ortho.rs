//! The orthographic camera of `stage`, to see a model as a tile board shows
//! it. The arithmetic is in bmcp_geom::iso.

use super::*;
use crate::ops::look::Bounds;
use bmcp_geom::iso;

/// Closer to the vertical, "up" in the image stops being world Z.
const MAX_ELEVATION: f64 = 80.0;

pub(super) fn wanted(a: &StageArgs) -> bool {
    a.ortho || a.ortho_scale.is_some()
}

pub(super) fn check(a: &StageArgs) -> Result<(), OpErr> {
    if !wanted(a) && a.elevation.is_none() {
        return Ok(());
    }
    if a.camera.is_none() {
        return Err(invalid(
            "ortho, ortho_scale and elevation place a camera: give camera too, e.g. camera=iso",
        ));
    }
    if a.elevation
        .is_some_and(|e| !(-MAX_ELEVATION..=MAX_ELEVATION).contains(&e))
    {
        return Err(invalid(
            "elevation goes from -80 to 80 degrees; use camera=top to look straight down",
        ));
    }
    if a.ortho_scale.is_some_and(|s| !s.is_finite() || s <= 0.0) {
        return Err(invalid("ortho_scale must be > 0"));
    }
    if wanted(a) && (a.lens.is_some() || a.two_point) {
        return Err(invalid(
            "an orthographic camera has no lens or two_point; ortho_scale sets how much it shows",
        ));
    }
    Ok(())
}

/// The direction to the camera at the elevation asked for. An orthographic
/// iso is a true isometric unless told otherwise.
pub(super) fn tilt(view: V3, a: &StageArgs) -> Result<V3, OpErr> {
    let named_iso = a
        .camera
        .as_ref()
        .and_then(Value::as_str)
        .is_some_and(|n| n.trim().to_lowercase().starts_with("iso"));
    let degrees = match a.elevation {
        Some(e) => e,
        None if wanted(a) && named_iso => iso::TRUE_ISO,
        None => return Ok(view),
    };
    iso::elevate(view, degrees)
        .ok_or_else(|| invalid("elevation needs a camera with a heading, not one straight above"))
}

/// Places Stage_Camera and reports it.
pub(super) fn place_camera(
    py: Python<'_>,
    scene: &Obj<'_>,
    b: &Bounds,
    view: V3,
    a: &StageArgs,
    done: &mut Vec<String>,
) -> Result<(), OpErr> {
    let c = b.center();
    let hint = if view[2].abs() > 0.99 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let right = norm(cross(hint, view));
    let up = cross(view, right);
    let mut half = [0.0f64; 3];
    for corner in &b.corners {
        let rel = [corner[0] - c[0], corner[1] - c[1], corner[2] - c[2]];
        for (h, axis) in half.iter_mut().zip([right, up, view]) {
            *h = h.max(dot(rel, axis).abs());
        }
    }
    let render = scene.g("render")?;
    let aspect = render.f("resolution_x")? / render.f("resolution_y")?.max(1.0);
    let scale = a
        .ortho_scale
        .unwrap_or_else(|| (iso::ortho_scale(half[0], half[1], aspect) * 1.1).max(1e-3));
    // The distance does not change the picture. Far enough for the lower edge
    // of the frame to start above the ground, however low the camera is.
    let level = view[0].hypot(view[1]);
    let dist = half[2] * 2.0 + scale * (1.0 + level / view[2].abs().max(0.1));

    remove(py, &["Stage_Camera"])?;
    let cam = bpy(py)?
        .path("data.cameras")?
        .call_method1("new", ("Stage_Camera",))?;
    cam.setattr("type", "ORTHO")?;
    cam.setattr("ortho_scale", scale)?;
    cam.setattr("clip_start", (dist * 0.01).clamp(0.001, 0.1))?;
    cam.setattr("clip_end", (dist * 8.0).max(100.0))?;
    let o = place(py, "Stage_Camera", &cam)?;
    o.setattr("matrix_world", look_at(py, add(c, view, dist), c)?)?;
    scene.setattr("camera", &o)?;
    let cut = if a.ortho_scale.is_some()
        && iso::ortho_scale(half[0], half[1], aspect) > scale * (1.0 + 1e-6)
    {
        ", which does not show the targets whole"
    } else {
        ""
    };
    done.push(format!(
        "orthographic camera Stage_Camera, {} deg above the horizon, ortho scale {}{cut}",
        num(view[2].clamp(-1.0, 1.0).asin().to_degrees()),
        num(scale),
    ));
    apply_camera_tuning(&cam, a, Some(dist), done)
}
