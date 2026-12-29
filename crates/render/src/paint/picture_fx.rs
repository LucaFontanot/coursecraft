//! Soft edges and reflections for pictures.
//!
//! Both work on the picture's triangle mesh, so the editor, the web player and the
//! offscreen renderer draw the same pixels, with or without a shape mask:
//!
//! - A soft edge multiplies every vertex's opacity by a smooth ramp of its distance to
//!   the picture's outline (0 on the edge, 1 at the feather width). Triangles near the
//!   edge are split worst-first wherever the linear fade deviates from the smooth ramp;
//!   triangles that are certainly inside the full-opacity area are left alone.
//! - A reflection mirrors the (soft-edged) mesh below the picture's bottom edge, cuts it
//!   where the fade reaches nothing, and fades each vertex from the start opacity to 0.
//!   Blur is approximated: the mirrored copy is feathered by the blur width. The picture's
//!   pixels are not blurred.

use egui::epaint::Vertex;
use egui::{Color32, Mesh, Painter, Pos2, pos2};

use crate::shape_fill::MAX_SHADED_FILL_VERTICES;
use crate::shape_geometry::Pt;

/// Feathers narrower than this many screen points are not drawn.
const MIN_FEATHER: f32 = 0.5;
/// The most outline edges a soft edge will measure against.
pub(crate) const MAX_OUTLINE_EDGES: usize = 4096;

/// A reflection in screen points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ReflectionPx {
    /// Opacity at the picture's bottom edge, `0..=1`.
    pub opacity: f32,
    /// Height of the mirrored part.
    pub size: f32,
    /// Space between the picture and its reflection.
    pub gap: f32,
    /// Feather applied to the mirrored copy (the blur approximation).
    pub blur: f32,
}

/// What to add to a picture's plain mesh.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PictureFx {
    /// Soft edge width in screen points (0 for none).
    pub soft: f32,
    pub reflection: Option<ReflectionPx>,
    /// Tilt, perspective, extrusion and bevel.
    pub three_d: Option<super::three_d::Projection3d>,
}

impl PictureFx {
    /// Whether anything needs drawing beyond the plain picture.
    pub(super) fn is_active(&self) -> bool {
        (self.soft.is_finite() && self.soft >= MIN_FEATHER)
            || self.reflection.is_some()
            || self.three_d.is_some()
    }

    /// Add a 3-D look for an object drawn in `rect` (unless `enabled` is false, as in Lite).
    #[must_use]
    pub(super) fn with_3d(
        mut self,
        effect: Option<&coursecraft_course::Effect3d>,
        rect: egui::Rect,
        scale: f32,
        enabled: bool,
    ) -> Self {
        self.three_d = effect
            .filter(|_| enabled)
            .and_then(|e| super::three_d::Projection3d::new(e, rect, scale));
        self
    }
}

/// Smooth 0..1 ramp.
fn smooth(t: f32) -> f32 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn lerp_vertex(a: &Vertex, b: &Vertex, u: f32) -> Vertex {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * u).round() as u8;
    Vertex {
        pos: pos2(
            a.pos.x + (b.pos.x - a.pos.x) * u,
            a.pos.y + (b.pos.y - a.pos.y) * u,
        ),
        uv: pos2(
            a.uv.x + (b.uv.x - a.uv.x) * u,
            a.uv.y + (b.uv.y - a.uv.y) * u,
        ),
        color: Color32::from_rgba_premultiplied(
            mix(a.color.r(), b.color.r()),
            mix(a.color.g(), b.color.g()),
            mix(a.color.b(), b.color.b()),
            mix(a.color.a(), b.color.a()),
        ),
    }
}

pub(super) fn triangles(mesh: &Mesh) -> Vec<[Vertex; 3]> {
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .filter_map(|t| {
            Some([
                *mesh.vertices.get(t[0] as usize)?,
                *mesh.vertices.get(t[1] as usize)?,
                *mesh.vertices.get(t[2] as usize)?,
            ])
        })
        .collect()
}

pub(super) fn mesh_from(texture_id: egui::TextureId, tris: &[[Vertex; 3]]) -> Mesh {
    let mut out = Mesh {
        texture_id,
        ..Mesh::default()
    };
    for tri in tris {
        let base = out.vertices.len() as u32;
        out.vertices.extend_from_slice(tri);
        out.add_triangle(base, base + 1, base + 2);
    }
    out
}

fn finite_vertex(v: &Vertex) -> bool {
    v.pos.x.is_finite() && v.pos.y.is_finite()
}

enum Cell {
    Tri([Vertex; 3]),
    Quad([Vertex; 4]),
}

enum DoneCell {
    Tri([Vertex; 3], [f32; 3]),
    Quad([Vertex; 4], [f32; 4]),
}

enum SplitKind {
    /// Bisect triangle edge `i` (`v[i]..v[(i+1)%3]`), producing 2 triangles.
    TriEdge(usize),
    /// Cut the two triangle edges incident to `apex`, producing 1 triangle + 1 quad.
    TriApex(usize),
    /// Cut opposite quad edges `(0, 2)` (`v0..v1` and `v2..v3`), producing 2 quads.
    QuadPair02,
    /// Cut opposite quad edges `(1, 3)` (`v1..v2` and `v3..v0`), producing 2 quads.
    QuadPair13,
}

enum CellClass {
    Drop,
    Done(DoneCell),
    Split(PendingCell),
}

struct PendingCell {
    cell: DoneCell,
    split: SplitKind,
    priority: f32,
}

impl PendingCell {
    fn tri_count(&self) -> usize {
        match &self.cell {
            DoneCell::Tri(..) => 1,
            DoneCell::Quad(..) => 2,
        }
    }
}

impl PartialEq for PendingCell {
    fn eq(&self, other: &Self) -> bool {
        self.priority.total_cmp(&other.priority) == std::cmp::Ordering::Equal
    }
}

impl Eq for PendingCell {}

impl PartialOrd for PendingCell {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for PendingCell {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.priority.total_cmp(&other.priority)
    }
}

struct EdgeEval {
    eligible: bool,
    needs_split: bool,
    score: f32,
}

#[allow(clippy::too_many_arguments)]
fn eval_edge(
    u: Pos2,
    v: Pos2,
    du: f32,
    dv: f32,
    fu: f32,
    fv: f32,
    d50: f32,
    len: f32,
    width: f32,
    min_edge: f32,
    distance: &impl Fn(Pos2) -> f32,
) -> EdgeEval {
    if len <= min_edge || !len.is_finite() {
        return EdgeEval {
            eligible: false,
            needs_split: false,
            score: 0.0,
        };
    }
    let d25 = distance(u.lerp(v, 0.25));
    let d75 = distance(u.lerp(v, 0.75));

    let dev25 = (smooth(d25 / width) - (fu + (fv - fu) * 0.25)).abs();
    let dev50 = (smooth(d50 / width) - (fu + (fv - fu) * 0.50)).abs();
    let dev75 = (smooth(d75 / width) - (fu + (fv - fu) * 0.75)).abs();
    let max_dev = dev25.max(dev50).max(dev75);

    let edge_d_min = du.min(dv).min(d25).min(d50).min(d75);
    let edge_d_max = du.max(dv).max(d25).max(d50).max(d75);

    if edge_d_max <= 1e-2 {
        return EdgeEval {
            eligible: false,
            needs_split: false,
            score: 0.0,
        };
    }
    if edge_d_min >= width && (edge_d_min - len * 0.125) >= width {
        return EdgeEval {
            eligible: false,
            needs_split: false,
            score: 0.0,
        };
    }

    let needs_split = max_dev > 0.008
        || (edge_d_min < width && edge_d_max > 1e-2 && len > width * 1.5)
        || (len > width * 2.0 && (edge_d_min - len * 0.125) < width);
    let score = len * (0.01 + max_dev * 10.0);
    EdgeEval {
        eligible: true,
        needs_split: needs_split && score.is_finite(),
        score: if score.is_finite() { score } else { 0.0 },
    }
}

fn classify_tri(
    tri: [Vertex; 3],
    width: f32,
    min_edge: f32,
    distance: &impl Fn(Pos2) -> f32,
) -> CellClass {
    if tri.iter().all(|v| v.color.a() == 0) {
        return CellClass::Drop;
    }
    let d = [
        distance(tri[0].pos),
        distance(tri[1].pos),
        distance(tri[2].pos),
    ];
    if !d.iter().all(|v| v.is_finite()) {
        return CellClass::Done(DoneCell::Tri(tri, d));
    }
    let mids = [
        tri[0].pos.lerp(tri[1].pos, 0.5),
        tri[1].pos.lerp(tri[2].pos, 0.5),
        tri[2].pos.lerp(tri[0].pos, 0.5),
    ];
    let dm = [distance(mids[0]), distance(mids[1]), distance(mids[2])];
    let centroid = pos2(
        (tri[0].pos.x + tri[1].pos.x + tri[2].pos.x) / 3.0,
        (tri[0].pos.y + tri[1].pos.y + tri[2].pos.y) / 3.0,
    );
    let dc = distance(centroid);

    let max_all_d = d[0]
        .max(d[1])
        .max(d[2])
        .max(dm[0])
        .max(dm[1])
        .max(dm[2])
        .max(dc);
    if max_all_d <= 1e-2
        || (tri.iter().any(|v| v.color.a() == 0)
            && tri
                .iter()
                .zip(d)
                .all(|(v, dist)| v.color.a() == 0 || dist <= 1e-2)
            && max_all_d <= 2.0)
    {
        return CellClass::Drop;
    }

    let sides = [
        (tri[0].pos - tri[1].pos).length(),
        (tri[1].pos - tri[2].pos).length(),
        (tri[2].pos - tri[0].pos).length(),
    ];
    let longest = sides[0].max(sides[1]).max(sides[2]);
    let min_v_d = d[0].min(d[1]).min(d[2]);
    let min_all_d = min_v_d.min(dm[0]).min(dm[1]).min(dm[2]).min(dc);

    if min_all_d >= width && (min_all_d - longest * 0.3 >= width || longest <= width * 2.0) {
        return CellClass::Done(DoneCell::Tri(tri, d));
    }
    if longest <= min_edge {
        return CellClass::Done(DoneCell::Tri(tri, d));
    }

    let f = [
        smooth(d[0] / width),
        smooth(d[1] / width),
        smooth(d[2] / width),
    ];
    let centroid_dev = (smooth(dc / width) - (f[0] + f[1] + f[2]) / 3.0).abs();

    let evals = [
        eval_edge(
            tri[0].pos, tri[1].pos, d[0], d[1], f[0], f[1], dm[0], sides[0], width, min_edge,
            distance,
        ),
        eval_edge(
            tri[1].pos, tri[2].pos, d[1], d[2], f[1], f[2], dm[1], sides[1], width, min_edge,
            distance,
        ),
        eval_edge(
            tri[2].pos, tri[0].pos, d[2], d[0], f[2], f[0], dm[2], sides[2], width, min_edge,
            distance,
        ),
    ];

    let need_count = evals.iter().filter(|e| e.needs_split).count();
    let decision = if need_count >= 2 {
        // Cut the two edges meeting at the apex opposite the lowest-priority edge,
        // turning thin slivers and boundary-aligned triangles into clean quads.
        let mut opp = 0usize;
        for i in 1..3 {
            let better_opp = (!evals[i].needs_split && evals[opp].needs_split)
                || (evals[i].needs_split == evals[opp].needs_split
                    && evals[i].score < evals[opp].score);
            if better_opp {
                opp = i;
            }
        }
        let apex = (opp + 2) % 3;
        let e_a = apex;
        let e_b = (apex + 2) % 3;
        let prio = evals[e_a].score.max(evals[e_b].score);
        if sides[e_a] > min_edge && sides[e_b] > min_edge && prio.is_finite() {
            Some((SplitKind::TriApex(apex), prio))
        } else {
            let mut best: Option<(usize, f32)> = None;
            for (i, e) in evals.iter().enumerate() {
                if e.needs_split && best.is_none_or(|(_, s)| e.score > s) {
                    best = Some((i, e.score));
                }
            }
            best.map(|(i, s)| (SplitKind::TriEdge(i), s))
        }
    } else if need_count == 1 {
        evals
            .iter()
            .enumerate()
            .find(|(_, e)| e.needs_split)
            .map(|(i, e)| (SplitKind::TriEdge(i), e.score))
    } else if centroid_dev > 0.01 {
        let mut longest_eligible: Option<(usize, f32)> = None;
        for (i, e) in evals.iter().enumerate() {
            if e.eligible && longest_eligible.is_none_or(|(_, l)| sides[i] > l) {
                longest_eligible = Some((i, sides[i]));
            }
        }
        longest_eligible.and_then(|(i, len)| {
            let score = len * (0.01 + centroid_dev * 10.0);
            score.is_finite().then_some((SplitKind::TriEdge(i), score))
        })
    } else {
        None
    };

    match decision {
        Some((split, priority)) => CellClass::Split(PendingCell {
            cell: DoneCell::Tri(tri, d),
            split,
            priority,
        }),
        None => CellClass::Done(DoneCell::Tri(tri, d)),
    }
}

fn classify_quad(
    quad: [Vertex; 4],
    width: f32,
    min_edge: f32,
    distance: &impl Fn(Pos2) -> f32,
) -> CellClass {
    if quad.iter().all(|v| v.color.a() == 0) {
        return CellClass::Drop;
    }
    let d = [
        distance(quad[0].pos),
        distance(quad[1].pos),
        distance(quad[2].pos),
        distance(quad[3].pos),
    ];
    if !d.iter().all(|v| v.is_finite()) {
        return CellClass::Done(DoneCell::Quad(quad, d));
    }
    let mids = [
        quad[0].pos.lerp(quad[1].pos, 0.5),
        quad[1].pos.lerp(quad[2].pos, 0.5),
        quad[2].pos.lerp(quad[3].pos, 0.5),
        quad[3].pos.lerp(quad[0].pos, 0.5),
    ];
    let dm = [
        distance(mids[0]),
        distance(mids[1]),
        distance(mids[2]),
        distance(mids[3]),
    ];
    let center = pos2(
        (quad[0].pos.x + quad[1].pos.x + quad[2].pos.x + quad[3].pos.x) * 0.25,
        (quad[0].pos.y + quad[1].pos.y + quad[2].pos.y + quad[3].pos.y) * 0.25,
    );
    let dc = distance(center);
    let diag_mid = quad[0].pos.lerp(quad[2].pos, 0.5);
    let dd = distance(diag_mid);

    let max_all_d = d[0]
        .max(d[1])
        .max(d[2])
        .max(d[3])
        .max(dm[0])
        .max(dm[1])
        .max(dm[2])
        .max(dm[3])
        .max(dc)
        .max(dd);
    if max_all_d <= 1e-2
        || (quad.iter().any(|v| v.color.a() == 0)
            && quad
                .iter()
                .zip(d)
                .all(|(v, dist)| v.color.a() == 0 || dist <= 1e-2)
            && max_all_d <= 2.0)
    {
        return CellClass::Drop;
    }

    let sides = [
        (quad[0].pos - quad[1].pos).length(),
        (quad[1].pos - quad[2].pos).length(),
        (quad[2].pos - quad[3].pos).length(),
        (quad[3].pos - quad[0].pos).length(),
    ];
    let diag_len = (quad[0].pos - quad[2].pos)
        .length()
        .max((quad[1].pos - quad[3].pos).length());
    let max_side = sides[0].max(sides[1]).max(sides[2]).max(sides[3]);
    let longest = max_side.max(diag_len);
    let min_v_d = d[0].min(d[1]).min(d[2]).min(d[3]);
    let min_all_d = min_v_d
        .min(dm[0])
        .min(dm[1])
        .min(dm[2])
        .min(dm[3])
        .min(dc)
        .min(dd);

    if min_all_d >= width && (min_all_d - longest * 0.35 >= width || longest <= width * 2.0) {
        return CellClass::Done(DoneCell::Quad(quad, d));
    }
    if max_side <= min_edge {
        return CellClass::Done(DoneCell::Quad(quad, d));
    }

    let f = [
        smooth(d[0] / width),
        smooth(d[1] / width),
        smooth(d[2] / width),
        smooth(d[3] / width),
    ];
    let center_dev = (smooth(dc / width) - (f[0] + f[1] + f[2] + f[3]) * 0.25).abs();
    let diag_dev = (smooth(dd / width) - (f[0] + f[2]) * 0.5).abs();
    let interior_dev = center_dev.max(diag_dev);

    let evals = [
        eval_edge(
            quad[0].pos,
            quad[1].pos,
            d[0],
            d[1],
            f[0],
            f[1],
            dm[0],
            sides[0],
            width,
            min_edge,
            distance,
        ),
        eval_edge(
            quad[1].pos,
            quad[2].pos,
            d[1],
            d[2],
            f[1],
            f[2],
            dm[1],
            sides[1],
            width,
            min_edge,
            distance,
        ),
        eval_edge(
            quad[2].pos,
            quad[3].pos,
            d[2],
            d[3],
            f[2],
            f[3],
            dm[2],
            sides[2],
            width,
            min_edge,
            distance,
        ),
        eval_edge(
            quad[3].pos,
            quad[0].pos,
            d[3],
            d[0],
            f[3],
            f[0],
            dm[3],
            sides[3],
            width,
            min_edge,
            distance,
        ),
    ];

    let p02_needs = evals[0].needs_split || evals[2].needs_split;
    let p13_needs = evals[1].needs_split || evals[3].needs_split;
    let p02_score = evals[0].score.max(evals[2].score);
    let p13_score = evals[1].score.max(evals[3].score);
    let p02_len = sides[0].max(sides[2]);
    let p13_len = sides[1].max(sides[3]);

    let decision = if p02_needs || p13_needs {
        let pick_02 = p02_needs && (!p13_needs || p02_score >= p13_score);
        if pick_02 {
            Some((SplitKind::QuadPair02, p02_score))
        } else {
            Some((SplitKind::QuadPair13, p13_score))
        }
    } else if interior_dev > 0.01 {
        let p02_can = p02_len > min_edge && (evals[0].eligible || evals[2].eligible);
        let p13_can = p13_len > min_edge && (evals[1].eligible || evals[3].eligible);
        if p02_can || p13_can {
            let pick_02 = p02_can && (!p13_can || p02_len >= p13_len);
            let len = if pick_02 { p02_len } else { p13_len };
            let score = len * (0.01 + interior_dev * 10.0);
            score.is_finite().then_some((
                if pick_02 {
                    SplitKind::QuadPair02
                } else {
                    SplitKind::QuadPair13
                },
                score,
            ))
        } else {
            None
        }
    } else {
        None
    };

    match decision {
        Some((split, priority)) => CellClass::Split(PendingCell {
            cell: DoneCell::Quad(quad, d),
            split,
            priority,
        }),
        None => CellClass::Done(DoneCell::Quad(quad, d)),
    }
}

fn classify_cell(
    cell: Cell,
    width: f32,
    min_edge: f32,
    distance: &impl Fn(Pos2) -> f32,
) -> CellClass {
    match cell {
        Cell::Tri(tri) => classify_tri(tri, width, min_edge, distance),
        Cell::Quad(quad) => classify_quad(quad, width, min_edge, distance),
    }
}

pub(crate) fn pos_key(p: Pos2) -> (u32, u32) {
    let x = if p.x == 0.0 { 0.0_f32 } else { p.x };
    let y = if p.y == 0.0 { 0.0_f32 } else { p.y };
    (x.to_bits(), y.to_bits())
}

pub(crate) fn edge_key(a: Pos2, b: Pos2) -> ((u32, u32), (u32, u32)) {
    let ka = pos_key(a);
    let kb = pos_key(b);
    if ka <= kb { (ka, kb) } else { (kb, ka) }
}

type SplitMap = std::collections::HashMap<((u32, u32), (u32, u32)), (Vertex, f32)>;

fn midpoint(
    a: &Vertex,
    b: &Vertex,
    split_map: &mut SplitMap,
    distance: &impl Fn(Pos2) -> f32,
) -> Vertex {
    let key = edge_key(a.pos, b.pos);
    split_map
        .entry(key)
        .or_insert_with(|| {
            let m = if pos_key(a.pos) <= pos_key(b.pos) {
                lerp_vertex(a, b, 0.5)
            } else {
                lerp_vertex(b, a, 0.5)
            };
            (m, distance(m.pos))
        })
        .0
}

/// Edges above which [`fade_mesh_with_budget`] coarsens subdivision rather than
/// keeping full per-edge density. All built-in shapes stay at or below 256 curve segments.
const COARSE_EDGE_THRESHOLD: usize = 300;
/// Maximum BVH depth for [`OutlineIndex`].
const BVH_MAX_DEPTH: usize = 24;
/// Leaf edge count for [`OutlineIndex`].
const BVH_LEAF_EDGES: usize = 8;
/// Minimum edge count before building a BVH instead of scanning linearly.
const BVH_MIN_EDGES: usize = 32;

fn distance_to_segment_sq(p: Pt, a: Pt, b: Pt) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let (apx, apy) = (p.0 - a.0, p.1 - a.1);
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 1e-12 {
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (dx, dy) = (apx - abx * t, apy - aby * t);
    dx * dx + dy * dy
}

#[derive(Clone, Copy)]
struct BvhNode {
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    /// Leaf: start index in `edges`; internal: left child index in `nodes`.
    first: u32,
    /// Leaf: unused; internal: right child index in `nodes`.
    second: u32,
    /// Non-zero for leaves (edge count); zero for internal nodes.
    count: u32,
}

impl BvhNode {
    fn dist_sq(&self, p: Pos2) -> f32 {
        let dx = if p.x < self.min_x {
            self.min_x - p.x
        } else if p.x > self.max_x {
            p.x - self.max_x
        } else {
            0.0
        };
        let dy = if p.y < self.min_y {
            self.min_y - p.y
        } else if p.y > self.max_y {
            p.y - self.max_y
        } else {
            0.0
        };
        dx * dx + dy * dy
    }
}

/// Spatial index over closed contour edges for exact O(log N) distance and
/// even-odd containment queries.
pub(super) struct OutlineIndex {
    edges: Vec<(Pt, Pt)>,
    nodes: Vec<BvhNode>,
}

impl OutlineIndex {
    pub(super) fn from_contours(contours: &[Vec<Pt>]) -> Option<Self> {
        let mut edges = outline_edges(contours)?;
        let mut nodes = Vec::new();
        if edges.len() > BVH_MIN_EDGES {
            let len = edges.len();
            build_bvh(&mut edges, 0, len, 0, &mut nodes);
        }
        Some(Self { edges, nodes })
    }

    pub(super) fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Exact distance from `p` to the nearest outline edge.
    pub(super) fn distance(&self, p: Pos2) -> f32 {
        self.distance_capped(p, f32::INFINITY)
    }

    /// Exact distance from `p` to the nearest outline edge when closer than `cap`,
    /// otherwise returns at least `cap`. Prunes BVH subtrees farther than `cap`.
    pub(super) fn distance_capped(&self, p: Pos2, cap: f32) -> f32 {
        if !(p.x.is_finite() && p.y.is_finite()) {
            return f32::INFINITY;
        }
        let mut best_sq = if cap.is_finite() && cap >= 0.0 {
            cap * cap
        } else {
            f32::INFINITY
        };
        if self.nodes.is_empty() {
            #[cfg(debug_assertions)]
            crate::media::test_counts::note_fade_edge_tests(self.edges.len() as u64);
            for &(a, b) in &self.edges {
                let d2 = distance_to_segment_sq((p.x, p.y), a, b);
                if d2 < best_sq {
                    best_sq = d2;
                }
            }
            return best_sq.sqrt();
        }
        let mut stack = [0usize; BVH_MAX_DEPTH * 2 + 4];
        let mut top = 1usize;
        stack[0] = 0;
        #[cfg(debug_assertions)]
        let mut tested: u64 = 0;
        while top > 0 {
            top -= 1;
            let Some(&node) = self.nodes.get(stack[top]) else {
                continue;
            };
            if node.dist_sq(p) >= best_sq {
                continue;
            }
            if node.count > 0 {
                let start = node.first as usize;
                let end = start
                    .saturating_add(node.count as usize)
                    .min(self.edges.len());
                #[cfg(debug_assertions)]
                {
                    tested = tested.saturating_add((end - start) as u64);
                }
                for &(a, b) in &self.edges[start..end] {
                    let d2 = distance_to_segment_sq((p.x, p.y), a, b);
                    if d2 < best_sq {
                        best_sq = d2;
                    }
                }
            } else {
                let left = node.first as usize;
                let right = node.second as usize;
                let dl = self.nodes.get(left).map_or(f32::INFINITY, |n| n.dist_sq(p));
                let dr = self
                    .nodes
                    .get(right)
                    .map_or(f32::INFINITY, |n| n.dist_sq(p));
                // Visit the nearer child first so `best_sq` shrinks before the farther one.
                let (far, d_far, near, d_near) = if dl <= dr {
                    (right, dr, left, dl)
                } else {
                    (left, dl, right, dr)
                };
                if d_far < best_sq && top < stack.len() {
                    stack[top] = far;
                    top += 1;
                }
                if d_near < best_sq && top < stack.len() {
                    stack[top] = near;
                    top += 1;
                }
            }
        }
        #[cfg(debug_assertions)]
        if tested > 0 {
            crate::media::test_counts::note_fade_edge_tests(tested);
        }
        best_sq.sqrt()
    }

    /// Exact even-odd point-in-polygon parity against all indexed contours.
    pub(super) fn contains(&self, p: Pos2) -> bool {
        const EPS: f32 = 1e-6;
        if !(p.x.is_finite() && p.y.is_finite()) {
            return false;
        }
        let check = |a: Pt, b: Pt, inside: &mut bool| {
            if (a.1 > p.y) != (b.1 > p.y) {
                let dy = b.1 - a.1;
                if dy.abs() > EPS {
                    let t = (p.y - a.1) / dy;
                    let x = a.0 + t * (b.0 - a.0);
                    if p.x < x {
                        *inside = !*inside;
                    }
                }
            }
        };
        let mut inside = false;
        if self.nodes.is_empty() {
            #[cfg(debug_assertions)]
            crate::media::test_counts::note_fade_edge_tests(self.edges.len() as u64);
            for &(a, b) in &self.edges {
                check(a, b, &mut inside);
            }
            return inside;
        }
        let mut stack = [0usize; BVH_MAX_DEPTH * 2 + 4];
        let mut top = 1usize;
        stack[0] = 0;
        #[cfg(debug_assertions)]
        let mut tested: u64 = 0;
        while top > 0 {
            top -= 1;
            let Some(&node) = self.nodes.get(stack[top]) else {
                continue;
            };
            if p.y < node.min_y || p.y > node.max_y || p.x > node.max_x {
                continue;
            }
            if node.count > 0 {
                let start = node.first as usize;
                let end = start
                    .saturating_add(node.count as usize)
                    .min(self.edges.len());
                #[cfg(debug_assertions)]
                {
                    tested = tested.saturating_add((end - start) as u64);
                }
                for &(a, b) in &self.edges[start..end] {
                    check(a, b, &mut inside);
                }
            } else {
                let left = node.first as usize;
                let right = node.second as usize;
                if top < stack.len() {
                    stack[top] = right;
                    top += 1;
                }
                if top < stack.len() {
                    stack[top] = left;
                    top += 1;
                }
            }
        }
        #[cfg(debug_assertions)]
        if tested > 0 {
            crate::media::test_counts::note_fade_edge_tests(tested);
        }
        inside
    }
}

fn build_bvh(
    edges: &mut [(Pt, Pt)],
    start: usize,
    end: usize,
    depth: usize,
    nodes: &mut Vec<BvhNode>,
) -> usize {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for &(a, b) in &edges[start..end] {
        min_x = min_x.min(a.0).min(b.0);
        min_y = min_y.min(a.1).min(b.1);
        max_x = max_x.max(a.0).max(b.0);
        max_y = max_y.max(a.1).max(b.1);
    }
    let idx = nodes.len();
    let count = end.saturating_sub(start);
    if count <= BVH_LEAF_EDGES || depth >= BVH_MAX_DEPTH {
        nodes.push(BvhNode {
            min_x,
            min_y,
            max_x,
            max_y,
            first: start as u32,
            second: 0,
            count: count as u32,
        });
        return idx;
    }
    let split_x = (max_x - min_x) >= (max_y - min_y);
    let pivot = if split_x {
        (min_x + max_x) * 0.5
    } else {
        (min_y + max_y) * 0.5
    };
    let mut mid = start;
    for i in start..end {
        let (a, b) = edges[i];
        let centre = if split_x {
            (a.0 + b.0) * 0.5
        } else {
            (a.1 + b.1) * 0.5
        };
        if centre < pivot {
            edges.swap(i, mid);
            mid += 1;
        }
    }
    if mid == start || mid == end {
        mid = start + count / 2;
    }
    nodes.push(BvhNode {
        min_x,
        min_y,
        max_x,
        max_y,
        first: 0,
        second: 0,
        count: 0,
    });
    let left = build_bvh(edges, start, mid, depth + 1, nodes);
    let right = build_bvh(edges, mid, end, depth + 1, nodes);
    if let Some(node) = nodes.get_mut(idx) {
        node.first = left as u32;
        node.second = right as u32;
    }
    idx
}

/// Clip a triangle mesh to `clip` so off-screen geometry of huge shapes is never
/// subdivided. Triangles already inside `clip` pass through unchanged.
pub(super) fn clip_mesh_to_rect(mesh: &Mesh, clip: egui::Rect) -> Mesh {
    let mut out = Mesh {
        texture_id: mesh.texture_id,
        ..Mesh::default()
    };
    if !clip.is_positive() || !clip.min.is_finite() || !clip.max.is_finite() || mesh.is_empty() {
        return out;
    }
    let mut poly: Vec<Vertex> = Vec::with_capacity(8);
    let mut next: Vec<Vertex> = Vec::with_capacity(8);
    for tri in triangles(mesh) {
        if !tri.iter().all(finite_vertex) {
            continue;
        }
        let min_x = tri[0].pos.x.min(tri[1].pos.x).min(tri[2].pos.x);
        let max_x = tri[0].pos.x.max(tri[1].pos.x).max(tri[2].pos.x);
        let min_y = tri[0].pos.y.min(tri[1].pos.y).min(tri[2].pos.y);
        let max_y = tri[0].pos.y.max(tri[1].pos.y).max(tri[2].pos.y);
        if max_x < clip.min.x || min_x > clip.max.x || max_y < clip.min.y || min_y > clip.max.y {
            continue;
        }
        if min_x >= clip.min.x && max_x <= clip.max.x && min_y >= clip.min.y && max_y <= clip.max.y
        {
            let base = out.vertices.len() as u32;
            out.vertices.extend_from_slice(&tri);
            out.add_triangle(base, base + 1, base + 2);
            if out.vertices.len() >= MAX_SHADED_FILL_VERTICES {
                break;
            }
            continue;
        }
        poly.clear();
        poly.extend_from_slice(&tri);
        for plane in 0..4u8 {
            if poly.len() < 3 {
                break;
            }
            next.clear();
            let signed = |p: Pos2| match plane {
                0 => p.x - clip.min.x,
                1 => clip.max.x - p.x,
                2 => p.y - clip.min.y,
                _ => clip.max.y - p.y,
            };
            let n = poly.len();
            for i in 0..n {
                let a = poly[i];
                let b = poly[(i + 1) % n];
                let da = signed(a.pos);
                let db = signed(b.pos);
                let a_in = da >= 0.0;
                let b_in = db >= 0.0;
                if a_in {
                    next.push(a);
                }
                if a_in != b_in {
                    let denom = da - db;
                    if denom.abs() > 1e-12 {
                        let u = (da / denom).clamp(0.0, 1.0);
                        next.push(lerp_vertex(&a, &b, u));
                    }
                }
            }
            std::mem::swap(&mut poly, &mut next);
        }
        if poly.len() < 3 {
            continue;
        }
        let base = out.vertices.len() as u32;
        out.vertices.extend_from_slice(&poly);
        for k in 1..poly.len() as u32 - 1 {
            out.add_triangle(base, base + k, base + k + 1);
        }
        if out.vertices.len() >= MAX_SHADED_FILL_VERTICES {
            break;
        }
    }
    out
}

/// Fade a picture's mesh to nothing at its outline over `width` points.
///
/// `contours` is the picture's outline in the same space as the mesh. A feather that is
/// too narrow, or an outline that is too detailed to measure, leaves the mesh as it is.
pub(super) fn feather_mesh(mesh: &Mesh, contours: &[Vec<Pt>], width: f32) -> Mesh {
    if !(width.is_finite() && width >= MIN_FEATHER) || mesh.is_empty() {
        return mesh.clone();
    }
    let Some(index) = OutlineIndex::from_contours(contours) else {
        return mesh.clone();
    };
    fade_mesh_with_budget(mesh, width, index.edge_count(), |p| index.distance(p))
}

/// The edges of an outline, or `None` when there are none or too many to measure against.
pub(super) fn outline_edges(contours: &[Vec<Pt>]) -> Option<Vec<(Pt, Pt)>> {
    let mut edges: Vec<(Pt, Pt)> = Vec::new();
    for contour in contours {
        let n = contour.len();
        if n < 2 {
            continue;
        }
        for i in 0..n {
            let (a, b) = (contour[i], contour[(i + 1) % n]);
            if [a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) {
                edges.push((a, b));
            }
        }
    }
    (!edges.is_empty() && edges.len() <= MAX_OUTLINE_EDGES).then_some(edges)
}

/// Multiply a mesh's opacity by a smooth ramp of `distance`: 0 where it is 0, 1 from `width` on.
///
/// Triangles are split where the ramp needs it, within [`MAX_SHADED_FILL_VERTICES`], and those
/// that end up fully clear are left out. `distance` must change by at most one point per point.
/// Above [`COARSE_EDGE_THRESHOLD`] outline edges, subdivision coarsens smoothly instead of
/// dropping the fade.
pub(super) fn fade_mesh_with_budget(
    mesh: &Mesh,
    width: f32,
    edge_count: usize,
    distance: impl Fn(Pos2) -> f32,
) -> Mesh {
    if !(width.is_finite() && width > 0.0) || mesh.is_empty() {
        return mesh.clone();
    }
    let base_min_edge = (width * 0.15).max(1.0);
    let base_cap = MAX_SHADED_FILL_VERTICES * 7 / 8;
    let (min_edge, split_vertex_cap) = if edge_count > COARSE_EDGE_THRESHOLD {
        let excess = (edge_count as f32 / COARSE_EDGE_THRESHOLD as f32).sqrt();
        let coarse_edge = (base_min_edge * excess).min(width * 0.75);
        let coarse_cap = (base_cap as f32 / excess)
            .round()
            .clamp(6000.0, base_cap as f32) as usize;
        (coarse_edge, coarse_cap)
    } else {
        (base_min_edge, base_cap)
    };
    let mut split_map: SplitMap = SplitMap::new();
    let mut heap: std::collections::BinaryHeap<PendingCell> = std::collections::BinaryHeap::new();
    let mut done: Vec<DoneCell> = Vec::new();
    let mut done_tris: usize = 0;
    let mut heap_tris: usize = 0;
    for tri in triangles(mesh)
        .into_iter()
        .filter(|t| t.iter().all(finite_vertex))
    {
        match classify_cell(Cell::Tri(tri), width, min_edge, &distance) {
            CellClass::Drop => {}
            CellClass::Done(cell) => {
                done_tris += 1;
                done.push(cell);
            }
            CellClass::Split(pending) => {
                heap_tris += pending.tri_count();
                heap.push(pending);
            }
        }
    }

    while let Some(item) = heap.pop() {
        if (done_tris + heap_tris + 2) * 3 > split_vertex_cap {
            done_tris += item.tri_count();
            done.push(item.cell);
            while let Some(rest) = heap.pop() {
                done_tris += rest.tri_count();
                done.push(rest.cell);
            }
            break;
        }
        heap_tris = heap_tris.saturating_sub(item.tri_count());
        let children: [Cell; 2] = match (item.cell, item.split) {
            (DoneCell::Tri(tri, _), SplitKind::TriEdge(s)) => {
                let (a, b, c) = (tri[s], tri[(s + 1) % 3], tri[(s + 2) % 3]);
                let m = midpoint(&a, &b, &mut split_map, &distance);
                [Cell::Tri([a, m, c]), Cell::Tri([m, b, c])]
            }
            (DoneCell::Tri(tri, _), SplitKind::TriApex(apex)) => {
                let (a, b, c) = (tri[apex], tri[(apex + 1) % 3], tri[(apex + 2) % 3]);
                let m_ab = midpoint(&a, &b, &mut split_map, &distance);
                let m_ac = midpoint(&a, &c, &mut split_map, &distance);
                [Cell::Tri([a, m_ab, m_ac]), Cell::Quad([m_ab, b, c, m_ac])]
            }
            (DoneCell::Quad(q, _), SplitKind::QuadPair02) => {
                let m01 = midpoint(&q[0], &q[1], &mut split_map, &distance);
                let m23 = midpoint(&q[2], &q[3], &mut split_map, &distance);
                [
                    Cell::Quad([q[0], m01, m23, q[3]]),
                    Cell::Quad([m01, q[1], q[2], m23]),
                ]
            }
            (DoneCell::Quad(q, _), SplitKind::QuadPair13) => {
                let m12 = midpoint(&q[1], &q[2], &mut split_map, &distance);
                let m30 = midpoint(&q[3], &q[0], &mut split_map, &distance);
                [
                    Cell::Quad([q[0], q[1], m12, m30]),
                    Cell::Quad([m30, m12, q[2], q[3]]),
                ]
            }
            (cell, _) => {
                done_tris += match &cell {
                    DoneCell::Tri(..) => 1,
                    DoneCell::Quad(..) => 2,
                };
                done.push(cell);
                continue;
            }
        };
        for child in children {
            match classify_cell(child, width, min_edge, &distance) {
                CellClass::Drop => {}
                CellClass::Done(cell) => {
                    done_tris += match &cell {
                        DoneCell::Tri(..) => 1,
                        DoneCell::Quad(..) => 2,
                    };
                    done.push(cell);
                }
                CellClass::Split(pending) => {
                    heap_tris += pending.tri_count();
                    heap.push(pending);
                }
            }
        }
    }

    // Conform any edge that a neighbour split so shared edges share exact vertices
    // (no T-junction pinholes or double-blended overlaps).
    let max_tris = MAX_SHADED_FILL_VERTICES / 3;
    let mut stack: Vec<([Vertex; 3], [f32; 3], u8)> = Vec::with_capacity(done_tris);
    for cell in done {
        match cell {
            DoneCell::Tri(tri, d) => stack.push((tri, d, 0)),
            DoneCell::Quad(q, d) => {
                stack.push(([q[0], q[1], q[2]], [d[0], d[1], d[2]], 0));
                stack.push(([q[0], q[2], q[3]], [d[0], d[2], d[3]], 0));
            }
        }
    }
    let mut out_tris: Vec<[Vertex; 3]> = Vec::with_capacity(stack.len());
    while let Some((mut tri, d, depth)) = stack.pop() {
        if depth < 16 && out_tris.len() + stack.len() + 2 <= max_tris {
            let found = (0..3).find_map(|i| {
                let a = tri[i].pos;
                let b = tri[(i + 1) % 3].pos;
                let &(m, dm) = split_map.get(&edge_key(a, b))?;
                let km = pos_key(m.pos);
                (km != pos_key(a) && km != pos_key(b)).then_some((i, m, dm))
            });
            if let Some((i, m, dm)) = found {
                let j = (i + 1) % 3;
                let k = (i + 2) % 3;
                stack.push(([m, tri[j], tri[k]], [dm, d[j], d[k]], depth + 1));
                stack.push(([tri[i], m, tri[k]], [d[i], dm, d[k]], depth + 1));
                continue;
            }
        }
        for (vertex, dist) in tri.iter_mut().zip(d) {
            vertex.color = vertex.color.gamma_multiply(smooth(dist / width));
        }
        out_tris.push(tri);
    }
    mesh_from(mesh.texture_id, &out_tris)
}

/// Mirror a picture mesh below `axis_y`, `gap` points further down, and fade it from
/// `opacity` to nothing over `size` points. Triangles are cut where the fade ends.
pub(super) fn mirror_fade_mesh(mesh: &Mesh, axis_y: f32, reflection: &ReflectionPx) -> Mesh {
    let start = axis_y + reflection.gap.max(0.0);
    let size = reflection.size;
    let mut out = Mesh {
        texture_id: mesh.texture_id,
        ..Mesh::default()
    };
    if !(size.is_finite() && size > 0.0 && axis_y.is_finite() && start.is_finite()) {
        return out;
    }
    let limit = start + size;
    let opacity = if reflection.opacity.is_finite() {
        reflection.opacity.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let fade = |y: f32| opacity * (1.0 - ((y - start) / size).clamp(0.0, 1.0));
    for tri in triangles(mesh) {
        if !tri.iter().all(finite_vertex) {
            continue;
        }
        // Mirror: y' = 2 * axis + gap - y.
        let mirrored: Vec<Vertex> = tri
            .iter()
            .map(|v| {
                let mut m = *v;
                m.pos.y = 2.0 * axis_y + reflection.gap.max(0.0) - v.pos.y;
                m
            })
            .collect();
        // Keep the part with y' <= limit (Sutherland-Hodgman against one half-plane).
        let mut polygon: Vec<Vertex> = Vec::with_capacity(4);
        for i in 0..3 {
            let (a, b) = (mirrored[i], mirrored[(i + 1) % 3]);
            let (a_in, b_in) = (a.pos.y <= limit, b.pos.y <= limit);
            if a_in {
                polygon.push(a);
            }
            if a_in != b_in {
                let (p, q) = if pos_key(a.pos) <= pos_key(b.pos) {
                    (&a, &b)
                } else {
                    (&b, &a)
                };
                let u = (limit - p.pos.y) / (q.pos.y - p.pos.y);
                if u.is_finite() {
                    polygon.push(lerp_vertex(p, q, u.clamp(0.0, 1.0)));
                }
            }
        }
        if polygon.len() < 3 {
            continue;
        }
        let base = out.vertices.len() as u32;
        for vertex in &mut polygon {
            vertex.color = vertex.color.gamma_multiply(fade(vertex.pos.y));
        }
        out.vertices.extend_from_slice(&polygon);
        for k in 1..polygon.len() as u32 - 1 {
            out.add_triangle(base, base + k, base + k + 1);
        }
        if out.vertices.len() >= MAX_SHADED_FILL_VERTICES {
            break;
        }
    }
    out
}

/// Add a picture's mesh to `painter` with its soft edge and reflection.
///
/// `mesh` is the plain textured picture (already tinted); `contours` its outline and
/// `axis_y` the picture's bottom edge, all in screen space.
pub(super) fn add_picture_mesh(
    painter: &Painter,
    mesh: Mesh,
    contours: &[Vec<Pt>],
    axis_y: f32,
    fx: &PictureFx,
) {
    if mesh.is_empty() {
        return;
    }
    let soft = if fx.soft.is_finite() { fx.soft } else { 0.0 };
    let base = if soft >= MIN_FEATHER {
        feather_mesh(&mesh, contours, soft)
    } else {
        mesh.clone()
    };
    let mirrored = fx.reflection.as_ref().map(|reflection| {
        let blur = if reflection.blur.is_finite() {
            reflection.blur
        } else {
            0.0
        };
        let source = if blur >= MIN_FEATHER {
            feather_mesh(&mesh, contours, blur.max(soft))
        } else {
            base.clone()
        };
        mirror_fade_mesh(&source, axis_y, reflection)
    });
    if let Some(proj) = &fx.three_d {
        super::three_d::paint(painter, proj, &base, mirrored.as_ref(), contours);
        return;
    }
    if let Some(mirrored) = mirrored.filter(|m| !m.is_empty()) {
        painter.add(egui::Shape::mesh(mirrored));
    }
    painter.add(egui::Shape::mesh(base));
}

/// The largest feather a picture of this size takes: half its smaller side.
pub(super) fn cap_feather(width: f32, size: egui::Vec2) -> f32 {
    let limit = (size.x.min(size.y) * 0.5).max(0.0);
    if width.is_finite() {
        width.clamp(0.0, limit)
    } else {
        0.0
    }
}

/// Turn a picture's model values (slide pixels) into screen-space effects.
pub(super) fn fx_for(
    soft_edge: Option<f32>,
    reflection: Option<&coursecraft_course::Reflection>,
    scale: f32,
    size: egui::Vec2,
) -> PictureFx {
    if !(scale.is_finite() && scale > 0.0) {
        return PictureFx::default();
    }
    let soft = cap_feather(soft_edge.unwrap_or(0.0) * scale, size);
    let reflection = reflection.map(|r| {
        let r = r.sanitised();
        ReflectionPx {
            opacity: r.opacity,
            size: r.size * size.y.max(0.0),
            gap: r.gap * scale,
            blur: cap_feather(r.blur * scale, size),
        }
    });
    PictureFx {
        soft,
        reflection,
        three_d: None,
    }
}

/// Paint a plain rectangular picture as a mesh, so it can take a soft edge and a reflection.
pub(super) fn paint_rect_picture(
    painter: &Painter,
    texture: egui::TextureId,
    rect: egui::Rect,
    window: egui::Rect,
    tint: Color32,
    fx: &PictureFx,
) {
    if !(rect.is_positive() && rect.min.is_finite() && rect.max.is_finite()) {
        return;
    }
    let mut mesh = Mesh::with_texture(texture);
    mesh.add_rect_with_uv(rect, window, tint);
    let contour: Vec<Pt> = vec![
        (rect.min.x, rect.min.y),
        (rect.max.x, rect.min.y),
        (rect.max.x, rect.max.y),
        (rect.min.x, rect.max.y),
    ];
    add_picture_mesh(painter, mesh, &[contour], rect.max.y, fx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape_fill::fill_contours_uv;

    #[test]
    fn feather_mesh_stays_well_under_vertex_cap_for_rounded_rectangles() {
        for (w, h, r, feather) in [
            (480.0_f32, 340.0, 24.0, 28.0),
            (480.0, 340.0, 40.8, 28.0),
            (240.0, 170.0, 12.0, 14.0),
        ] {
            let rect = egui::Rect::from_min_size(pos2(10.0, 10.0), egui::vec2(w, h));
            let contours = crate::shape_geometry::shape_contours_adjusted(
                coursecraft_course::ShapeKind::RoundedRectangle,
                w,
                h,
                &[r / h.min(w)],
            );
            let contours: Vec<Vec<Pt>> = contours
                .into_iter()
                .map(|c| {
                    c.into_iter()
                        .map(|(x, y)| (x + rect.min.x, y + rect.min.y))
                        .collect()
                })
                .collect();
            let mesh = fill_contours_uv(&contours, 2.0, |_| (0.0, 0.0));
            let out = feather_mesh(&mesh, &contours, feather);
            assert!(
                out.vertices.len() < MAX_SHADED_FILL_VERTICES / 2,
                "{w}x{h} feather_mesh used {} vertices (cap {MAX_SHADED_FILL_VERTICES})",
                out.vertices.len()
            );
        }
    }

    #[test]
    fn m99_rotated_reflection_non_dyadic_cut_does_not_split_interior_diagonal() {
        let rect = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 300.0));
        let mut mesh = Mesh::with_texture(egui::TextureId::Managed(1));
        mesh.add_rect_with_uv(
            rect,
            egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let refl = mirror_fade_mesh(
            &mesh,
            rect.max.y,
            &ReflectionPx {
                opacity: 1.0,
                size: 100.0,
                gap: 0.0,
                blur: 0.0,
            },
        );
        let orig_verts = refl.vertices.len();
        let orig_indices = refl.indices.len();

        let out =
            crate::mesh_post::MeshPost::turn(rect.center(), 17.0, false, false).apply(refl, 1.0);
        // Only the 3 non-transparent outer edges (top, left, right) should be feathered;
        // the bottom edge is transparent and the clipped interior diagonal must stay shared.
        assert_eq!(
            out.vertices.len(),
            orig_verts + 12,
            "expected exactly 3 feathered edges (+12 verts)"
        );
        assert_eq!(
            out.indices.len(),
            orig_indices + 18,
            "expected exactly 3 feathered edges (+18 indices)"
        );
    }
}
