//! Skin weights without Blender: the arithmetic of the `rig` tool.

use crate::{V3, dot, len, sub};

/// The deforming weights of one vertex: (bone slot, weight), each slot once.
pub type Row = Vec<(u32, f32)>;

/// How far from 1 a sum may be and still count as normalised. Files with
/// 8-bit weights are off by up to about 0.004.
pub const SUM_TOLERANCE: f64 = 5e-3;

pub fn total(row: &Row) -> f64 {
    row.iter().map(|(_, w)| f64::from(*w)).sum()
}

pub fn weight_of(row: &Row, bone: u32) -> f64 {
    row.iter()
        .find(|(b, _)| *b == bone)
        .map_or(0.0, |(_, w)| f64::from(*w))
}

/// Scales a row to add up to 1. False when it has no weight to scale.
pub fn normalize(row: &mut Row) -> bool {
    row.retain(|(_, w)| *w > 0.0);
    let sum = total(row);
    if sum <= 0.0 {
        return false;
    }
    for (_, w) in row.iter_mut() {
        *w = (f64::from(*w) / sum) as f32;
    }
    true
}

/// Keeps the strongest `max` weights of at least `threshold` (always at least
/// one) and normalises. A row that already complies is left as it is.
pub fn limit(row: &mut Row, max: usize, threshold: f64) {
    let used = row.iter().filter(|(_, w)| *w > 0.0).count();
    let weak = row
        .iter()
        .any(|(_, w)| *w > 0.0 && f64::from(*w) < threshold);
    if used <= max && !weak {
        return;
    }
    row.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let strong = row
        .iter()
        .take_while(|(_, w)| f64::from(*w) >= threshold)
        .count();
    row.truncate(strong.min(max).max(1));
    normalize(row);
}

/// Moves a vertex towards having `weight` on `bone`: `blend` 0 leaves it as it
/// was, 1 gets there. The other bones share the rest in the proportions they
/// had; without any other bone, `bone` takes it all.
pub fn assign(row: &mut Row, bone: u32, weight: f64, blend: f64) {
    if blend <= 0.0 {
        return;
    }
    let others: f64 = total(row) - weight_of(row, bone);
    if others <= 0.0 {
        *row = vec![(bone, 1.0)];
        return;
    }
    let sum = total(row);
    let old = weight_of(row, bone) / sum;
    let new = old + (weight - old) * blend;
    let share = (1.0 - new) / others;
    row.retain(|(b, _)| *b != bone);
    for (_, w) in row.iter_mut() {
        *w = (f64::from(*w) * share) as f32;
    }
    row.push((bone, new as f32));
    row.retain(|(_, w)| *w > 0.0);
}

/// What [`remove`] did to a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    /// It had none of the dropped bones.
    Untouched,
    /// The bones left share the weight.
    Shared,
    /// Nothing was left: the strongest dropped bone is given.
    Emptied(u32),
}

/// Drops the weights of some bones and normalises what is left.
pub fn remove(row: &mut Row, drop: impl Fn(u32) -> bool) -> Removed {
    let strongest = row
        .iter()
        .filter(|(b, w)| drop(*b) && *w > 0.0)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(b, _)| *b);
    let Some(strongest) = strongest else {
        return Removed::Untouched;
    };
    row.retain(|(b, _)| !drop(*b));
    if normalize(row) {
        Removed::Shared
    } else {
        Removed::Emptied(strongest)
    }
}

/// Adds the weights of some bones to `to`. True when the row had any.
pub fn merge(row: &mut Row, from: impl Fn(u32) -> bool, to: u32) -> bool {
    let moved: f64 = row
        .iter()
        .filter(|(b, _)| from(*b))
        .map(|(_, w)| f64::from(*w))
        .sum();
    if moved <= 0.0 {
        return false;
    }
    let sum = weight_of(row, to) + moved;
    row.retain(|(b, _)| !from(*b) && *b != to);
    row.push((to, sum as f32));
    true
}

/// True when two rows hold the same weights, whatever their order.
pub fn same(a: &Row, b: &Row) -> bool {
    const EPS: f64 = 1e-6;
    a.iter()
        .all(|(s, w)| (weight_of(b, *s) - f64::from(*w)).abs() <= EPS)
        && b.iter()
            .all(|(s, w)| (weight_of(a, *s) - f64::from(*w)).abs() <= EPS)
}

/// The rows of a triangle blended at a point on it.
pub fn blend_at(tri: [V3; 3], rows: [&Row; 3], p: V3) -> Row {
    let mut out = Row::new();
    for (k, row) in barycentric(tri, p).iter().zip(rows) {
        for (bone, w) in row {
            let add = (k * f64::from(*w)) as f32;
            match out.iter_mut().find(|(b, _)| b == bone) {
                Some((_, sum)) => *sum += add,
                None => out.push((*bone, add)),
            }
        }
    }
    normalize(&mut out);
    out
}

fn barycentric([a, b, c]: [V3; 3], p: V3) -> [f64; 3] {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(p, a));
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let (wu, wv) = (dot(w, u), dot(w, v));
    let den = uu * vv - uv * uv;
    if den <= 1e-12 * uu * vv || den <= 0.0 {
        // A sliver: the nearest corner will do.
        let d = [a, b, c].map(|q| len(sub(p, q)));
        let near = (0..3).min_by(|&i, &j| d[i].total_cmp(&d[j])).unwrap_or(0);
        return std::array::from_fn(|i| f64::from(u8::from(i == near)));
    }
    let y = ((vv * wu - uv * wv) / den).clamp(0.0, 1.0);
    let z = ((uu * wv - uv * wu) / den).clamp(0.0, 1.0);
    let x = (1.0 - y - z).max(0.0);
    let sum = x + y + z;
    [x / sum, y / sum, z / sum]
}

/// Fractions along the way from one point to another.
#[derive(Debug, Clone, Copy)]
pub struct Axis {
    origin: V3,
    /// Unit direction divided by the length of the way.
    step: V3,
}

impl Axis {
    /// None when the two points are level along the direction.
    pub fn new(from: V3, to: V3, direction: Option<V3>) -> Option<Self> {
        let way = sub(to, from);
        let dir = direction.unwrap_or(way);
        let size = len(dir);
        if !size.is_finite() || size < 1e-12 {
            return None;
        }
        let unit = dir.map(|c| c / size);
        let length = dot(way, unit);
        // Against the direction the fractions would run backwards.
        (length > 1e-9).then(|| Self {
            origin: from,
            step: unit.map(|c| c / length),
        })
    }

    pub fn fraction(&self, p: V3) -> f64 {
        dot(sub(p, self.origin), self.step)
    }
}

/// A 3x4 transform, row by row.
pub type M34 = [[f64; 4]; 3];

pub fn transform(m: &M34, p: V3) -> V3 {
    std::array::from_fn(|r| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3])
}

/// Linear blend skinning, as Blender and game engines do it: weights count
/// relative to their sum, and a vertex without any stays at rest.
pub fn skin(p: V3, row: &Row, bones: &[M34]) -> V3 {
    let sum = total(row);
    if sum <= 0.0 {
        return p;
    }
    let mut out = [0.0; 3];
    for (bone, w) in row {
        let q = transform(&bones[*bone as usize], p);
        for (o, c) in out.iter_mut().zip(q) {
            *o += c * f64::from(*w) / sum;
        }
    }
    out
}

/// How edge lengths of a pose compare with the rest pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub min: f64,
    pub max: f64,
    /// Mean of |ratio - 1|.
    pub mean: f64,
    /// Share of edges more than 5% longer or shorter.
    pub off: f64,
    /// The edge that changed most, as an index into the edges given.
    pub worst: usize,
}

/// None when no edge has a length to compare.
pub fn stretch(rest: &[V3], posed: &[V3], edges: &[[usize; 2]]) -> Option<Stretch> {
    let mut out = Stretch {
        min: f64::MAX,
        max: 0.0,
        mean: 0.0,
        off: 0.0,
        worst: 0,
    };
    let (mut n, mut worst) = (0usize, -1.0);
    for (i, [a, b]) in edges.iter().enumerate() {
        let base = len(sub(rest[*a], rest[*b]));
        if base < 1e-9 {
            continue;
        }
        let ratio = len(sub(posed[*a], posed[*b])) / base;
        let error = (ratio - 1.0).abs();
        n += 1;
        out.min = out.min.min(ratio);
        out.max = out.max.max(ratio);
        out.mean += error;
        out.off += f64::from(u8::from(error > 0.05));
        if error > worst {
            worst = error;
            out.worst = i;
        }
    }
    (n > 0).then(|| {
        out.mean /= n as f64;
        out.off /= n as f64;
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(row: &Row, expected: &[(u32, f64)]) {
        assert_eq!(row.len(), expected.len(), "{row:?}");
        for (b, w) in expected {
            assert!((weight_of(row, *b) - w).abs() < 1e-6, "{row:?}");
        }
    }

    #[test]
    fn normalize_scales_and_reports_empty_rows() {
        let mut row = vec![(0, 0.2), (1, 0.6), (2, 0.0)];
        assert!(normalize(&mut row));
        close(&row, &[(0, 0.25), (1, 0.75)]);
        assert!(!normalize(&mut vec![(0, 0.0)]));
    }

    #[test]
    fn limit_keeps_the_strongest_and_never_empties() {
        let mut row = vec![(0, 0.1), (1, 0.4), (2, 0.2), (3, 0.3)];
        limit(&mut row, 2, 0.0);
        close(&row, &[(1, 4.0 / 7.0), (3, 3.0 / 7.0)]);
        let mut weak = vec![(0, 0.1), (1, 0.05)];
        limit(&mut weak, 4, 0.5);
        close(&weak, &[(0, 1.0)]);
        // Nothing to drop: not even normalised.
        let mut fine = vec![(0, 0.5), (1, 0.2)];
        limit(&mut fine, 4, 0.1);
        close(&fine, &[(0, 0.5), (1, 0.2)]);
    }

    #[test]
    fn assign_blends_and_keeps_the_proportions_of_the_rest() {
        let start: Row = vec![(0, 0.2), (1, 0.6), (2, 0.2)];
        let mut row = start.clone();
        assign(&mut row, 0, 1.0, 0.5);
        close(&row, &[(0, 0.6), (1, 0.3), (2, 0.1)]);
        let mut row = start.clone();
        assign(&mut row, 0, 1.0, 1.0);
        close(&row, &[(0, 1.0)]);
        let mut row = start.clone();
        assign(&mut row, 3, 0.5, 1.0);
        close(&row, &[(0, 0.1), (1, 0.3), (2, 0.1), (3, 0.5)]);
        let mut row = start.clone();
        assign(&mut row, 0, 1.0, 0.0);
        assert_eq!(row, start);
        let mut empty = Row::new();
        assign(&mut empty, 7, 0.5, 1.0);
        close(&empty, &[(7, 1.0)]);
    }

    #[test]
    fn remove_shares_the_weight_or_says_what_was_lost() {
        let mut row = vec![(0, 0.5), (1, 0.25), (2, 0.25)];
        assert_eq!(remove(&mut row, |b| b == 0), Removed::Shared);
        close(&row, &[(1, 0.5), (2, 0.5)]);
        assert_eq!(remove(&mut row, |b| b == 9), Removed::Untouched);
        let mut row = vec![(3, 0.4), (4, 0.6)];
        assert_eq!(remove(&mut row, |_| true), Removed::Emptied(4));
    }

    #[test]
    fn merge_adds_up_without_normalising() {
        let mut row = vec![(0, 0.5), (1, 0.2), (2, 0.1)];
        assert!(merge(&mut row, |b| b == 1 || b == 2, 0));
        close(&row, &[(0, 0.8)]);
        assert!(!merge(&mut row, |b| b == 1, 0));
    }

    #[test]
    fn axis_measures_along_a_direction() {
        let line = Axis::new([0.0; 3], [3.0, 0.0, 4.0], None).unwrap();
        assert!((line.fraction([3.0, 0.0, 4.0]) - 1.0).abs() < 1e-12);
        let up = Axis::new([0.0; 3], [3.0, 0.0, 4.0], Some([0.0, 0.0, 2.0])).unwrap();
        assert!((up.fraction([9.0, 9.0, 1.0]) - 0.25).abs() < 1e-12);
        assert!(Axis::new([0.0; 3], [1.0, 0.0, 0.0], Some([0.0, 0.0, 1.0])).is_none());
        assert!(Axis::new([0.0; 3], [0.0, 0.0, -1.0], Some([0.0, 0.0, 1.0])).is_none());
    }

    #[test]
    fn a_rigid_region_does_not_stretch() {
        // Bone 0 stays; bone 1 turns 90 degrees about Z.
        let bones: [M34; 2] = [
            [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]],
            [[0., -1., 0., 0.], [1., 0., 0., 0.], [0., 0., 1., 0.]],
        ];
        let rest = [[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
        let edges = [[0, 1], [1, 2]];
        let rigid: Row = vec![(1, 0.5)];
        let posed = rest.map(|p| skin(p, &rigid, &bones));
        assert_eq!(posed[0], [0.0, 1.0, 0.0]);
        let s = stretch(&rest, &posed, &edges).unwrap();
        assert!(s.mean < 1e-12 && s.off == 0.0);
        let mixed = [
            skin(rest[0], &rigid, &bones),
            skin(rest[1], &vec![(0, 0.5), (1, 0.5)], &bones),
            skin(rest[2], &Row::new(), &bones),
        ];
        assert_eq!(mixed[2], rest[2]);
        let s = stretch(&rest, &mixed, &edges).unwrap();
        assert!(s.max > 2.0 && s.off == 0.5 && s.worst == 1, "{s:?}");
        assert!(stretch(&rest, &rest, &[[0, 0]]).is_none());
    }

    #[test]
    fn blending_on_a_triangle_follows_the_corners() {
        let tri = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let rows: [Row; 3] = [vec![(0, 1.0)], vec![(1, 1.0)], vec![(0, 0.5), (1, 0.5)]];
        let refs = [&rows[0], &rows[1], &rows[2]];
        close(&blend_at(tri, refs, [0.5, 0.0, 0.0]), &[(0, 0.5), (1, 0.5)]);
        close(&blend_at(tri, refs, [0.0, 0.0, 0.0]), &[(0, 1.0)]);
        let sliver = [[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        close(&blend_at(sliver, refs, [1.1, 0.0, 0.0]), &[(1, 1.0)]);
    }
}
