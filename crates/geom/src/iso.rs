//! Arithmetic of a tile board: the angle and size of an orthographic camera,
//! and the factor that makes a model fit its tile. Z is up, angles in degrees.

pub type V3 = [f64; 3];

/// Height of a true isometric camera above the horizon, atan(1 / sqrt 2):
/// the three axes look equally long.
pub const TRUE_ISO: f64 = 35.264_389_682_754_654;

/// The direction `view` (from the subject to the camera) raised to `degrees`
/// above the horizon with the same heading. None when it has no heading.
pub fn elevate(view: V3, degrees: f64) -> Option<V3> {
    let flat = view[0].hypot(view[1]);
    if flat < 1e-6 {
        return None;
    }
    let (sin, cos) = degrees.to_radians().sin_cos();
    Some([view[0] / flat * cos, view[1] / flat * cos, sin])
}

/// Blender's `ortho_scale` (world units across the longer side of the image)
/// that shows `half_width` and `half_height` either side of the centre, for
/// an image `aspect` = width / height.
pub fn ortho_scale(half_width: f64, half_height: f64, aspect: f64) -> f64 {
    if aspect >= 1.0 {
        2.0 * half_width.max(half_height * aspect)
    } else {
        2.0 * half_height.max(half_width / aspect)
    }
}

/// The uniform scale that makes a model of `size` fit under `height` and
/// inside a square tile of side `width`. None when nothing is asked for or a
/// limit falls on a side without length.
pub fn fit_factor(size: V3, height: Option<f64>, width: Option<f64>) -> Option<f64> {
    let limits = [(height, size[2]), (width, size[0].max(size[1]))];
    let mut factor: Option<f64> = None;
    for (limit, length) in limits {
        let Some(limit) = limit else { continue };
        if length < 1e-9 {
            return None;
        }
        let f = limit / length;
        factor = Some(factor.map_or(f, |k| k.min(f)));
    }
    factor
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn elevation_keeps_the_heading() {
        let v = elevate([1.0, -1.0, 0.75], TRUE_ISO).unwrap();
        for (got, want) in v.iter().zip([1.0, -1.0, 1.0]) {
            assert!(close(*got, want / 3f64.sqrt()), "{v:?}");
        }
        let v = elevate([0.0, -2.0, 5.0], 30.0).unwrap();
        assert!(close(v[0], 0.0) && close(v[1], -(0.75f64.sqrt())) && close(v[2], 0.5));
        assert!(elevate([0.0, 0.0, 1.0], 30.0).is_none());
    }

    #[test]
    fn the_scale_covers_the_longer_side() {
        assert!(close(ortho_scale(1.0, 0.5, 1.0), 2.0));
        assert!(close(ortho_scale(1.0, 1.0, 2.0), 4.0));
        assert!(close(ortho_scale(3.0, 1.0, 2.0), 6.0));
        assert!(close(ortho_scale(1.0, 1.0, 0.5), 4.0));
        assert!(close(ortho_scale(0.2, 1.0, 0.5), 2.0));
    }

    #[test]
    fn the_tightest_limit_wins() {
        let size = [2.0, 4.0, 8.0];
        assert!(close(fit_factor(size, Some(1.0), None).unwrap(), 0.125));
        assert!(close(fit_factor(size, None, Some(1.0)).unwrap(), 0.25));
        assert!(close(
            fit_factor(size, Some(1.0), Some(1.0)).unwrap(),
            0.125
        ));
        assert!(close(fit_factor(size, Some(4.0), Some(1.0)).unwrap(), 0.25));
        assert!(fit_factor(size, None, None).is_none());
        assert!(fit_factor([1.0, 1.0, 0.0], Some(1.0), Some(1.0)).is_none());
        assert!(fit_factor([1.0, 1.0, 0.0], None, Some(2.0)).is_some());
    }
}
