//! Filled polygons (T5-050, TDD §10.1): the campaign map's provinces and
//! its markers.
//!
//! A polygon is cut into triangles once, by ear clipping
//! ([`triangulate`]); a frame's triangles are projected on the CPU and
//! uploaded as a triangle list of screen-space vertices with a colour
//! each ([`PolygonScene`]), the way the lines are. A campaign map is a few
//! hundred triangles, so nothing of it lives on the GPU between frames.
//! The colours are sRGB, as content writes them, and the pass's shader
//! (`polygons.wgsl`) decodes them: a pixel of a fill is the colour it was
//! given.

use glam::Vec2;

use crate::lines::LineVertex;

/// Twice the signed area of a polygon: positive when its points run
/// counter-clockwise (y up).
pub fn signed_area2(points: &[Vec2]) -> f32 {
    let n = points.len();
    (0..n)
        .map(|i| points[i].perp_dot(points[(i + 1) % n]))
        .sum()
}

/// Whether `p` lies in the triangle `a b c` (counter-clockwise), its edges
/// included.
fn in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    (b - a).perp_dot(p - a) >= 0.0
        && (c - b).perp_dot(p - b) >= 0.0
        && (a - c).perp_dot(p - c) >= 0.0
}

/// A simple polygon as triangles, by ear clipping: indices into `points`,
/// `n − 2` triangles for `n` points, in either winding. The triangles come
/// out counter-clockwise. Fewer than three points give none. A polygon
/// that is not simple (it crosses itself) still gives `n − 2` triangles:
/// where no ear is found the next corner is cut, so the fill is wrong
/// there and nothing loops for ever.
pub fn triangulate(points: &[Vec2]) -> Vec<[u32; 3]> {
    let n = points.len();
    if n < 3 {
        return Vec::new();
    }
    // The corners still to cut, counter-clockwise.
    let mut ring: Vec<u32> = if signed_area2(points) >= 0.0 {
        (0..n as u32).collect()
    } else {
        (0..n as u32).rev().collect()
    };
    let at = |i: u32| points[i as usize];
    let mut triangles = Vec::with_capacity(n - 2);
    while ring.len() > 3 {
        let m = ring.len();
        let ear = (0..m).find(|&i| {
            let (prev, here, next) = (ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]);
            let (a, b, c) = (at(prev), at(here), at(next));
            // A convex corner with no other corner inside it.
            (b - a).perp_dot(c - b) > 0.0
                && ring.iter().all(|&other| {
                    other == prev || other == here || other == next || {
                        let p = at(other);
                        // A corner that repeats one of the ear's points
                        // (a pinch) is not inside it.
                        p == a || p == b || p == c || !in_triangle(p, a, b, c)
                    }
                })
        });
        let i = ear.unwrap_or(0);
        triangles.push([ring[(i + m - 1) % m], ring[i], ring[(i + 1) % m]]);
        ring.remove(i);
    }
    triangles.push([ring[0], ring[1], ring[2]]);
    triangles
}

/// Even-odd point-in-polygon (crossing number), as the content's own test
/// of a campaign map's provinces.
pub fn polygon_contains(points: &[Vec2], p: Vec2) -> bool {
    let n = points.len();
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (points[i], points[j]);
        if (a.y <= p.y) != (b.y <= p.y) {
            let x = a.x + (p.y - a.y) * (b.x - a.x) / (b.y - a.y);
            if p.x < x {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Every filled triangle of one frame, as a triangle list of screen-space
/// vertices (three a triangle), drawn in order: a later triangle covers an
/// earlier one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PolygonScene {
    pub vertices: Vec<LineVertex>,
}

impl PolygonScene {
    pub fn clear(&mut self) {
        self.vertices.clear();
    }

    pub fn triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, colour: [u8; 4]) {
        for p in [a, b, c] {
            self.vertices.push(LineVertex {
                pos: p.to_array(),
                colour,
            });
        }
    }

    /// A triangulated polygon whose points are already on the screen.
    pub fn polygon(&mut self, screen_points: &[Vec2], triangles: &[[u32; 3]], colour: [u8; 4]) {
        for t in triangles {
            self.triangle(
                screen_points[t[0] as usize],
                screen_points[t[1] as usize],
                screen_points[t[2] as usize],
                colour,
            );
        }
    }

    /// An axis-aligned rectangle of the screen.
    pub fn rect(&mut self, min: Vec2, max: Vec2, colour: [u8; 4]) {
        let (b, d) = (Vec2::new(max.x, min.y), Vec2::new(min.x, max.y));
        self.triangle(min, b, max, colour);
        self.triangle(min, max, d, colour);
    }

    pub fn triangle_count(&self) -> usize {
        self.vertices.len() / 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(points: &[Vec2], triangles: &[[u32; 3]]) -> f32 {
        triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| points[i as usize]);
                (b - a).perp_dot(c - a) * 0.5
            })
            .sum()
    }

    /// The task's pin: a known polygon has a known number of triangles.
    /// An L of six corners is four, and they cover the L exactly.
    #[test]
    fn a_known_polygon_has_its_triangle_count_and_its_area() {
        let l = [
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 3.0),
            Vec2::new(0.0, 3.0),
        ];
        let triangles = triangulate(&l);
        assert_eq!(triangles.len(), 4);
        assert!((area(&l, &triangles) - 6.0).abs() < 1e-5);
        // Every triangle is counter-clockwise and lies inside the L: its
        // centroid is in the polygon.
        for t in &triangles {
            let [a, b, c] = t.map(|i| l[i as usize]);
            assert!((b - a).perp_dot(c - a) > 0.0, "{t:?}");
            assert!(polygon_contains(&l, (a + b + c) / 3.0), "{t:?}");
        }
        // The same L written clockwise: the same count and area.
        let mut clockwise = l;
        clockwise.reverse();
        let triangles = triangulate(&clockwise);
        assert_eq!(triangles.len(), 4);
        assert!((area(&clockwise, &triangles) - 6.0).abs() < 1e-5);
    }

    #[test]
    fn the_edges_of_the_method() {
        assert!(triangulate(&[Vec2::ZERO, Vec2::X]).is_empty());
        let triangle = [Vec2::ZERO, Vec2::X, Vec2::Y];
        assert_eq!(triangulate(&triangle), vec![[0, 1, 2]]);
        // A square with a point on one edge: three triangles, one of no
        // area at most, the square's area in all.
        let square = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(0.0, 2.0),
        ];
        let triangles = triangulate(&square);
        assert_eq!(triangles.len(), 3);
        assert!((area(&square, &triangles) - 4.0).abs() < 1e-5);
        // A bow tie is no simple polygon: it still ends, with n − 2.
        let bow = [
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(0.0, 2.0),
        ];
        assert_eq!(triangulate(&bow).len(), 2);
    }

    #[test]
    fn a_scene_holds_three_vertices_a_triangle() {
        let mut scene = PolygonScene::default();
        scene.triangle(Vec2::ZERO, Vec2::X, Vec2::Y, [1, 2, 3, 255]);
        scene.rect(Vec2::ZERO, Vec2::ONE, [0; 4]);
        let points = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
        scene.polygon(&points, &triangulate(&points), [9; 4]);
        assert_eq!(scene.triangle_count(), 5);
        assert_eq!(scene.vertices.len(), 15);
        scene.clear();
        assert_eq!(scene.triangle_count(), 0);
    }

    #[test]
    fn a_point_is_inside_or_outside_by_the_crossing_number() {
        let l = [
            Vec2::new(0.0, 0.0),
            Vec2::new(4.0, 0.0),
            Vec2::new(4.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 3.0),
            Vec2::new(0.0, 3.0),
        ];
        assert!(polygon_contains(&l, Vec2::new(0.5, 2.0)));
        assert!(polygon_contains(&l, Vec2::new(3.0, 0.5)));
        assert!(!polygon_contains(&l, Vec2::new(3.0, 2.0)));
        assert!(!polygon_contains(&l, Vec2::new(-1.0, 0.5)));
    }
}
