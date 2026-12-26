//! Shapes of motion paths: ready-made presets, a drawn line simplified to curves, and bending
//! one segment by a handle. Pure geometry; commands and the editor's canvas call it.

use crate::{MotionPath, Point};
use serde::{Deserialize, Serialize};

/// The curve controls of a path: one entry per segment, `None` for a straight one.
pub type MotionControls = Vec<Option<[Point; 2]>>;

/// A path's shape: its anchors and its curve controls.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MotionShape {
    pub points: Vec<Point>,
    pub controls: MotionControls,
}

/// Width and height a preset takes unless told otherwise, in slide pixels.
pub const MOTION_PRESET_SIZE: f32 = 200.0;
/// Smallest and largest preset size, in slide pixels.
pub const MOTION_PRESET_SIZE_RANGE: (f32, f32) = (1.0, 10_000.0);
/// Most anchors a motion path may have.
pub const MOTION_MAX_POINTS: usize = 100;
/// Furthest a motion path's point or control may be from the origin.
const COORD_LIMIT: f32 = 100_000.0;
/// Distance of a quarter circle's controls from its ends, for radius 1.
const QUARTER: f32 = 0.552_284_8;

/// A ready-made motion path. Every one starts at `{0, 0}`, so it is meant for a `relative` path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionPreset {
    /// Straight to the right.
    Line,
    /// Half a circle over the top, ending to the right.
    Arc,
    /// Right, then down round a corner.
    Turn,
    /// Clockwise from the top, back to the start.
    Circle,
    Square,
    Triangle,
    Star,
    /// A loop on the right, then one on the left, through the start.
    FigureEight,
    /// Two waves to the right.
    Wave,
    /// Three turns outwards from the start.
    Spiral,
}

fn pt(x: f32, y: f32) -> Point {
    Point { x, y }
}

/// Collects a path segment by segment.
struct Pen {
    shape: MotionShape,
}

impl Pen {
    fn new() -> Self {
        Self {
            shape: MotionShape {
                points: vec![pt(0.0, 0.0)],
                controls: Vec::new(),
            },
        }
    }

    fn line(mut self, x: f32, y: f32) -> Self {
        self.shape.points.push(pt(x, y));
        self.shape.controls.push(None);
        self
    }

    fn curve(mut self, c0: (f32, f32), c1: (f32, f32), end: (f32, f32)) -> Self {
        self.shape.points.push(pt(end.0, end.1));
        self.shape
            .controls
            .push(Some([pt(c0.0, c0.1), pt(c1.0, c1.1)]));
        self
    }

    fn done(self) -> MotionShape {
        self.shape.tidy()
    }
}

impl MotionShape {
    /// No controls at all when every segment is straight.
    fn tidy(mut self) -> Self {
        if self.controls.iter().all(Option::is_none) {
            self.controls.clear();
        }
        self
    }
}

impl MotionPreset {
    /// Every preset, in menu order.
    pub const ALL: [Self; 10] = [
        Self::Line,
        Self::Arc,
        Self::Turn,
        Self::Circle,
        Self::Square,
        Self::Triangle,
        Self::Star,
        Self::FigureEight,
        Self::Wave,
        Self::Spiral,
    ];

    /// Plain English name, the menu label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Arc => "Arc",
            Self::Turn => "Turn",
            Self::Circle => "Circle",
            Self::Square => "Square",
            Self::Triangle => "Triangle",
            Self::Star => "Star",
            Self::FigureEight => "Figure eight",
            Self::Wave => "Wave",
            Self::Spiral => "Spiral",
        }
    }

    /// The preset's anchors and controls, `size` pixels across (clamped to
    /// [`MOTION_PRESET_SIZE_RANGE`]; a non-finite size is the default).
    #[must_use]
    pub fn shape(self, size: f32) -> MotionShape {
        let s = if size.is_finite() {
            size.clamp(MOTION_PRESET_SIZE_RANGE.0, MOTION_PRESET_SIZE_RANGE.1)
        } else {
            MOTION_PRESET_SIZE
        };
        let r = s / 2.0;
        let k = r * QUARTER;
        match self {
            Self::Line => Pen::new().line(s, 0.0).done(),
            Self::Arc => Pen::new()
                .curve((0.0, -k), (r - k, -r), (r, -r))
                .curve((r + k, -r), (s, -k), (s, 0.0))
                .done(),
            Self::Turn => Pen::new()
                .line(r, 0.0)
                .curve((r + k, 0.0), (s, r - k), (s, r))
                .line(s, s)
                .done(),
            Self::Circle => Pen::new()
                .curve((k, 0.0), (r, r - k), (r, r))
                .curve((r, r + k), (k, s), (0.0, s))
                .curve((-k, s), (-r, r + k), (-r, r))
                .curve((-r, r - k), (-k, 0.0), (0.0, 0.0))
                .done(),
            Self::Square => Pen::new()
                .line(s, 0.0)
                .line(s, s)
                .line(0.0, s)
                .line(0.0, 0.0)
                .done(),
            Self::Triangle => {
                let h = s * 0.866_025_4;
                Pen::new().line(r, h).line(-r, h).line(0.0, 0.0).done()
            }
            Self::Star => {
                let inner = r * 0.381_966;
                let mut pen = Pen::new();
                for i in 1..10u8 {
                    let radius = if i % 2 == 0 { r } else { inner };
                    let (sin, cos) = (f32::from(i) * std::f32::consts::PI / 5.0).sin_cos();
                    pen = pen.line(radius * sin, r - radius * cos);
                }
                pen.line(0.0, 0.0).done()
            }
            Self::FigureEight => {
                let (ax, ay, side) = (r * 0.45, r * 0.6, r * 0.55);
                Pen::new()
                    .curve((ax, -ay), (r, -side), (r, 0.0))
                    .curve((r, side), (ax, ay), (0.0, 0.0))
                    .curve((-ax, -ay), (-r, -side), (-r, 0.0))
                    .curve((-r, side), (-ax, ay), (0.0, 0.0))
                    .done()
            }
            Self::Wave => {
                // Each half wave is one curve; its top is 3/4 of the way to the controls.
                let half = s / 4.0;
                let lift = s / 6.0 / 0.75;
                let mut pen = Pen::new();
                for i in 0..4u8 {
                    let x = f32::from(i) * half;
                    let y = if i % 2 == 0 { -lift } else { lift };
                    pen = pen.curve(
                        (x + half * 0.364_2, y),
                        (x + half * 0.635_8, y),
                        (x + half, 0.0),
                    );
                }
                pen.done()
            }
            Self::Spiral => {
                // Radius grows evenly with the angle; each quarter turn is one curve whose
                // controls follow the spiral's own direction at both ends.
                const QUARTERS: u8 = 12;
                let step = std::f32::consts::FRAC_PI_2;
                let growth = r / (f32::from(QUARTERS) * step);
                let at = |i: u8| {
                    let angle = f32::from(i) * step;
                    let (sin, cos) = angle.sin_cos();
                    let radius = growth * angle;
                    let point = (radius * cos, radius * sin);
                    let slope = (growth * cos - radius * sin, growth * sin + radius * cos);
                    (point, slope)
                };
                let mut pen = Pen::new();
                for i in 0..QUARTERS {
                    let ((p0, d0), (p1, d1)) = (at(i), at(i + 1));
                    let third = step / 3.0;
                    pen = pen.curve(
                        (p0.0 + d0.0 * third, p0.1 + d0.1 * third),
                        (p1.0 - d1.0 * third, p1.1 - d1.1 * third),
                        p1,
                    );
                }
                pen.done()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Bending one segment
// ---------------------------------------------------------------------------

/// Which handle of a segment is moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BendHandle {
    /// A point on the segment itself, `t` along it (`0..=1`): the curve passes through it.
    On { t: f32 },
    /// The first (0) or second (1) curve control.
    Control(usize),
}

/// A bend this close (slide pixels) to the straight line makes the segment straight again.
const STRAIGHT_WITHIN: f32 = 3.0;

fn clamp_coord(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-COORD_LIMIT, COORD_LIMIT)
    } else {
        0.0
    }
}

fn between(a: Point, b: Point, t: f32) -> Point {
    pt(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

fn dist(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

impl MotionPath {
    /// The controls segment `i` has, or the ones a straight segment stands for (a third and two
    /// thirds along it). `None` when there is no such segment.
    fn controls_or_straight(&self, i: usize) -> Option<(Point, [Point; 2], Point)> {
        let (a, b) = (*self.points.get(i)?, *self.points.get(i.checked_add(1)?)?);
        let c = self
            .segment_controls(i)
            .unwrap_or_else(|| [between(a, b, 1.0 / 3.0), between(a, b, 2.0 / 3.0)]);
        Some((a, c, b))
    }

    /// The point `t` along segment `i` (not by length), where its bend handle sits.
    #[must_use]
    pub fn segment_point(&self, i: usize, t: f32) -> Option<Point> {
        let (a, [c0, c1], b) = self.controls_or_straight(i)?;
        let t = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.5
        };
        let u = 1.0 - t;
        let (wa, w0, w1, wb) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        Some(pt(
            wa * a.x + w0 * c0.x + w1 * c1.x + wb * b.x,
            wa * a.y + w0 * c0.y + w1 * c1.y + wb * b.y,
        ))
    }

    /// The path's controls after the `handle` of segment `segment` is moved to `to` (in the
    /// path's own space). A straight segment turns into a curve; one bent back onto its
    /// straight line turns straight again. An unknown segment or a handle at an end of the
    /// segment changes nothing.
    #[must_use]
    pub fn bent_controls(&self, segment: usize, handle: BendHandle, to: Point) -> MotionControls {
        let segments = self.points.len().saturating_sub(1);
        let mut out: MotionControls = (0..segments).map(|i| self.segment_controls(i)).collect();
        let Some((a, mut c, b)) = self.controls_or_straight(segment) else {
            return self.controls.clone();
        };
        let to = pt(clamp_coord(to.x), clamp_coord(to.y));
        match handle {
            BendHandle::Control(which) => {
                let Some(slot) = c.get_mut(which) else {
                    return self.controls.clone();
                };
                *slot = to;
            }
            BendHandle::On { t } => {
                // Both controls move alike, by as much as brings the curve through `to`.
                let weight = 3.0 * t * (1.0 - t);
                let Some(from) = self.segment_point(segment, t) else {
                    return self.controls.clone();
                };
                if !(weight.is_finite() && weight > 0.01) {
                    return self.controls.clone();
                }
                let (dx, dy) = ((to.x - from.x) / weight, (to.y - from.y) / weight);
                for p in &mut c {
                    *p = pt(clamp_coord(p.x + dx), clamp_coord(p.y + dy));
                }
            }
        }
        let straight = dist(c[0], between(a, b, 1.0 / 3.0)) <= STRAIGHT_WITHIN
            && dist(c[1], between(a, b, 2.0 / 3.0)) <= STRAIGHT_WITHIN;
        if let Some(slot) = out.get_mut(segment) {
            *slot = (!straight).then_some(c);
        }
        if out.iter().all(Option::is_none) {
            out.clear();
        }
        out
    }
}

// ---------------------------------------------------------------------------
// A drawn line simplified to curves
// ---------------------------------------------------------------------------

/// A turn sharper than this between two long stretches of a drawn line stays a corner.
const CORNER_COS: f32 = 0.34; // about 70 degrees
/// Most points of a drawn line that are looked at; a longer one is thinned evenly first. The
/// fitting can take time that grows with the square of this, and runs up to 16 times.
const MAX_DRAWN_POINTS: usize = 2_000;

fn sub(a: Point, b: Point) -> Point {
    pt(a.x - b.x, a.y - b.y)
}

fn dot(a: Point, b: Point) -> f32 {
    a.x * b.x + a.y * b.y
}

/// `v` with length 1, or zero for a vector without a length.
fn unit(v: Point) -> Point {
    let len = v.x.hypot(v.y);
    if len.is_finite() && len > 1e-6 {
        pt(v.x / len, v.y / len)
    } else {
        pt(0.0, 0.0)
    }
}

fn along(p: Point, dir: Point, by: f32) -> Point {
    pt(p.x + dir.x * by, p.y + dir.y * by)
}

fn cubic(p: &[Point; 4], t: f32) -> Point {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    pt(
        a * p[0].x + b * p[1].x + c * p[2].x + d * p[3].x,
        a * p[0].y + b * p[1].y + c * p[2].y + d * p[3].y,
    )
}

/// How far along the drawn stretch each point is, from 0 to 1, by length.
fn chord_params(points: &[Point]) -> Vec<f32> {
    let mut out = Vec::with_capacity(points.len());
    let mut total = 0.0f32;
    out.push(0.0);
    for w in points.windows(2) {
        total += dist(w[0], w[1]);
        out.push(total);
    }
    if total > 0.0 {
        for v in &mut out {
            *v /= total;
        }
    }
    out
}

/// The least-squares curve through the ends of `points` leaving along `t0` and arriving along
/// `t1` (both point into the stretch).
fn fit_one(points: &[Point], params: &[f32], t0: Point, t1: Point) -> Option<[Point; 4]> {
    let (first, last) = (*points.first()?, *points.last()?);
    let chord = dist(first, last);
    let third = chord / 3.0;
    let (mut c00, mut c01, mut c11, mut x0, mut x1) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for (p, &t) in points.iter().zip(params) {
        let u = 1.0 - t;
        let (b0, b1, b2, b3) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        let a0 = pt(t0.x * b1, t0.y * b1);
        let a1 = pt(t1.x * b2, t1.y * b2);
        c00 += dot(a0, a0);
        c01 += dot(a0, a1);
        c11 += dot(a1, a1);
        let rest = pt(
            p.x - (first.x * (b0 + b1) + last.x * (b2 + b3)),
            p.y - (first.y * (b0 + b1) + last.y * (b2 + b3)),
        );
        x0 += dot(a0, rest);
        x1 += dot(a1, rest);
    }
    let det = c00 * c11 - c01 * c01;
    let (mut h0, mut h1) = (third, third);
    if det.abs() > 1e-9 {
        h0 = (x0 * c11 - x1 * c01) / det;
        h1 = (c00 * x1 - c01 * x0) / det;
    }
    // A handle that points backwards or runs far past the stretch would loop: use a third.
    let sane = |h: f32| h.is_finite() && h > chord * 0.01 && h < (chord * 3.0).max(1.0);
    if !sane(h0) || !sane(h1) {
        let length: f32 = points.windows(2).map(|w| dist(w[0], w[1])).sum();
        h0 = length / 3.0;
        h1 = length / 3.0;
    }
    Some([first, along(first, t0, h0), along(last, t1, h1), last])
}

/// The furthest drawn point from the curve: its index and distance.
fn worst(points: &[Point], params: &[f32], curve: &[Point; 4]) -> (usize, f32) {
    let mut out = (points.len() / 2, 0.0f32);
    for (i, (p, &t)) in points.iter().zip(params).enumerate() {
        let d = dist(*p, cubic(curve, t));
        if d > out.1 {
            out = (i, d);
        }
    }
    out
}

/// Move each parameter to where the curve is nearest its point (one Newton step each).
fn refine(points: &[Point], params: &mut [f32], c: &[Point; 4]) {
    for (p, t) in points.iter().zip(params.iter_mut()) {
        let u = 1.0 - *t;
        let q = sub(cubic(c, *t), *p);
        let (d10, d21, d32) = (sub(c[1], c[0]), sub(c[2], c[1]), sub(c[3], c[2]));
        let d1 = pt(
            3.0 * (u * u * d10.x + 2.0 * u * *t * d21.x + *t * *t * d32.x),
            3.0 * (u * u * d10.y + 2.0 * u * *t * d21.y + *t * *t * d32.y),
        );
        let (e0, e1) = (sub(d21, d10), sub(d32, d21));
        let d2 = pt(6.0 * (u * e0.x + *t * e1.x), 6.0 * (u * e0.y + *t * e1.y));
        let slope = dot(d1, d1) + dot(q, d2);
        if slope.abs() > 1e-9 {
            let next = *t - dot(q, d1) / slope;
            if next.is_finite() {
                *t = next.clamp(0.0, 1.0);
            }
        }
    }
}

/// Fit `points` (one stretch without a corner) with curves within `tolerance`, onto `shape`,
/// whose last point is the stretch's first.
fn fit_stretch(points: &[Point], tolerance: f32, shape: &mut MotionShape) {
    let last = points.len().saturating_sub(1);
    // The direction the line leaves point `i` towards point `j`, over a few samples.
    let heading = |i: usize, j: usize| {
        let to = if j > i {
            (i + 3).min(j)
        } else {
            i.saturating_sub(3).max(j)
        };
        match (points.get(i), points.get(to)) {
            (Some(a), Some(b)) => unit(sub(*b, *a)),
            _ => pt(0.0, 0.0),
        }
    };
    if last == 0 {
        return;
    }
    // Stretches still to fit, the next one on top, each with its end directions.
    let mut todo = vec![(0usize, last, heading(0, last), heading(last, 0))];
    while let Some((i, j, t0, t1)) = todo.pop() {
        let Some(part) = points.get(i..=j) else {
            continue;
        };
        let (Some(&a), Some(&b)) = (part.first(), part.last()) else {
            continue;
        };
        // Nearly straight: a straight segment says it better than a curve.
        let flat = part
            .iter()
            .all(|p| segment_distance(*p, a, b) <= tolerance * 0.5);
        if part.len() <= 2 || flat {
            shape.points.push(b);
            shape.controls.push(None);
            continue;
        }
        let mut params = chord_params(part);
        let mut best = None;
        for _ in 0..5 {
            let Some(curve) = fit_one(part, &params, t0, t1) else {
                break;
            };
            let (at, error) = worst(part, &params, &curve);
            if error <= tolerance {
                best = Some((curve, None));
                break;
            }
            best = Some((curve, Some(at)));
            if error > tolerance * 6.0 {
                break;
            }
            refine(part, &mut params, &curve);
        }
        match best {
            Some((curve, None)) => {
                shape.points.push(b);
                shape.controls.push(Some([curve[1], curve[2]]));
            }
            Some((_, Some(at))) => {
                let mid = i + at.clamp(1, part.len() - 2);
                // One direction through the join, so the two curves meet smoothly.
                let before = points.get(mid.saturating_sub(2).max(i));
                let after = points.get((mid + 2).min(j));
                let through = match (before, after) {
                    (Some(p), Some(q)) => unit(sub(*q, *p)),
                    _ => pt(0.0, 0.0),
                };
                let back = pt(-through.x, -through.y);
                todo.push((mid, j, through, t1));
                todo.push((i, mid, t0, back));
            }
            None => {
                shape.points.push(b);
                shape.controls.push(None);
            }
        }
    }
}

fn segment_distance(p: Point, a: Point, b: Point) -> f32 {
    let ab = sub(b, a);
    let len2 = dot(ab, ab);
    if !(len2.is_finite() && len2 > 1e-8) {
        return dist(p, a);
    }
    let t = (dot(sub(p, a), ab) / len2).clamp(0.0, 1.0);
    dist(p, between(a, b, t))
}

/// The indices of the points that keep the drawn line within `tolerance`, ends included.
fn outline_indices(points: &[Point], tolerance: f32) -> Vec<usize> {
    let last = points.len().saturating_sub(1);
    let mut keep = vec![0, last];
    let mut todo = vec![(0usize, last)];
    while let Some((i, j)) = todo.pop() {
        let (Some(&a), Some(&b)) = (points.get(i), points.get(j)) else {
            continue;
        };
        let far = points
            .iter()
            .enumerate()
            .take(j)
            .skip(i + 1)
            .map(|(k, p)| (k, segment_distance(*p, a, b)))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((k, d)) = far
            && d > tolerance
        {
            keep.push(k);
            todo.push((i, k));
            todo.push((k, j));
        }
    }
    keep.sort_unstable();
    keep.dedup();
    keep
}

/// Turn a freehand line into a path of few curves that stays within about `tolerance` pixels
/// of it, keeping sharp corners sharp. The result has at most [`MOTION_MAX_POINTS`] points: a
/// line too busy for that is followed less closely. `None` when the line goes nowhere (fewer
/// than two different finite points).
#[must_use]
pub fn simplify_to_curves(drawn: &[Point], tolerance: f32) -> Option<MotionShape> {
    let mut points: Vec<Point> = Vec::with_capacity(drawn.len().min(MAX_DRAWN_POINTS));
    for p in drawn {
        if !(p.x.is_finite() && p.y.is_finite()) {
            continue;
        }
        let p = pt(clamp_coord(p.x), clamp_coord(p.y));
        if points.last().is_none_or(|q| dist(*q, p) > 0.01) {
            points.push(p);
        }
    }
    if points.len() > MAX_DRAWN_POINTS {
        let last = points.len() - 1;
        points = (0..MAX_DRAWN_POINTS)
            .filter_map(|i| points.get(i * last / (MAX_DRAWN_POINTS - 1)).copied())
            .collect();
    }
    if points.len() < 2 {
        return None;
    }
    let mut tolerance = if tolerance.is_finite() {
        tolerance.clamp(0.1, 100.0)
    } else {
        2.0
    };
    for _ in 0..16 {
        let shape = fit(&points, tolerance);
        if shape.points.len() <= MOTION_MAX_POINTS {
            return Some(shape);
        }
        tolerance *= 1.7;
    }
    // Still too busy: evenly spaced points of the line, joined straight.
    let last = points.len() - 1;
    let few: Vec<Point> = (0..MOTION_MAX_POINTS)
        .filter_map(|i| points.get(i * last / (MOTION_MAX_POINTS - 1)).copied())
        .collect();
    Some(MotionShape {
        points: few,
        controls: Vec::new(),
    })
}

fn fit(points: &[Point], tolerance: f32) -> MotionShape {
    let outline = outline_indices(points, tolerance);
    let mut cuts = vec![0usize];
    let long = (tolerance * 4.0).max(8.0);
    for w in outline.windows(3) {
        let (Some(&a), Some(&b), Some(&c)) = (points.get(w[0]), points.get(w[1]), points.get(w[2]))
        else {
            continue;
        };
        let cos = dot(unit(sub(b, a)), unit(sub(c, b)));
        if cos < CORNER_COS && dist(a, b) >= long && dist(b, c) >= long {
            cuts.push(w[1]);
        }
    }
    cuts.push(points.len().saturating_sub(1));
    let mut shape = MotionShape {
        points: points.first().copied().into_iter().collect(),
        controls: Vec::new(),
    };
    for w in cuts.windows(2) {
        if let Some(stretch) = points.get(w[0]..=w[1]) {
            fit_stretch(stretch, tolerance, &mut shape);
        }
    }
    for pair in shape.controls.iter_mut().flatten() {
        for p in pair {
            *p = pt(clamp_coord(p.x), clamp_coord(p.y));
        }
    }
    shape.tidy()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(points: Vec<Point>, controls: MotionControls) -> MotionPath {
        let mut p: MotionPath = serde_json::from_value(serde_json::json!({
            "id": "p", "points": [{ "x": 0, "y": 0 }, { "x": 1, "y": 0 }]
        }))
        .expect("path");
        p.points = points;
        p.controls = controls;
        p
    }

    fn near(a: Point, b: Point, by: f32) -> bool {
        dist(a, b) <= by
    }

    #[test]
    fn every_preset_starts_at_the_origin_and_is_a_legal_path() {
        for preset in MotionPreset::ALL {
            for size in [0.0, 1.0, 200.0, 1e9, f32::NAN, f32::INFINITY] {
                let s = preset.shape(size);
                assert_eq!(s.points[0], pt(0.0, 0.0), "{preset:?}");
                assert!((2..=MOTION_MAX_POINTS).contains(&s.points.len()));
                assert!(s.controls.is_empty() || s.controls.len() == s.points.len() - 1);
                let all = s.points.iter().chain(s.controls.iter().flatten().flatten());
                for p in all {
                    assert!(p.x.is_finite() && p.y.is_finite(), "{preset:?} {size}");
                    assert!(p.x.abs() <= COORD_LIMIT && p.y.abs() <= COORD_LIMIT);
                }
            }
        }
    }

    #[test]
    fn closed_presets_come_back_and_open_ones_do_not() {
        for preset in MotionPreset::ALL {
            let s = preset.shape(200.0);
            let closed = near(*s.points.last().expect("last"), pt(0.0, 0.0), 0.01);
            let expected = matches!(
                preset,
                MotionPreset::Circle
                    | MotionPreset::Square
                    | MotionPreset::Triangle
                    | MotionPreset::Star
                    | MotionPreset::FigureEight
            );
            assert_eq!(closed, expected, "{preset:?}");
        }
    }

    #[test]
    fn a_circle_keeps_its_distance_from_the_centre() {
        let s = MotionPreset::Circle.shape(200.0);
        for p in path(s.points, s.controls).flattened() {
            assert!((dist(p, pt(0.0, 100.0)) - 100.0).abs() < 0.1, "{p:?}");
        }
    }

    #[test]
    fn a_spiral_only_moves_away_from_the_start() {
        let s = MotionPreset::Spiral.shape(200.0);
        let far: Vec<f32> = path(s.points, s.controls)
            .flattened()
            .iter()
            .map(|p| p.x.hypot(p.y))
            .collect();
        assert!(far.windows(2).all(|w| w[1] >= w[0] - 0.2), "{far:?}");
        assert!((far.last().expect("end") - 100.0).abs() < 0.1);
    }

    #[test]
    fn preset_names_round_trip() {
        for preset in MotionPreset::ALL {
            let json = serde_json::to_string(&preset).expect("json");
            assert_eq!(
                serde_json::from_str::<MotionPreset>(&json).expect("back"),
                preset
            );
        }
        assert_eq!(
            serde_json::to_string(&MotionPreset::FigureEight).expect("json"),
            "\"figure_eight\""
        );
    }

    #[test]
    fn bending_passes_through_the_pointer_and_back_is_straight() {
        let straight = path(
            vec![pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 100.0)],
            Vec::new(),
        );
        for t in [0.35, 0.5, 0.65] {
            let mut p = straight.clone();
            p.controls = p.bent_controls(0, BendHandle::On { t }, pt(50.0, -40.0));
            assert_eq!(p.controls.len(), 2);
            assert!(p.controls[1].is_none(), "the other segment is left alone");
            assert!(near(
                p.segment_point(0, t).expect("on"),
                pt(50.0, -40.0),
                0.01
            ));
            let on_line = straight.segment_point(0, t).expect("line");
            assert!(p.bent_controls(0, BendHandle::On { t }, on_line).is_empty());
        }
    }

    #[test]
    fn a_control_moves_alone() {
        let p = path(vec![pt(0.0, 0.0), pt(90.0, 0.0)], Vec::new());
        let c = p.bent_controls(0, BendHandle::Control(1), pt(60.0, 50.0));
        assert_eq!(c, vec![Some([pt(30.0, 0.0), pt(60.0, 50.0)])]);
    }

    #[test]
    fn odd_bends_change_nothing_or_stay_finite() {
        let p = path(vec![pt(0.0, 0.0), pt(90.0, 0.0)], Vec::new());
        assert!(
            p.bent_controls(7, BendHandle::On { t: 0.5 }, pt(1.0, 9.0))
                .is_empty()
        );
        assert!(
            p.bent_controls(0, BendHandle::Control(2), pt(1.0, 9.0))
                .is_empty()
        );
        assert!(
            p.bent_controls(0, BendHandle::On { t: 0.0 }, pt(1.0, 9.0))
                .is_empty()
        );
        let far = p.bent_controls(0, BendHandle::On { t: 0.5 }, pt(f32::INFINITY, 1e30));
        for q in far.iter().flatten().flatten() {
            assert!(q.x.abs() <= COORD_LIMIT && q.y.abs() <= COORD_LIMIT);
        }
        // A segment of no length can be pulled into a loop.
        let dot = path(vec![pt(5.0, 5.0), pt(5.0, 5.0)], Vec::new());
        let c = dot.bent_controls(0, BendHandle::On { t: 0.5 }, pt(5.0, 45.0));
        assert_eq!(c.len(), 1);
    }

    fn farthest(drawn: &[Point], shape: &MotionShape) -> f32 {
        let line = path(shape.points.clone(), shape.controls.clone()).flattened();
        drawn
            .iter()
            .map(|p| {
                line.windows(2)
                    .map(|w| segment_distance(*p, w[0], w[1]))
                    .fold(f32::INFINITY, f32::min)
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn a_drawn_wave_becomes_a_few_curves_close_to_it() {
        let drawn: Vec<Point> = (0..400)
            .map(|i| {
                let x = i as f32;
                pt(x, (x / 40.0).sin() * 60.0)
            })
            .collect();
        let s = simplify_to_curves(&drawn, 2.0).expect("shape");
        assert!(s.points.len() <= 14, "{} points", s.points.len());
        assert!(s.controls.iter().any(Option::is_some));
        assert_eq!(s.points.first(), drawn.first());
        assert_eq!(s.points.last(), drawn.last());
        assert!(farthest(&drawn, &s) <= 3.0, "{}", farthest(&drawn, &s));
    }

    #[test]
    fn a_drawn_corner_stays_sharp_and_straight() {
        let mut drawn: Vec<Point> = (0..=100).map(|i| pt(i as f32, 0.0)).collect();
        drawn.extend((1..=100).map(|i| pt(100.0, i as f32)));
        let s = simplify_to_curves(&drawn, 2.0).expect("shape");
        assert_eq!(
            s.points,
            vec![pt(0.0, 0.0), pt(100.0, 0.0), pt(100.0, 100.0)]
        );
        assert!(s.controls.is_empty());
    }

    #[test]
    fn a_drawn_circle_closes() {
        let drawn: Vec<Point> = (0..=180)
            .map(|i| {
                let a = (i as f32 * 2.0).to_radians();
                pt(80.0 * a.cos(), 80.0 * a.sin())
            })
            .collect();
        let s = simplify_to_curves(&drawn, 1.5).expect("shape");
        assert!(near(s.points[0], *s.points.last().expect("end"), 0.01));
        assert!(farthest(&drawn, &s) <= 2.5);
    }

    #[test]
    fn hostile_drawings_do_not_break_it() {
        assert_eq!(simplify_to_curves(&[], 2.0), None);
        assert_eq!(simplify_to_curves(&[pt(1.0, 1.0); 50], 2.0), None);
        assert_eq!(
            simplify_to_curves(&[pt(f32::NAN, 0.0), pt(0.0, f32::INFINITY)], 2.0),
            None
        );
        let two = simplify_to_curves(&[pt(0.0, 0.0), pt(0.5, 0.0)], f32::NAN).expect("two");
        assert_eq!(two.points.len(), 2);
        // A dense scribble across the whole slide is followed as well as 100 points allow.
        let busy: Vec<Point> = (0..5_000)
            .map(|i| {
                let k = i as f32;
                pt((k * 12.9898).sin() * 900.0, (k * 78.233).cos() * 500.0)
            })
            .collect();
        let s = simplify_to_curves(&busy, 2.0).expect("busy");
        assert!((2..=MOTION_MAX_POINTS).contains(&s.points.len()));
        for p in s.points.iter().chain(s.controls.iter().flatten().flatten()) {
            assert!(p.x.is_finite() && p.y.is_finite());
        }
    }
}
