//! Following a surface from a face over connected faces, to tell apart
//! surfaces that lie next to each other: `select.surface` of `rig`.

use crate::{V3, cross, dot, len, sub};
use std::collections::{HashMap, VecDeque};

/// The faces of a mesh and what is known of them.
#[derive(Debug, Default, Clone)]
pub struct Faces {
    /// First corner of each face, and the number of corners at the end.
    pub starts: Vec<usize>,
    /// Vertex of each corner.
    pub corners: Vec<usize>,
    /// UV of each corner; for `Limits::seams`.
    pub uvs: Option<Vec<[f32; 2]>>,
    /// Colour of each face, 0-1; for `Limits::color`.
    pub colors: Option<Vec<[f32; 3]>>,
}

impl Faces {
    pub fn count(&self) -> usize {
        self.starts.len().saturating_sub(1)
    }

    pub fn range(&self, face: usize) -> std::ops::Range<usize> {
        self.starts[face]..self.starts[face + 1]
    }

    fn next(&self, face: usize, corner: usize) -> usize {
        let r = self.range(face);
        if corner + 1 == r.end {
            r.start
        } else {
            corner + 1
        }
    }
}

/// Where the surface ends besides its own border.
#[derive(Debug, Default, Clone, Copy)]
pub struct Limits {
    /// Largest angle between neighbouring faces, in radians.
    pub max_angle: Option<f64>,
    /// Stop where the UV map is cut.
    pub seams: bool,
    /// Largest difference from the colour of the first face, 0-1.
    pub color: Option<f64>,
}

#[derive(Debug)]
pub struct Reached {
    /// Each vertex and the one at its place that passes, usually itself.
    pub verts: Vec<(usize, usize)>,
    /// Faces reached.
    pub faces: usize,
    /// The nearest point of the first face, and how far it is from the seed.
    pub start: V3,
    pub distance: f64,
}

/// UVs closer than this are the same place of the map.
const SAME_UV: f32 = 1e-5;
/// Vertices closer than this fraction of the size of the mesh are one.
const SAME_PLACE: f64 = 1e-6;

/// The first vertex at the place of each one. Importers split vertices where
/// the UVs or the normals are cut, but the surface goes on there.
pub fn weld(points: &[V3]) -> Vec<usize> {
    let (mut min, mut max) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in points {
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    let near = (len(sub(max, min)) * SAME_PLACE).max(1e-12);
    let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::with_capacity(points.len());
    let mut out = Vec::with_capacity(points.len());
    for (i, p) in points.iter().enumerate() {
        let cell: [i64; 3] = std::array::from_fn(|k| ((p[k] - min[k]) / near).floor() as i64);
        let first = (0..27)
            .filter_map(|n| {
                cells.get(&[
                    cell[0] + n % 3 - 1,
                    cell[1] + n / 3 % 3 - 1,
                    cell[2] + n / 9 - 1,
                ])
            })
            .flatten()
            .copied()
            .find(|j| len(sub(points[*j], *p)) <= near);
        if first.is_none() {
            cells.entry(cell).or_default().push(i);
        }
        out.push(first.unwrap_or(i));
    }
    out
}

/// The nearest point of a triangle.
fn nearest_on([a, b, c]: [V3; 3], p: V3) -> V3 {
    let along = |from: V3, way: V3, t: f64| -> V3 { std::array::from_fn(|k| from[k] + way[k] * t) };
    let on_edge = |a: V3, b: V3| {
        let way = sub(b, a);
        let size = dot(way, way);
        let t = if size > 0.0 {
            (dot(sub(p, a), way) / size).clamp(0.0, 1.0)
        } else {
            0.0
        };
        along(a, way, t)
    };
    let n = cross(sub(b, a), sub(c, a));
    let size = dot(n, n);
    if size > 0.0 {
        let flat = along(p, n, -dot(sub(p, a), n) / size);
        let inside = |a: V3, b: V3| dot(cross(sub(b, a), sub(flat, a)), n) >= 0.0;
        if inside(a, b) && inside(b, c) && inside(c, a) {
            return flat;
        }
    }
    let edges = [on_edge(a, b), on_edge(b, c), on_edge(c, a)];
    let far = |q: &V3| len(sub(*q, p));
    edges
        .into_iter()
        .min_by(|x, y| far(x).total_cmp(&far(y)))
        .unwrap_or(a)
}

/// Unit normal; None for a face without area.
fn normal(points: &[V3], corners: &[usize]) -> Option<V3> {
    let origin = points[*corners.first()?];
    let mut sum = [0.0; 3];
    for pair in corners.windows(2) {
        let n = cross(sub(points[pair[0]], origin), sub(points[pair[1]], origin));
        sum = std::array::from_fn(|k| sum[k] + n[k]);
    }
    let size = len(sum);
    (size > 1e-300).then(|| sum.map(|c| c / size))
}

/// The surface that contains the face nearest to `seed`. Only the vertices
/// that pass count: a face without any is not crossed, nor an edge without
/// any, so the surface does not leak through what the other criteria leave
/// out. None when no face has a vertex that passes.
pub fn follow(
    points: &[V3],
    faces: &Faces,
    passes: &[bool],
    seed: V3,
    limits: &Limits,
) -> Option<Reached> {
    let place = weld(points);
    // For each place, a vertex there that passes.
    let mut open: Vec<Option<usize>> = vec![None; points.len()];
    for (i, at) in place.iter().enumerate() {
        if passes[i] && open[*at].is_none() {
            open[*at] = Some(i);
        }
    }
    let at = |corner: usize| place[faces.corners[corner]];
    let crossable = |f: usize| faces.range(f).any(|c| open[at(c)].is_some());

    let mut first: Option<(f64, usize, V3)> = None;
    for f in (0..faces.count()).filter(|f| crossable(*f)) {
        let corners = &faces.corners[faces.range(f)];
        for pair in corners[1..].windows(2) {
            let q = nearest_on([corners[0], pair[0], pair[1]].map(|v| points[v]), seed);
            let d = len(sub(q, seed));
            if first.is_none_or(|(best, _, _)| d < best) {
                first = Some((d, f, q));
            }
        }
    }
    let (distance, first, start) = first?;

    // The corners that start each edge, by its two places in order.
    let mut edges: HashMap<(usize, usize), Vec<(usize, usize)>> = HashMap::new();
    for f in 0..faces.count() {
        for c in faces.range(f) {
            let (a, b) = (at(c), at(faces.next(f, c)));
            if a != b {
                edges.entry((a.min(b), a.max(b))).or_default().push((f, c));
            }
        }
    }
    let normals: Vec<Option<V3>> = if limits.max_angle.is_some() {
        (0..faces.count())
            .map(|f| normal(points, &faces.corners[faces.range(f)]))
            .collect()
    } else {
        Vec::new()
    };
    let bends = |f: usize, g: usize, same_way: bool| {
        limits.max_angle.is_some_and(|max| {
            let (Some(a), Some(b)) = (normals[f], normals[g]) else {
                // A face without area could hide a crease.
                return true;
            };
            // Both faces run along the edge the same way: one is flipped.
            let level = if same_way { -dot(a, b) } else { dot(a, b) };
            level.clamp(-1.0, 1.0).acos() > max + 1e-6
        })
    };
    let cut = |(f, c): (usize, usize), (g, d): (usize, usize), same_way: bool| {
        let Some(uvs) = faces.uvs.as_ref().filter(|_| limits.seams) else {
            return false;
        };
        let apart = |a: usize, b: usize| (0..2).any(|k| (uvs[a][k] - uvs[b][k]).abs() > SAME_UV);
        let (c2, d2) = (faces.next(f, c), faces.next(g, d));
        if same_way {
            apart(c, d) || apart(c2, d2)
        } else {
            apart(c, d2) || apart(c2, d)
        }
    };
    let other_color = |g: usize| match (&faces.colors, limits.color) {
        (Some(colors), Some(max)) => {
            (0..3).any(|k| f64::from((colors[g][k] - colors[first][k]).abs()) > max)
        }
        _ => false,
    };

    let mut reached = vec![false; faces.count()];
    reached[first] = true;
    let mut queue = VecDeque::from([first]);
    while let Some(f) = queue.pop_front() {
        for c in faces.range(f) {
            let (a, b) = (at(c), at(faces.next(f, c)));
            if a == b || open[a].is_none() && open[b].is_none() {
                continue;
            }
            for &(g, d) in &edges[&(a.min(b), a.max(b))] {
                let same_way = at(d) == a;
                if !reached[g]
                    && !bends(f, g, same_way)
                    && !cut((f, c), (g, d), same_way)
                    && !other_color(g)
                {
                    reached[g] = true;
                    queue.push_back(g);
                }
            }
        }
    }

    let mut inside = vec![false; points.len()];
    for f in (0..faces.count()).filter(|f| reached[*f]) {
        for c in faces.range(f) {
            inside[at(c)] = true;
        }
    }
    Some(Reached {
        verts: (0..points.len())
            .filter(|i| inside[place[*i]])
            .filter_map(|i| Some((i, if passes[i] { i } else { open[place[i]]? })))
            .collect(),
        faces: reached.iter().filter(|r| **r).count(),
        start,
        distance,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn faces(list: &[&[usize]]) -> Faces {
        let mut out = Faces {
            starts: vec![0],
            ..Default::default()
        };
        for f in list {
            out.corners.extend(*f);
            out.starts.push(out.corners.len());
        }
        out
    }

    /// Four squares in a row along x, folded up by 90 degrees after the second.
    fn strip() -> (Vec<V3>, Faces) {
        let spine = [[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [2.0, 1.0], [2.0, 2.0]];
        let points = spine
            .iter()
            .flat_map(|[x, z]| [[*x, 0.0, *z], [*x, 1.0, *z]])
            .collect();
        let list: Vec<Vec<usize>> = (0..4)
            .map(|i| vec![2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1])
            .collect();
        let list: Vec<&[usize]> = list.iter().map(Vec::as_slice).collect();
        (points, faces(&list))
    }

    fn verts(r: &Reached) -> Vec<usize> {
        r.verts.iter().map(|(v, _)| *v).collect()
    }

    const NEAR_FIRST: V3 = [0.5, 0.5, 0.3];

    #[test]
    fn a_crease_stops_it_whichever_way_the_faces_look() {
        let (points, mut f) = strip();
        let all = vec![true; points.len()];
        let go = |f: &Faces, degrees: Option<f64>| {
            let limits = Limits {
                max_angle: degrees.map(f64::to_radians),
                ..Default::default()
            };
            follow(&points, f, &all, NEAR_FIRST, &limits).unwrap()
        };
        let r = go(&f, None);
        assert_eq!((r.faces, r.verts.len()), (4, 10));
        assert!((r.distance - 0.3).abs() < 1e-12 && r.start == [0.5, 0.5, 0.0]);
        assert_eq!(go(&f, Some(90.0)).faces, 4);
        assert_eq!(verts(&go(&f, Some(60.0))), (0..6).collect::<Vec<_>>());
        // Flipping the second square does not make a crease.
        f.corners[4..8].reverse();
        assert_eq!(go(&f, Some(60.0)).faces, 2);
        assert_eq!(go(&f, Some(90.0)).faces, 4);
    }

    #[test]
    fn a_face_without_area_does_not_hide_a_crease() {
        let (points, _) = strip();
        // The fold is bridged by a sliver along the edge of vertices 4 and 5.
        let mut points = points;
        points.push([2.0, 0.5, 0.0]);
        let f = faces(&[&[0, 2, 3, 1], &[2, 4, 5, 3], &[5, 4, 10], &[4, 6, 7, 5, 10]]);
        let all = vec![true; points.len()];
        let limits = Limits {
            max_angle: Some(1.0),
            ..Default::default()
        };
        assert_eq!(
            follow(&points, &f, &all, NEAR_FIRST, &limits)
                .unwrap()
                .faces,
            2
        );
    }

    #[test]
    fn a_cut_in_the_uvs_stops_it_only_when_asked() {
        let (points, mut f) = strip();
        let all = vec![true; points.len()];
        let mut uvs: Vec<[f32; 2]> = f
            .corners
            .iter()
            .map(|v| [(v / 2) as f32, (v % 2) as f32])
            .collect();
        let limits = Limits {
            seams: true,
            ..Default::default()
        };
        f.uvs = Some(uvs.clone());
        assert_eq!(
            follow(&points, &f, &all, NEAR_FIRST, &limits)
                .unwrap()
                .faces,
            4
        );
        uvs[4..].iter_mut().for_each(|uv| uv[1] += 3.0);
        f.uvs = Some(uvs);
        let r = follow(&points, &f, &all, NEAR_FIRST, &limits).unwrap();
        assert_eq!(verts(&r), [0, 1, 2, 3]);
        let r = follow(&points, &f, &all, NEAR_FIRST, &Limits::default()).unwrap();
        assert_eq!(r.faces, 4);
    }

    #[test]
    fn colours_are_compared_with_the_first_one() {
        let (points, mut f) = strip();
        let all = vec![true; points.len()];
        f.colors = Some([0.1, 0.2, 0.3, 0.4].map(|c| [0.5, c, 0.5]).to_vec());
        let limits = Limits {
            color: Some(0.15),
            ..Default::default()
        };
        // Each step is within the limit; the third face is not.
        let r = follow(&points, &f, &all, NEAR_FIRST, &limits).unwrap();
        assert_eq!(r.faces, 2);
    }

    #[test]
    fn split_vertices_stay_together() {
        let (mut points, _) = strip();
        // The second square has vertices of its own where it meets the first.
        points.push([1.0, 0.0, 0.0]);
        points.push([1.0, 1.0, 1e-8]);
        let f = faces(&[&[0, 2, 3, 1], &[10, 4, 5, 11]]);
        assert_eq!(weld(&points)[10..], [2, 3]);
        let mut passes = vec![true; points.len()];
        passes[10] = false;
        let r = follow(&points, &f, &passes, NEAR_FIRST, &Limits::default()).unwrap();
        assert_eq!(r.faces, 2);
        assert_eq!(verts(&r), [0, 1, 2, 3, 4, 5, 10, 11]);
        assert!(r.verts.contains(&(10, 2)), "{r:?}");
    }

    #[test]
    fn it_does_not_cross_what_the_other_criteria_leave_out() {
        let (points, f) = strip();
        // Only the two ends pass: the middle is in between.
        let mut passes = vec![false; points.len()];
        for v in [0, 1, 8, 9] {
            passes[v] = true;
        }
        let r = follow(&points, &f, &passes, NEAR_FIRST, &Limits::default()).unwrap();
        assert_eq!((r.faces, verts(&r)), (1, vec![0, 1]));
        // The seed goes to the nearest face that passes, however far.
        passes[0] = false;
        passes[1] = false;
        let r = follow(&points, &f, &passes, NEAR_FIRST, &Limits::default()).unwrap();
        assert_eq!(verts(&r), [8, 9]);
        assert!(r.distance > 1.0);
        let none = vec![false; points.len()];
        assert!(follow(&points, &f, &none, NEAR_FIRST, &Limits::default()).is_none());
    }

    #[test]
    fn the_nearest_point_of_a_triangle() {
        let t = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        for (p, q) in [
            ([0.5, 0.5, 3.0], [0.5, 0.5, 0.0]),
            ([-1.0, -1.0, 0.0], [0.0, 0.0, 0.0]),
            ([1.0, -1.0, 1.0], [1.0, 0.0, 0.0]),
            ([2.0, 2.0, 0.0], [1.0, 1.0, 0.0]),
        ] {
            assert!(len(sub(nearest_on(t, p), q)) < 1e-12, "{p:?}");
        }
    }
}
