//! The involute profile of a spur gear, as a planar outline.
//!
//! The outline is generated in a local 2D frame: X along the first tooth's
//! centre line, Y across it. The caller maps it to world coordinates with a
//! `Frame`. Tip and root lands are circular arcs, so the extruded gear has
//! exact cylindrical tip and root surfaces; the involute flanks are chords
//! sampled at uniform radius steps ([`FLANK_CHORDS`] chords per flank), the
//! same discretisation the FreeCAD references in the gear evidence use.
//!
//! This is a standard full-depth involute gear with no profile shift: pitch
//! radius `r_p = m z / 2`, base radius `r_b = r_p cos(alpha)`, addendum
//! `r_a = r_p + m`, dedendum `r_f = r_p - 1.25 m`, tooth width at the pitch
//! circle `pi m / 2`. The root is the root circle; there is no trochoidal
//! fillet, so the root corner is sharp.
//!
//! Derivation of the flank. Parameterise an involute of the base circle by
//! `t = tan(phi)`, where `phi` is the pressure angle at radius `r`:
//!
//! ```text
//! r(t) = r_b sqrt(1 + t^2),   inv(t) = tan(phi) - phi = t - atan(t).
//! ```
//!
//! Unwinding the string from a base point turns the radius through `inv(t)`.
//! A tooth centred on angle 0 has half angular thickness `pi / (2 z)` at the
//! pitch circle (`t = tan(alpha)`): the tooth thickness decreases toward the
//! tip, so the right flank has polar angle
//!
//! ```text
//! theta(t) = theta_0 - inv(t),   theta_0 = pi / (2 z) + inv(tan(alpha)),
//! ```
//!
//! and the left flank is `-theta(t)`. At the pitch circle
//! `theta = pi / (2 z) + inv(tan(alpha)) - inv(tan(alpha)) = pi / (2 z)`;
//! at the tip `theta` is smaller. The sign matters: adding `inv(t)` instead
//! makes the half-angle grow with radius, widening the tooth toward the tip
//! instead of narrowing it. When the root circle lies outside the base circle
//! (roughly 42 teeth or more at 20 degrees) the flank starts on the root
//! circle itself at `t_start = sqrt((r_f / r_b)^2 - 1)`; otherwise it starts
//! at the base circle `t_start = 0`, with a radial line from the root circle
//! to the base circle. The tip is at `t_tip = sqrt((r_a / r_b)^2 - 1)`.
//!
//! Licensed under GNU LGPL 2.1 (see LICENSE_LGPL_21.txt).

use std::f64::consts::{PI, TAU};
use std::ops::Range;

use kern_math::Frame;

/// Number of chords on each involute flank.
///
/// The FreeCAD reference outline (`tools/fc2.py` in the worker 6 evidence)
/// samples each flank at 200 equal radius steps from `max(r_b, r_f)` to
/// `r_a`; matching that sampling keeps the built profile, its mass
/// properties and its STEP round trip equal to the reference within 1e-6 of
/// the volume, area and inertia. Both tips and root arcs stay exact circles.
pub(crate) const FLANK_CHORDS: usize = 200;

/// The largest tooth count this profile generator accepts. Beyond this the
/// outline has more corners than the current mesher handles comfortably.
pub(crate) const MAX_TEETH: u32 = 200;

/// A point in the gear's local profile plane, in millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Point2 {
    /// Along the first tooth's centre line.
    pub x: f64,
    /// Across it.
    pub y: f64,
}

impl Point2 {
    fn polar(radius: f64, angle: f64) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self {
            x: radius * cos,
            y: radius * sin,
        }
    }
}

/// A closed outline: corners in order, and for each corner the point the
/// segment leaving it passes through when that segment is a circular arc.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Profile {
    /// The corners, counter-clockwise in the local plane.
    pub corners: Vec<Point2>,
    /// `arcs[i]` is the through point for the segment from corner `i` to the
    /// next corner (wrapping around), or `None` for a straight segment.
    pub arcs: Vec<Option<Point2>>,
    /// The exact area of the true involute profile, in mm^2, independent of
    /// the chord approximation.
    pub area: f64,
    /// Runs of consecutive straight segments that the prism builder should
    /// emit as one degree-1 B-spline edge and ruled wall face each: the two
    /// flank polylines of every tooth (with the radial root-to-base piece
    /// when the root is inside the base circle). The stored profile still
    /// holds every corner, so membership tests stay exact.
    pub chains: Vec<Range<usize>>,
}

/// The dimensions shared by the full outline and one tooth.
#[derive(Debug, Clone, Copy)]
struct Shape {
    teeth: f64,
    base: f64,
    tip: f64,
    root: f64,
    /// The tooth half-angle at the base circle, `pi/(2 teeth) + inv(alpha)`.
    theta0: f64,
    /// The involute parameter where the flank starts (0 at the base circle).
    t_start: f64,
    /// The flank angle where the flank starts.
    theta_start: f64,
    /// The involute parameter at the tip circle.
    t_tip: f64,
    /// The flank angle at the tip circle.
    theta_tip: f64,
}

impl Shape {
    fn new(module: f64, teeth: u32, pressure_angle_deg: f64) -> Result<Self, String> {
        if !module.is_finite() || module <= 0.0 {
            return Err(format!(
                "the gear module is {module}; it must be a finite positive length in mm"
            ));
        }
        if teeth < 4 {
            return Err(format!(
                "the gear has {teeth} teeth; at least 4 are needed for a usable involute profile"
            ));
        }
        if teeth > MAX_TEETH {
            return Err(format!(
                "the gear has {teeth} teeth; this build accepts at most {MAX_TEETH}. Use a \
                 larger module with fewer teeth, or a `prism` for a special outline"
            ));
        }
        if !pressure_angle_deg.is_finite()
            || pressure_angle_deg <= 0.0
            || pressure_angle_deg >= 45.0
        {
            return Err(format!(
                "the pressure angle is {pressure_angle_deg} degrees; it must be between 0 and 45 \
                 (20 is the usual value)"
            ));
        }
        let pressure = pressure_angle_deg.to_radians();
        let pitch = module * f64::from(teeth) / 2.0;
        let base = pitch * pressure.cos();
        let tip = pitch + module;
        let root = pitch - 1.25 * module;
        if root <= 0.0 {
            return Err(format!(
                "a module {module} gear with {teeth} teeth has a root radius of {root} mm; \
                 the teeth would meet at the centre, so increase the module or the tooth count"
            ));
        }
        let half_pitch = PI / (2.0 * f64::from(teeth));
        let theta0 = half_pitch + involute(pressure.tan());
        let (t_start, theta_start) = if root <= base {
            (0.0, theta0)
        } else {
            let ratio = root / base;
            let t = (ratio * ratio - 1.0).sqrt();
            (t, theta0 - involute(t))
        };
        if theta_start <= 0.0 {
            return Err(format!(
                "a {pressure_angle_deg} degree pressure angle leaves a root tooth half-angle of \
                 {theta_start} rad at {teeth} teeth; the involute flanks would cross the tooth \
                 centre line before the root circle. Increase the pressure angle or the tooth \
                 count"
            ));
        }
        let ratio = tip / base;
        let t_tip = (ratio * ratio - 1.0).sqrt();
        let theta_tip = theta0 - involute(t_tip);
        let half_step = PI / f64::from(teeth);
        if theta_tip <= 0.0 {
            return Err(format!(
                "at {teeth} teeth and module {module} the teeth are pointed: the flank half-angle \
                 {theta_tip} rad closes to zero before the tip circle. Increase the tooth count \
                 or reduce the pressure angle"
            ));
        }
        if theta_start >= half_step {
            return Err(format!(
                "at {teeth} teeth and module {module} the root circle is too wide for the tooth \
                 spaces; the profile has no root land. Increase the pressure angle"
            ));
        }
        Ok(Self {
            teeth: f64::from(teeth),
            base,
            tip,
            root,
            theta0,
            t_start,
            theta_start,
            t_tip,
            theta_tip,
        })
    }

    /// A point on the left (`right == false`) or right flank at involute
    /// parameter `t`, with the tooth centred on `centre`.
    fn flank(&self, centre: f64, t: f64, right: bool) -> Point2 {
        let radius = self.base * (1.0 + t * t).sqrt();
        let angle = self.theta0 - involute(t);
        Point2::polar(radius, centre + if right { angle } else { -angle })
    }

    /// The exact area of the full outline, by Green's theorem.
    ///
    /// The boundary runs counter-clockwise, so `A = 1/2 ∮ r^2 d(theta)`.
    /// Each of the `N` tip arcs sweeps `2 theta_tip`, contributing
    /// `N tip^2 theta_tip`. The root arcs together sweep
    /// `2 pi - 2 N theta_start`, contributing
    /// `pi root^2 - N root^2 theta_start`. On a flank
    /// `r^2 = base^2 (1 + t^2)` and `d(theta)/dt = -t^2 / (1 + t^2)` on the
    /// right flank; the boundary traverses that flank from `t_tip` down to
    /// `t_start`, so `r^2 d(theta) = base^2 t^2 dt` with the traversal
    /// flipping both signs. The left flank is its mirror and gives the same
    /// positive integral. Each flank therefore contributes
    /// `base^2 (t_tip^3 - t_start^3) / 3`, and the `2 N` flanks contribute
    /// `N base^2 (t_tip^3 - t_start^3) / 3` to the half-integral.
    ///
    /// ```text
    /// A = pi root^2 - N root^2 theta_start
    ///     + N (tip^2 theta_tip + base^2 (t_tip^3 - t_start^3) / 3).
    /// ```
    ///
    /// The radial segment from the root circle to the base circle when
    /// `root < base` has constant `theta`, so it adds nothing.
    fn area(&self) -> f64 {
        PI * self.root * self.root - self.teeth * self.root * self.root * self.theta_start
            + self.teeth
                * (self.tip * self.tip * self.theta_tip
                    + self.base * self.base * (self.t_tip.powi(3) - self.t_start.powi(3)) / 3.0)
    }
}

/// `inv(t) = tan(phi) - phi` for an involute parameter `t = tan(phi)`.
fn involute(t: f64) -> f64 {
    t - t.atan()
}

/// The involute parameters from the start of the flank to the tip at uniform
/// radius steps, matching the FreeCAD reference outline.
fn flank_parameters(t_start: f64, t_tip: f64, base: f64) -> Vec<f64> {
    let r_start = base * (1.0 + t_start * t_start).sqrt();
    let r_tip = base * (1.0 + t_tip * t_tip).sqrt();
    (0..=FLANK_CHORDS)
        .map(|index| {
            let radius = r_start + (r_tip - r_start) * index as f64 / FLANK_CHORDS as f64;
            let ratio = radius / base;
            (ratio * ratio - 1.0).max(0.0).sqrt()
        })
        .collect()
}

/// The full outline: every tooth, with root lands between them.
pub(crate) fn full_profile(
    module: f64,
    teeth: u32,
    pressure_angle_deg: f64,
) -> Result<Profile, String> {
    let shape = Shape::new(module, teeth, pressure_angle_deg)?;
    let step = TAU / shape.teeth;
    let samples = flank_parameters(shape.t_start, shape.t_tip, shape.base);
    let mut corners = Vec::new();
    let mut arcs = Vec::new();
    let mut chains = Vec::with_capacity(2 * teeth as usize);
    let radial = usize::from(shape.t_start == 0.0);

    for index in 0..teeth {
        let centre = f64::from(index) * step;
        let root_start = corners.len();
        if index > 0 {
            // The segment from the previous tooth's right root to this
            // tooth's left root is the root land between the two teeth.
            if let Some(arc) = arcs.last_mut() {
                *arc = Some(Point2::polar(shape.root, centre - step / 2.0));
            }
        }
        corners.push(Point2::polar(shape.root, centre - shape.theta_start));
        arcs.push(None);

        if shape.t_start == 0.0 {
            // Below the base circle the simplified flank is a radial line.
            corners.push(Point2::polar(shape.base, centre - shape.theta0));
            arcs.push(None);
        }

        // Left flank from the start of the involute to the tip.
        for &t in samples.iter().skip(1) {
            corners.push(shape.flank(centre, t, false));
            arcs.push(None);
        }

        // Tip land from the left tip to the right tip.
        if let Some(arc) = arcs.last_mut() {
            *arc = Some(Point2::polar(shape.tip, centre));
        }
        corners.push(shape.flank(centre, shape.t_tip, true));
        arcs.push(None);

        // Right flank back down to the start of the involute.
        for &t in samples.iter().rev().skip(1) {
            corners.push(shape.flank(centre, t, true));
            arcs.push(None);
        }
        if shape.t_start == 0.0 {
            corners.push(Point2::polar(shape.root, centre + shape.theta0));
            arcs.push(None);
        }

        // Every segment of the left flank (radial piece included, when there
        // is one) lies on one straight polyline, and so does the right flank.
        // The left chain ends at the left tip corner, whose leaving segment is
        // the tip arc; the right chain starts at the right tip corner and runs
        // down to the root corner, whose leaving segment is the root land.
        let left_start = root_start;
        let left_end = left_start + FLANK_CHORDS + radial;
        let right_start = left_end + 1;
        let right_end = right_start + FLANK_CHORDS + radial;
        chains.push(left_start..left_end);
        chains.push(right_start..right_end);
    }

    // Close the outline with the root land between the last tooth and the
    // first; it is the segment leaving the last right root.
    if let Some(arc) = arcs.last_mut() {
        *arc = Some(Point2::polar(shape.root, -step / 2.0));
    }
    debug_assert_eq!(corners.len(), arcs.len());
    let area = shape.area();
    Ok(Profile {
        corners,
        arcs,
        area,
        chains,
    })
}

pub(crate) fn check(
    module: f64,
    teeth: u32,
    pressure_angle_deg: f64,
    thickness: f64,
    bore: Option<f64>,
) -> Result<(), String> {
    let shape = Shape::new(module, teeth, pressure_angle_deg)?;
    if !thickness.is_finite() || thickness <= 0.0 {
        return Err(format!(
            "the gear thickness is {thickness} mm; it must be a finite positive length along \
             the axis"
        ));
    }
    if let Some(diameter) = bore {
        if !diameter.is_finite() || diameter <= 0.0 {
            return Err(format!(
                "the gear bore is {diameter} mm; give a positive diameter, or omit 'bore' for \
                 a solid gear"
            ));
        }
        if diameter >= 2.0 * shape.root {
            return Err(format!(
                "the gear bore is {diameter} mm across, but the root circle is only {:.3} mm \
                 across. A larger bore would cut through the root and leave the teeth \
                 disconnected, so use a smaller bore",
                2.0 * shape.root
            ));
        }
    }
    Ok(())
}

/// A clockwise circular hole of `radius`, centred on the local origin. The
/// two half-circle arcs keep the hole exact when the gear prism is built.
pub(crate) fn bore_profile(radius: f64) -> Result<Profile, String> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(format!(
            "the bore radius is {radius} mm; it must be a finite positive length"
        ));
    }
    Ok(Profile {
        corners: vec![Point2 { x: radius, y: 0.0 }, Point2 { x: -radius, y: 0.0 }],
        arcs: vec![
            Some(Point2 { x: 0.0, y: -radius }),
            Some(Point2 { x: 0.0, y: radius }),
        ],
        area: PI * radius * radius,
        chains: Vec::new(),
    })
}

/// The exact area of the full involute outline, in mm^2.
#[cfg(test)]
pub(crate) fn analytic_area(
    module: f64,
    teeth: u32,
    pressure_angle_deg: f64,
) -> Result<f64, String> {
    Ok(Shape::new(module, teeth, pressure_angle_deg)?.area())
}

/// Put a profile in world coordinates: the local plane is mapped through
/// `frame`, and the outline is extruded along the frame's Z by `height`.
pub(crate) fn place(profile: &Profile, frame: &Frame) -> (Vec<[f64; 3]>, Vec<Option<[f64; 3]>>) {
    let point = |p: Point2| {
        let world = frame.point(p.x, p.y, 0.0);
        [world.x, world.y, world.z]
    };
    let corners = profile.corners.iter().map(|p| point(*p)).collect();
    let arcs = profile.arcs.iter().map(|arc| arc.map(point)).collect();
    (corners, arcs)
}

/// The area of the outline as built, treating each arc as the exact circular
/// arc through its three points. This is what the extruded solid encloses in
/// the plane, before any bore is cut.
#[cfg(test)]
pub(crate) fn outline_area(profile: &Profile) -> f64 {
    let mut total = 0.0;
    let count = profile.corners.len();
    for index in 0..count {
        let a = profile.corners[index];
        let b = profile.corners[(index + 1) % count];
        total += match profile.arcs[index] {
            None => 0.5 * (a.x * b.y - a.y * b.x),
            Some(mid) => 0.5 * arc_cross(a, mid, b),
        };
    }
    total
}

/// The Green's-theorem contribution of the circular arc from `a` through `m`
/// to `b`: the cross product integral, `2 * (sector area + triangle terms)`.
#[cfg(test)]
fn arc_cross(a: Point2, m: Point2, b: Point2) -> f64 {
    let (centre, radius) = circumcentre(a, m, b);
    let angle = |p: Point2| (p.y - centre.y).atan2(p.x - centre.x);
    let start = angle(a);
    let end = angle(b);
    let mid = angle(m);
    let sweep = |from: f64, to: f64| {
        let mut delta = (to - from).rem_euclid(TAU);
        if delta > PI {
            delta -= TAU;
        }
        delta
    };
    let total_angle = sweep(start, mid) + sweep(mid, end);
    // Integral of x dy - y dx along an arc centred at `centre`:
    // centre x (b - a) - centre y (b.x - a.x) + r^2 * sweep.
    centre.x * (b.y - a.y) - centre.y * (b.x - a.x) + radius * radius * total_angle
}

#[cfg(test)]
fn circumcentre(a: Point2, m: Point2, b: Point2) -> (Point2, f64) {
    let ax = a.x;
    let ay = a.y;
    let bx = b.x - ax;
    let by = b.y - ay;
    let mx = m.x - ax;
    let my = m.y - ay;
    let det = 2.0 * (mx * by - my * bx);
    let m2 = mx * mx + my * my;
    let b2 = bx * bx + by * by;
    let cx = (by * m2 - my * b2) / det;
    let cy = (mx * b2 - bx * m2) / det;
    (
        Point2 {
            x: ax + cx,
            y: ay + cy,
        },
        cx.hypot(cy),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn the_outline_area_matches_the_closed_form_within_the_chord_error() {
        for (module, teeth, angle) in [
            (2.0, 24, 20.0),
            (1.0, 12, 20.0),
            (3.0, 40, 25.0),
            (5.0, 60, 20.0),
        ] {
            let profile = full_profile(module, teeth, angle).unwrap();
            let built = outline_area(&profile);
            let closed = analytic_area(module, teeth, angle).unwrap();
            let relative = (built - closed).abs() / closed;
            assert!(
                relative <= 3e-3,
                "{teeth} teeth, module {module}: outline {built}, closed form {closed}, \
                 relative {relative}"
            );
        }
    }

    #[test]
    fn a_higher_resolution_outline_approaches_the_closed_form() {
        let closed = analytic_area(2.0, 24, 20.0).unwrap();
        let built = outline_area(&full_profile(2.0, 24, 20.0).unwrap());
        assert!(
            built <= closed,
            "the involute flank bows outside its chord, so chords cut inside the tooth and \
             the built area must not exceed the closed form: built {built}, closed {closed}"
        );
        assert!((closed - built) / closed < 2e-3);
    }

    #[test]
    fn every_flank_chord_stays_within_the_tolerance() {
        for (module, teeth, angle) in [(2.0, 24, 20.0), (1.0, 12, 20.0), (5.0, 60, 25.0)] {
            let shape = Shape::new(module, teeth, angle).unwrap();
            let samples = flank_parameters(shape.t_start, shape.t_tip, shape.base);
            for window in samples.windows(2) {
                let (t0, t1) = (window[0], window[1]);
                let p0 = shape.flank(0.0, t0, true);
                let p1 = shape.flank(0.0, t1, true);
                for step in 1..20 {
                    let t = t0 + (t1 - t0) * f64::from(step) / 20.0;
                    let exact = shape.flank(0.0, t, true);
                    let chord = Point2 {
                        x: p0.x + (p1.x - p0.x) * (t - t0) / (t1 - t0),
                        y: p0.y + (p1.y - p0.y) * (t - t0) / (t1 - t0),
                    };
                    let error = ((exact.x - chord.x).powi(2) + (exact.y - chord.y).powi(2)).sqrt();
                    assert!(
                        error <= 0.005,
                        "{teeth} teeth, module {module}: a flank chord strays {error} mm"
                    );
                }
            }
        }
    }

    #[test]
    fn a_high_tooth_count_starts_the_flank_above_the_base_circle() {
        let shape = Shape::new(5.0, 60, 20.0).unwrap();
        assert!(shape.root > shape.base);
        assert!(shape.t_start > 0.0);
        assert!(shape.theta_start < shape.theta0);
        let profile = full_profile(5.0, 60, 20.0).unwrap();
        assert!(outline_area(&profile) < analytic_area(5.0, 60, 20.0).unwrap() * 1.01);
    }

    /// Closed-form exact area of the involute outline written directly from
    /// the standard gear equations, without `Shape` or `analytic_area`: with
    /// `theta = pi/(2N) + inv(alpha) - inv(t)` and `r = r_b sqrt(1 + t^2)`,
    /// Green's theorem around one tooth and one root land, times N, gives
    /// `A = pi r_f^2 - N r_f^2 theta_s + N (r_a^2 theta_t + r_b^2 (t_t^3 - t_s^3) / 3)`.
    fn independent_involute_area(module: f64, teeth: u32, angle_deg: f64) -> f64 {
        let n = f64::from(teeth);
        let alpha = angle_deg.to_radians();
        let inv = |phi: f64| phi.tan() - phi;
        let pitch = module * n / 2.0;
        let base = pitch * alpha.cos();
        let tip = pitch + module;
        let root = pitch - 1.25 * module;
        let theta0 = PI / (2.0 * n) + inv(alpha);
        let t_start = if root <= base {
            0.0
        } else {
            ((root / base).powi(2) - 1.0).sqrt()
        };
        let t_tip = ((tip / base).powi(2) - 1.0).sqrt();
        let theta_start = theta0 - (t_start - t_start.atan());
        let theta_tip = theta0 - (t_tip - t_tip.atan());
        PI * root * root - n * root * root * theta_start
            + n * (tip * tip * theta_tip + base * base * (t_tip.powi(3) - t_start.powi(3)) / 3.0)
    }

    #[test]
    fn the_involute_area_matches_the_independent_closed_form_and_narrows_to_the_tip() {
        for (module, teeth, angle) in [
            (3.0, 8, 20.0),
            (1.0, 4, 20.0),
            (2.0, 24, 20.0),
            (1.5, 40, 25.0),
            (5.0, 60, 20.0),
        ] {
            let expected = independent_involute_area(module, teeth, angle);
            let analytic = analytic_area(module, teeth, angle).unwrap();
            let relative = (analytic - expected).abs() / expected;
            assert!(
                relative <= 1e-12,
                "{teeth} teeth, module {module}, {angle} deg: analytic {analytic}, \
                 independent {expected}, relative {relative}"
            );
            let profile = full_profile(module, teeth, angle).unwrap();
            let built = outline_area(&profile);
            let relative = (built - expected).abs() / expected;
            assert!(
                relative <= 3e-3,
                "{teeth} teeth, module {module}: chord outline {built}, independent \
                 {expected}, relative {relative}"
            );
            // At the pitch circle the tooth half-angle is pi/(2N); it must
            // shrink toward the tip, not grow.
            let shape = Shape::new(module, teeth, angle).unwrap();
            let pitch_t = angle.to_radians().tan();
            let pitch_point = shape.flank(0.0, pitch_t, true);
            let pitch_angle = pitch_point.y.atan2(pitch_point.x);
            let half_pitch = PI / (2.0 * f64::from(teeth));
            assert!(
                (pitch_angle - half_pitch).abs() <= 1e-12,
                "{teeth} teeth, module {module}: pitch half-angle {pitch_angle} vs {half_pitch}"
            );
            assert!(
                shape.theta_tip < half_pitch,
                "{teeth} teeth, module {module}: tip half-angle {} must be below the pitch \
                 half-angle {half_pitch}",
                shape.theta_tip
            );
        }
    }

    #[test]
    fn a_bore_profile_is_an_exact_clockwise_circle() {
        let radius = 3.0;
        let profile = bore_profile(radius).unwrap();
        for point in profile.corners.iter().chain(profile.arcs.iter().flatten()) {
            let r = point.x.hypot(point.y);
            assert!((r - radius).abs() < 1e-12, "point at radius {r}");
        }
        let area = outline_area(&profile);
        assert!(area < 0.0, "a hole winds clockwise, got area {area}");
        assert!(
            (-area - PI * radius * radius).abs() < 1e-12,
            "circle area {} against {}",
            -area,
            PI * radius * radius
        );
    }

    #[test]
    fn no_profile_has_two_corners_at_the_same_point() {
        for (module, teeth, angle) in [(4.0, 4, 20.0), (2.0, 20, 20.0), (5.0, 60, 20.0)] {
            let profile = full_profile(module, teeth, angle).unwrap();
            let count = profile.corners.len();
            for index in 0..count {
                let a = profile.corners[index];
                let b = profile.corners[(index + 1) % count];
                let distance = (a.x - b.x).hypot(a.y - b.y);
                assert!(
                    distance > 1e-9,
                    "{teeth} teeth, module {module}: the profile repeats a corner at \
                     segment {index}: {a:?} then {b:?}"
                );
            }
        }
    }
}
