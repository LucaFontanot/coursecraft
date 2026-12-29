//! The story part (catalog page `project.md`): slide size, variables, the media
//! library, the scene list and the question banks.

use std::collections::HashSet;

use coursecraft_course::{Builtin, RandomStart, ValueKind};
use serde_json::{Value, json};

use super::context::{Ctx, MediaDef, Var};
use super::values::{elements, g, guid, n};
use crate::NoteKind;
use crate::model::{
    BankLst, Checksum, Element, Flag, Item, Md5Checksum, MediaLst, Prop, PropLst, QuizMgr, Scene,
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

/// The factor the published player applies to text-document font sizes in a
/// project with `UseNewFontScaling="true"`: the slide width over 960, never
/// below 1. A 1920-wide project draws a span's 27.5 pt at 55 pt while its
/// master text styles stay as written. Used when no object carries the
/// per-paragraph documents that give the factor directly.
pub(crate) fn new_font_scale(story: &Item, (w, _): (u32, u32)) -> Option<f64> {
    (super::values::flag(story, "UseNewFontScaling") == Some(true))
        .then(|| (f64::from(w) / 960.0).clamp(1.0, 8.0))
}

/// The CourseCraft built-in a source built-in maps to, if there is one. Menu
/// sections are CourseCraft scenes, so `MenuSection.*` and the menu's section
/// counts map to `Scene.*` and the course's scene counts. Player settings the
/// learner switches (`Player.DisplayCaptions`, `Player.AccessibleText`,
/// `Player.ZoomToFit`, `Player.BackgroundAudioVolume`) have no equivalent.
fn builtin_equivalent(name: &str) -> Option<Builtin> {
    Some(match name {
        "Project.SlideNumber" => Builtin::CourseSlideNumber,
        "Project.TotalSlides" => Builtin::CourseTotalSlides,
        "Project.SlidesViewed" => Builtin::CourseSlidesViewed,
        "Project.Progress" => Builtin::CourseProgress,
        "Project.SceneNumber" | "Menu.SectionNumber" => Builtin::SceneNumber,
        "Project.TotalScenes" | "Menu.TotalSections" => Builtin::CourseTotalScenes,
        "Project.ScenesViewed" | "Menu.SectionsViewed" => Builtin::CourseScenesViewed,
        "Project.ElapsedTime" => Builtin::CourseTimeSpentMs,
        "Project.ActivityId" => Builtin::CourseId,
        "Project.SlideTitle" | "Menu.SlideTitle" => Builtin::SlideTitle,
        "Project.SlideReference" | "Menu.SlideReference" => Builtin::SlideReference,
        "Scene.SlideNumber" | "MenuSection.SlideNumber" => Builtin::SceneSlideNumber,
        "Scene.TotalSlides" | "MenuSection.TotalSlides" => Builtin::SceneTotalSlides,
        "Scene.SlidesViewed" | "MenuSection.SlidesViewed" => Builtin::SceneSlidesViewed,
        "Scene.Progress" | "MenuSection.Progress" => Builtin::SceneProgress,
        "Scene.ElapsedTime" => Builtin::SceneTimeSpentMs,
        "Slide.ElapsedTime" => Builtin::SlideTimeSpentMs,
        "Slide.Id" => Builtin::SlideId,
        "Menu.SlideNumber" => Builtin::MenuSlideNumber,
        "Menu.TotalSlides" => Builtin::MenuTotalSlides,
        "Menu.SlidesViewed" => Builtin::MenuSlidesViewed,
        "Menu.Progress" => Builtin::MenuProgress,
        "Question.Correct" => Builtin::QuestionCorrect,
        "Player.LanguageCode" => Builtin::PlayerLanguage,
        "Player.LanguageIsRightToLeft" => Builtin::PlayerRightToLeft,
        // A quiz's result variables: `<Quiz>.ScorePoints`, ...
        n if n.ends_with(".ScorePoints") => Builtin::CourseScorePoints,
        n if n.ends_with(".ScorePercent") => Builtin::CourseScorePercent,
        n if n.ends_with(".PassPercent") => Builtin::QuizPassingPercent,
        n if n.ends_with(".PassPoints") => Builtin::QuizPassingPoints,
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
        let mut kind = raw(&v.data_type).unwrap_or("text").to_string();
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
            let mut var = json!({ "name": name, "value": value });
            if kind == "num"
                && let Some(fields) = var.as_object_mut()
            {
                let on = |flag: &Option<Flag>| flag.as_ref().and_then(Flag::get) == Some(true);
                if on(&v.is_random)
                    && let (Some(min), Some(max)) = (n(&v.random_min), n(&v.random_max))
                {
                    if (RandomStart { min, max }).whole_bounds().is_some() {
                        fields.insert("random_start".into(), json!({ "min": min, "max": max }));
                    } else {
                        cx.report.note(
                            None,
                            NoteKind::Setting,
                            format!(
                                "variable \"{name}\": random initial range is outside the supported bounds"
                            ),
                        );
                    }
                }
                if on(&v.default_empty_if_zero) {
                    fields.insert("empty_when_zero".into(), json!(true));
                }
            }
            out.push(var);
            Some(name)
        } else {
            builtin_equivalent(source).map(|b| {
                // Conditions compare by the CourseCraft built-in's kind.
                kind = match b.kind() {
                    ValueKind::Bool => "bool",
                    ValueKind::Number => "num",
                    ValueKind::Text => "text",
                }
                .to_owned();
                b.name().to_owned()
            })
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

#[cfg(test)]
mod builtin_map_tests {
    use super::builtin_equivalent;
    use coursecraft_course::Builtin;

    #[test]
    fn source_built_ins_map_to_coursecraft_names() {
        for (source, ours) in [
            ("Project.Progress", "Course.Progress"),
            ("Menu.Progress", "Menu.Progress"),
            ("Project.ElapsedTime", "Course.TimeSpentMs"),
            ("Slide.ElapsedTime", "Slide.TimeSpentMs"),
            ("MenuSection.SlidesViewed", "Scene.SlidesViewed"),
            ("Question.Correct", "Question.Correct"),
            ("Quiz1.ScorePercent", "Course.ScorePercent"),
            ("Player.LanguageCode", "Player.Language"),
        ] {
            assert_eq!(builtin_equivalent(source).map(Builtin::name), Some(ours));
        }
        assert_eq!(builtin_equivalent("Player.DisplayCaptions"), None);
    }
}

#[cfg(test)]
mod font_scale_tests {
    #![allow(clippy::unwrap_used)]

    use super::new_font_scale;
    use crate::model::parse_document as parse;

    #[test]
    fn new_font_scaling_grows_with_the_slide_width_from_960() {
        let on = parse(br#"<story UseNewFontScaling="true" />"#).unwrap();
        let off = parse(br#"<story UseNewFontScaling="false" />"#).unwrap();
        assert_eq!(new_font_scale(&on, (1920, 1080)), Some(2.0));
        assert_eq!(new_font_scale(&on, (960, 540)), Some(1.0));
        assert_eq!(new_font_scale(&on, (720, 405)), Some(1.0), "never below 1");
        assert_eq!(new_font_scale(&off, (1920, 1080)), None);
    }
}
