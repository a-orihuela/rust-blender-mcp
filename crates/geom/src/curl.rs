//! Bending a part of a mesh around an arc, to close hands that have no finger
//! bones: the arithmetic of `rig action=curl`. Ported from `hand_bend.py` of
//! the owner's iso-editor.

use crate::weights::M34;
use crate::{V3, cross, dot, len, sub};

/// Axes of a bone, measured in lengths of it from its head.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    head: V3,
    length: f64,
    /// Unit vectors: along the bone, where the bend goes, and across both.
    axes: [V3; 3],
}

impl Frame {
    /// None when the bone has no length or `direction` runs along it.
    pub fn new(head: V3, tail: V3, direction: V3) -> Option<Self> {
        let unit = |v: V3| {
            let size = len(v);
            (size.is_finite() && size > 1e-9).then(|| v.map(|c| c / size))
        };
        let along = unit(sub(tail, head))?;
        let direction = unit(direction)?;
        let level = dot(direction, along);
        if level.abs() > 0.999 {
            return None;
        }
        let bend = unit(sub(direction, along.map(|c| c * level)))?;
        Some(Self {
            head,
            length: len(sub(tail, head)),
            axes: [along, bend, cross(along, bend)],
        })
    }

    /// A world point as [along, bend, across].
    pub fn local(&self, p: V3) -> V3 {
        let d = sub(p, self.head);
        self.axes.map(|a| dot(d, a) / self.length)
    }

    pub fn world(&self, q: V3) -> V3 {
        std::array::from_fn(|i| {
            let along: f64 = (0..3).map(|k| self.axes[k][i] * q[k]).sum();
            self.head[i] + along * self.length
        })
    }

    /// 1 or -1: which way across points to `direction`. None when it is level.
    pub fn side(&self, direction: V3) -> Option<f64> {
        let d = dot(direction, self.axes[2]);
        (d.abs() > 1e-3 * len(direction)).then(|| d.signum())
    }
}

/// An arc from the plane `start` to the plane `end`. Past the end the bend goes
/// on straight, so nothing tears. All in the coordinates of a [`Frame`].
#[derive(Debug, Clone, Copy)]
pub struct Bend {
    pub start: f64,
    pub end: f64,
    /// Radians.
    pub angle: f64,
    /// How much earlier each plane comes per unit across.
    pub start_slope: f64,
    pub end_slope: f64,
    /// Where across the planes are at their nominal place.
    pub pivot: f64,
    /// Offset towards the bend that keeps its length.
    pub neutral: f64,
}

impl Bend {
    fn start_at(&self, q: V3) -> f64 {
        self.start - self.start_slope * (q[2] - self.pivot)
    }

    /// True for the points beyond the start.
    pub fn reaches(&self, q: V3) -> bool {
        q[0] > self.start_at(q)
    }

    pub fn apply(&self, q: V3) -> V3 {
        if self.angle == 0.0 || !self.reaches(q) {
            return q;
        }
        let start = self.start_at(q);
        let end = self.end - self.end_slope * (q[2] - self.pivot);
        // Tilted planes may cross: the arc never gets shorter than this.
        let span = end.max(start + 1e-4) - start;
        let k = self.angle / span;
        let beyond = q[0] - start;
        let arc = beyond.min(span);
        let (sin, cos) = (k * arc).sin_cos();
        let straight = beyond - arc;
        let height = q[1] - self.neutral;
        [
            start + sin / k + cos * straight - sin * height,
            (1.0 - cos) / k + sin * straight + cos * height + self.neutral,
            q[2],
        ]
    }
}

/// The transform that undoes another. None when it flattens space.
pub fn invert(m: &M34) -> Option<M34> {
    let [x, y, z] = std::array::from_fn(|c| [m[0][c], m[1][c], m[2][c]]);
    let det = dot(x, cross(y, z));
    if !det.is_finite() || det.abs() <= 1e-12 * len(x) * len(y) * len(z) || det == 0.0 {
        return None;
    }
    let moved: V3 = std::array::from_fn(|r| m[r][3]);
    let rows = [cross(y, z), cross(z, x), cross(x, y)].map(|r| r.map(|c| c / det));
    Some(rows.map(|r| [r[0], r[1], r[2], -dot(r, moved)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::weights::transform;

    const BEND: Bend = Bend {
        start: 0.5,
        end: 1.5,
        angle: 2.2,
        start_slope: 0.0,
        end_slope: 0.0,
        pivot: 0.0,
        neutral: 0.1,
    };

    fn near(a: V3, b: V3, eps: f64) -> bool {
        len(sub(a, b)) < eps
    }

    #[test]
    fn a_frame_goes_there_and_back() {
        let f = Frame::new([1.0, 2.0, 3.0], [3.0, 2.0, 3.0], [0.5, 0.0, -1.0]).unwrap();
        assert!(near(f.local([3.0, 2.0, 3.0]), [1.0, 0.0, 0.0], 1e-12));
        // The direction is made perpendicular to the bone.
        assert!(near(f.local([1.0, 2.0, 1.0]), [0.0, 1.0, 0.0], 1e-12));
        let p = [0.3, -4.0, 2.5];
        assert!(near(f.world(f.local(p)), p, 1e-12));
        assert_eq!(f.side([0.0, 1.0, 0.0]), Some(1.0));
        assert_eq!(f.side([0.0, -2.0, 5.0]), Some(-1.0));
        assert_eq!(f.side([1.0, 0.0, 0.0]), None);
        assert!(Frame::new([0.0; 3], [0.0; 3], [0.0, 0.0, 1.0]).is_none());
        assert!(Frame::new([0.0; 3], [1.0, 0.0, 0.0], [-2.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn it_bends_beyond_the_start_and_does_not_tear() {
        for q in [[-1.0, 0.3, 0.2], [0.5, -0.2, 0.0]] {
            assert_eq!(BEND.apply(q), q);
        }
        let flat = Bend { angle: 0.0, ..BEND };
        assert_eq!(flat.apply([2.0, 0.3, 0.2]), [2.0, 0.3, 0.2]);
        let tilted = Bend {
            start_slope: 0.4,
            end_slope: -0.3,
            pivot: 0.1,
            ..BEND
        };
        for across in [-0.4, 0.1, 0.6] {
            let start = 0.5 - 0.4 * (across - 0.1);
            let end = 1.5 + 0.3 * (across - 0.1);
            for edge in [start, end] {
                let a = tilted.apply([edge - 1e-7, 0.3, across]);
                let b = tilted.apply([edge + 1e-7, 0.3, across]);
                assert!(near(a, b, 1e-5), "{across} {edge}: {a:?} {b:?}");
            }
        }
        // Planes so tilted that they cross.
        let wild = Bend {
            start_slope: 9.0,
            end_slope: -9.0,
            ..BEND
        };
        assert!(
            wild.apply([1.0, 0.2, -0.5])
                .iter()
                .chain(&wild.apply([1.0, 0.2, 0.5]))
                .all(|c| c.is_finite())
        );
    }

    #[test]
    fn the_neutral_line_keeps_its_length_and_turns_by_the_angle() {
        let at = |t: f64| BEND.apply([t, 0.1, 0.0]);
        let steps = 2000;
        let length: f64 = (0..steps)
            .map(|i| {
                let t = |i: i32| 0.5 + 1.5 * f64::from(i) / f64::from(steps);
                len(sub(at(t(i + 1)), at(t(i))))
            })
            .sum();
        assert!((length - 1.5).abs() < 1e-5, "{length}");
        let tip = sub(at(2.0), at(1.8));
        assert!((tip[1].atan2(tip[0]) - 2.2).abs() < 1e-9, "{tip:?}");
    }

    #[test]
    fn a_slope_starts_one_side_earlier() {
        let b = Bend {
            start_slope: 0.5,
            ..BEND
        };
        assert!(b.reaches([0.45, 0.0, 0.2]) && !b.reaches([0.55, 0.0, -0.2]));
        assert!(b.reaches([0.51, 0.0, 0.0]) && !b.reaches([0.5, 0.0, 0.0]));
    }

    #[test]
    fn mirrored_hands_bend_as_mirror_images() {
        let mirror = |p: V3| [-p[0], p[1], p[2]];
        let (down, back) = ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
        let bent = |head: V3, tail: V3, p: V3| {
            let f = Frame::new(head, tail, down).unwrap();
            let bend = Bend {
                start_slope: 0.4 * f.side(back).unwrap(),
                ..BEND
            };
            f.world(bend.apply(f.local(p)))
        };
        let (head, tail) = ([0.1, 0.2, 0.3], [2.1, 0.3, 0.2]);
        for p in [[1.9, 0.6, 0.4], [2.6, -0.3, 0.1], [4.0, 0.2, 0.3]] {
            let left = bent(head, tail, p);
            let right = bent(mirror(head), mirror(tail), mirror(p));
            assert!(near(mirror(left), right, 1e-12) && !near(left, p, 1e-3));
        }
    }

    #[test]
    fn inverting_undoes_a_transform() {
        let m: M34 = [
            [0.0, -2.0, 0.1, 5.0],
            [1.0, 0.0, 0.0, -1.0],
            [0.0, 0.3, 0.01, 2.0],
        ];
        let back = invert(&m).unwrap();
        let p = [0.4, 1.5, -2.0];
        assert!(near(transform(&back, transform(&m, p)), p, 1e-9));
        assert!(invert(&[[1.0, 0.0, 0.0, 0.0]; 3]).is_none());
        assert!(invert(&[[0.0; 4]; 3]).is_none());
    }
}
