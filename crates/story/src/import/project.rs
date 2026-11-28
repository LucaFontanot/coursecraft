//! The story part (catalog page `project.md`): slide size, variables, the media
//! library, the scene list and the question banks.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::context::{Ctx, MediaDef, Var};
use super::values::{elements, g, guid};
use crate::model::{
    BankLst, Checksum, Element, Item, Md5Checksum, MediaLst, Prop, PropLst, QuizMgr, Scene,
    SceneLst, SldId, SldIdLst, Story, Stream, Sz, Var as VarEl, VarLst, VarType, raw,
};

/// Slide size in pixels from project setting 15 (`propLst › prop@id=15 › sz`), kept
/// within the model's limits.
pub(crate) fn slide_size(story: &Story) -> (u32, u32) {
    let sz = story
        .first::<PropLst>()
        .and_then(|l| l.all::<Prop>().find(|p| raw(&p.id) == Some("15")))
        .and_then(|p| p.first::<Sz>());
    let get = |v: Option<&str>| v.and_then(craft_xml::value::to_u32).filter(|v| *v > 0);
    match (
        get(sz.and_then(|s| raw(&s.w))),
        get(sz.and_then(|s| raw(&s.h))),
    ) {
        (Some(w), Some(h)) => (w.clamp(64, 8192), h.clamp(64, 8192)),
        _ => (720, 540),
    }
}

/// Built-ins CourseCraft has an equivalent for.
fn builtin_equivalent(name: &str) -> Option<&'static str> {
    Some(match name {
        "Project.Progress" | "Menu.Progress" => "Course.Progress",
        "Project.SlideNumber" | "Menu.SlideNumber" => "Course.SlideNumber",
        "Project.TotalSlides" | "Menu.TotalSlides" => "Course.TotalSlides",
        "Scene.SlideNumber" => "Scene.SlideNumber",
        "Project.SceneNumber" => "Scene.Number",
        "Slide.ElapsedTime" => "Slide.ElapsedMs",
        n if n.ends_with(".ScorePoints") => "Course.ScorePoints",
        n if n.ends_with(".ScorePercent") => "Course.ScorePercent",
        n if n.ends_with(".PassPercent") => "Quiz.PassPercent",
        n if n.ends_with(".PassPoints") => "Quiz.PassPoints",
        _ => return None,
    })
}

fn sanitize_name(name: &str, used: &mut HashSet<String>) -> String {
    let mut base: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    if base.is_empty() || coursecraft_course::builtin_variable_kind(&base).is_some() {
        base = format!("var_{base}");
    }
    let mut name = base.clone();
    let mut n = 1u32;
    while !used.insert(name.clone()) {
        n = n.saturating_add(1);
        name = format!("{base}_{n}");
    }
    name
}

/// `varLst › var`: author-made variables become course variables; built-ins are
/// remembered with their CourseCraft equivalent, if any, for conditions and events.
pub(crate) fn variables(cx: &mut Ctx<'_>, story: &Story) -> Vec<Value> {
    let mut out = Vec::new();
    let mut used = HashSet::new();
    for v in story
        .first::<VarLst>()
        .into_iter()
        .flat_map(|l| l.all::<VarEl>())
        .take(5_000)
    {
        let Some(id) = g(&v.g) else { continue };
        let kind = raw(&v.data_type).unwrap_or("text").to_string();
        let source = raw(&v.name).unwrap_or_default();
        let user = matches!(v.type_, Some(VarType::User));
        let name = if user {
            let name = sanitize_name(source, &mut used);
            let val = raw(&v.val).unwrap_or_default();
            let value = match kind.as_str() {
                "bool" => json!(matches!(val, "true" | "True")),
                "num" => json!(
                    val.trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|f| f.is_finite())
                        .unwrap_or(0.0)
                ),
                _ => json!(val.chars().take(10_000).collect::<String>()),
            };
            out.push(json!({ "name": name, "value": value }));
            Some(name)
        } else {
            builtin_equivalent(source).map(str::to_string)
        };
        cx.vars.insert(
            id.to_string(),
            Var {
                name,
                source_name: source.to_string(),
                kind,
                user,
            },
        );
    }
    out
}

/// `mediaLst`: every library entry's content hash and size, so objects naming an entry
/// by `assetG` find their file.
pub(crate) fn media_library(cx: &mut Ctx<'_>, story: &Story) {
    let lists = story.first::<MediaLst>().into_iter().flat_map(|l| {
        // Saved as `mediaLst › mediaLst › entries`; accept entries one level up too.
        elements(&l.children).flat_map(|c| {
            if c.local() == "mediaLst" {
                c.elements().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
    });
    for m in lists.take(50_000) {
        let (Some(id), Some(_)) = (guid(m, "g"), m.attr("type")) else {
            continue;
        };
        let stream = |c: &[Item]| elements(c).find_map(Item::get::<Stream>).map(Element::text);
        let hash = match (m.first::<Checksum>(), m.first::<Md5Checksum>()) {
            (Some(c), _) => stream(&c.children),
            (None, Some(c)) => stream(&c.children),
            (None, None) => None,
        }
        .map(|h| h.trim().to_ascii_lowercase())
        .filter(|h| !h.is_empty());
        let bytes = m.attr("bytes").and_then(|b| b.parse().ok());
        cx.library.insert(id.to_string(), MediaDef { bytes, hash });
    }
}

/// One scene and the relationship ids of its slides, in order.
pub(crate) struct SceneDef {
    /// The scene's GUID, which `jumpToScene` names it by.
    pub(crate) g: Option<String>,
    pub(crate) title: String,
    pub(crate) slides: Vec<String>,
}

/// `sceneLst › scene › sldIdLst › sldId`.
pub(crate) fn scenes(story: &Story) -> Vec<SceneDef> {
    story
        .first::<SceneLst>()
        .into_iter()
        .flat_map(|l| l.all::<Scene>())
        .enumerate()
        .map(|(si, scene)| {
            let name = raw(&scene.name).unwrap_or_default();
            let title = if name.trim().is_empty() {
                format!("Scene {}", si.saturating_add(1))
            } else {
                name.chars().take(200).collect()
            };
            SceneDef {
                g: g(&scene.g).map(str::to_string),
                title,
                slides: slide_ids(scene).map(|s| s.trim().to_string()).collect(),
            }
        })
        .collect()
}

fn slide_ids(scene: &Scene) -> impl Iterator<Item = String> + '_ {
    scene
        .first::<SldIdLst>()
        .into_iter()
        .flat_map(|l| l.all::<SldId>())
        .map(Element::text)
}

/// One question bank (`quizMgr › bankLst › scene`).
pub(crate) struct BankDef {
    /// The bank's GUID, which a draw slide names it by (`bankSld@bankG`).
    pub(crate) g: Option<String>,
    pub(crate) title: String,
    pub(crate) slides: Vec<String>,
}

/// `quizMgr › bankLst › scene`: each bank's title and slides. A bank without a name
/// takes its description, else a numbered title.
pub(crate) fn banks(story: &Story) -> Vec<BankDef> {
    let banks = story.first::<QuizMgr>().and_then(|q| q.first::<BankLst>());
    banks
        .into_iter()
        .flat_map(|b| b.all::<Scene>())
        .take(200)
        .enumerate()
        .map(|(i, bank)| {
            let title = [raw(&bank.name), raw(&bank.desc)]
                .into_iter()
                .flatten()
                .map(str::trim)
                .find(|t| !t.is_empty())
                .map_or_else(
                    || format!("Question bank {}", i.saturating_add(1)),
                    |t| t.chars().take(200).collect(),
                );
            BankDef {
                g: g(&bank.g).map(str::to_string),
                title,
                slides: slide_ids(bank).map(|s| s.trim().to_string()).collect(),
            }
        })
        .collect()
}
