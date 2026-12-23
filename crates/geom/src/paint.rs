//! A line drawn on the texture of a model by its place in space: which pixels
//! it covers, and how much of each.

use std::collections::HashMap;

type V3 = [f64; 3];

/// A triangle with the place of its corners in space and in the image, in
/// pixels from its first row and column.
#[derive(Clone, Copy, Debug)]
pub struct Tri {
    pub at: [V3; 3],
    pub px: [[f64; 2]; 3],
}

pub struct Line {
    /// At least one.
    pub points: Vec<V3>,
    pub width: f64,
    /// Over which the edge fades, beyond the width.
    pub feather: f64,
    /// The unit vector that the painted side looks along.
    pub facing: Option<V3>,
}

fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

fn dot(a: V3, b: V3) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn cross(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| {
        let (j, k) = ((i + 1) % 3, (i + 2) % 3);
        a[j] * b[k] - a[k] * b[j]
    })
}

fn normal(t: &[V3; 3]) -> V3 {
    cross(sub(t[1], t[0]), sub(t[2], t[0]))
}

/// How far along `dir` from `from` the ray meets the triangle.
fn hit(from: V3, dir: V3, t: &[V3; 3]) -> Option<f64> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(dir, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-18 {
        return None;
    }
    let s = sub(from, t[0]);
    let u = dot(s, p) / det;
    let q = cross(s, e1);
    let v = dot(dir, q) / det;
    let edge = -1e-9;
    (u >= edge && v >= edge && u + v <= 1.0 - edge).then(|| dot(e2, q) / det)
}

impl Line {
    /// Moves the points along `facing` onto the outermost surface there that
    /// looks that way. The error is the first point with none.
    pub fn land(&mut self, tris: &[[V3; 3]]) -> Result<(), usize> {
        let Some(f) = self.facing else { return Ok(()) };
        for (i, p) in self.points.iter_mut().enumerate() {
            let far = tris
                .iter()
                .filter(|t| dot(normal(t), f) > 0.0)
                .filter_map(|t| hit(*p, f, t))
                .max_by(f64::total_cmp)
                .ok_or(i)?;
            *p = std::array::from_fn(|k| p[k] + f[k] * far);
        }
        Ok(())
    }

    /// How much of the colour a place takes, 0-1.
    fn cover(&self, p: V3) -> f64 {
        let flat = |v: V3| match self.facing {
            Some(f) => {
                let d = dot(v, f);
                std::array::from_fn(|i| v[i] - f[i] * d)
            }
            None => v,
        };
        let mut best = f64::INFINITY;
        let n = self.points.len();
        for i in 0..n.saturating_sub(1).max(1) {
            let (a, b) = (self.points[i], self.points[(i + 1).min(n - 1)]);
            let (ab, ap) = (flat(sub(b, a)), flat(sub(p, a)));
            let l = dot(ab, ab);
            let t = if l > 0.0 {
                (dot(ap, ab) / l).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let off = sub(ap, ab.map(|v| v * t));
            best = best.min(dot(off, off).sqrt());
        }
        let beyond = best - self.width / 2.0;
        if beyond <= 0.0 {
            1.0
        } else if beyond < self.feather {
            1.0 - beyond / self.feather
        } else {
            0.0
        }
    }

    /// The range along `facing` where the line can be: what lies deeper, such
    /// as the inside of a mouth or the back of the head, is another surface.
    fn depths(&self) -> Option<(V3, f64, f64)> {
        let f = self.facing?;
        let along: Vec<f64> = self.points.iter().map(|p| dot(*p, f)).collect();
        let lo = along.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = along.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let length: f64 = self
            .points
            .windows(2)
            .map(|w| {
                let d = sub(w[1], w[0]);
                dot(d, d).sqrt()
            })
            .sum();
        let room = length / 4.0 + self.width / 2.0 + self.feather;
        Some((f, lo - room, hi + room))
    }

    /// The share of each pixel (column, row) that the line covers, and how
    /// many triangles it is on. A pixel is taken up to one beyond the edge of
    /// its triangle, so that no seam shows between two pieces of the texture.
    pub fn pixels(&self, tris: &[Tri]) -> (HashMap<[i64; 2], f64>, usize) {
        let mut out: HashMap<[i64; 2], (f64, f64)> = HashMap::new();
        let depths = self.depths();
        let reach = self.width / 2.0 + self.feather;
        let mut used = 0;
        for t in tris {
            if let Some((f, lo, hi)) = depths {
                let d = t.at.map(|p| dot(p, f));
                if dot(normal(&t.at), f) <= 0.0
                    || d.iter().all(|v| *v < lo)
                    || d.iter().all(|v| *v > hi)
                {
                    continue;
                }
            } else {
                // By box: most of the model is far from the line.
                let apart = (0..3).any(|k| {
                    let (a, b) = bounds(t.at.iter().map(|p| p[k]));
                    let (c, d) = bounds(self.points.iter().map(|p| p[k]));
                    a > d + reach || b < c - reach
                });
                if apart {
                    continue;
                }
            }
            let [a, b, c] = t.px;
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-9 {
                continue;
            }
            // Pixels per unit of each barycentric weight: the heights.
            let heights = [(b, c), (c, a), (a, b)]
                .map(|(p, q)| area.abs() / (q[0] - p[0]).hypot(q[1] - p[1]).max(1e-12));
            let (x0, x1) = bounds(t.px.iter().map(|p| p[0]));
            let (y0, y1) = bounds(t.px.iter().map(|p| p[1]));
            let mut any = false;
            for y in (y0 - 1.5).floor() as i64..=(y1 + 0.5).ceil() as i64 {
                for x in (x0 - 1.5).floor() as i64..=(x1 + 0.5).ceil() as i64 {
                    let p = [x as f64 + 0.5, y as f64 + 0.5];
                    let w = |u: [f64; 2], v: [f64; 2]| {
                        ((v[0] - u[0]) * (p[1] - u[1]) - (p[0] - u[0]) * (v[1] - u[1])) / area
                    };
                    let bary = [w(b, c), w(c, a), w(a, b)];
                    let outside = (0..3).map(|k| -bary[k] * heights[k]).fold(0.0f64, f64::max);
                    if outside > 1.0 {
                        continue;
                    }
                    let place =
                        std::array::from_fn(|i| (0..3).map(|k| bary[k] * t.at[k][i]).sum::<f64>());
                    let share = self.cover(place);
                    any |= share > 0.0 && outside == 0.0;
                    // The triangle that holds the pixel says, not its neighbour.
                    let e = out.entry([x, y]).or_insert((outside, share));
                    if outside < e.0 || outside == e.0 && share > e.1 {
                        *e = (outside, share);
                    }
                }
            }
            used += usize::from(any);
        }
        let out = out
            .into_iter()
            .filter(|(_, (_, share))| *share > 0.0)
            .map(|(k, (_, share))| (k, share))
            .collect();
        (out, used)
    }
}

fn bounds(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of side 1 at depth y, looking to -Y, on 100 x 100 pixels.
    fn wall(y: f64) -> [Tri; 2] {
        let c = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        [[0, 1, 2], [0, 2, 3]].map(|t: [usize; 3]| Tri {
            at: t.map(|i| [c[i][0], y, c[i][1]]),
            px: t.map(|i| c[i].map(|v| v * 100.0)),
        })
    }

    fn line(points: &[V3], facing: Option<V3>) -> Line {
        Line {
            points: points.to_vec(),
            width: 0.1,
            feather: 0.02,
            facing,
        }
    }

    #[test]
    fn a_line_covers_its_width_and_fades() {
        let (px, faces) = line(&[[0.2, 0.0, 0.5], [0.8, 0.0, 0.5]], None).pixels(&wall(0.0));
        assert_eq!(faces, 2);
        assert_eq!(px.get(&[50, 50]), Some(&1.0));
        assert_eq!(px.get(&[50, 45]), Some(&1.0));
        assert!((px[&[50, 44]] - 0.75).abs() < 1e-6);
        assert!(!px.contains_key(&[50, 42]) && !px.contains_key(&[12, 50]));
        assert!(px.contains_key(&[16, 50]), "the end is round");
    }

    #[test]
    fn facing_lands_on_the_front_and_leaves_what_is_behind() {
        let front = [0.0, -1.0, 0.0];
        let mut tris = wall(0.0).to_vec();
        tris.extend(wall(0.5));
        let mut l = line(&[[0.2, 3.0, 0.5], [0.8, 3.0, 0.5]], Some(front));
        l.land(&tris.iter().map(|t| t.at).collect::<Vec<_>>())
            .unwrap();
        assert!(l.points.iter().all(|p| p[1].abs() < 1e-9));
        assert_eq!(l.pixels(&tris).1, 2);
        // From behind there is nothing to land on.
        let mut back = line(&[[0.5, 0.0, 0.5]], Some([0.0, 1.0, 0.0]));
        assert_eq!(back.land(&[wall(0.0)[0].at]), Err(0));
    }

    #[test]
    fn a_dot_is_round_and_a_far_one_touches_nothing() {
        let (px, _) = line(&[[0.5, 0.0, 0.5]], None).pixels(&wall(0.0));
        assert!(px.contains_key(&[45, 50]) && !px.contains_key(&[44, 44]));
        assert!(
            line(&[[0.5, 0.3, 0.5]], None)
                .pixels(&wall(0.0))
                .0
                .is_empty()
        );
    }
}
