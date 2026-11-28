//! The import pipeline: package → project part → media library → scenes and slides →
//! course JSON → validated [`Course`](coursecraft_course::Course).
//!
//! Every part is read into the typed [`model`](crate::model), and one transformer per
//! structure turns it into course JSON. The modules follow the field catalog's pages
//! (`docs/formats/story/catalog/`), so a catalog row's import status points at the
//! module that reads it:
//!
//! | Module | Catalog page | Reads |
//! |---|---|---|
//! | [`package`] | `package.md` | The container, the main part, the authoring version, the title |
//! | [`project`] | `project.md` | Slide size, variables, media library, scenes, question banks |
//! | [`masters`] | `masters.md` | Master palettes, fonts, backgrounds and objects |
//! | [`slides`] | `slides.md` | Slides, layers, transitions, notes |
//! | [`objects`] | `objects.md` | Slide objects of every kind, frames, fills, outlines, media, inputs, vectors |
//! | [`states`] | `states.md` | Object states |
//! | [`timeline`] | `timeline.md` | Object timing, entrance and exit effects, motion paths |
//! | [`text`] | `text.md` | Rich text documents and notes |
//! | [`triggers`] | `triggers.md` | Triggers, events, actions, conditions |
//! | [`questions`] | `questions.md` | Multiple choice and multiple response questions |
//!
//! [`colors`] resolves the colour model all of them use, [`context`] holds the
//! import-wide state (variables, slide ids, media), and [`values`] reads attributes by
//! name for code that handles a family of elements alike.

pub(crate) mod colors;
pub(crate) mod context;
pub(crate) mod masters;
pub(crate) mod objects;
pub(crate) mod package;
pub(crate) mod project;
pub(crate) mod questions;
pub(crate) mod slides;
pub(crate) mod states;
pub(crate) mod tables;
pub(crate) mod text;
pub(crate) mod timeline;
pub(crate) mod triggers;
pub(crate) mod values;

use std::collections::{HashMap, HashSet};

use coursecraft_course::SCHEMA_VERSION;
use serde_json::{Value, json};

use self::context::{Ctx, xml_part};
use self::masters::{Masters, with_background};
use self::text::Fonts;
use self::values::guid;
use crate::model::{Item, Story};
use crate::{Imported, Limits, StoryError, repair};

pub(crate) fn run(
    bytes: &[u8],
    fallback_title: &str,
    limits: Limits,
) -> Result<Imported, StoryError> {
    let pkg = package::open(bytes, limits)?;
    let main = package::main_part(&pkg);
    let root = xml_part(&pkg, &main)?.ok_or(StoryError::MissingProject)?;
    // A main part with another root holds no scenes, and fails as "no slides" below.
    let empty = Story::default();
    let story = root.get::<Story>().unwrap_or(&empty);

    let mut cx = Ctx::new(&pkg, limits);
    cx.report.app_version = package::app_version(&pkg);

    let title = package::title(&pkg).unwrap_or_else(|| fallback_title.to_string());
    let size = project::slide_size(story);
    let variables = project::variables(&mut cx, story);
    project::media_library(&mut cx, story);
    let masters = Masters::read(&pkg, &main);

    let story_rels = pkg.rels(&main);
    let scene_defs = project::scenes(story);
    // Slides taken out of the menu sit in `toc › deleted`, not in the scene tree.
    let hidden: HashSet<&str> = root
        .child("toc")
        .and_then(|t| t.child("deleted"))
        .into_iter()
        .flat_map(|d| d.elements().take(10_000))
        .filter_map(|e| guid(e, "refG"))
        .collect();
    let mut planned: Vec<(usize, Item)> = Vec::new();
    for (si, scene) in scene_defs.iter().enumerate() {
        for rid in &scene.slides {
            let Some(part) = story_rels.target(rid) else {
                continue;
            };
            let Some(root) = xml_part(&pkg, part)? else {
                continue;
            };
            if planned.len() >= limits.max_slides {
                return Err(StoryError::TooManySlides(planned.len().saturating_add(1)));
            }
            let id = format!("slide{}", planned.len().saturating_add(1));
            if let Some(g) = guid(&root, "g") {
                cx.slides.insert(g.to_string(), id);
            }
            planned.push((si, root));
        }
    }
    if planned.is_empty() {
        return Err(StoryError::NoSlides);
    }
    project::note_banks(&mut cx, story);
    let results_scene = practice_rule(&root, &planned);

    let scale = text::size_scale(planned.iter().map(|(_, root)| root)).unwrap_or(1.0);
    let mut scene_slides: Vec<Vec<Value>> = vec![Vec::new(); scene_defs.len()];
    let mut master_list: Vec<Value> = Vec::new();
    // Layout index → the CourseCraft master made from it (`None` when every object
    // plays) and the objects copied onto each slide.
    let mut master_for: HashMap<usize, (Option<String>, Vec<Value>)> = HashMap::new();
    for (n, (si, root)) in planned.iter().enumerate() {
        let id = format!("slide{}", n.saturating_add(1));
        let layout = guid(root, "layoutG");
        let (palette, fonts, background) = masters.for_layout(layout);
        let fonts = Fonts {
            scale,
            ..fonts.clone()
        };
        let slide = slides::convert(
            &mut cx,
            root,
            masters.parts(layout).map(|(_, m, l)| (m, l)),
            &|g| masters.parts(Some(g)).map(|(_, m, l)| (m, l)),
            n.saturating_add(1),
            &id,
            palette,
            &fonts,
        );
        let mut slide = with_background(slide, background);
        if guid(root, "g").is_some_and(|g| hidden.contains(g))
            && let Value::Object(s) = &mut slide
        {
            s.insert("hide_from_menu".into(), json!(true));
        }
        if results_scene.is_some_and(|rs| rs != *si)
            && let Some(Value::Object(q)) = slide.get_mut("question")
        {
            q.insert("practice".into(), json!(true));
        }
        if let Some((li, master, layout_el)) = masters.parts(layout) {
            let (mid, per_slide) = master_for.entry(li).or_insert_with(|| {
                let mid = format!("master{}", master_list.len().saturating_add(1));
                let parts = masters::convert(
                    &mut cx,
                    (master, layout_el),
                    n.saturating_add(1),
                    &mid,
                    palette,
                    &fonts,
                    background,
                );
                let mid = parts.master.map(|m| {
                    master_list.push(m);
                    mid
                });
                (mid, parts.per_slide)
            });
            if let Value::Object(s) = &mut slide {
                if let Some(mid) = mid {
                    s.insert("master".into(), json!(mid));
                }
                if !per_slide.is_empty()
                    && let Some(Value::Array(objs)) = s.get_mut("objects")
                {
                    objs.splice(0..0, per_slide.iter().cloned());
                }
            }
        }
        if let Some(list) = scene_slides.get_mut(*si) {
            list.push(slide);
        }
    }

    let scenes_json: Vec<Value> = scene_defs
        .into_iter()
        .enumerate()
        .zip(scene_slides)
        .filter(|(_, slides)| !slides.is_empty())
        .map(|((i, scene), slides)| {
            json!({
                "id": format!("scene{}", i.saturating_add(1)),
                "title": scene.title,
                "slides": slides,
            })
        })
        .collect();
    cx.report.scenes = scenes_json.len();
    cx.report.slides = planned.len();
    cx.report.media = cx.media.len();

    let mut course = json!({
        "schema_version": SCHEMA_VERSION,
        "id": "imported-story",
        "title": title,
        "slide_size": { "w": size.0, "h": size.1 },
        "variables": variables,
        "scenes": scenes_json,
    });
    if !master_list.is_empty()
        && let Value::Object(c) = &mut course
    {
        c.insert("masters".into(), Value::Array(master_list));
    }
    let mut report = std::mem::take(&mut cx.report);
    let media = std::mem::take(&mut cx.media);
    let course = repair::validated(course, &mut report).map_err(StoryError::Build)?;
    Ok(Imported {
        course,
        media,
        report,
    })
}

/// The scene of the results slide whose quiz lists no questions of its own, when the
/// project has one. Such a quiz is published scoring only the questions in that scene
/// (the questions drawn there from banks); questions in other scenes are self-checks
/// that add nothing to the score.
fn practice_rule(root: &Item, planned: &[(usize, Item)]) -> Option<usize> {
    let quizzes: Vec<&Item> = root
        .child("quizMgr")?
        .child("quizLst")?
        .elements()
        .take(100)
        .collect();
    if quizzes.is_empty()
        || quizzes.iter().any(|q| {
            q.child("questionIdLst")
                .is_some_and(|l| l.elements().next().is_some())
        })
    {
        return None;
    }
    let results: Vec<usize> = planned
        .iter()
        .filter(|(_, slide)| {
            slide
                .child("shapeLst")
                .is_some_and(|l| l.elements().any(|e| e.local() == "rsltsIntr"))
        })
        .map(|(si, _)| *si)
        .collect();
    match results.as_slice() {
        [one] => Some(*one),
        _ => None,
    }
}
