//! A small constrained Delaunay triangulation in the plane.
//!
//! Points are snapped to an integer grid, so the two predicates (which side of
//! a line, inside which circle) are computed exactly in `i128` and the
//! combinatorics can never contradict themselves. Only the connectivity comes
//! from here: the caller keeps the real coordinates of every point.
//!
//! The algorithm is the textbook one: insert the points into a large triangle
//! with Lawson flips, force each boundary segment in by flipping the edges that
//! cross it (Sloan), then keep the triangles that an odd number of boundary
//! segments separate from the outside.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Grid coordinates of the points themselves run over `0..=GRID`.
///
/// A sliver face can be only a few parts per million of its own extent wide,
/// so the grid has to resolve much less than a millionth of the boundary box.
/// With `GRID = 2^29` one grid step is under two millionths of the face
/// extent, which keeps the two sides of such a sliver distinct.
const GRID: f64 = (1_u64 << 29) as f64;
/// The far corner of the enclosing right triangle: its legs lie along `x = -1`
/// and `y = -1` and its hypotenuse is `x + y = FAR - 1`, which still puts the
/// grid corner `(GRID, GRID)` strictly inside. The largest coordinate
/// difference in a predicate is `FAR = 2 * 2^29 + 2 < 2^30`, so the three
/// terms of `in_circle` stay below `12 * FAR^4 < 2^124`, well inside `i128`.
const FAR: i64 = 2 * (1_i64 << 29) + 2;
const NONE: usize = usize::MAX;

type Point = (i64, i64);

#[derive(Debug, Clone, Copy)]
struct Tri {
    /// Corners, counter-clockwise.
    v: [usize; 3],
    /// `n[i]` is the triangle across the edge opposite `v[i]`.
    n: [usize; 3],
    /// Whether the edge opposite `v[i]` is a boundary segment.
    fixed: [bool; 3],
}

fn orient(a: Point, b: Point, c: Point) -> i128 {
    i128::from(b.0 - a.0) * i128::from(c.1 - a.1) - i128::from(b.1 - a.1) * i128::from(c.0 - a.0)
}

/// The smallest corner of a triangle, in degrees, used only to choose between
/// two diagonals of a quadrilateral.
fn smallest_angle(a: Point, b: Point, c: Point) -> f64 {
    let mut smallest = 180.0_f64;
    for (v, p, q) in [(a, b, c), (b, c, a), (c, a, b)] {
        let (ux, uy) = ((p.0 - v.0) as f64, (p.1 - v.1) as f64);
        let (vx, vy) = ((q.0 - v.0) as f64, (q.1 - v.1) as f64);
        let angle = (ux * vy - uy * vx)
            .abs()
            .atan2(ux * vx + uy * vy)
            .to_degrees();
        smallest = smallest.min(angle);
    }
    smallest
}

/// Whether `d` is strictly inside the circle through the counter-clockwise
/// triangle `a b c`.
fn in_circle(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (ax, ay) = (i128::from(a.0 - d.0), i128::from(a.1 - d.1));
    let (bx, by) = (i128::from(b.0 - d.0), i128::from(b.1 - d.1));
    let (cx, cy) = (i128::from(c.0 - d.0), i128::from(c.1 - d.1));
    let det = (ax * ax + ay * ay) * (bx * cy - by * cx)
        + (bx * bx + by * by) * (cx * ay - cy * ax)
        + (cx * cx + cy * cy) * (ax * by - ay * bx);
    det > 0
}

/// What can stop a triangulation. Each is a short phrase for an error message.
pub(crate) type Failure = &'static str;

pub(crate) struct Cdt {
    grid: Vec<Point>,
    /// One triangle that has the vertex as a corner.
    at: Vec<usize>,
    tris: Vec<Tri>,
    origin: (f64, f64),
    scale: f64,
    last: usize,
}

impl Cdt {
    /// An empty triangulation that can hold points inside the box of `bounds`.
    pub(crate) fn new(bounds: &[(f64, f64)]) -> Result<Self, Failure> {
        let mut min = (f64::INFINITY, f64::INFINITY);
        let mut max = (f64::NEG_INFINITY, f64::NEG_INFINITY);
        for p in bounds {
            if !(p.0.is_finite() && p.1.is_finite()) {
                return Err("a boundary point has no finite chart position");
            }
            min = (min.0.min(p.0), min.1.min(p.1));
            max = (max.0.max(p.0), max.1.max(p.1));
        }
        let extent = (max.0 - min.0).max(max.1 - min.1);
        if !(extent.is_finite() && extent > 0.0) {
            return Err("the face boundary has no extent");
        }
        Ok(Self {
            // Ids 0, 1, 2 are the enclosing triangle.
            grid: vec![(-1, -1), (FAR, -1), (-1, FAR)],
            at: vec![0; 3],
            tris: vec![Tri {
                v: [0, 1, 2],
                n: [NONE; 3],
                fixed: [false; 3],
            }],
            origin: min,
            scale: GRID / extent,
            last: 0,
        })
    }

    fn snap(&self, p: (f64, f64)) -> Point {
        (
            ((p.0 - self.origin.0) * self.scale).round() as i64,
            ((p.1 - self.origin.1) * self.scale).round() as i64,
        )
    }

    fn index_of(&self, t: usize, vertex: usize) -> Result<usize, Failure> {
        self.tris[t]
            .v
            .iter()
            .position(|&w| w == vertex)
            .ok_or("the triangulation lost a corner")
    }

    fn relink(&mut self, t: usize, old: usize, new: usize) {
        if t != NONE {
            for slot in &mut self.tris[t].n {
                if *slot == old {
                    *slot = new;
                }
            }
        }
    }

    /// Insert a point given in chart coordinates; returns its id. Ids are
    /// handed out in insertion order, starting at 3.
    pub(crate) fn insert(&mut self, p: (f64, f64)) -> Result<usize, Failure> {
        let q = self.snap(p);
        let mut t = self.last;
        let mut steps = 0_usize;
        let on_edge = loop {
            steps += 1;
            if steps > 4 * self.tris.len() + 16 {
                return Err("a point could not be located in the triangulation");
            }
            let v = self.tris[t].v;
            let mut next = NONE;
            let mut zero = NONE;
            let mut zeros = 0;
            for k in 0..3 {
                let i = (k + steps) % 3;
                let side = orient(self.grid[v[(i + 1) % 3]], self.grid[v[(i + 2) % 3]], q);
                if side < 0 {
                    next = self.tris[t].n[i];
                    if next == NONE {
                        return Err("a point fell outside the triangulation");
                    }
                    break;
                }
                if side == 0 {
                    zero = i;
                    zeros += 1;
                }
            }
            if next == NONE {
                if zeros > 1 {
                    return Err("two boundary points of a face coincide in its chart");
                }
                break zero;
            }
            t = next;
        };
        let id = self.grid.len();
        self.grid.push(q);
        self.at.push(t);
        let stack = if on_edge == NONE {
            self.split_face(t, id)
        } else {
            self.split_edge(t, on_edge, id)
        };
        self.legalize(stack)?;
        Ok(id)
    }

    fn split_face(&mut self, t: usize, p: usize) -> Vec<(usize, usize)> {
        let old = self.tris[t];
        let [a, b, c] = old.v;
        let [na, nb, nc] = old.n;
        let (t0, t1, t2) = (t, self.tris.len(), self.tris.len() + 1);
        self.tris[t0] = Tri {
            v: [p, b, c],
            n: [na, t1, t2],
            fixed: [old.fixed[0], false, false],
        };
        self.tris.push(Tri {
            v: [p, c, a],
            n: [nb, t2, t0],
            fixed: [old.fixed[1], false, false],
        });
        self.tris.push(Tri {
            v: [p, a, b],
            n: [nc, t0, t1],
            fixed: [old.fixed[2], false, false],
        });
        self.relink(nb, t, t1);
        self.relink(nc, t, t2);
        self.at[p] = t0;
        self.at[a] = t1;
        self.at[b] = t0;
        self.at[c] = t0;
        self.last = t0;
        vec![(t0, p), (t1, p), (t2, p)]
    }

    /// Split the unconstrained edge opposite corner `i` of `t` at point `p`.
    fn split_edge(&mut self, t: usize, i: usize, p: usize) -> Vec<(usize, usize)> {
        let old = self.tris[t];
        let (a, b, c) = (old.v[i], old.v[(i + 1) % 3], old.v[(i + 2) % 3]);
        let (n_ca, n_ab) = (old.n[(i + 1) % 3], old.n[(i + 2) % 3]);
        let (f_ca, f_ab) = (old.fixed[(i + 1) % 3], old.fixed[(i + 2) % 3]);
        let u = old.n[i];
        let other = self.tris[u];
        let j = other.n.iter().position(|&x| x == t).unwrap_or(0);
        let d = other.v[j];
        let (n_bd, n_dc) = (other.n[(j + 1) % 3], other.n[(j + 2) % 3]);
        let (f_bd, f_dc) = (other.fixed[(j + 1) % 3], other.fixed[(j + 2) % 3]);
        let (t1, t2, t3, t4) = (t, self.tris.len(), u, self.tris.len() + 1);
        self.tris[t1] = Tri {
            v: [p, a, b],
            n: [n_ab, t4, t2],
            fixed: [f_ab, false, false],
        };
        self.tris.push(Tri {
            v: [p, c, a],
            n: [n_ca, t1, t3],
            fixed: [f_ca, false, false],
        });
        self.tris[t3] = Tri {
            v: [p, d, c],
            n: [n_dc, t2, t4],
            fixed: [f_dc, false, false],
        };
        self.tris.push(Tri {
            v: [p, b, d],
            n: [n_bd, t3, t1],
            fixed: [f_bd, false, false],
        });
        self.relink(n_ca, t, t2);
        self.relink(n_bd, u, t4);
        self.at[p] = t1;
        self.at[a] = t1;
        self.at[b] = t1;
        self.at[c] = t2;
        self.at[d] = t3;
        self.last = t1;
        vec![(t1, p), (t2, p), (t3, p), (t4, p)]
    }

    /// Flip the edge opposite corner `i` of `t`, if the two triangles form a
    /// convex quadrilateral. `(a, b, c)` + `(d, c, b)` becomes `(a, b, d)` in
    /// `t` and `(a, d, c)` in the neighbour.
    fn flip(&mut self, t: usize, i: usize) -> Option<usize> {
        let old = self.tris[t];
        let u = old.n[i];
        if u == NONE || old.fixed[i] {
            return None;
        }
        let other = self.tris[u];
        let j = other.n.iter().position(|&x| x == t)?;
        let (a, b, c) = (old.v[i], old.v[(i + 1) % 3], old.v[(i + 2) % 3]);
        let d = other.v[j];
        let g = &self.grid;
        if orient(g[a], g[b], g[d]) <= 0 || orient(g[a], g[d], g[c]) <= 0 {
            return None;
        }
        let (n_ca, n_ab) = (old.n[(i + 1) % 3], old.n[(i + 2) % 3]);
        let (f_ca, f_ab) = (old.fixed[(i + 1) % 3], old.fixed[(i + 2) % 3]);
        let (n_bd, n_dc) = (other.n[(j + 1) % 3], other.n[(j + 2) % 3]);
        let (f_bd, f_dc) = (other.fixed[(j + 1) % 3], other.fixed[(j + 2) % 3]);
        self.tris[t] = Tri {
            v: [a, b, d],
            n: [n_bd, u, n_ab],
            fixed: [f_bd, false, f_ab],
        };
        self.tris[u] = Tri {
            v: [a, d, c],
            n: [n_dc, n_ca, t],
            fixed: [f_dc, f_ca, false],
        };
        self.relink(n_bd, u, t);
        self.relink(n_ca, t, u);
        self.at[a] = t;
        self.at[b] = t;
        self.at[c] = u;
        self.at[d] = t;
        Some(u)
    }

    fn should_flip(&self, t: usize, i: usize) -> bool {
        let tri = &self.tris[t];
        let u = tri.n[i];
        if u == NONE || tri.fixed[i] {
            return false;
        }
        let Some(j) = self.tris[u].n.iter().position(|&x| x == t) else {
            return false;
        };
        let d = self.tris[u].v[j];
        let [a, b, c] = tri.v;
        let g = &self.grid;
        in_circle(g[a], g[b], g[c], g[d])
    }

    /// Restore the Delaunay property around a new point `p`: each entry is a
    /// triangle with `p` as a corner, whose far edge may need a flip.
    fn legalize(&mut self, mut stack: Vec<(usize, usize)>) -> Result<(), Failure> {
        let mut budget = 1000 + 64 * self.tris.len();
        while let Some((t, p)) = stack.pop() {
            let i = self.index_of(t, p)?;
            if self.should_flip(t, i) {
                if let Some(u) = self.flip(t, i) {
                    stack.push((t, p));
                    stack.push((u, p));
                    budget = budget
                        .checked_sub(1)
                        .ok_or("the Delaunay flips did not settle")?;
                }
            }
        }
        Ok(())
    }

    /// The triangles around a vertex.
    fn fan(&self, vertex: usize) -> Result<Vec<usize>, Failure> {
        let start = self.at[vertex];
        let mut out = vec![start];
        let mut t = start;
        loop {
            let i = self.index_of(t, vertex)?;
            t = self.tris[t].n[(i + 1) % 3];
            if t == start {
                return Ok(out);
            }
            if t == NONE || out.len() > self.tris.len() {
                return Err("the triangles around a point do not close");
            }
            out.push(t);
        }
    }

    /// The triangle and corner opposite the edge `x y`, if that edge exists.
    fn find_edge(&self, x: usize, y: usize) -> Result<Option<(usize, usize)>, Failure> {
        // A corner of the enclosing triangle has no closed fan of triangles,
        // so an edge to one is looked up from its other end.
        let around = if x < 3 { y } else { x };
        for t in self.fan(around)? {
            let i = self.index_of(t, around)?;
            let v = self.tris[t].v;
            if around == x && v[(i + 1) % 3] == y {
                return Ok(Some((t, (i + 2) % 3)));
            }
            if around == y && v[(i + 2) % 3] == x {
                return Ok(Some((t, (i + 1) % 3)));
            }
        }
        Ok(None)
    }

    /// Force the segment between two inserted points to be an edge, and fix it.
    pub(crate) fn constrain(&mut self, a: usize, b: usize) -> Result<(), Failure> {
        if self.find_edge(a, b)?.is_none() {
            self.recover(a, b)?;
        }
        for (x, y) in [(a, b), (b, a)] {
            let (t, i) = self
                .find_edge(x, y)?
                .ok_or("a boundary segment could not be recovered")?;
            self.tris[t].fixed[i] = true;
        }
        Ok(())
    }

    fn recover(&mut self, a: usize, b: usize) -> Result<(), Failure> {
        const TOUCH: Failure = "a boundary point lies on another boundary segment";
        let (pa, pb) = (self.grid[a], self.grid[b]);
        // The triangle at `a` that the segment leaves through.
        let mut first = None;
        for t in self.fan(a)? {
            let i = self.index_of(t, a)?;
            let v = self.tris[t].v;
            let (x, y) = (v[(i + 1) % 3], v[(i + 2) % 3]);
            let (px, py) = (self.grid[x], self.grid[y]);
            let ahead = |p: Point| {
                i128::from(p.0 - pa.0) * i128::from(pb.0 - pa.0)
                    + i128::from(p.1 - pa.1) * i128::from(pb.1 - pa.1)
                    > 0
            };
            let (sx, sy) = (orient(pa, pb, px), orient(pa, pb, py));
            if (sx == 0 && ahead(px)) || (sy == 0 && ahead(py)) {
                return Err(TOUCH);
            }
            if sx < 0 && sy > 0 {
                first = Some((t, i));
                break;
            }
        }
        let (mut t, mut i) = first.ok_or("a boundary segment has no way out of its start")?;
        let mut crossing: VecDeque<(usize, usize)> = VecDeque::new();
        loop {
            if self.tris[t].fixed[i] {
                return Err("two boundary segments of a face cross in its chart");
            }
            let v = self.tris[t].v;
            let (x, y) = (v[(i + 1) % 3], v[(i + 2) % 3]);
            crossing.push_back((x, y));
            if crossing.len() > self.tris.len() {
                return Err("a boundary segment did not reach its end");
            }
            let u = self.tris[t].n[i];
            if u == NONE {
                return Err("a boundary segment left the triangulation");
            }
            let j = self.tris[u]
                .n
                .iter()
                .position(|&w| w == t)
                .ok_or("the triangulation lost a neighbour")?;
            let d = self.tris[u].v[j];
            if d == b {
                break;
            }
            let side = orient(pa, pb, self.grid[d]);
            if side == 0 {
                return Err(TOUCH);
            }
            // `x` is on the right of the segment and `y` on the left.
            let keep = if side < 0 { y } else { x };
            let drop = if keep == y { x } else { y };
            t = u;
            i = self.index_of(u, drop)?;
        }
        let mut budget = 10_000 + 200 * crossing.len() * crossing.len();
        while let Some((x, y)) = crossing.pop_front() {
            budget = budget
                .checked_sub(1)
                .ok_or("a boundary segment could not be flipped into place")?;
            let (t, i) = self
                .find_edge(x, y)?
                .ok_or("the triangulation lost an edge")?;
            match self.flip(t, i) {
                None => crossing.push_back((x, y)),
                Some(_) => {
                    // After the flip `t` is `(p, x, q)`: the new edge is `p q`.
                    let (p, q) = (self.tris[t].v[0], self.tris[t].v[2]);
                    let ends = p == a || p == b || q == a || q == b;
                    if !ends {
                        let (sp, sq) = (orient(pa, pb, self.grid[p]), orient(pa, pb, self.grid[q]));
                        if (sp < 0 && sq > 0) || (sp > 0 && sq < 0) {
                            crossing.push_back((p, q));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Flip every free edge until the triangulation is constrained Delaunay.
    pub(crate) fn make_delaunay(&mut self) -> Result<(), Failure> {
        let mut stack: Vec<usize> = (0..self.tris.len()).collect();
        let mut budget = 10_000 + 200 * self.tris.len();
        while let Some(t) = stack.pop() {
            for i in 0..3 {
                if self.should_flip(t, i) {
                    if let Some(u) = self.flip(t, i) {
                        budget = budget
                            .checked_sub(1)
                            .ok_or("the Delaunay flips did not settle")?;
                        stack.push(t);
                        stack.push(u);
                        stack.extend(self.tris[t].n.iter().filter(|&&n| n != NONE));
                        stack.extend(self.tris[u].n.iter().filter(|&&n| n != NONE));
                        break;
                    }
                }
            }
        }
        Ok(())
    }

    /// Which triangles are inside: an odd number of fixed edges away from the
    /// enclosing triangle.
    pub(crate) fn inside(&self) -> Vec<bool> {
        let mut state: Vec<Option<bool>> = vec![None; self.tris.len()];
        let mut stack = Vec::new();
        for (t, tri) in self.tris.iter().enumerate() {
            if tri.v.iter().any(|&v| v < 3) {
                state[t] = Some(false);
                stack.push(t);
                break;
            }
        }
        while let Some(t) = stack.pop() {
            let here = state[t].unwrap_or(false);
            for i in 0..3 {
                let u = self.tris[t].n[i];
                if u != NONE && state[u].is_none() {
                    state[u] = Some(here != self.tris[t].fixed[i]);
                    stack.push(u);
                }
            }
        }
        state.into_iter().map(|s| s.unwrap_or(false)).collect()
    }

    /// Split every free interior edge that `too_long` objects to, at its
    /// midpoint, until none is left. `too_long` sees the two point ids;
    /// `added` is told the chart position of each new point, whose id is the
    /// next one in order.
    pub(crate) fn refine(
        &mut self,
        inside: &mut Vec<bool>,
        limit: usize,
        mut too_long: impl FnMut(usize, usize) -> Result<bool, Failure>,
        mut added: impl FnMut((f64, f64)) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let mut queue: VecDeque<usize> = (0..self.tris.len()).filter(|&t| inside[t]).collect();
        let mut queued = vec![false; self.tris.len()];
        for &t in &queue {
            queued[t] = true;
        }
        let mut points = 0_usize;
        let mut skipped: BTreeSet<(usize, usize)> = BTreeSet::new();
        let mut bad_fixed: BTreeMap<(usize, usize), i128> = BTreeMap::new();
        while let Some(t) = queue.pop_front() {
            queued[t] = false;
            if !inside[t] {
                continue;
            }
            let tri = self.tris[t];
            // A triangle sitting on a fixed edge that itself fails the test
            // cannot be made finer than that edge: the fixed edge stays, and
            // splitting the free edges towards it would only pack slivers
            // along it. In the worst case both free edges alternate taking
            // midpoints and creep towards thirds of the fixed edge forever.
            // Record how long that fixed edge is, and leave free edges no
            // longer than it alone; longer ones still split to shrink the
            // triangle down to the fixed edge's own scale.
            let mut floor = 0_i128;
            for i in 0..3 {
                if !tri.fixed[i] {
                    continue;
                }
                let (x, y) = (tri.v[(i + 1) % 3], tri.v[(i + 2) % 3]);
                let key = (x.min(y), x.max(y));
                let length = if let Some(&known) = bad_fixed.get(&key) {
                    known
                } else if too_long(x, y)? {
                    let (p, q) = (self.grid[x], self.grid[y]);
                    let length = i128::from(p.0 - q.0).pow(2) + i128::from(p.1 - q.1).pow(2);
                    bad_fixed.insert(key, length);
                    length
                } else {
                    0_i128
                };
                floor = floor.max(length);
            }
            // The longest objecting edge first keeps the triangles from thinning.
            let mut worst: Option<(i128, usize)> = None;
            for i in 0..3 {
                if tri.fixed[i] || tri.n[i] == NONE {
                    continue;
                }
                let (x, y) = (tri.v[(i + 1) % 3], tri.v[(i + 2) % 3]);
                let key = (x.min(y), x.max(y));
                if skipped.contains(&key) {
                    continue;
                }
                if !too_long(x, y)? {
                    continue;
                }
                let (p, q) = (self.grid[x], self.grid[y]);
                let length = i128::from(p.0 - q.0).pow(2) + i128::from(p.1 - q.1).pow(2);
                if length <= floor {
                    skipped.insert(key);
                    continue;
                }
                if worst.is_none_or(|(known, _)| length > known) {
                    worst = Some((length, i));
                }
            }
            let Some((_, i)) = worst else { continue };
            let tri = self.tris[t];
            let (a, x, y) = (tri.v[i], tri.v[(i + 1) % 3], tri.v[(i + 2) % 3]);
            let u = tri.n[i];
            let j = self.tris[u]
                .n
                .iter()
                .position(|&w| w == t)
                .ok_or("the triangulation lost a neighbour")?;
            let d = self.tris[u].v[j];
            let (p, q) = (self.grid[x], self.grid[y]);
            let mid = ((p.0 + q.0).div_euclid(2), (p.1 + q.1).div_euclid(2));
            let (ga, gd) = (self.grid[a], self.grid[d]);
            // On a chart with points snapped to the integer grid, the
            // midpoint of an edge can land on an existing corner or make the
            // split quadrilateral fold. Leave such an edge alone: the mesh is
            // already as fine there as the chart grid can tell apart, and
            // insisting on it would split forever.
            if mid == p
                || mid == q
                || mid == ga
                || mid == gd
                || orient(ga, p, mid) <= 0
                || orient(ga, mid, q) <= 0
                || orient(gd, q, mid) <= 0
                || orient(gd, mid, p) <= 0
            {
                skipped.insert((x.min(y), x.max(y)));
                continue;
            }
            // Splitting an edge whose midpoint lands right beside its opposite
            // corner would replace two usable triangles with slivers against
            // the boundary. If the other diagonal makes better triangles, take
            // that diagonal instead; it removes the near-collinear edge while
            // keeping every vertex where it is.
            let split_angle = smallest_angle(ga, p, mid)
                .min(smallest_angle(ga, mid, q))
                .min(smallest_angle(gd, q, mid))
                .min(smallest_angle(gd, mid, p));
            if split_angle < 2.0 && !self.tris[t].fixed[i] {
                let before = smallest_angle(ga, p, q).min(smallest_angle(gd, q, p));
                let flipped = smallest_angle(ga, p, gd).min(smallest_angle(ga, gd, q));
                if flipped > before.max(split_angle) + 0.5 && self.flip(t, i).is_some() {
                    for touched in [t, u] {
                        if inside[touched] && !queued[touched] {
                            queued[touched] = true;
                            queue.push_back(touched);
                        }
                    }
                    continue;
                }
            }
            points += 1;
            if points > limit {
                return Err("a face needs more triangles than the mesher allows");
            }
            let id = self.grid.len();
            self.grid.push(mid);
            self.at.push(t);
            added((
                self.origin.0 + mid.0 as f64 / self.scale,
                self.origin.1 + mid.1 as f64 / self.scale,
            ))?;
            let stack = self.split_edge(t, i, id);
            self.legalize(stack)?;
            inside.resize(self.tris.len(), false);
            queued.resize(self.tris.len(), false);
            for touched in self.fan(id)? {
                inside[touched] = true;
                if !queued[touched] {
                    queued[touched] = true;
                    queue.push_back(touched);
                }
            }
        }
        Ok(())
    }

    /// The inside triangles, as point ids.
    pub(crate) fn triangles(&self, inside: &[bool]) -> Vec<[usize; 3]> {
        self.tris
            .iter()
            .zip(inside)
            .filter(|&(_, &keep)| keep)
            .map(|(tri, _)| tri.v)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn run(loops: &[&[(f64, f64)]]) -> Vec<[usize; 3]> {
        let all: Vec<(f64, f64)> = loops.iter().flat_map(|l| l.iter().copied()).collect();
        let mut cdt = Cdt::new(&all).unwrap();
        let ids: Vec<usize> = all.iter().map(|&p| cdt.insert(p).unwrap()).collect();
        let mut start = 0;
        for l in loops {
            for k in 0..l.len() {
                cdt.constrain(ids[start + k], ids[start + (k + 1) % l.len()])
                    .unwrap();
            }
            start += l.len();
        }
        cdt.make_delaunay().unwrap();
        cdt.triangles(&cdt.inside())
    }

    #[test]
    fn a_square_with_a_square_hole_has_eight_triangles() {
        let outer = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
        let hole = [(4.0, 4.0), (4.0, 6.0), (6.0, 6.0), (6.0, 4.0)];
        assert_eq!(run(&[&outer, &hole]).len(), 8);
    }

    #[test]
    fn collinear_boundary_points_make_no_flat_triangle() {
        let outer = [
            (0.0, 0.0),
            (3.0, 0.0),
            (7.0, 0.0),
            (10.0, 0.0),
            (10.0, 5.0),
            (0.0, 5.0),
        ];
        assert_eq!(run(&[&outer]).len(), 4);
    }

    #[test]
    fn a_concave_comb_keeps_only_its_inside() {
        let outer = [
            (0.0, 0.0),
            (9.0, 0.0),
            (9.0, 9.0),
            (6.0, 9.0),
            (6.0, 1.0),
            (3.0, 1.0),
            (3.0, 9.0),
            (0.0, 9.0),
        ];
        assert_eq!(run(&[&outer]).len(), 6);
    }
}
