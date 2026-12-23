//! Exact bounding boxes and interior extreme points of B-spline faces.
//!
//! A B-spline surface is a polynomial (or rational) map whose image over a
//! knot span is a Bezier patch. The convex hull property of Bezier control
//! nets gives a true outer bound; splitting a patch in two with de Casteljau
//! agrees on the surface and shrinks the hull towards it. The search below
//! splits the patches that can still extend past the best point sampled so
//! far, so an interior extremum is found without sampling the whole chart at
//! the final resolution. The resulting box is an outer bound (plus a tiny
//! rounding guard), never a box fitted to the samples.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use kern_math::{BSplineSurface, Vec3};

use crate::classify::face_domain_contains;
use crate::error::ShapeError;
use crate::shape::{Face, FaceDomain, FaceSurface};

/// A homogeneous Bezier control net `[u][v]`, each point `[x*w, y*w, z*w, w]`.
type ControlNet = Vec<Vec<[f64; 4]>>;

/// One Bezier piece of a B-spline surface.
struct RawPatch {
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
    net: ControlNet,
}

/// A patch being scanned, with its dehomogenized control-point box.
struct Patch {
    u0: f64,
    u1: f64,
    v0: f64,
    v1: f64,
    /// Widths relative to the patch the scan started from, so the direction
    /// with more room to shrink is always split.
    width_u: f64,
    width_v: f64,
    net: ControlNet,
    low: [f64; 3],
    high: [f64; 3],
}

impl Patch {
    fn new(rect: (f64, f64, f64, f64), net: ControlNet) -> Result<Self, ShapeError> {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for row in &net {
            for control in row {
                let weight = control[3];
                if !(weight.is_finite() && weight > 0.0) {
                    return Err(ShapeError::NotFinite);
                }
                let point = [
                    control[0] / weight,
                    control[1] / weight,
                    control[2] / weight,
                ];
                if !point.iter().all(|value| value.is_finite()) {
                    return Err(ShapeError::NotFinite);
                }
                for axis in 0..3 {
                    low[axis] = low[axis].min(point[axis]);
                    high[axis] = high[axis].max(point[axis]);
                }
            }
        }
        Ok(Self {
            u0: rect.0,
            u1: rect.1,
            v0: rect.2,
            v1: rect.3,
            width_u: 1.0,
            width_v: 1.0,
            net,
            low,
            high,
        })
    }

    fn split(&self, along_u: bool) -> Option<(Self, Self)> {
        let (left, right) = if along_u {
            split_net_u(&self.net, 0.5)
        } else {
            split_net_v(&self.net, 0.5)
        };
        let um = 0.5 * (self.u0 + self.u1);
        let vm = 0.5 * (self.v0 + self.v1);
        if along_u && (um <= self.u0 || um >= self.u1) {
            return None;
        }
        if !along_u && (vm <= self.v0 || vm >= self.v1) {
            return None;
        }
        let (first_rect, second_rect) = if along_u {
            (
                (self.u0, um, self.v0, self.v1),
                (um, self.u1, self.v0, self.v1),
            )
        } else {
            (
                (self.u0, self.u1, self.v0, vm),
                (self.u0, self.u1, vm, self.v1),
            )
        };
        let mut first = Self::new(first_rect, left).ok()?;
        let mut second = Self::new(second_rect, right).ok()?;
        if along_u {
            first.width_u = self.width_u * 0.5;
            first.width_v = self.width_v;
            second.width_u = self.width_u * 0.5;
            second.width_v = self.width_v;
        } else {
            first.width_u = self.width_u;
            first.width_v = self.width_v * 0.5;
            second.width_u = self.width_u;
            second.width_v = self.width_v * 0.5;
        }
        Some((first, second))
    }
}

/// Split a homogeneous Bezier net at `t` in u.
fn split_net_u(net: &[Vec<[f64; 4]>], t: f64) -> (ControlNet, ControlNet) {
    let rows = net.len();
    let cols = net[0].len();
    let mut left = vec![vec![[0.0; 4]; cols]; rows];
    let mut right = vec![vec![[0.0; 4]; cols]; rows];
    let mut work = net.to_vec();
    for j in 0..cols {
        left[0][j] = work[0][j];
        right[rows - 1][j] = work[rows - 1][j];
    }
    for level in 1..rows {
        for i in 0..rows - level {
            for j in 0..cols {
                for component in 0..4 {
                    work[i][j][component] =
                        (1.0 - t) * work[i][j][component] + t * work[i + 1][j][component];
                }
            }
        }
        for j in 0..cols {
            left[level][j] = work[0][j];
            right[rows - 1 - level][j] = work[rows - 1 - level][j];
        }
    }
    (left, right)
}

/// Split a homogeneous Bezier net at `t` in v.
fn split_net_v(net: &[Vec<[f64; 4]>], t: f64) -> (ControlNet, ControlNet) {
    let rows = net.len();
    let cols = net[0].len();
    let mut left = vec![vec![[0.0; 4]; cols]; rows];
    let mut right = vec![vec![[0.0; 4]; cols]; rows];
    for i in 0..rows {
        let mut work = net[i].clone();
        left[i][0] = work[0];
        right[i][cols - 1] = work[cols - 1];
        for level in 1..cols {
            for j in 0..cols - level {
                for component in 0..4 {
                    work[j][component] =
                        (1.0 - t) * work[j][component] + t * work[j + 1][component];
                }
            }
            left[i][level] = work[0];
            right[i][cols - 1 - level] = work[cols - 1 - level];
        }
    }
    (left, right)
}

/// Binomial coefficients up to the largest degree a triangular patch needs.
struct Binomials {
    choose: Vec<Vec<f64>>,
    half: Vec<f64>,
}

impl Binomials {
    fn new(max_degree: usize) -> Self {
        let mut choose = vec![vec![0.0; max_degree + 1]; max_degree + 1];
        for n in 0..=max_degree {
            choose[n][0] = 1.0;
            choose[n][n] = 1.0;
            for k in 1..n {
                choose[n][k] = choose[n - 1][k - 1] + choose[n - 1][k];
            }
        }
        let mut half = Vec::with_capacity(max_degree + 1);
        let mut power = 1.0;
        for _ in 0..=max_degree {
            half.push(power);
            power *= 0.5;
        }
        Self { choose, half }
    }

    fn choose(&self, n: usize, k: usize) -> f64 {
        self.choose[n][k]
    }

    fn half_choose(&self, n: usize, k: usize) -> f64 {
        self.choose[n][k] * self.half[n]
    }

    fn multinomial(&self, n: usize, a: usize, b: usize, c: usize) -> f64 {
        self.choose(n, a) * self.choose(n - a, b) * self.choose(n - a - b, c)
    }
}

/// Number of control points in a triangular Bernstein net of degree `n`.
fn tri_len(n: usize) -> usize {
    (n + 1) * (n + 2) / 2
}

/// Start of row `i` (the count of the first barycentric coordinate) in a
/// flattened triangular net of degree `n`.
fn tri_row_start(n: usize, i: usize) -> usize {
    i * (n + 1) - i * i.saturating_sub(1) / 2
}

/// Index of the control point for barycentric counts `(i, j, n - i - j)`.
fn tri_index(n: usize, i: usize, j: usize) -> usize {
    tri_row_start(n, i) + j
}

/// Distribution of successes when `n - k` copies of `lo` and `k` copies of
/// `hi` are expanded as convex combinations of the chart endpoints. Keeping
/// this expansion in one dimension lets the tensor-product blossom be
/// evaluated with positive convex weights only.
struct Blossom1D {
    degree: usize,
    hi_index: usize,
    mid_index: usize,
    weight_lo: Vec<Vec<f64>>,
    weight_hi: Vec<Vec<f64>>,
    weight_mid: Vec<Vec<f64>>,
}

impl Blossom1D {
    fn new(degree: usize, values: [f64; 3], binom: &Binomials) -> Self {
        let mut min_index = 0_usize;
        let mut max_index = 0_usize;
        for index in 1..3 {
            if values[index] < values[min_index] {
                min_index = index;
            }
            if values[index] > values[max_index] {
                max_index = index;
            }
        }
        let (lo_index, hi_index, mid_index, t) = if min_index == max_index {
            (0, 1, 2, 0.0)
        } else {
            let mid = 3 - min_index - max_index;
            let span = values[max_index] - values[min_index];
            let t = ((values[mid] - values[min_index]) / span).clamp(0.0, 1.0);
            (min_index, max_index, mid, t)
        };
        let table = |p: f64| -> Vec<Vec<f64>> {
            let mut rows = Vec::with_capacity(degree + 1);
            for count in 0..=degree {
                let mut row = Vec::with_capacity(count + 1);
                for successes in 0..=count {
                    row.push(
                        binom.choose(count, successes)
                            * (1.0 - p).powi((count - successes) as i32)
                            * p.powi(successes as i32),
                    );
                }
                let sum: f64 = row.iter().sum();
                if sum.is_finite() && sum > 0.0 {
                    for weight in &mut row {
                        *weight /= sum;
                    }
                }
                rows.push(row);
            }
            rows
        };
        Self {
            degree,
            hi_index,
            mid_index,
            weight_lo: table(values[lo_index]),
            weight_hi: table(values[hi_index]),
            weight_mid: table(t),
        }
    }

    /// Prepared values of the 1D blossom restricted to arguments drawn from
    /// the two extreme vertex values: entry `k` is the blossom with `n - k`
    /// copies of the low value and `k` copies of the high value.
    fn prepare(&self, control: &[[f64; 4]]) -> Vec<[f64; 4]> {
        let n = self.degree;
        let mut segment = vec![[0.0; 4]; n + 1];
        for hi_count in 0..=n {
            let lo_count = n - hi_count;
            let row_lo = &self.weight_lo[lo_count];
            let row_hi = &self.weight_hi[hi_count];
            let mut value = [0.0; 4];
            for (a, &wa) in row_lo.iter().enumerate() {
                if wa == 0.0 {
                    continue;
                }
                for (b, &wb) in row_hi.iter().enumerate() {
                    let weight = wa * wb;
                    if weight == 0.0 {
                        continue;
                    }
                    let point = control[a + b];
                    for component in 0..4 {
                        value[component] += weight * point[component];
                    }
                }
            }
            segment[hi_count] = value;
        }
        segment
    }

    fn evaluate(&self, segment: &[[f64; 4]], counts: [usize; 3]) -> [f64; 4] {
        let hi_count = counts[self.hi_index];
        let mid_count = counts[self.mid_index];
        let row_mid = &self.weight_mid[mid_count];
        let mut value = [0.0; 4];
        for (r, &weight) in row_mid.iter().enumerate() {
            if weight == 0.0 {
                continue;
            }
            let point = segment[hi_count + r];
            for component in 0..4 {
                value[component] += weight * point[component];
            }
        }
        value
    }
}

/// Convert one tensor-product Bezier patch into a triangular Bernstein net
/// over the parameter triangle with vertices `vertices` in the patch's local
/// `[0, 1]^2` chart. The blossom average uses only nonnegative weights, so
/// the result is a stable convex combination of the patch control points.
fn triangular_control_net(
    net: &ControlNet,
    vertices: [(f64, f64); 3],
    binom: &Binomials,
) -> Vec<[f64; 4]> {
    let degree_u = net.len() - 1;
    let degree_v = net[0].len() - 1;
    let degree = degree_u + degree_v;
    let u_values = [vertices[0].0, vertices[1].0, vertices[2].0];
    let v_values = [vertices[0].1, vertices[1].1, vertices[2].1];
    let u_blossom = Blossom1D::new(degree_u, u_values, binom);

    let mut prepared_u = Vec::with_capacity(degree_v + 1);
    for (j, _) in net[0].iter().enumerate() {
        let column: Vec<[f64; 4]> = (0..=degree_u).map(|i| net[i][j]).collect();
        prepared_u.push(u_blossom.prepare(&column));
    }

    let mut u_table = vec![Vec::new(); tri_len(degree_u)];
    let mut multinomial_u = vec![0.0; tri_len(degree_u)];
    for i in 0..=degree_u {
        for j in 0..=degree_u - i {
            let k = degree_u - i - j;
            let index = tri_index(degree_u, i, j);
            multinomial_u[index] = binom.multinomial(degree_u, i, j, k);
            let mut row = Vec::with_capacity(degree_v + 1);
            for prepared in &prepared_u {
                row.push(u_blossom.evaluate(prepared, [i, j, k]));
            }
            u_table[index] = row;
        }
    }

    let v_blossom = Blossom1D::new(degree_v, v_values, binom);
    let mut multinomial_v = vec![0.0; tri_len(degree_v)];
    for i in 0..=degree_v {
        for j in 0..=degree_v - i {
            let k = degree_v - i - j;
            multinomial_v[tri_index(degree_v, i, j)] = binom.multinomial(degree_v, i, j, k);
        }
    }

    let mut result = vec![[0.0; 4]; tri_len(degree)];
    for i_u in 0..=degree_u {
        for j_u in 0..=degree_u - i_u {
            let index_u = tri_index(degree_u, i_u, j_u);
            let u_row = &u_table[index_u];
            let shift_u = multinomial_u[index_u];
            let prepared_v = v_blossom.prepare(u_row);
            for i_v in 0..=degree_v {
                for j_v in 0..=degree_v - i_v {
                    let k_v = degree_v - i_v - j_v;
                    let index_v = tri_index(degree_v, i_v, j_v);
                    let value = v_blossom.evaluate(&prepared_v, [i_v, j_v, k_v]);
                    let weight = shift_u * multinomial_v[index_v];
                    let out_index = tri_index(degree, i_u + i_v, j_u + j_v);
                    for (slot, value_component) in result[out_index].iter_mut().zip(value.iter()) {
                        *slot += weight * value_component;
                    }
                }
            }
        }
    }
    for i in 0..=degree {
        for j in 0..=degree - i {
            let k = degree - i - j;
            let index = tri_index(degree, i, j);
            let denominator = binom.multinomial(degree, i, j, k);
            for slot in &mut result[index] {
                *slot /= denominator;
            }
        }
    }
    result
}

/// A homogeneous triangular Bernstein patch over one parameter triangle.
struct TriPatch {
    vertices: [(f64, f64); 3],
    degree: usize,
    net: Vec<[f64; 4]>,
    low: [f64; 3],
    high: [f64; 3],
}

impl TriPatch {
    fn new(
        vertices: [(f64, f64); 3],
        degree: usize,
        net: Vec<[f64; 4]>,
    ) -> Result<Self, ShapeError> {
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for control in &net {
            let weight = control[3];
            if !(weight.is_finite() && weight > 0.0) {
                return Err(ShapeError::NotFinite);
            }
            let point = [
                control[0] / weight,
                control[1] / weight,
                control[2] / weight,
            ];
            if !point.iter().all(|value| value.is_finite()) {
                return Err(ShapeError::NotFinite);
            }
            for axis in 0..3 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        Ok(Self {
            vertices,
            degree,
            net,
            low,
            high,
        })
    }

    fn permute(&self, order: [usize; 3]) -> Result<Self, ShapeError> {
        let degree = self.degree;
        let mut net = vec![[0.0; 4]; tri_len(degree)];
        for i in 0..=degree {
            for j in 0..=degree - i {
                let k = degree - i - j;
                let mut old = [0_usize; 3];
                old[order[0]] += i;
                old[order[1]] += j;
                old[order[2]] += k;
                let source = tri_index(degree, old[0], old[1]);
                let target = tri_index(degree, i, j);
                net[target] = self.net[source];
            }
        }
        Self::new(
            [
                self.vertices[order[0]],
                self.vertices[order[1]],
                self.vertices[order[2]],
            ],
            degree,
            net,
        )
    }

    fn split_longest(&self, binom: &Binomials) -> Option<(Self, Self)> {
        let edge_length = |a: usize, b: usize| -> f64 {
            let dx = self.vertices[a].0 - self.vertices[b].0;
            let dy = self.vertices[a].1 - self.vertices[b].1;
            dx * dx + dy * dy
        };
        let lengths = [
            (edge_length(1, 2), 1, 2, 0),
            (edge_length(2, 0), 2, 0, 1),
            (edge_length(0, 1), 0, 1, 2),
        ];
        let &(_, a, b, opposite) = lengths
            .iter()
            .max_by(|left, right| left.0.total_cmp(&right.0))?;
        let parent = self.permute([opposite, a, b]).ok()?;
        let degree = parent.degree;
        let mut first_net = vec![[0.0; 4]; tri_len(degree)];
        let mut second_net = vec![[0.0; 4]; tri_len(degree)];
        for i in 0..=degree {
            for j in 0..=degree - i {
                let k = degree - i - j;
                let mut first = [0.0; 4];
                for c in 0..=k {
                    let weight = binom.half_choose(k, c);
                    if weight == 0.0 {
                        continue;
                    }
                    let point = parent.net[tri_index(degree, i, j + c)];
                    for component in 0..4 {
                        first[component] += weight * point[component];
                    }
                }
                let mut second = [0.0; 4];
                for c in 0..=j {
                    let weight = binom.half_choose(j, c);
                    if weight == 0.0 {
                        continue;
                    }
                    let point = parent.net[tri_index(degree, i, c)];
                    for component in 0..4 {
                        second[component] += weight * point[component];
                    }
                }
                let index = tri_index(degree, i, j);
                first_net[index] = first;
                second_net[index] = second;
            }
        }
        let v0 = parent.vertices[0];
        let v1 = parent.vertices[1];
        let v2 = parent.vertices[2];
        let mid = (0.5 * (v1.0 + v2.0), 0.5 * (v1.1 + v2.1));
        let first = Self::new([v0, v1, mid], degree, first_net).ok()?;
        let second = Self::new([v0, mid, v2], degree, second_net).ok()?;
        Some((first, second))
    }
}

/// The knot spans of a B-spline surface, refined to Bezier form.
fn raw_patches(surface: &BSplineSurface) -> Result<Vec<RawPatch>, ShapeError> {
    let (degree_u, degree_v) = surface.degrees();
    let poles = surface.poles();
    let weights = surface.weights();
    let mut grid: ControlNet = Vec::with_capacity(poles.len());
    for (i, row) in poles.iter().enumerate() {
        let mut out_row = Vec::with_capacity(row.len());
        for (j, &point) in row.iter().enumerate() {
            let weight = match weights {
                Some(rows) => rows[i][j],
                None => 1.0,
            };
            out_row.push([point.x * weight, point.y * weight, point.z * weight, weight]);
        }
        grid.push(out_row);
    }
    let mut knots_u = surface.expanded_knots_u().to_vec();
    let mut knots_v = surface.expanded_knots_v().to_vec();
    grid = refine_grid(grid, &mut knots_u, degree_u, true);
    grid = refine_grid(grid, &mut knots_v, degree_v, false);

    let poles_u = grid.len();
    let poles_v = grid[0].len();
    let mut spans_u = Vec::new();
    for span in degree_u..poles_u {
        if knots_u[span + 1] > knots_u[span] {
            spans_u.push(span);
        }
    }
    let mut spans_v = Vec::new();
    for span in degree_v..poles_v {
        if knots_v[span + 1] > knots_v[span] {
            spans_v.push(span);
        }
    }
    let mut out = Vec::with_capacity(spans_u.len() * spans_v.len());
    for &span_u in &spans_u {
        for &span_v in &spans_v {
            let mut net = Vec::with_capacity(degree_u + 1);
            for i in 0..=degree_u {
                let row = span_u - degree_u + i;
                let mut out_row = Vec::with_capacity(degree_v + 1);
                for j in 0..=degree_v {
                    let column = span_v - degree_v + j;
                    out_row.push(grid[row][column]);
                }
                net.push(out_row);
            }
            out.push(RawPatch {
                u0: knots_u[span_u],
                u1: knots_u[span_u + 1],
                v0: knots_v[span_v],
                v1: knots_v[span_v + 1],
                net,
            });
        }
    }
    Ok(out)
}

/// Insert one knot into each curve of a control grid along one direction.
fn insert_knot(
    grid: ControlNet,
    knots: &mut Vec<f64>,
    degree: usize,
    along_u: bool,
    t: f64,
) -> ControlNet {
    let count = if along_u { grid.len() } else { grid[0].len() };
    let other = if along_u { grid[0].len() } else { grid.len() };
    let mut k = 0_usize;
    for (index, &knot) in knots.iter().enumerate() {
        if knot <= t {
            k = index;
        }
    }
    let mut out = if along_u {
        vec![vec![[0.0; 4]; other]; count + 1]
    } else {
        vec![vec![[0.0; 4]; count + 1]; other]
    };
    let fetch = |source: &ControlNet, index: usize, lane: usize| -> [f64; 4] {
        if along_u {
            source[index][lane]
        } else {
            source[lane][index]
        }
    };
    let store = |target: &mut ControlNet, index: usize, lane: usize, point: [f64; 4]| {
        if along_u {
            target[index][lane] = point;
        } else {
            target[lane][index] = point;
        }
    };
    for i in 0..=count {
        for lane in 0..other {
            let point = if i + degree <= k {
                fetch(&grid, i, lane)
            } else if i > k {
                fetch(&grid, i - 1, lane)
            } else {
                let denominator = knots[i + degree] - knots[i];
                let alpha = if denominator == 0.0 {
                    0.0
                } else {
                    (t - knots[i]) / denominator
                };
                let before = fetch(&grid, i - 1, lane);
                if alpha == 0.0 || i >= count {
                    before
                } else {
                    let after = fetch(&grid, i, lane);
                    std::array::from_fn(|component| {
                        alpha * after[component] + (1.0 - alpha) * before[component]
                    })
                }
            };
            store(&mut out, i, lane, point);
        }
    }
    knots.insert(k + 1, t);
    out
}

/// Raise every knot's multiplicity so each span is a Bezier segment.
fn refine_grid(
    mut grid: ControlNet,
    knots: &mut Vec<f64>,
    degree: usize,
    along_u: bool,
) -> ControlNet {
    let poles = if along_u { grid.len() } else { grid[0].len() };
    let start = knots[degree];
    let end = knots[poles];
    let mut values: Vec<f64> = Vec::new();
    for &knot in knots.iter() {
        if knot < start || knot > end {
            continue;
        }
        if values.iter().all(|&seen| seen != knot) {
            values.push(knot);
        }
    }
    for value in values {
        let target = if value == start || value == end {
            degree + 1
        } else {
            degree
        };
        loop {
            let present = knots.iter().filter(|&&knot| knot == value).count();
            if present >= target {
                break;
            }
            grid = insert_knot(grid, knots, degree, along_u, value);
        }
    }
    grid
}

/// Clip a Bezier patch to a rectangle in parameter space.
fn clip_patch(patch: &RawPatch, bounds: (f64, f64, f64, f64)) -> Option<RawPatch> {
    let u0 = patch.u0.max(bounds.0);
    let u1 = patch.u1.min(bounds.1);
    let v0 = patch.v0.max(bounds.2);
    let v1 = patch.v1.min(bounds.3);
    if !(u1 > u0 && v1 > v0) {
        return None;
    }
    let mut net = patch.net.clone();
    let left_u = patch.u0;
    let mut right_u = patch.u1;
    if u1 < right_u {
        let t = (u1 - left_u) / (right_u - left_u);
        let (left, _) = split_net_u(&net, t);
        net = left;
        right_u = u1;
    }
    if u0 > left_u {
        let t = (u0 - left_u) / (right_u - left_u);
        let (_, right) = split_net_u(&net, t);
        net = right;
    }
    let low_v = patch.v0;
    let mut high_v = patch.v1;
    if v1 < high_v {
        let t = (v1 - low_v) / (high_v - low_v);
        let (left, _) = split_net_v(&net, t);
        net = left;
        high_v = v1;
    }
    if v0 > low_v {
        let t = (v0 - low_v) / (high_v - low_v);
        let (_, right) = split_net_v(&net, t);
        net = right;
    }
    Some(RawPatch {
        u0,
        u1,
        v0,
        v1,
        net,
    })
}

/// One entry of the refinement queue.
struct Queued {
    key: f64,
    patch: Patch,
}

impl PartialEq for Queued {
    fn eq(&self, other: &Self) -> bool {
        self.key.total_cmp(&other.key) == Ordering::Equal
    }
}

impl Eq for Queued {}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key.total_cmp(&other.key)
    }
}

struct Extremes {
    low: [f64; 3],
    high: [f64; 3],
    params_low: [(f64, f64); 3],
    params_high: [(f64, f64); 3],
    observed: bool,
}

impl Extremes {
    fn new() -> Self {
        Self {
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
            params_low: [(0.0, 0.0); 3],
            params_high: [(0.0, 0.0); 3],
            observed: false,
        }
    }

    fn observe(&mut self, u: f64, v: f64, point: Vec3) -> Result<(), ShapeError> {
        let values = [point.x, point.y, point.z];
        for axis in 0..3 {
            let value = values[axis];
            if !value.is_finite() {
                return Err(ShapeError::NotFinite);
            }
            if value < self.low[axis] {
                self.low[axis] = value;
                self.params_low[axis] = (u, v);
            }
            if value > self.high[axis] {
                self.high[axis] = value;
                self.params_high[axis] = (u, v);
            }
        }
        self.observed = true;
        Ok(())
    }
}

/// Whether `(x, y)` lies inside a closed polygon given without a repeated point.
fn polygon_contains(ring: &[(f64, f64)], x: f64, y: f64) -> bool {
    let count = ring.len();
    if count < 3 {
        return false;
    }
    let mut inside = false;
    for index in 0..count {
        let (x0, y0) = ring[index];
        let (x1, y1) = ring[(index + 1) % count];
        if (y0 > y) != (y1 > y) {
            let crossing = x0 + (y - y0) * (x1 - x0) / (y1 - y0);
            if x < crossing {
                inside = !inside;
            }
        }
    }
    inside
}

/// Clip a line segment to an axis-aligned rectangle, returning the parameter
/// interval in `[0, 1]` that lies inside it.
fn clip_segment_to_rect(
    a: (f64, f64),
    b: (f64, f64),
    rect: (f64, f64, f64, f64),
) -> Option<(f64, f64)> {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let mut low = 0.0_f64;
    let mut high = 1.0_f64;
    for (p, q) in [
        (-dx, a.0 - rect.0),
        (dx, rect.1 - a.0),
        (-dy, a.1 - rect.2),
        (dy, rect.3 - a.1),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            if t > high {
                return None;
            }
            low = low.max(t);
        } else {
            if t < low {
                return None;
            }
            high = high.min(t);
        }
    }
    (low <= high).then_some((low, high))
}

fn rect_corners(rect: (f64, f64, f64, f64)) -> [(f64, f64); 4] {
    [
        (rect.0, rect.2),
        (rect.1, rect.2),
        (rect.1, rect.3),
        (rect.0, rect.3),
    ]
}

fn rect_scale(rect: (f64, f64, f64, f64)) -> f64 {
    rect.0
        .abs()
        .max(rect.1.abs())
        .max(rect.2.abs())
        .max(rect.3.abs())
}

fn expand_rect(rect: (f64, f64, f64, f64), pad: f64) -> (f64, f64, f64, f64) {
    (rect.0 - pad, rect.1 + pad, rect.2 - pad, rect.3 + pad)
}

/// True when a segment touches the rectangle at any point.
fn segment_hits_rect(a: (f64, f64), b: (f64, f64), rect: (f64, f64, f64, f64)) -> bool {
    clip_segment_to_rect(a, b, rect).is_some()
}

/// True when the whole rectangle is outside a simple polygon, with no corner
/// inside and no polygon edge touching it.
fn rect_fully_outside_polygon(ring: &[(f64, f64)], rect: (f64, f64, f64, f64)) -> bool {
    if ring.len() < 3 {
        return true;
    }
    if rect_corners(rect)
        .into_iter()
        .any(|(x, y)| polygon_contains(ring, x, y))
    {
        return false;
    }
    for index in 0..ring.len() {
        let a = ring[index];
        let b = ring[(index + 1) % ring.len()];
        if segment_hits_rect(a, b, rect) {
            return false;
        }
    }
    true
}

/// True when the whole rectangle lies inside a simple polygon, with every
/// corner inside and no polygon edge crossing or touching it.
fn rect_fully_inside_polygon(ring: &[(f64, f64)], rect: (f64, f64, f64, f64)) -> bool {
    if ring.len() < 3 {
        return false;
    }
    if !rect_corners(rect)
        .into_iter()
        .all(|(x, y)| polygon_contains(ring, x, y))
    {
        return false;
    }
    for index in 0..ring.len() {
        let a = ring[index];
        let b = ring[(index + 1) % ring.len()];
        if segment_hits_rect(a, b, rect) {
            return false;
        }
    }
    true
}

/// Whether any kept point of the face can lie in the parameter rectangle.
///
/// Rectangular, whole and plane-only domains have already been clipped to the
/// face's chart. A trimmed face keeps the part of its outer loop outside the
/// holes; a complementary face keeps the whole chart outside the loops.
fn rectangle_may_intersect_face(face: &Face, rect: (f64, f64, f64, f64)) -> bool {
    match &face.domain {
        FaceDomain::Whole
        | FaceDomain::Rectangle { .. }
        | FaceDomain::Disk { .. }
        | FaceDomain::Annulus { .. }
        | FaceDomain::Polygon { .. } => true,
        FaceDomain::Trimmed { loops } => {
            let Some(outer) = loops.first() else {
                return false;
            };
            let pad = 1e-12 * (1.0 + rect_scale(rect));
            let grown = expand_rect(rect, pad);
            if rect_fully_outside_polygon(outer, grown) {
                return false;
            }
            !loops[1..]
                .iter()
                .any(|hole| rect_fully_inside_polygon(hole, grown))
        }
        FaceDomain::Complement { loops } => {
            let pad = 1e-12 * (1.0 + rect_scale(rect));
            let grown = expand_rect(rect, pad);
            !loops
                .iter()
                .any(|hole| rect_fully_inside_polygon(hole, grown))
        }
    }
}

fn sample_patch(
    surface: &BSplineSurface,
    face: &Face,
    patch: &Patch,
    extremes: &mut Extremes,
) -> Result<(), ShapeError> {
    let fractions = [0.0, 0.5, 1.0];
    for &fu in &fractions {
        let u = patch.u0 + (patch.u1 - patch.u0) * fu;
        for &fv in &fractions {
            let v = patch.v0 + (patch.v1 - patch.v0) * fv;
            if face_domain_contains(face, u, v) {
                let point = surface.point(u, v)?;
                extremes.observe(u, v, point)?;
            }
        }
    }
    let loops = match &face.domain {
        FaceDomain::Trimmed { loops } | FaceDomain::Complement { loops } => loops.as_slice(),
        _ => return Ok(()),
    };
    let rect = (patch.u0, patch.u1, patch.v0, patch.v1);
    for ring in loops {
        if ring.len() < 2 {
            continue;
        }
        for index in 0..ring.len() {
            let a = ring[index];
            let b = ring[(index + 1) % ring.len()];
            let Some((first, last)) = clip_segment_to_rect(a, b, rect) else {
                continue;
            };
            for t in [first, 0.5 * (first + last), last] {
                let u = a.0 + (b.0 - a.0) * t;
                let v = a.1 + (b.1 - a.1) * t;
                if face_domain_contains(face, u, v) {
                    let point = surface.point(u, v)?;
                    extremes.observe(u, v, point)?;
                }
            }
        }
    }
    Ok(())
}

fn potential(patch: &Patch, extremes: &Extremes) -> f64 {
    let mut best = 0.0_f64;
    for axis in 0..3 {
        best = best.max(patch.high[axis] - extremes.high[axis]);
        best = best.max(extremes.low[axis] - patch.low[axis]);
    }
    best
}

/// Split a patch in one direction and report the worst gap above the current
/// extremes that its kept children still have. When a coordinate is constant
/// along one parameter direction, splitting that way leaves the gap unchanged;
/// the search must split the other way instead of doubling every patch.
fn candidate_split(
    face: &Face,
    extremes: &Extremes,
    patch: &Patch,
    along_u: bool,
) -> Option<(f64, (Patch, Patch))> {
    let (first, second) = patch.split(along_u)?;
    let mut worst = f64::NEG_INFINITY;
    for child in [&first, &second] {
        let bounds = (child.u0, child.u1, child.v0, child.v1);
        if !rectangle_may_intersect_face(face, bounds) {
            continue;
        }
        worst = worst.max(potential(child, extremes));
    }
    Some((worst, (first, second)))
}

/// Clip a convex polygon to an axis-aligned parameter rectangle.
fn clip_polygon_to_rect(
    mut polygon: Vec<(f64, f64)>,
    rect: (f64, f64, f64, f64),
) -> Vec<(f64, f64)> {
    let planes = [
        (0_usize, rect.0, true),
        (0, rect.1, false),
        (1, rect.2, true),
        (1, rect.3, false),
    ];
    for (axis, bound, keep_greater) in planes {
        if polygon.is_empty() {
            break;
        }
        let mut next = Vec::with_capacity(polygon.len() + 2);
        let mut previous = polygon[polygon.len() - 1];
        let mut prev_value = if axis == 0 { previous.0 } else { previous.1 };
        let mut prev_inside = if keep_greater {
            prev_value >= bound
        } else {
            prev_value <= bound
        };
        for current in polygon {
            let current_value = if axis == 0 { current.0 } else { current.1 };
            let current_inside = if keep_greater {
                current_value >= bound
            } else {
                current_value <= bound
            };
            if current_inside != prev_inside {
                let denominator = current_value - prev_value;
                let fraction = if denominator == 0.0 {
                    0.0
                } else {
                    ((bound - prev_value) / denominator).clamp(0.0, 1.0)
                };
                let mut crossing = (
                    previous.0 + fraction * (current.0 - previous.0),
                    previous.1 + fraction * (current.1 - previous.1),
                );
                if axis == 0 {
                    crossing.0 = bound;
                } else {
                    crossing.1 = bound;
                }
                next.push(crossing);
            }
            if current_inside {
                next.push(current);
            }
            previous = current;
            prev_value = current_value;
            prev_inside = current_inside;
        }
        polygon = next;
    }
    polygon
}

fn polygon_signed_area(points: &[(f64, f64)]) -> f64 {
    let count = points.len();
    if count < 3 {
        return 0.0;
    }
    let mut sum = 0.0;
    for index in 0..count {
        let a = points[index];
        let b = points[(index + 1) % count];
        sum += a.0 * b.1 - b.0 * a.1;
    }
    0.5 * sum
}

fn clean_loop(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for &point in points {
        let duplicate = out.last().is_some_and(|last| {
            let scale = 1.0
                + last
                    .0
                    .abs()
                    .max(last.1.abs())
                    .max(point.0.abs())
                    .max(point.1.abs());
            let tolerance = 1e-14 * scale;
            (last.0 - point.0).abs() <= tolerance && (last.1 - point.1).abs() <= tolerance
        });
        if !duplicate {
            out.push(point);
        }
    }
    if out.len() > 1 {
        let first = out[0];
        let last = out[out.len() - 1];
        if first.0 == last.0 && first.1 == last.1 {
            out.pop();
        }
    }
    out
}

/// Orient a trimmed face's loops for `triangulate_region`: outer loop
/// counter-clockwise and holes clockwise.
fn oriented_trimmed_loops(loops: &[Vec<(f64, f64)>]) -> Option<Vec<Vec<(f64, f64)>>> {
    let outer = loops.first()?;
    let mut outer = clean_loop(outer);
    if outer.len() < 3 {
        return None;
    }
    if polygon_signed_area(&outer) < 0.0 {
        outer.reverse();
    }
    if polygon_signed_area(&outer) == 0.0 {
        return None;
    }
    let mut out = vec![outer];
    for hole in loops.iter().skip(1) {
        let mut clean = clean_loop(hole);
        if clean.len() < 3 {
            continue;
        }
        let area = polygon_signed_area(&clean);
        if area == 0.0 {
            continue;
        }
        if area > 0.0 {
            clean.reverse();
        }
        out.push(clean);
    }
    Some(out)
}

/// Triangulate the parameter region a non-rectangular face domain selects.
fn domain_triangles(face: &Face, rect: (f64, f64, f64, f64)) -> Option<Vec<[(f64, f64); 3]>> {
    match &face.domain {
        FaceDomain::Trimmed { loops } => {
            let loops = oriented_trimmed_loops(loops)?;
            crate::region::triangulate_region(&loops)
        }
        FaceDomain::Complement { loops } => {
            let outer = vec![
                (rect.0, rect.2),
                (rect.1, rect.2),
                (rect.1, rect.3),
                (rect.0, rect.3),
            ];
            let mut all = vec![outer];
            for hole in loops {
                let mut clean = clean_loop(hole);
                if clean.len() < 3 {
                    continue;
                }
                let area = polygon_signed_area(&clean);
                if area == 0.0 {
                    continue;
                }
                if area > 0.0 {
                    clean.reverse();
                }
                all.push(clean);
            }
            crate::region::triangulate_region(&all)
        }
        FaceDomain::Polygon { points } => crate::mass::triangulate_polygon(points),
        _ => None,
    }
}

/// Build the triangular Bernstein patches covering the intersection of the
/// domain triangles with the surface's knot spans.
fn triangular_patches(
    surface: &BSplineSurface,
    raw: &[RawPatch],
    triangles: &[[(f64, f64); 3]],
    binom: &Binomials,
) -> Result<Vec<TriPatch>, ShapeError> {
    let mut patches = Vec::new();
    for raw_patch in raw {
        let rect = (raw_patch.u0, raw_patch.u1, raw_patch.v0, raw_patch.v1);
        for triangle in triangles {
            let clipped = clip_polygon_to_rect(triangle.to_vec(), rect);
            if clipped.len() < 3 {
                continue;
            }
            for index in 1..clipped.len() - 1 {
                let a = clipped[0];
                let b = clipped[index];
                let c = clipped[index + 1];
                let area2 = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
                if !area2.is_finite() || area2 == 0.0 {
                    continue;
                }
                let mut local = [(0.0, 0.0); 3];
                for (slot, point) in [a, b, c].into_iter().enumerate() {
                    local[slot] = (
                        ((point.0 - raw_patch.u0) / (raw_patch.u1 - raw_patch.u0)).clamp(0.0, 1.0),
                        ((point.1 - raw_patch.v0) / (raw_patch.v1 - raw_patch.v0)).clamp(0.0, 1.0),
                    );
                }
                let degree = surface.degrees().0 + surface.degrees().1;
                let net = triangular_control_net(&raw_patch.net, local, binom);
                patches.push(TriPatch::new([a, b, c], degree, net)?);
            }
        }
    }
    Ok(patches)
}

fn sample_tri_patch(
    surface: &BSplineSurface,
    face: &Face,
    patch: &TriPatch,
    extremes: &mut Extremes,
) -> Result<(), ShapeError> {
    for i in 0..=3 {
        for j in 0..=3 - i {
            let k = 3 - i - j;
            let u = (i as f64 * patch.vertices[0].0
                + j as f64 * patch.vertices[1].0
                + k as f64 * patch.vertices[2].0)
                / 3.0;
            let v = (i as f64 * patch.vertices[0].1
                + j as f64 * patch.vertices[1].1
                + k as f64 * patch.vertices[2].1)
                / 3.0;
            if face_domain_contains(face, u, v) {
                let point = surface.point(u, v)?;
                extremes.observe(u, v, point)?;
            }
        }
    }
    Ok(())
}

fn tri_potential(patch: &TriPatch, extremes: &Extremes) -> f64 {
    let mut best = 0.0_f64;
    for axis in 0..3 {
        best = best.max(patch.high[axis] - extremes.high[axis]);
        best = best.max(extremes.low[axis] - patch.low[axis]);
    }
    best
}

/// The extreme parameters of a coordinate over a domain with polygonal or
/// curved trim boundaries. The domain is triangulated first, so every patch
/// lies wholly inside the kept region and its convex hull never includes
/// surface from across a trim edge.
fn triangular_extremes(
    surface: &BSplineSurface,
    face: &Face,
    rect: (f64, f64, f64, f64),
    raw: &[RawPatch],
    triangles: &[[(f64, f64); 3]],
    binom: &Binomials,
) -> Result<Option<Extremes>, ShapeError> {
    let patches = triangular_patches(surface, raw, triangles, binom)?;
    if patches.is_empty() {
        return Ok(None);
    }
    let mut extremes = Extremes::new();
    let mut coord_scale = 0.0_f64;
    let mut span_scale = 0.0_f64;
    let mut fallback_low = [f64::INFINITY; 3];
    let mut fallback_high = [f64::NEG_INFINITY; 3];
    for patch in &patches {
        sample_tri_patch(surface, face, patch, &mut extremes)?;
        for axis in 0..3 {
            coord_scale = coord_scale
                .max(patch.low[axis].abs())
                .max(patch.high[axis].abs());
            fallback_low[axis] = fallback_low[axis].min(patch.low[axis]);
            fallback_high[axis] = fallback_high[axis].max(patch.high[axis]);
        }
    }
    for axis in 0..3 {
        span_scale = span_scale.max(fallback_high[axis] - fallback_low[axis]);
    }
    let pad = 1e-13 * coord_scale.max(1.0) + 5e-13 * span_scale.max(1.0);
    let tolerance = 1e-13 * coord_scale.max(1.0) + 1e-13 * span_scale.max(1.0);
    if !extremes.observed {
        return Ok(Some(Extremes {
            low: fallback_low.map(|value| value - pad),
            high: fallback_high.map(|value| value + pad),
            params_low: [(rect.0, rect.2); 3],
            params_high: [(rect.0, rect.2); 3],
            observed: false,
        }));
    }

    let mut queue: BinaryHeap<queued_tri::QueuedTri> = BinaryHeap::new();
    for patch in patches {
        let key = tri_potential(&patch, &extremes);
        queue.push(queued_tri::QueuedTri { key, patch });
    }
    let mut residual = 0.0_f64;
    let mut split_count = 0_usize;
    const SPLIT_LIMIT: usize = 50_000;
    while let Some(item) = queue.pop() {
        let still = tri_potential(&item.patch, &extremes);
        if still <= tolerance {
            continue;
        }
        if split_count >= SPLIT_LIMIT {
            return Ok(Some(Extremes {
                low: fallback_low.map(|value| value - pad),
                high: fallback_high.map(|value| value + pad),
                params_low: extremes.params_low,
                params_high: extremes.params_high,
                observed: true,
            }));
        }
        split_count += 1;
        let Some((first, second)) = item.patch.split_longest(binom) else {
            residual = residual.max(still);
            continue;
        };
        for child in [first, second] {
            sample_tri_patch(surface, face, &child, &mut extremes)?;
            let key = tri_potential(&child, &extremes);
            if key > tolerance {
                queue.push(queued_tri::QueuedTri { key, patch: child });
            }
        }
    }
    let slack = tolerance + pad + residual;
    let mut refined = extremes;
    for axis in 0..3 {
        for (maximize, params, best) in [
            (true, refined.params_high[axis], refined.high[axis]),
            (false, refined.params_low[axis], refined.low[axis]),
        ] {
            if let Some((u, v, value)) =
                refine_stationary(surface, face, rect, params.0, params.1, axis, maximize)
            {
                if maximize && value > best {
                    refined.high[axis] = value;
                    refined.params_high[axis] = (u, v);
                } else if !maximize && value < best {
                    refined.low[axis] = value;
                    refined.params_low[axis] = (u, v);
                }
            }
        }
    }
    for axis in 0..3 {
        refined.high[axis] += slack;
        refined.low[axis] -= slack;
    }
    Ok(Some(refined))
}

mod queued_tri {
    use super::TriPatch;
    use std::cmp::Ordering;

    pub(super) struct QueuedTri {
        pub(super) key: f64,
        pub(super) patch: TriPatch,
    }

    impl PartialEq for QueuedTri {
        fn eq(&self, other: &Self) -> bool {
            self.key.total_cmp(&other.key) == Ordering::Equal
        }
    }

    impl Eq for QueuedTri {}

    impl PartialOrd for QueuedTri {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }

    impl Ord for QueuedTri {
        fn cmp(&self, other: &Self) -> Ordering {
            self.key.total_cmp(&other.key)
        }
    }
}

/// Exact extremes of a non-rational bilinear patch over a rectangle. On each
/// knot span the surface is bilinear in the parameters, so every coordinate
/// reaches its extremes at a grid point of the expanded knots clipped to the
/// rectangle. This avoids the tolerance padding of the adaptive subdivision,
/// which would loosen a face box by more than tiny features allow.
fn bilinear_rect_extremes(
    surface: &BSplineSurface,
    rect: (f64, f64, f64, f64),
) -> Result<Option<Extremes>, ShapeError> {
    let grid = |knots: &[f64], low: f64, high: f64| -> Vec<f64> {
        let mut values = vec![low];
        for &knot in knots {
            if knot > low && knot < high {
                let value = knot;
                let distinct = match values.last() {
                    Some(&last) => (value - last).abs() > 1e-12 * (1.0 + value.abs()),
                    None => true,
                };
                if distinct {
                    values.push(value);
                }
            }
        }
        values.push(high);
        values
    };
    let us = grid(surface.expanded_knots_u(), rect.0, rect.1);
    let vs = grid(surface.expanded_knots_v(), rect.2, rect.3);
    if us.len().saturating_mul(vs.len()) > 100_000 {
        return Ok(None);
    }
    let mut extremes = Extremes::new();
    for &u in &us {
        for &v in &vs {
            let point = surface.point(u, v)?;
            extremes.observe(u, v, point)?;
        }
    }
    Ok(Some(extremes))
}

/// The extreme parameters of a coordinate over the face's parameter domain.
fn rectangular_extremes(
    surface: &BSplineSurface,
    face: &Face,
    rect: (f64, f64, f64, f64),
) -> Result<Option<Extremes>, ShapeError> {
    let raw = raw_patches(surface)?;
    let mut patches = Vec::new();
    for raw_patch in &raw {
        if let Some(clipped) = clip_patch(raw_patch, rect) {
            let bounds = (clipped.u0, clipped.u1, clipped.v0, clipped.v1);
            if rectangle_may_intersect_face(face, bounds) {
                patches.push(Patch::new(bounds, clipped.net)?);
            }
        }
    }
    if patches.is_empty() {
        return Ok(None);
    }
    let mut extremes = Extremes::new();
    for patch in &patches {
        sample_patch(surface, face, patch, &mut extremes)?;
    }
    let mut coord_scale = 0.0_f64;
    let mut span_scale = 0.0_f64;
    let mut fallback_low = [f64::INFINITY; 3];
    let mut fallback_high = [f64::NEG_INFINITY; 3];
    for patch in &patches {
        for axis in 0..3 {
            coord_scale = coord_scale
                .max(patch.low[axis].abs())
                .max(patch.high[axis].abs());
            fallback_low[axis] = fallback_low[axis].min(patch.low[axis]);
            fallback_high[axis] = fallback_high[axis].max(patch.high[axis]);
        }
    }
    for axis in 0..3 {
        span_scale = span_scale.max(fallback_high[axis] - fallback_low[axis]);
    }
    let pad = 1e-13 * coord_scale.max(1.0) + 5e-13 * span_scale.max(1.0);
    let tolerance = 1e-13 * coord_scale.max(1.0) + 1e-13 * span_scale.max(1.0);
    if !extremes.observed {
        return Ok(Some(Extremes {
            low: fallback_low.map(|value| value - pad),
            high: fallback_high.map(|value| value + pad),
            params_low: [(rect.0, rect.2); 3],
            params_high: [(rect.0, rect.2); 3],
            observed: false,
        }));
    }

    let mut queue: BinaryHeap<Queued> = BinaryHeap::new();
    for patch in patches {
        let key = potential(&patch, &extremes);
        queue.push(Queued { key, patch });
    }
    let mut residual = 0.0_f64;
    let mut split_count = 0_usize;
    const SPLIT_LIMIT: usize = 50_000;
    while let Some(item) = queue.pop() {
        let still = potential(&item.patch, &extremes);
        if still <= tolerance {
            continue;
        }
        if split_count >= SPLIT_LIMIT {
            return Ok(Some(Extremes {
                low: fallback_low.map(|value| value - pad),
                high: fallback_high.map(|value| value + pad),
                params_low: extremes.params_low,
                params_high: extremes.params_high,
                observed: true,
            }));
        }
        split_count += 1;
        let children = match (
            candidate_split(face, &extremes, &item.patch, true),
            candidate_split(face, &extremes, &item.patch, false),
        ) {
            (Some((score_u, children_u)), Some((score_v, children_v))) => {
                let prefer_u = if score_u < score_v {
                    true
                } else if score_v < score_u {
                    false
                } else {
                    item.patch.width_u >= item.patch.width_v
                };
                if prefer_u { children_u } else { children_v }
            }
            (Some((_, children)), None) | (None, Some((_, children))) => children,
            (None, None) => {
                residual = residual.max(still);
                continue;
            }
        };
        let (first, second) = children;
        for child in [first, second] {
            let bounds = (child.u0, child.u1, child.v0, child.v1);
            if !rectangle_may_intersect_face(face, bounds) {
                continue;
            }
            sample_patch(surface, face, &child, &mut extremes)?;
            let key = potential(&child, &extremes);
            if key > tolerance {
                queue.push(Queued { key, patch: child });
            }
        }
    }
    let slack = tolerance + pad + residual;
    let mut refined = extremes;
    for axis in 0..3 {
        for (maximize, params, best) in [
            (true, refined.params_high[axis], refined.high[axis]),
            (false, refined.params_low[axis], refined.low[axis]),
        ] {
            if let Some((u, v, value)) =
                refine_stationary(surface, face, rect, params.0, params.1, axis, maximize)
            {
                let idx = axis;
                if maximize && value > best {
                    refined.high[idx] = value;
                    refined.params_high[idx] = (u, v);
                } else if !maximize && value < best {
                    refined.low[idx] = value;
                    refined.params_low[idx] = (u, v);
                }
            }
        }
    }
    for axis in 0..3 {
        refined.high[axis] += slack;
        refined.low[axis] -= slack;
    }
    Ok(Some(refined))
}

/// Polish a nearby stationary point of one coordinate to machine precision.
fn refine_stationary(
    surface: &BSplineSurface,
    face: &Face,
    rect: (f64, f64, f64, f64),
    start_u: f64,
    start_v: f64,
    axis: usize,
    maximize: bool,
) -> Option<(f64, f64, f64)> {
    let sign = if maximize { 1.0 } else { -1.0 };
    let component = |point: Vec3| match axis {
        0 => point.x,
        1 => point.y,
        _ => point.z,
    };
    if !face_domain_contains(face, start_u, start_v) {
        return None;
    }
    let mut u = start_u;
    let mut v = start_v;
    let initial = surface.point(u, v).ok()?;
    let mut best_value = sign * component(initial);
    let mut best_u = u;
    let mut best_v = v;
    let width = (rect.1 - rect.0).abs().max(1e-300);
    let height = (rect.3 - rect.2).abs().max(1e-300);
    for _ in 0..12 {
        let d = surface.derivatives(u, v).ok()?;
        let gu = sign * component(d.du);
        let gv = sign * component(d.dv);
        let huu = sign * component(d.duu);
        let huv = sign * component(d.duv);
        let hvv = sign * component(d.dvv);
        let det = huu * hvv - huv * huv;
        let scale = (huu * hvv).abs() + huv * huv;
        if det.abs() <= 1e-16 * scale.max(1e-300) {
            break;
        }
        let du = -(hvv * gu - huv * gv) / det;
        let dv = -(-huv * gu + huu * gv) / det;
        if !du.is_finite() || !dv.is_finite() {
            break;
        }
        if du.abs() > 0.25 * width || dv.abs() > 0.25 * height {
            break;
        }
        let next_u = u + du;
        let next_v = v + dv;
        if next_u < rect.0
            || next_u > rect.1
            || next_v < rect.2
            || next_v > rect.3
            || !next_u.is_finite()
            || !next_v.is_finite()
            || !face_domain_contains(face, next_u, next_v)
        {
            break;
        }
        let point = surface.point(next_u, next_v).ok()?;
        let value = sign * component(point);
        if !value.is_finite() || value < best_value {
            break;
        }
        best_value = value;
        best_u = next_u;
        best_v = next_v;
        u = next_u;
        v = next_v;
        if du.abs() <= 1e-15 * width && dv.abs() <= 1e-15 * height {
            break;
        }
    }
    if best_u == start_u && best_v == start_v {
        return None;
    }
    Some((best_u, best_v, sign * best_value))
}

/// The box of one B-spline face's portion of its surface, and the parameter
/// locations of the coordinate extremes.
///
/// Every domain is bounded by adaptive Bezier subdivision restricted to it:
/// rectangular and whole domains over their chart rectangle, trimmed domains
/// over the outer loop outside the holes, and complementary domains over the
/// whole chart outside the removed loops.
pub(crate) fn bspline_face_extremes(face: &Face) -> Result<Option<FaceExtremes>, ShapeError> {
    let FaceSurface::BSpline(surface) = &face.surface else {
        return Ok(None);
    };
    let (u0, u1) = surface.domain_u();
    let (v0, v1) = surface.domain_v();
    let rect = match &face.domain {
        FaceDomain::Whole => (u0, u1, v0, v1),
        FaceDomain::Rectangle {
            u0: fu0,
            u1: fu1,
            v0: fv0,
            v1: fv1,
        } => (
            fu0.max(u0).min(u1),
            fu1.max(u0).min(u1),
            fv0.max(v0).min(v1),
            fv1.max(v0).min(v1),
        ),
        FaceDomain::Trimmed { .. }
        | FaceDomain::Complement { .. }
        | FaceDomain::Disk { .. }
        | FaceDomain::Annulus { .. }
        | FaceDomain::Polygon { .. } => (u0, u1, v0, v1),
    };
    if !(rect.1 > rect.0 && rect.3 > rect.2) {
        return Ok(None);
    }
    if matches!(
        &face.domain,
        FaceDomain::Whole | FaceDomain::Rectangle { .. }
    ) && surface.degrees() == (1, 1)
        && !surface.is_rational()
    {
        if let Some(extremes) = bilinear_rect_extremes(surface, rect)? {
            let low = Vec3::new(extremes.low[0], extremes.low[1], extremes.low[2]);
            let high = Vec3::new(extremes.high[0], extremes.high[1], extremes.high[2]);
            if !low.is_finite() || !high.is_finite() {
                return Err(ShapeError::NotFinite);
            }
            let mut parameters: Vec<(f64, f64)> = Vec::with_capacity(6);
            let span = (rect.1 - rect.0)
                .abs()
                .max((rect.3 - rect.2).abs())
                .max(1.0);
            let dedup = 1e-12 * span;
            for axis in 0..3 {
                for params in [extremes.params_low[axis], extremes.params_high[axis]] {
                    if face_domain_contains(face, params.0, params.1)
                        && parameters.iter().all(|&(u, v)| {
                            (u - params.0).abs() > dedup || (v - params.1).abs() > dedup
                        })
                    {
                        parameters.push(params);
                    }
                }
            }
            return Ok(Some(FaceExtremes {
                bounds: ExtremesOut { low, high },
                parameters,
            }));
        }
    }
    let extremes = match &face.domain {
        FaceDomain::Trimmed { .. } | FaceDomain::Complement { .. } | FaceDomain::Polygon { .. } => {
            let triangles = domain_triangles(face, rect);
            let triangular = match triangles {
                Some(triangles) if !triangles.is_empty() => {
                    let raw = raw_patches(surface)?;
                    let (degree_u, degree_v) = surface.degrees();
                    let binom = Binomials::new(degree_u + degree_v);
                    triangular_extremes(surface, face, rect, &raw, &triangles, &binom)?
                }
                _ => None,
            };
            match triangular {
                Some(extremes) => Some(extremes),
                None => rectangular_extremes(surface, face, rect)?,
            }
        }
        _ => rectangular_extremes(surface, face, rect)?,
    };
    let Some(extremes) = extremes else {
        return Ok(None);
    };
    let low = Vec3::new(extremes.low[0], extremes.low[1], extremes.low[2]);
    let high = Vec3::new(extremes.high[0], extremes.high[1], extremes.high[2]);
    if !low.is_finite() || !high.is_finite() {
        return Err(ShapeError::NotFinite);
    }
    let mut parameters: Vec<(f64, f64)> = Vec::with_capacity(6);
    if extremes.observed {
        let span = (rect.1 - rect.0)
            .abs()
            .max((rect.3 - rect.2).abs())
            .max(1.0);
        let dedup = 1e-12 * span;
        for axis in 0..3 {
            for params in [extremes.params_low[axis], extremes.params_high[axis]] {
                if face_domain_contains(face, params.0, params.1)
                    && parameters
                        .iter()
                        .all(|&(u, v)| (u - params.0).abs() > dedup || (v - params.1).abs() > dedup)
                {
                    parameters.push(params);
                }
            }
        }
    }
    Ok(Some(FaceExtremes {
        bounds: ExtremesOut { low, high },
        parameters,
    }))
}

pub(crate) struct ExtremesOut {
    pub(crate) low: Vec3,
    pub(crate) high: Vec3,
}

pub(crate) struct FaceExtremes {
    pub(crate) bounds: ExtremesOut,
    pub(crate) parameters: Vec<(f64, f64)>,
}

/// Parameters where a B-spline face reaches its box extremes, for the mesher
/// to put a vertex on every extreme.
pub fn bspline_extreme_parameters(face: &Face) -> Vec<(f64, f64)> {
    match bspline_face_extremes(face) {
        Ok(Some(extremes)) => extremes.parameters,
        _ => Vec::new(),
    }
}
