//! Questions (catalog page `questions.md`): a form-based multiple choice or multiple
//! response question becomes the slide's question. Other kinds stay as plain objects
//! and are reported.

use serde_json::{Map, Value, json};

use super::context::Ctx;
use super::objects::{self, SlideCx};
use super::text;
use super::values::{elements, g, guid, n};
use crate::NoteKind;
use crate::model::{
    ChildLst, Element, FmtText, G, IntrProps, Item, Plain, Radio, ScoreData, StateLst, Text, raw,
};

/// The slide's question, read from its `…Intr` object and the `radio` choices that
/// name it as parent. The prompt box stays on the slide in its own style and place;
/// the player then lays out only the answer rows.
pub(crate) fn convert(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    root: &Item,
    base: &[Value],
) -> Option<Value> {
    let shapes = root.child("shapeLst")?;
    let intr = shapes.elements().find(|e| e.local().ends_with("Intr"))?;
    let kind = match intr.local() {
        "multiChoiceIntr" => "multiple_choice",
        "multiRespIntr" => "multiple_response",
        other => {
            let what = match other {
                "freePickOneIntr" | "freePickManyIntr" => "freeform pick question",
                "dragDropIntr" => "freeform drag-and-drop question",
                "rsltsIntr" => "results slide",
                _ => "question",
            };
            cx.report.note(Some(scx.slide_no), NoteKind::Question, what);
            return None;
        }
    };
    let ig = guid(intr, "g")?;
    let order: Vec<String> = intr
        .first::<ChildLst>()
        .map(|l| l.all::<G>().map(|g| g.text().trim().to_string()).collect())
        .unwrap_or_default();
    let mut radios: Vec<&Radio> = shapes
        .all::<Radio>()
        .filter(|r| raw(&r.parent_g) == Some(ig))
        .collect();
    radios.sort_by_key(|r| {
        order
            .iter()
            .position(|g| Some(g.as_str()) == raw(&r.g))
            .unwrap_or(usize::MAX)
    });
    let mut choices = Vec::new();
    for (i, r) in radios.iter().take(20).enumerate() {
        let text = choice_text(scx, r);
        let correct = r
            .first::<ScoreData>()
            .is_some_and(|d| raw(&d.correct) == Some("true"));
        choices.push(
            json!({ "id": format!("c{}", i.saturating_add(1)), "text": text, "correct": correct }),
        );
    }
    // Scored by choice: a choice worth points is a correct one.
    if !choices.iter().any(|c| c["correct"] == json!(true)) {
        for (c, r) in choices.iter_mut().zip(&radios) {
            let pts = r
                .first::<ScoreData>()
                .and_then(|d| n(&d.pts))
                .unwrap_or(0.0);
            if pts > 0.0 {
                c["correct"] = json!(true);
            }
        }
    }
    let correct = choices
        .iter()
        .filter(|c| c["correct"] == json!(true))
        .count();
    let kind = if kind == "multiple_choice" && correct > 1 {
        "multiple_response"
    } else {
        kind
    };
    if choices.len() < 2 || correct == 0 {
        cx.report.note(
            Some(scx.slide_no),
            NoteKind::Question,
            "question without a correct answer",
        );
        return None;
    }
    let props = intr.first::<IntrProps>();
    let title_g = props.and_then(|p| g(&p.title_box_g));
    let mut prompt = String::new();
    let mut prompt_object = None;
    if let Some(tg) = title_g
        && let Some(title_el) = shapes.elements().find(|e| e.attr("g") == Some(tg))
    {
        prompt = title_el
            .child_text("plain")
            .map(|p| p.trim().to_string())
            .unwrap_or_default();
        prompt_object = scx
            .ids
            .get(tg)
            .filter(|id| {
                base.iter()
                    .any(|o| o.get("id").and_then(Value::as_str) == Some(id.as_str()))
            })
            .cloned();
    }
    let mut q = Map::new();
    if let Some(id) = prompt_object {
        q.insert("prompt_object".into(), json!(id));
    }
    // The answer rows sit where the question's choice list does.
    q.insert("frame".into(), objects::frame(intr));
    q.insert("kind".into(), json!(kind));
    q.insert(
        "prompt".into(),
        json!(prompt.chars().take(2_000).collect::<String>()),
    );
    q.insert("choices".into(), Value::Array(choices));
    if let Some(points) = props
        .and_then(|p| raw(&p.cor_pts))
        .and_then(craft_xml::value::to_u32)
    {
        q.insert("points".into(), json!(points.min(1_000)));
    }
    let attempts = match props.and_then(|p| raw(&p.attempts)) {
        Some("two") => 2,
        Some("three") => 3,
        Some(n) => n.parse().unwrap_or(1).clamp(1, 10),
        None => 1,
    };
    q.insert("attempts".into(), json!(attempts));
    if props.and_then(|p| raw(&p.shuffle)) == Some("true") {
        q.insert("shuffle".into(), json!(true));
    }
    for (layer, key) in [
        (props.and_then(|p| g(&p.cor_fb_g)), "correct_layer"),
        (props.and_then(|p| g(&p.inc_fb_g)), "incorrect_layer"),
        (props.and_then(|p| g(&p.try_fb_g)), "try_again_layer"),
    ] {
        if let Some(layer) = layer
            .and_then(|g| scx.ids.get(g))
            .filter(|id| id.starts_with("layer"))
        {
            q.insert(key.into(), json!(layer));
        }
    }
    Some(Value::Object(q))
}

fn choice_text(scx: &SlideCx<'_>, r: &Radio) -> String {
    let plain = r
        .first::<Plain>()
        .map(|p| p.text().trim().to_string())
        .unwrap_or_default();
    if !plain.is_empty() {
        return plain.chars().take(1_000).collect();
    }
    let fields = [
        r.first::<Text>().map(Element::text),
        r.first::<FmtText>().map(Element::text),
    ];
    for field in fields.into_iter().flatten() {
        if let Some(t) = text::read(&field, scx.palette, scx.fonts) {
            let t = t.text.trim().to_string();
            if !t.is_empty() {
                return t.chars().take(1_000).collect();
            }
        }
    }
    // The text may live only in the Normal state's copy, directly or in the radio
    // that state draws (`stateLst/*/shapeLst/radio/text`).
    let state = r
        .first::<StateLst>()
        .and_then(|l| elements(&l.children).next());
    let inner = state
        .and_then(|s| s.child("shapeLst"))
        .into_iter()
        .flat_map(|l| l.elements().filter_map(|e| e.child("text")));
    state
        .and_then(|s| s.child("text"))
        .into_iter()
        .chain(inner)
        .filter_map(|f| text::read(&f.text(), scx.palette, scx.fonts))
        .map(|t| t.text.trim().chars().take(1_000).collect::<String>())
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| "Choice".to_string())
}
