//! Laying out and drawing the four views.

use kern_math::Vec3;

use crate::canvas::{Canvas, Color, SCALE, text_width};
use crate::{Scene, Stroke, corner, number};

const CELL_W: usize = 640;
const CELL_H: usize = 520;
const HEADER: usize = 58;
/// Room around a flat view for its label and dimension lines.
const LEFT: f64 = 78.0;
const RIGHT: f64 = 38.0;
const TOP: f64 = 48.0;
const BOTTOM: f64 = 72.0;

const INK: Color = [28, 30, 34];
const TANGENT: Color = [105, 118, 135];
const HIDDEN: Color = [135, 142, 152];
const DIMENSION: Color = [178, 52, 28];
const LABEL: Color = [70, 76, 86];
const FRAME: Color = [214, 218, 224];
const PART: [f64; 3] = [150.0, 176.0, 208.0];

/// An orthographic camera over one cell of the picture.
struct Camera {
    /// Screen right, screen up and towards the viewer, as model directions.
    right: Vec3,
    up: Vec3,
    toward: Vec3,
    /// Pixels per mm.
    scale: f64,
    /// Where the model origin lands, in final pixels of the whole picture.
    origin: (f64, f64),
}

impl Camera {
    fn project(&self, p: Vec3) -> (f64, f64) {
        (
            self.origin.0 + p.dot(self.right) * self.scale,
            self.origin.1 - p.dot(self.up) * self.scale,
        )
    }
}

/// One view: its cell, its directions and the axes it measures.
struct View {
    label: &'static str,
    cell: (usize, usize),
    right: Vec3,
    up: Vec3,
    /// Model axes along screen right and screen up; `None` for the isometric.
    axes: Option<(usize, usize)>,
}

fn views() -> [View; 4] {
    let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
    let s2 = 0.5_f64.sqrt();
    let s6 = 6.0_f64.sqrt();
    [
        View {
            label: "TOP   X right, Y up",
            cell: (0, 0),
            right: x,
            up: y,
            axes: Some((0, 1)),
        },
        View {
            label: "ISOMETRIC   FROM +X -Y +Z",
            cell: (1, 0),
            right: Vec3::new(s2, s2, 0.0),
            up: Vec3::new(-1.0 / s6, 1.0 / s6, 2.0 / s6),
            axes: None,
        },
        View {
            label: "FRONT   X right, Z up",
            cell: (0, 1),
            right: x,
            up: z,
            axes: Some((0, 2)),
        },
        View {
            label: "RIGHT   Y right, Z up",
            cell: (1, 1),
            right: y,
            up: z,
            axes: Some((1, 2)),
        },
    ]
}

pub(crate) fn draw(scene: &Scene, name: &str, min: [f64; 3], max: [f64; 3]) -> Canvas {
    let mut canvas = Canvas::new(2 * CELL_W, HEADER + 2 * CELL_H);
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    let centre = (scene.min + scene.max) * 0.5;

    let mut title: String = name.chars().take(40).collect();
    if !title.is_empty() {
        title.push_str("    ");
    }
    title.push_str(&format!(
        "size  X {} x Y {} x Z {} mm",
        number(size[0]),
        number(size[1]),
        number(size[2])
    ));
    canvas.text(14.0, 10.0, &title, INK, false);
    let range = format!("FROM ({}) TO ({})", corner(min), corner(max));
    canvas.text(14.0, 34.0, &range, LABEL, false);

    // The three flat views share one scale, so their sizes compare.
    let room = (CELL_W as f64 - LEFT - RIGHT, CELL_H as f64 - TOP - BOTTOM);
    let mut flat = f64::INFINITY;
    for view in views() {
        if let Some((a, b)) = view.axes {
            flat = flat
                .min(room.0 / size[a].max(1e-9))
                .min(room.1 / size[b].max(1e-9));
        }
    }

    for view in views() {
        let (cx, cy) = (view.cell.0 * CELL_W, HEADER + view.cell.1 * CELL_H);
        canvas.fill(cx, cy, CELL_W, 1, FRAME);
        canvas.fill(cx, cy, 1, CELL_H, FRAME);
        canvas.text(cx as f64 + 14.0, cy as f64 + 12.0, view.label, LABEL, false);

        let toward = view.right.cross(view.up);
        let (scale, middle) = match view.axes {
            Some(_) => (
                flat,
                (
                    cx as f64 + LEFT + room.0 / 2.0,
                    cy as f64 + TOP + room.1 / 2.0,
                ),
            ),
            None => {
                let mut half = (1e-9_f64, 1e-9_f64);
                for t in &scene.triangles {
                    for p in t.p {
                        let q = p - centre;
                        half.0 = half.0.max(q.dot(view.right).abs());
                        half.1 = half.1.max(q.dot(view.up).abs());
                    }
                }
                let fit = ((CELL_W as f64 / 2.0 - 70.0) / half.0)
                    .min((CELL_H as f64 / 2.0 - 70.0) / half.1);
                (
                    fit,
                    (
                        cx as f64 + CELL_W as f64 / 2.0,
                        cy as f64 + CELL_H as f64 / 2.0,
                    ),
                )
            }
        };
        let camera = Camera {
            right: view.right,
            up: view.up,
            toward,
            scale,
            origin: (
                middle.0 - centre.dot(view.right) * scale,
                middle.1 + centre.dot(view.up) * scale,
            ),
        };
        let depth = Depth::of(scene, &camera, &mut canvas, (cx, cy));
        lines(scene, &camera, &depth, &mut canvas, view.axes.is_some());
        match view.axes {
            Some((a, b)) => {
                let half = (size[a] * scale / 2.0, size[b] * scale / 2.0);
                dimensions(&mut canvas, middle, half, size[a], size[b]);
            }
            None => triad(
                &mut canvas,
                &camera,
                (cx as f64 + 62.0, (cy + CELL_H) as f64 - 56.0),
            ),
        }
    }
    canvas
}

/// The depth of the nearest surface at every sample of one cell.
struct Depth {
    left: i64,
    top: i64,
    width: i64,
    height: i64,
    near: Vec<f64>,
}

impl Depth {
    /// Shade the triangles into the canvas and keep their depths.
    fn of(scene: &Scene, camera: &Camera, canvas: &mut Canvas, cell: (usize, usize)) -> Self {
        let s = SCALE as f64;
        let mut depth = Self {
            left: (cell.0 * SCALE) as i64,
            top: (cell.1 * SCALE) as i64,
            width: (CELL_W * SCALE) as i64,
            height: (CELL_H * SCALE) as i64,
            near: vec![f64::NEG_INFINITY; CELL_W * CELL_H * SCALE * SCALE],
        };
        // Light from over the viewer's left shoulder.
        let light = (camera.toward * 0.75 + camera.up * 0.55 - camera.right * 0.4)
            .normalized()
            .unwrap_or(camera.toward);
        for t in &scene.triangles {
            let screen = t.p.map(|p| {
                let (x, y) = camera.project(p);
                (x * s, y * s, p.dot(camera.toward))
            });
            let [a, b, c] = screen;
            let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
            if area.abs() < 1e-12 {
                continue;
            }
            let x0 = (a.0.min(b.0).min(c.0).floor() as i64).max(depth.left);
            let x1 = (a.0.max(b.0).max(c.0).ceil() as i64).min(depth.left + depth.width - 1);
            let y0 = (a.1.min(b.1).min(c.1).floor() as i64).max(depth.top);
            let y1 = (a.1.max(b.1).max(c.1).ceil() as i64).min(depth.top + depth.height - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                    let wa = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / area;
                    let wb = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / area;
                    let wc = 1.0 - wa - wb;
                    if wa < -1e-9 || wb < -1e-9 || wc < -1e-9 {
                        continue;
                    }
                    let z = wa * a.2 + wb * b.2 + wc * c.2;
                    let index = ((y - depth.top) * depth.width + x - depth.left) as usize;
                    if z <= depth.near[index] {
                        continue;
                    }
                    depth.near[index] = z;
                    let blended = t.n[0] * wa + t.n[1] * wb + t.n[2] * wc;
                    let mut normal = blended.normalized().unwrap_or(camera.toward);
                    if normal.dot(camera.toward) < 0.0 {
                        normal = -normal;
                    }
                    let lit =
                        0.42 + 0.50 * normal.dot(light).max(0.0) + 0.20 * normal.dot(camera.toward);
                    let color = PART.map(|base| (base * lit).clamp(0.0, 255.0).round() as u8);
                    canvas.sample(x, y, color);
                }
            }
        }
        depth
    }

    /// Whether a point at depth `z` on sample `(x, y)` can be seen: nothing
    /// around that sample is clearly in front of all of it.
    fn visible(&self, x: i64, y: i64, z: f64, slack: f64) -> bool {
        let reach = 2;
        for dy in [-reach, 0, reach] {
            for dx in [-reach, 0, reach] {
                let (cx, cy) = (x + dx - self.left, y + dy - self.top);
                if cx < 0 || cy < 0 || cx >= self.width || cy >= self.height {
                    return true;
                }
                if self.near[(cy * self.width + cx) as usize] <= z + slack {
                    return true;
                }
            }
        }
        false
    }
}

/// Draw the edges and silhouettes: hidden ones first, dashed, then the
/// visible ones over them.
fn lines(scene: &Scene, camera: &Camera, depth: &Depth, canvas: &mut Canvas, show_hidden: bool) {
    let slack = 2.5 / camera.scale;
    let mut segments: Vec<(Stroke, Vec3, Vec3)> = Vec::new();
    for (stroke, points) in &scene.edges {
        for pair in points.windows(2) {
            segments.push((*stroke, pair[0], pair[1]));
        }
    }
    for t in &scene.triangles {
        if let Some((a, b)) = silhouette(t, camera.toward) {
            segments.push((Stroke::Sharp, a, b));
        }
    }

    let s = SCALE as f64;
    let mut seen: Vec<(Stroke, i64, i64)> = Vec::new();
    let mut hidden: Vec<(i64, i64)> = Vec::new();
    for (stroke, a, b) in segments {
        let (pa, pb) = (camera.project(a), camera.project(b));
        let (za, zb) = (a.dot(camera.toward), b.dot(camera.toward));
        let length = ((pb.0 - pa.0).hypot(pb.1 - pa.1) * s * 1.5).ceil().max(1.0);
        let flat = (pb.0 - pa.0).abs() >= (pb.1 - pa.1).abs();
        for k in 0..=length as usize {
            let f = k as f64 / length;
            let x = ((pa.0 + (pb.0 - pa.0) * f) * s).round() as i64;
            let y = ((pa.1 + (pb.1 - pa.1) * f) * s).round() as i64;
            if depth.visible(x, y, za + (zb - za) * f, slack) {
                seen.push((stroke, x, y));
            } else if show_hidden && stroke == Stroke::Sharp {
                let along = if flat { x } else { y };
                if along.rem_euclid(26) < 15 {
                    hidden.push((x, y));
                }
            }
        }
    }
    for (x, y) in hidden {
        for dy in -1..1 {
            for dx in -1..1 {
                canvas.sample(x + dx, y + dy, HIDDEN);
            }
        }
    }
    for wanted in [Stroke::Tangent, Stroke::Sharp] {
        let (color, low, high) = match wanted {
            Stroke::Tangent => (TANGENT, -1, 1),
            Stroke::Sharp => (INK, -1, 2),
        };
        for &(stroke, x, y) in &seen {
            if stroke != wanted {
                continue;
            }
            for dy in low..high {
                for dx in low..high {
                    canvas.sample(x + dx, y + dy, color);
                }
            }
        }
    }
}

/// Where a curved surface turns away from the viewer inside this triangle.
fn silhouette(t: &crate::tess::Triangle, toward: Vec3) -> Option<(Vec3, Vec3)> {
    if !t.curved {
        return None;
    }
    let facing = t.n.map(|n| {
        let value = n.dot(toward);
        // A wall seen exactly edge on must not flicker on rounding.
        if value.abs() < 1e-9 { 0.0 } else { value }
    });
    let mut ends = Vec::with_capacity(2);
    for (i, j) in [(0, 1), (1, 2), (2, 0)] {
        if (facing[i] < 0.0) != (facing[j] < 0.0) {
            let f = facing[i] / (facing[i] - facing[j]);
            ends.push(t.p[i] + (t.p[j] - t.p[i]) * f);
        }
    }
    match ends.as_slice() {
        [a, b] => Some((*a, *b)),
        _ => None,
    }
}

/// The overall width under the part and the overall height at its left.
fn dimensions(canvas: &mut Canvas, middle: (f64, f64), half: (f64, f64), width: f64, height: f64) {
    let (left, right) = (middle.0 - half.0, middle.0 + half.0);
    let (top, bottom) = (middle.1 - half.1, middle.1 + half.1);

    let y = bottom + 30.0;
    canvas.line((left, bottom + 6.0), (left, y + 7.0), DIMENSION);
    canvas.line((right, bottom + 6.0), (right, y + 7.0), DIMENSION);
    let inside = right - left >= 26.0;
    if inside {
        canvas.line((left, y), (right, y), DIMENSION);
        canvas.arrow((left, y), (-1.0, 0.0), DIMENSION);
        canvas.arrow((right, y), (1.0, 0.0), DIMENSION);
    } else {
        canvas.line((left - 22.0, y), (right + 22.0, y), DIMENSION);
        canvas.arrow((left, y), (1.0, 0.0), DIMENSION);
        canvas.arrow((right, y), (-1.0, 0.0), DIMENSION);
    }
    let text = format!("{} mm", number(width));
    canvas.text(
        middle.0 - text_width(&text) / 2.0,
        y + 11.0,
        &text,
        DIMENSION,
        false,
    );

    let x = left - 30.0;
    canvas.line((left - 6.0, top), (x - 7.0, top), DIMENSION);
    canvas.line((left - 6.0, bottom), (x - 7.0, bottom), DIMENSION);
    if bottom - top >= 26.0 {
        canvas.line((x, top), (x, bottom), DIMENSION);
        canvas.arrow((x, top), (0.0, -1.0), DIMENSION);
        canvas.arrow((x, bottom), (0.0, 1.0), DIMENSION);
    } else {
        canvas.line((x, top - 22.0), (x, bottom + 22.0), DIMENSION);
        canvas.arrow((x, top), (0.0, 1.0), DIMENSION);
        canvas.arrow((x, bottom), (0.0, -1.0), DIMENSION);
    }
    let text = format!("{} mm", number(height));
    canvas.text(
        x - 25.0,
        middle.1 + text_width(&text) / 2.0,
        &text,
        DIMENSION,
        true,
    );
}

/// The three model axes as the isometric camera sees them.
fn triad(canvas: &mut Canvas, camera: &Camera, at: (f64, f64)) {
    let axes: [(Vec3, &str, Color); 3] = [
        (Vec3::X, "X", [205, 45, 40]),
        (Vec3::Y, "Y", [30, 145, 55]),
        (Vec3::Z, "Z", [40, 85, 210]),
    ];
    for (axis, name, color) in axes {
        let dir = (axis.dot(camera.right), -axis.dot(camera.up));
        let tip = (at.0 + dir.0 * 38.0, at.1 + dir.1 * 38.0);
        canvas.line(at, tip, color);
        let size = dir.0.hypot(dir.1).max(1e-9);
        let unit = (dir.0 / size, dir.1 / size);
        canvas.arrow(tip, unit, color);
        canvas.text(
            tip.0 + unit.0 * 11.0 - 5.0,
            tip.1 + unit.1 * 11.0 - 7.0,
            name,
            color,
            false,
        );
    }
}
