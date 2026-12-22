//! The long axis of a model, and the turn that points it where it is wanted:
//! what a weapon needs to go into a hand. From `prepare_weapon.py` of
//! sf2remaster (same owner). Z is up, angles in degrees.

pub type V3 = [f64; 3];
pub type M3 = [[f64; 3]; 3];

fn dot(a: V3, b: V3) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub fn mul(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|i| a[r][i] * b[i][c]).sum()))
}

pub fn turn(m: &M3, v: V3) -> V3 {
    m.map(|row| dot(row, v))
}

/// Directions and variances of the principal axes of a covariance matrix,
/// the widest first (Jacobi rotations).
fn principal(mut m: M3) -> [(V3, f64); 3] {
    let mut axes: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..32 {
        let rest = m[0][1].abs() + m[0][2].abs() + m[1][2].abs();
        if rest <= (m[0][0] + m[1][1] + m[2][2]) * 1e-15 {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if m[p][q] == 0.0 {
                continue;
            }
            let theta = (m[q][q] - m[p][p]) / (2.0 * m[p][q]);
            let t = theta.signum() / (theta.abs() + theta.hypot(1.0));
            let cos = t.hypot(1.0).recip();
            let sin = t * cos;
            let mut r: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
            (r[p][p], r[q][q], r[p][q], r[q][p]) = (cos, cos, sin, -sin);
            let back: M3 = std::array::from_fn(|i| std::array::from_fn(|j| r[j][i]));
            m = mul(&mul(&back, &m), &r);
            axes = mul(&axes, &r);
        }
    }
    let mut out: [(V3, f64); 3] =
        std::array::from_fn(|c| (std::array::from_fn(|r| axes[r][c]), m[c][c]));
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// The long axis of a cloud of points, from the butt to the tip.
#[derive(Debug, Clone, Copy)]
pub struct LongAxis {
    pub centre: V3,
    /// Unit vector towards the tip.
    pub axis: V3,
    /// The two ends along `axis`, measured from `centre`.
    pub ends: [f64; 2],
    /// Mean distance to the axis of the half at the butt and of the one at
    /// the tip.
    pub spread: [f64; 2],
    /// Whether one half is wider: otherwise the tip is the end that already
    /// looked towards `target`.
    pub told_apart: bool,
}

impl LongAxis {
    /// The tip is the wider end, as in an axe, a spear or a staff; `flip`
    /// takes the other. None when no direction is longer than the rest.
    pub fn of(points: &[V3], target: V3, flip: bool) -> Option<Self> {
        let n = points.len() as f64;
        let mut centre = [0.0; 3];
        for p in points {
            for i in 0..3 {
                centre[i] += p[i] / n;
            }
        }
        let from_centre = |p: &V3| -> V3 { std::array::from_fn(|i| p[i] - centre[i]) };
        let mut cov = [[0.0; 3]; 3];
        for d in points.iter().map(from_centre) {
            for (r, row) in cov.iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell += d[r] * d[c] / n;
                }
            }
        }
        let [(mut axis, first), (_, second), _] = principal(cov);
        // Under a 1% difference the direction is noise.
        if first.is_nan() || first <= 0.0 || first.sqrt() < second.max(0.0).sqrt() * 1.01 {
            return None;
        }
        let (mut ends, mut sums, mut counts) = ([0.0f64; 2], [0.0; 2], [0.0f64; 2]);
        for d in points.iter().map(from_centre) {
            let along = dot(d, axis);
            ends = [ends[0].min(along), ends[1].max(along)];
            if along != 0.0 {
                let half = usize::from(along > 0.0);
                sums[half] += length(std::array::from_fn(|i| d[i] - axis[i] * along));
                counts[half] += 1.0;
            }
        }
        let mut spread = [0, 1].map(|i| sums[i] / counts[i].max(1.0));
        let told_apart = (spread[1] - spread[0]).abs() > spread[0].max(spread[1]) * 1e-4
            && spread[0].max(spread[1]) > (ends[1] - ends[0]) * 1e-6;
        let backwards = if told_apart {
            spread[1] < spread[0]
        } else {
            dot(axis, target) < 0.0
        };
        if backwards != flip {
            axis = axis.map(|v| -v);
            ends = [-ends[1], -ends[0]];
            spread.reverse();
        }
        Some(Self {
            centre,
            axis,
            ends,
            spread,
            told_apart,
        })
    }

    pub fn length(&self) -> f64 {
        self.ends[1] - self.ends[0]
    }

    /// The point of the axis at `fraction` of the length from the butt.
    pub fn at(&self, fraction: f64) -> V3 {
        let along = self.ends[0] + fraction * self.length();
        std::array::from_fn(|i| self.centre[i] + self.axis[i] * along)
    }
}

/// Rotation about the unit vector `k`.
fn about(k: V3, sin: f64, cos: f64) -> M3 {
    let skew = [[0.0, -k[2], k[1]], [k[2], 0.0, -k[0]], [-k[1], k[0], 0.0]];
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            f64::from(u8::from(r == c)) * cos + skew[r][c] * sin + k[r] * k[c] * (1.0 - cos)
        })
    })
}

/// The shortest turn that takes the unit vector `from` to the unit vector
/// `to`.
fn shortest(from: V3, to: V3) -> M3 {
    let normal = cross(from, to);
    let (sin, cos) = (length(normal), dot(from, to));
    if cos < 0.0 && sin < 1e-3 {
        // Close to half a turn the shortest one goes about an axis that is
        // only noise. Half a turn about X (Z for X itself), then the rest.
        let x = [1.0, 0.0, 0.0];
        let other = if to[0].abs() < 0.9 {
            x
        } else {
            [0.0, 0.0, 1.0]
        };
        let side = cross(to, cross(other, to));
        let l = length(side);
        let half = about(side.map(|v| v / l), 0.0, -1.0);
        return mul(&shortest(turn(&half, from), to), &half);
    }
    if sin < 1e-12 {
        return about(to, 0.0, 1.0);
    }
    about(normal.map(|v| v / sin), sin, cos)
}

/// The shortest turn that takes the unit vector `from` to the unit vector
/// `to`, followed by `roll` degrees about `to`.
pub fn aim(from: V3, to: V3, roll: f64) -> M3 {
    let (sin, cos) = roll.to_radians().sin_cos();
    mul(&about(to, sin, cos), &shortest(from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    const Z: V3 = [0.0, 0.0, 1.0];

    fn close(a: V3, b: V3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9)
    }

    /// A shaft along X from -3 to 5 with a wide head at the +X end.
    fn axe() -> Vec<V3> {
        let mut points = Vec::new();
        for i in 0..=8 {
            let half = if i > 6 { 1.0 } else { 0.1 };
            for (y, z) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                points.push([f64::from(i) - 3.0, y * half, z * half]);
            }
        }
        points
    }

    #[test]
    fn the_wider_end_is_the_tip_however_it_is_turned() {
        let place = aim([1.0, 0.0, 0.0], [0.48, -0.6, 0.64], 25.0);
        let points: Vec<V3> = axe().iter().map(|p| turn(&place, *p)).collect();
        for (flip, sign) in [(false, 1.0), (true, -1.0)] {
            let l = LongAxis::of(&points, Z, flip).unwrap();
            assert!(l.told_apart);
            assert!(close(l.axis, [0.48, -0.6, 0.64].map(|v| v * sign)), "{l:?}");
            assert!((l.length() - 8.0).abs() < 1e-9);
            assert_eq!(l.spread[1] > l.spread[0], !flip);
            // A quarter from the butt: x = -1, or 3 from the other end.
            let x = if flip { 3.0 } else { -1.0 };
            assert!(close(l.at(0.25), turn(&place, [x, 0.0, 0.0])), "{l:?}");
        }
    }

    #[test]
    fn equal_ends_keep_the_side_they_were_on() {
        let bar: Vec<V3> = [-1.0, 1.0]
            .iter()
            .flat_map(|x| [[*x, 0.1, 0.0], [*x, -0.1, 0.0]])
            .collect();
        for side in [1.0, -1.0] {
            let l = LongAxis::of(&bar, [side, 0.0, 0.0], false).unwrap();
            assert!(!l.told_apart && close(l.axis, [side, 0.0, 0.0]), "{l:?}");
            let l = LongAxis::of(&bar, [side, 0.0, 0.0], true).unwrap();
            assert!(close(l.axis, [-side, 0.0, 0.0]), "{l:?}");
        }
    }

    #[test]
    fn a_shape_without_a_long_axis_has_none() {
        let cube: Vec<V3> = (0..8)
            .map(|i| [i & 1, i >> 1 & 1, i >> 2].map(f64::from))
            .collect();
        assert!(LongAxis::of(&cube, Z, false).is_none());
        assert!(LongAxis::of(&[[1.0, 2.0, 3.0]], Z, false).is_none());
        assert!(LongAxis::of(&[], Z, false).is_none());
    }

    #[test]
    fn aiming_is_a_rotation_that_ends_on_the_target() {
        let axes = [Z, [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        for to in axes.iter().flat_map(|a| [*a, a.map(|v| -v)]) {
            for from in [[0.48, -0.6, 0.64], to, to.map(|v| -v)] {
                let m = aim(from, to, 40.0);
                assert!(close(turn(&m, from), to), "{from:?} {to:?}");
                let (x, y, z) = (m[0], m[1], m[2]);
                assert!(close(cross(x, y), z), "a mirror: {m:?}");
            }
        }
        // Roll is counterclockwise seen from the tip.
        assert!(close(
            turn(&aim(Z, Z, 90.0), [1.0, 0.0, 0.0]),
            [0.0, 1.0, 0.0]
        ));
    }

    #[test]
    fn turning_over_does_not_depend_on_noise() {
        for (x, y) in [(0.0, 0.0), (3e-6, 0.0), (-2e-6, 4e-6), (0.0, -1e-5)] {
            let l = length([x, y, -1.0]);
            let m = aim([x / l, y / l, -1.0 / l], Z, 0.0);
            assert!(close(turn(&m, [x / l, y / l, -1.0 / l]), Z));
            let front = turn(&m, [0.0, -1.0, 0.0]);
            assert!((front[1] - 1.0).abs() < 1e-4, "{x} {y}: {front:?}");
        }
    }
}
