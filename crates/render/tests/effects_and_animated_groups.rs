//! Visual effects, animated group backdrops, and chart rendering regression tests.
//! They count work with counters that only debug builds have.
#![cfg(debug_assertions)]

use coursecraft_course::{Course, Size};
use coursecraft_logic::{Input, Player};
use coursecraft_render::media::{MediaCache, MediaFetch, MediaSource};
use coursecraft_render::offscreen::{RgbaImage, render_player_rgba, render_ui};
use coursecraft_render::{
    AccessRole, Highlight, PlayerFrame, SlideTransform, build_access_tree, compose, paint,
    test_counts,
};
use egui::{Pos2, Rect, vec2};
use serde_json::{Value, json};

struct EmptyMedia;
impl MediaSource for EmptyMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn render_img(course: &Course, slide_id: &str, width: u32) -> RgbaImage {
    let mut player = started(course);
    if player.current_slide().map(|s| s.id.as_str()) != Some(slide_id) {
        player.handle(&Input::Jump {
            slide: slide_id.to_owned(),
        });
    }
    render_player_rgba(&player, width, &[], &EmptyMedia, None).expect("render rgba")
}

fn px(img: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    [
        img.pixels[i],
        img.pixels[i + 1],
        img.pixels[i + 2],
        img.pixels[i + 3],
    ]
}

fn single_effect_course(obj: Value) -> Course {
    let text = json!({
        "schema_version": 1,
        "id": "fx-course",
        "title": "Effects",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "objects": [
                    {
                        "id": "bg_left",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#000000" },
                        "frame": { "x": 0, "y": 0, "w": 640, "h": 720 }
                    },
                    {
                        "id": "bg_right",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFFFFF" },
                        "frame": { "x": 640, "y": 0, "w": 640, "h": 720 }
                    },
                    obj
                ]
            }]
        }]
    })
    .to_string();
    Course::from_json(&text).expect("valid effect course")
}

#[test]
fn huge_backdrop_blur_bounds_working_pixels_to_visible_slide_without_dropping_effect() {
    let huge_rr = single_effect_course(json!({
        "id": "huge_rr",
        "kind": { "type": "shape", "shape": "rounded_rectangle", "fill": "#FFFFFF00" },
        "frame": { "x": -5000, "y": -5000, "w": 20000, "h": 20000 },
        "backdrop": { "blend": "normal", "blur": 100.0 }
    }));
    test_counts::reset_all();
    let img = render_img(&huge_rr, "s1", 1280);
    let mixed_pixels = test_counts::backdrop_pixel_count();
    assert!(
        mixed_pixels > 0 && mixed_pixels <= 1024 * 1024 + 4096,
        "huge blurred backdrop must cap working pixels near 1024x1024 (got {mixed_pixels})"
    );
    // The blur must soften the black/white edge at x=640 (never dropped).
    let left_of_edge = px(&img, 620, 360)[0];
    let right_of_edge = px(&img, 660, 360)[0];
    assert!(
        (20..235).contains(&left_of_edge) && (20..235).contains(&right_of_edge),
        "huge backdrop blur should still soften the centre edge, got left={left_of_edge}, right={right_of_edge}"
    );

    let large_star = single_effect_course(json!({
        "id": "star4000",
        "kind": { "type": "shape", "shape": "star_5", "fill": "#99336680" },
        "frame": { "x": 0, "y": 0, "w": 4000, "h": 4000 },
        "backdrop": { "blend": "difference", "blur": 80.0 }
    }));
    test_counts::reset_all();
    let img_star = render_img(&large_star, "s1", 1280);
    let star_pixels = test_counts::backdrop_pixel_count();
    assert!(!img_star.pixels.is_empty());
    assert!(
        star_pixels > 0 && star_pixels <= 1024 * 1024 + 4096,
        "large star blurred backdrop must stay within working pixel cap (got {star_pixels})"
    );
}

#[test]
fn huge_inner_and_outer_shadows_bound_raster_and_edge_work_to_visible_slide() {
    let huge_inner = single_effect_course(json!({
        "id": "huge_in",
        "kind": { "type": "shape", "shape": "rounded_rectangle", "fill": "#336699" },
        "frame": { "x": -5000, "y": -5000, "w": 20000, "h": 20000 },
        "shadow": { "color": "#00000080", "offset_x": 10.0, "offset_y": 10.0, "blur": 40.0, "inner": true }
    }));
    test_counts::reset_all();
    let img_in = render_img(&huge_inner, "s1", 1280);
    assert!(!img_in.pixels.is_empty());
    // Visible slide is 1280x720 = 921,600 px; scanline span clipping + visible mesh clipping
    // keep raster pixel tests bounded to a small multiple of visible pixels rather than
    // triangles * slide_pixels (>200M).
    let in_raster = test_counts::raster_pixel_test_count();
    let in_edges = test_counts::fade_edge_test_count();
    assert!(
        in_raster < 8_000_000,
        "huge inner-shadow raster tests should stay bounded by visible slide (got {in_raster})"
    );
    assert!(
        in_edges < 50_000,
        "huge inner-shadow edge tests should skip off-screen perimeter (got {in_edges})"
    );

    let huge_outer = single_effect_course(json!({
        "id": "huge_out",
        "kind": { "type": "shape", "shape": "rounded_rectangle", "fill": "#336699" },
        "frame": { "x": -5000, "y": -5000, "w": 20000, "h": 20000 },
        "shadow": {
            "color": "#00000080", "offset_x": 15.0, "offset_y": 15.0, "blur": 40.0, "inner": false,
            "more": [
                { "color": "#00000080", "offset_x": -15.0, "offset_y": -15.0, "blur": 40.0, "inner": false }
            ]
        }
    }));
    test_counts::reset_all();
    let img_out = render_img(&huge_outer, "s1", 1280);
    assert!(!img_out.pixels.is_empty());
    let out_raster = test_counts::raster_pixel_test_count();
    assert!(
        out_raster < 12_000_000,
        "huge outer-shadow raster tests should stay bounded by visible pixels (got {out_raster})"
    );
}

#[test]
fn high_vertex_closed_paths_with_inner_shadows_bound_edge_tests_and_keep_shadow() {
    for n in [200usize, 1000usize] {
        let points: Vec<_> = (0..n)
            .map(|i| {
                let a = (i as f64) * std::f64::consts::TAU / (n as f64);
                let r = if i % 2 == 0 { 0.48 } else { 0.36 };
                json!({ "x": 0.5 + r * a.cos(), "y": 0.5 + r * a.sin() })
            })
            .collect();
        let text = json!({
            "schema_version": 1,
            "id": "path-inner",
            "title": "Path Inner Shadow",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc",
                "title": "Scene",
                "slides": [{
                    "id": "s1",
                    "title": "Slide",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "poly",
                        "kind": {
                            "type": "path",
                            "closed": true,
                            "points": points,
                            "fill": "#FFFF00",
                            "outline": { "color": "#000000", "width": 0.0 }
                        },
                        "frame": { "x": 100, "y": 60, "w": 600, "h": 600 },
                        "shadow": {
                            "color": "#00000080", "offset_x": 6.0, "offset_y": 6.0, "blur": 20.0, "inner": true,
                            "more": [
                                { "color": "#FF000060", "offset_x": -6.0, "offset_y": 6.0, "blur": 20.0, "inner": true },
                                { "color": "#00FF0060", "offset_x": 6.0, "offset_y": -6.0, "blur": 20.0, "inner": true },
                                { "color": "#0000FF60", "offset_x": -6.0, "offset_y": -6.0, "blur": 20.0, "inner": true }
                            ]
                        }
                    }]
                }]
            }]
        })
        .to_string();
        let course = Course::from_json(&text).expect("valid closed path");
        test_counts::reset_all();
        let img = render_img(&course, "s1", 640);
        let edge_tests = test_counts::fade_edge_test_count();
        assert!(!img.pixels.is_empty());
        // Unindexed O(edges) scan on 200..1000 points x 4 inner shadows exceeds 50M-250M tests;
        // BVH indexing + coarsening above 300 edges keeps it well under 15M even at 1000 points.
        assert!(
            edge_tests < 15_000_000,
            "{n}-point path x 4 inner shadows did too many edge tests ({edge_tests})"
        );
        // The centre of the yellow polygon stays bright yellow while the rim is darkened (never dropped).
        let centre = px(&img, 200, 180);
        assert!(
            centre[0] > 230 && centre[1] > 230 && centre[2] < 30,
            "{n}-point path centre should stay yellow, got {centre:?}"
        );
    }
}

#[test]
fn ordinary_backdrop_keeps_full_resolution_without_coarsening() {
    let course = single_effect_course(json!({
        "id": "card",
        "kind": { "type": "shape", "shape": "rounded_rectangle", "fill": "#40A0FF" },
        "frame": { "x": 80, "y": 60, "w": 240, "h": 140 },
        "backdrop": { "blend": "multiply", "blur": 12.0 }
    }));
    test_counts::reset_all();
    let img = render_img(&course, "s1", 1280);
    let mixed_pixels = test_counts::backdrop_pixel_count();
    // 240x140 expanded by 2 px on each side = 244x144 = 35,136 px (exact 1:1 resolution).
    assert!(
        (34_000..=37_000).contains(&mixed_pixels),
        "ordinary 240x140 blurred shape should render at exact 1:1 resolution, got {mixed_pixels} px"
    );
    assert!(!img.pixels.is_empty());
}

#[test]
fn animated_group_keeps_member_blend_and_backdrop_blur_during_fade_and_movement() {
    // Multi-member group fading in AND flying in from the left:
    // - plain_a: opaque grey square (tests unified fade alongside blended/blurred siblings)
    // - blend_b: yellow multiply over blue background -> green multiply at moved position
    // - blur_c: clear glass blur over sharp black/white edge -> softened edge at moved position
    let text = json!({
        "schema_version": 1,
        "id": "grp-fx",
        "title": "Group Effects",
        "slide_size": { "w": 600, "h": 300 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "groups": [
                    {
                        "id": "g_fade",
                        "name": "Fading Group",
                        "entrance": { "effect": { "type": "fade" }, "duration_ms": 1000 }
                    },
                    {
                        "id": "g_move",
                        "name": "Moving Group",
                        "entrance": { "effect": { "type": "fly_in", "from": "left" }, "duration_ms": 1000 }
                    }
                ],
                "objects": [
                    {
                        "id": "bg_blue",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#0080FF" },
                        "frame": { "x": 0, "y": 0, "w": 300, "h": 300 }
                    },
                    {
                        "id": "bg_black",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#000000" },
                        "frame": { "x": 300, "y": 0, "w": 150, "h": 300 }
                    },
                    {
                        "id": "bg_white",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFFFFF" },
                        "frame": { "x": 450, "y": 0, "w": 150, "h": 300 }
                    },
                    {
                        "id": "plain_a",
                        "group": "g_fade",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#808080" },
                        "frame": { "x": 10, "y": 10, "w": 40, "h": 40 }
                    },
                    {
                        "id": "blend_b",
                        "group": "g_fade",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFFF00" },
                        "frame": { "x": 60, "y": 40, "w": 180, "h": 100 },
                        "backdrop": { "blend": "multiply", "blur": 0.0 }
                    },
                    {
                        "id": "blur_c",
                        "group": "g_fade",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFFFFF00" },
                        "frame": { "x": 380, "y": 40, "w": 140, "h": 100 },
                        "backdrop": { "blend": "normal", "blur": 20.0 }
                    },
                    {
                        "id": "moving_blend",
                        "group": "g_move",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFFF00" },
                        "frame": { "x": 120, "y": 170, "w": 120, "h": 80 },
                        "backdrop": { "blend": "multiply", "blur": 0.0 }
                    }
                ]
            }]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("valid group fx course");
    let mut player = started(&course);
    // Halfway through both animations (t = 500ms).
    player.handle(&Input::Tick { ms: 500 });

    // 1. Offscreen / MP4 / thumbnail pipeline (`render_player_rgba`).
    let img_offscreen = render_player_rgba(&player, 600, &[], &EmptyMedia, None).expect("rgba");

    let items = compose(&player);
    let blend_item = items
        .iter()
        .find(|it| matches!(&it.hit, coursecraft_render::Hit::Object(id) if id == "blend_b"))
        .expect("blend_b item");
    let fade_opacity = blend_item
        .group_anim
        .as_ref()
        .expect("fade group_anim")
        .sample
        .opacity;
    assert!(
        (0.1..0.95).contains(&fade_opacity),
        "expected mid-fade opacity, got {fade_opacity}"
    );
    // Multiply inside fading group over blue (#0080FF):
    // R stays ~0 (multiply), G stays ~128, B follows `(1 - opacity) * 255`.
    let expected_b = ((1.0 - fade_opacity) * 255.0).round() as u8;
    let fade_blend = px(&img_offscreen, 150, 90);
    assert!(
        fade_blend[0] < 10
            && fade_blend[1].abs_diff(128) <= 6
            && fade_blend[2].abs_diff(expected_b) <= 6,
        "fading group member must keep multiply blend and follow group opacity {fade_opacity} (expected B~{expected_b}), got {fade_blend:?}"
    );

    // Backdrop blur inside fading group over black/white edge at x=450:
    // softened at (446, 90) and (454, 90), untouched outside the group at (446, 260).
    let blur_left = px(&img_offscreen, 446, 90)[0];
    let blur_right = px(&img_offscreen, 454, 90)[0];
    let outside_left = px(&img_offscreen, 446, 260)[0];
    assert!(
        blur_left > 10 && blur_right < 245 && outside_left == 0,
        "fading group member must keep backdrop blur (left={blur_left}, right={blur_right}, outside={outside_left})"
    );

    // Moving group (`fly_in` from left) moves `moving_blend` to the left of its final rect (x=120..240).
    let moving_item = items
        .iter()
        .find(|it| matches!(&it.hit, coursecraft_render::Hit::Object(id) if id == "moving_blend"))
        .expect("moving_blend item");
    let ga = moving_item.group_anim.as_ref().expect("moving group_anim");
    let moved_cx = (moving_item.rect.center().x + ga.sample.offset.0)
        .round()
        .clamp(1.0, 299.0) as u32;
    let moved_px = px(&img_offscreen, moved_cx, 210);
    assert!(
        moved_px[0] < 10 && moved_px[1] > 110 && moved_px[2] < 20,
        "moving group member must blend at its animated position x={moved_cx}, got {moved_px:?}"
    );

    // 2. Direct `paint()` path (editor / live player) must produce the same pixels.
    let slide = player.current_slide().expect("slide");
    let bg = course.slide_background(slide);
    let img_paint = render_ui(
        600,
        300,
        1.0,
        |_| {},
        |ctx| {
            let mut cache = MediaCache::new();
            let t = SlideTransform::fit(
                Rect::from_min_size(Pos2::ZERO, vec2(600.0, 300.0)),
                Size { w: 600, h: 300 },
            )
            .expect("transform");
            let painter = ctx.layer_painter(egui::LayerId::background());
            paint(
                &painter,
                &t,
                &items,
                Highlight::default(),
                Some((&mut cache, &EmptyMedia)),
                Some(&course.theme),
                Some(bg),
            );
        },
    )
    .expect("direct paint");
    assert_eq!(
        img_offscreen.pixels, img_paint.pixels,
        "editor/player paint and offscreen/thumbnail/MP4 render must match pixel for pixel"
    );
}

#[test]
fn line_caps_produce_distinct_pixels_for_flat_round_and_square() {
    let make = |cap: &str| {
        let text = json!({
            "schema_version": 1,
            "id": "caps",
            "title": "Caps",
            "slide_size": { "w": 200, "h": 100 },
            "scenes": [{
                "id": "sc",
                "title": "Scene",
                "slides": [{
                    "id": "s1",
                    "title": "Slide",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "ln",
                        "kind": {
                            "type": "path",
                            "closed": false,
                            "points": [{ "x": 0.25, "y": 0.5 }, { "x": 0.75, "y": 0.5 }],
                            "outline": { "color": "#000000", "width": 24.0, "cap": cap }
                        },
                        "frame": { "x": 0, "y": 0, "w": 200, "h": 100 }
                    }]
                }]
            }]
        })
        .to_string();
        let c = Course::from_json(&text).expect("cap course");
        let p = started(&c);
        render_player_rgba(&p, 200, &[], &EmptyMedia, None).expect("render")
    };
    let flat = make("flat");
    let round = make("round");
    let square = make("square");
    assert_ne!(flat.pixels, round.pixels);
    assert_ne!(flat.pixels, square.pixels);
    assert_ne!(round.pixels, square.pixels);
}

#[test]
fn gradient_outline_on_open_path_paints_gradient_endpoints() {
    let text = json!({
        "schema_version": 1,
        "id": "grad-line",
        "title": "Grad Line",
        "slide_size": { "w": 300, "h": 100 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "objects": [{
                    "id": "ln",
                    "kind": {
                        "type": "path",
                        "closed": false,
                        "points": [{ "x": 0.0, "y": 0.5 }, { "x": 1.0, "y": 0.5 }],
                        "outline": {
                            "color": "#000000",
                            "width": 20.0,
                            "gradient": {
                                "type": "linear",
                                "angle": 0.0,
                                "stops": [
                                    { "position": 0.0, "color": "#FF0000" },
                                    { "position": 1.0, "color": "#0000FF" }
                                ]
                            }
                        }
                    },
                    "frame": { "x": 0, "y": 0, "w": 300, "h": 100 }
                }]
            }]
        }]
    })
    .to_string();
    let c = Course::from_json(&text).expect("grad line course");
    let p = started(&c);
    let img = render_player_rgba(&p, 300, &[], &EmptyMedia, None).expect("render");
    let left = px(&img, 15, 50);
    let right = px(&img, 285, 50);
    let has_red = (left[0] > 180 && left[2] < 80) || (right[0] > 180 && right[2] < 80);
    let has_blue = (left[2] > 180 && left[0] < 80) || (right[2] > 180 && right[0] < 80);
    assert!(has_red && has_blue, "left={left:?}, right={right:?}");
}

#[test]
fn charts_handle_many_categories_rtl_locale_commas_and_hostile_values() {
    let cats_100: Vec<String> = (1..=100).map(|i| format!("Category {i}")).collect();
    let vals_100: Vec<f64> = (1..=100).map(|i| (i as f64) * 12.5 + 1000.0).collect();
    let pie_vals: Vec<Value> = (1..=100)
        .map(|i| {
            if i % 10 == 0 {
                json!(null)
            } else if i % 7 == 0 {
                json!(-5.0)
            } else {
                json!(i as f64)
            }
        })
        .collect();
    let text = json!({
        "schema_version": 1,
        "id": "charts-de",
        "title": "Charts DE",
        "language": "de",
        "slide_size": { "w": 1280, "h": 720 },
        "theme": { "background": "#101820", "text": "#F5F7FA", "accent": "#2F6FEB" },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "s_col",
                    "title": "Column",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "ch1",
                        "kind": {
                            "type": "chart",
                            "chart_kind": "column",
                            "title": "Umsatz",
                            "categories": cats_100,
                            "series": [
                                { "name": "Nord", "values": vals_100 },
                                { "name": "Süd", "values": vals_100 }
                            ],
                            "legend": "right",
                            "bold": true,
                            "italic": true
                        },
                        "frame": { "x": 40, "y": 40, "w": 1200, "h": 640 }
                    }]
                },
                {
                    "id": "s_pie",
                    "title": "Pie",
                    "duration_ms": 5000,
                    "objects": [
                        {
                            "id": "pie100",
                            "kind": {
                                "type": "chart", "chart_kind": "pie", "title": "100 Slices",
                                "categories": (1..=100).map(|i| format!("Slice {i}")).collect::<Vec<_>>(),
                                "series": [{ "name": "S", "values": pie_vals }],
                                "legend": "right",
                                "slice_labels": "value_percent"
                            },
                            "frame": { "x": 40, "y": 40, "w": 600, "h": 500 }
                        },
                        {
                            "id": "pie_neg",
                            "kind": {
                                "type": "chart", "chart_kind": "pie", "title": "All Negative",
                                "categories": ["A", "B"],
                                "series": [{ "name": "S", "values": [-10.0, 0.0] }],
                                "legend": "right"
                            },
                            "frame": { "x": 660, "y": 40, "w": 560, "h": 500 }
                        }
                    ]
                }
            ]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("valid de chart course");
    assert!(!render_img(&course, "s_col", 640).pixels.is_empty());
    assert!(!render_img(&course, "s_pie", 640).pixels.is_empty());

    let player = started(&course);
    let mut frame = PlayerFrame::new();
    frame.sync_focus(&player, true, true);
    let items = compose(&player);
    let tree = build_access_tree(&player, &frame, &items, true, true);
    let row_count = tree
        .nodes
        .iter()
        .filter(|n| n.role == AccessRole::Row)
        .count();
    assert_eq!(row_count, 101);
    assert!(tree.nodes.iter().any(|n| n.label.contains("1.012,5")));

    let rtl_text = json!({
        "schema_version": 1,
        "id": "charts-ar",
        "title": "Charts AR",
        "language": "ar",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s_rtl",
                "title": "RTL Chart",
                "duration_ms": 5000,
                "objects": [{
                    "id": "ch_rtl",
                    "kind": {
                        "type": "chart",
                        "chart_kind": "bar",
                        "title": "النتائج",
                        "categories": ["الأول", "الثاني", "الثالث"],
                        "series": [{ "name": "سلسلة ١", "values": [12.5, 25.0, 40.5] }],
                        "legend": "right"
                    },
                    "frame": { "x": 60, "y": 60, "w": 900, "h": 500 }
                }]
            }]
        }]
    })
    .to_string();
    let rtl_course = Course::from_json(&rtl_text).expect("valid ar chart course");
    assert!(!render_img(&rtl_course, "s_rtl", 640).pixels.is_empty());
}

#[test]
fn zero_sized_objects_with_effects_render_without_panicking() {
    let text = json!({
        "schema_version": 1,
        "id": "zero-fx",
        "title": "Zero FX",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Zero",
                "duration_ms": 5000,
                "objects": [
                    {
                        "id": "zero_shape",
                        "kind": { "type": "shape", "shape": "ellipse", "fill": "#FF0000" },
                        "frame": { "x": 100, "y": 100, "w": 0, "h": 0 },
                        "backdrop": { "blend": "multiply", "blur": 50.0 },
                        "shadow": { "color": "#000000", "offset_x": 10.0, "offset_y": 10.0, "blur": 20.0, "inner": true }
                    },
                    {
                        "id": "zero_scroll",
                        "kind": { "type": "text", "text": "Hello scrolling world", "autofit": "scroll" },
                        "frame": { "x": 10, "y": 10, "w": 0, "h": 0 }
                    },
                    {
                        "id": "zero_stacked",
                        "kind": { "type": "text", "text": "STACKED", "style": { "direction": "stacked", "size": 400.0 } },
                        "frame": { "x": 20, "y": 20, "w": 0, "h": 0 }
                    },
                    {
                        "id": "zero_chart",
                        "kind": {
                            "type": "chart",
                            "chart_kind": "pie",
                            "categories": ["A", "B"],
                            "series": [{ "name": "S", "values": [1.0, 2.0] }]
                        },
                        "frame": { "x": 30, "y": 30, "w": 0, "h": 0 }
                    }
                ]
            }]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("valid course");
    assert!(!render_img(&course, "s1", 640).pixels.is_empty());
}

#[test]
fn a_chart_draws_every_drop_shadow_and_no_inner_one_outside() {
    let chart = |shadow: Value| {
        single_effect_course(json!({
            "id": "ch",
            "kind": { "type": "chart", "chart_kind": "column", "categories": ["A"],
                "series": [{ "name": "S", "values": [1.0] }], "legend": "none" },
            "frame": { "x": 700, "y": 100, "w": 200, "h": 100 },
            "shadow": shadow
        }))
    };
    let two = chart(json!({ "color": "#FF0000", "offset_x": 20, "blur": 0,
        "more": [{ "color": "#0000FF", "offset_x": 40, "blur": 0 }] }));
    let img = render_img(&two, "s1", 1280);
    assert_eq!(px(&img, 910, 150), [255, 0, 0, 255], "first shadow");
    assert_eq!(px(&img, 930, 150), [0, 0, 255, 255], "second shadow");

    let inner = chart(json!({ "color": "#FF0000", "offset_x": 20, "blur": 0, "inner": true }));
    let img = render_img(&inner, "s1", 1280);
    assert_eq!(px(&img, 910, 150), [255, 255, 255, 255], "no drop shadow");
}
