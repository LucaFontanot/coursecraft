//! Triggers: event, action and conditions of each `trig` element, mapped to
//! CourseCraft triggers. Targets come from the `…G` reference attributes, never
//! from `actSubType` alone (see `docs/formats/story/slides.md`, "Triggers").
//! Anything without an equivalent is dropped and reported; runtime semantics
//! stay those of `docs/spec/triggers.md`.

use craft_xml::El;
use serde_json::{Map, Value, json};

use crate::NoteKind;
use crate::convert::Ctx;
use crate::objects::{PendingTrigger, SlideCx, state_name};
use crate::xml::{flag, guid, iso_duration_ms, num};

/// Most JavaScript kept from an Execute JavaScript trigger (the model's limit).
const MAX_JS_BYTES: usize = 64 * 1024;

/// What a slide knows that trigger conversion needs.
pub(crate) struct SlideInfo<'a> {
    /// CourseCraft layer ids in order, so `layer: Some(i)` names `layer_ids[i]`.
    pub(crate) layer_ids: &'a [String],
    pub(crate) has_question: bool,
}

/// Why a trigger was not converted, for the report.
struct Skip(String);

type Res<T> = Result<T, Skip>;

fn skip<T>(why: impl Into<String>) -> Res<T> {
    Err(Skip(why.into()))
}

/// Convert one pending trigger. `None` (with a report note) when it has no equivalent.
pub(crate) fn convert(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    info: &SlideInfo<'_>,
    p: &PendingTrigger<'_>,
) -> Option<Value> {
    let data = p.trig.child("data")?;
    match build(cx, scx, info, p, data) {
        Ok(Some(t)) => Some(t),
        Ok(None) => None,
        Err(Skip(why)) => {
            let kind = if why.starts_with("condition") {
                NoteKind::Condition
            } else {
                NoteKind::Trigger
            };
            cx.report.note(Some(scx.slide_no), kind, why);
            None
        }
    }
}

fn build(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    info: &SlideInfo<'_>,
    p: &PendingTrigger<'_>,
    data: &El,
) -> Res<Option<Value>> {
    let event = data.attr("event").unwrap_or_default();
    let action = data.attr("action").unwrap_or_default();
    // The player's own Next / Prev buttons already go to the next / previous slide.
    if matches!(event, "OnNextButtonClick" | "OnPrevButtonClick")
        && action == "jumpToSlide"
        && guid_in(data, "slide", "jumpG").is_none()
    {
        return Ok(None);
    }
    // A slide-level click with a player-frame button (`frame@actionG`) is the player's
    // own Prev / Next / Submit button, which CourseCraft's player already provides.
    if p.owner.is_none() && event == "OnClick" && guid_in(data, "frame", "actionG").is_some() {
        if matches!(action, "jumpToSlide" | "submitInteraction") {
            return Ok(None);
        }
        return skip("player button trigger");
    }
    let when = event_json(cx, scx, info, p, data, event)?;
    let act = action_json(cx, scx, info, data, action)?;
    let mut t = Map::new();
    t.insert("action".into(), act);
    t.insert("when".into(), when);
    if let Some(c) = conditions(cx, scx, p.trig.child("condLst"), p.owner.as_deref())? {
        t.insert("condition".into(), c);
    }
    if flag(data, "enabled") == Some(false) {
        t.insert("disabled".into(), json!(true));
    }
    Ok(Some(Value::Object(t)))
}

fn guid_in<'a>(data: &'a El, child: &str, attr: &str) -> Option<&'a str> {
    data.child(child).and_then(|c| guid(c, attr))
}

fn layer_field(info: &SlideInfo<'_>, p: &PendingTrigger<'_>) -> Option<String> {
    p.layer.and_then(|i| info.layer_ids.get(i).cloned())
}

fn owner(p: &PendingTrigger<'_>, event: &str) -> Res<String> {
    p.owner
        .clone()
        .map_or_else(|| skip(format!("event {event} on a slide")), Ok)
}

fn with_layer(mut m: Map<String, Value>, layer: Option<String>) -> Value {
    if let Some(l) = layer {
        m.insert("layer".into(), json!(l));
    }
    Value::Object(m)
}

fn event_json(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    info: &SlideInfo<'_>,
    p: &PendingTrigger<'_>,
    data: &El,
    event: &str,
) -> Res<Value> {
    let other = data.child("other");
    let layer = layer_field(info, p);
    let mut m = Map::new();
    let tag = match event {
        "OnClick" => {
            m.insert("object".into(), json!(owner(p, event)?));
            "click"
        }
        "OnMouseHover" | "OnHover" => {
            m.insert("object".into(), json!(owner(p, event)?));
            "hover_start"
        }
        // On an object, "timeline starts" is the object's own start on its timeline.
        "OnStart" => {
            match p.owner.as_deref().and_then(|o| scx.starts.get(o)) {
                Some(&ms) if ms > 0 => {
                    m.insert("event".into(), json!("timeline_reaches"));
                    m.insert("ms".into(), json!(ms));
                }
                _ => {
                    m.insert("event".into(), json!("timeline_starts"));
                }
            }
            return Ok(with_layer(m, layer));
        }
        "OnEnd" => {
            m.insert("event".into(), json!("timeline_ends"));
            return Ok(with_layer(m, layer));
        }
        "OnTimelineEvent" => {
            let ms = other
                .and_then(|o| o.attr("time"))
                .and_then(iso_duration_ms)
                .unwrap_or(0);
            m.insert("event".into(), json!("timeline_reaches"));
            m.insert("ms".into(), json!(ms));
            return Ok(with_layer(m, layer));
        }
        "OnVariableValueChange" => {
            let var = other
                .and_then(|o| guid(o, "varChangeG"))
                .and_then(|g| cx.variable_name(g))
                .map_or_else(
                    || skip("event OnVariableValueChange on an unknown variable"),
                    Ok,
                )?;
            m.insert("variable".into(), json!(var));
            "variable_changes"
        }
        "OnSliderMoves" | "OnDialTurns" => {
            let obj = owner(p, event)?;
            let var = scx.input_vars.get(&obj).cloned().map_or_else(
                || skip(format!("event {event} on an input without a variable")),
                Ok,
            )?;
            m.insert("variable".into(), json!(var));
            "variable_changes"
        }
        "OnMediaComplete" => {
            m.insert("object".into(), json!(owner(p, event)?));
            "media_ends"
        }
        "OnStateChange" => {
            m.insert("object".into(), json!(owner(p, event)?));
            "state_changes"
        }
        "OnAnimationComplete" => {
            let obj = owner(p, event)?;
            if let Some((target, path)) = other
                .and_then(|o| guid(o, "animationG"))
                .and_then(|g| scx.paths.get(g))
                && *target == obj
            {
                m.insert("path".into(), json!(path));
            }
            m.insert("object".into(), json!(obj));
            "animation_completes"
        }
        other => return skip(format!("event {other}")),
    };
    m.insert("event".into(), json!(tag));
    Ok(Value::Object(m))
}

fn object_ref(scx: &SlideCx<'_>, g: Option<&str>, what: &str) -> Res<String> {
    g.and_then(|g| scx.ids.get(g))
        .filter(|id| id.starts_with("obj"))
        .cloned()
        .map_or_else(
            || skip(format!("{what} on an object that was not imported")),
            Ok,
        )
}

fn action_json(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    info: &SlideInfo<'_>,
    data: &El,
    action: &str,
) -> Res<Value> {
    let other = data.child("other");
    let sub = data.attr("actSubType").unwrap_or_default();
    let v = match action {
        "jumpToSlide" => {
            let target = match guid_in(data, "slide", "jumpG") {
                Some(g) => match cx.slide_id(g) {
                    Some(id) => json!({ "id": id }),
                    None => return skip("jump to a slide that was not imported"),
                },
                None if sub == "prev" => json!("previous"),
                None => json!("next"),
            };
            json!({ "action": "jump_to_slide", "target": target })
        }
        "showSubSlide" => {
            let layer = guid_in(data, "sldLayer", "showG")
                .and_then(|g| scx.ids.get(g))
                .filter(|id| id.starts_with("layer"))
                .map_or_else(|| skip("show a layer that was not imported"), Ok)?;
            json!({ "action": "show_layer", "layer": layer })
        }
        "hideSubSlide" => match guid_in(data, "sldLayer", "hideG") {
            Some(g) if sub != "me" => {
                let layer = scx
                    .ids
                    .get(g)
                    .filter(|id| id.starts_with("layer"))
                    .map_or_else(|| skip("hide a layer that was not imported"), Ok)?;
                json!({ "action": "hide_layer", "layer": layer })
            }
            _ => json!({ "action": "hide_layer" }),
        },
        "changeShapeState" => {
            let shape = data.child("shape");
            let obj = object_ref(
                scx,
                shape.and_then(|s| guid(s, "setStateG")),
                "change state",
            )?;
            let state = state_name(
                shape
                    .and_then(|s| s.attr("setStateName"))
                    .unwrap_or("Normal"),
            );
            let known = state == "normal"
                || state == "hidden"
                || scx
                    .states
                    .get(&obj)
                    .is_some_and(|names| names.contains(&state));
            if !known {
                return skip("change to a state that was not imported");
            }
            json!({ "action": "change_state", "object": obj, "state": state })
        }
        "adjustVar" => set_variable(cx, other)?,
        "Move" => {
            let path = other
                .and_then(|o| guid(o, "motionPathG"))
                .and_then(|g| scx.paths.get(g))
                .map_or_else(|| skip("move on a path that was not imported"), Ok)?;
            json!({ "action": "move_on_path", "object": path.0, "path": path.1 })
        }
        "playMedia" | "pauseMedia" | "stopMedia" => {
            let obj = object_ref(scx, media_target(data), "media action")?;
            let tag = match action {
                "playMedia" => "play_media",
                "pauseMedia" => "pause_media",
                _ => "stop_media",
            };
            json!({ "action": tag, "object": obj })
        }
        "PauseTimeline" => json!({ "action": "pause_timeline" }),
        "ResumeTimeline" => json!({ "action": "resume_timeline" }),
        "submitInteraction" if info.has_question => json!({ "action": "submit_question" }),
        "submitInteraction" => return skip("submit a question that was not converted"),
        "exitProject" => json!({ "action": "exit_course" }),
        "CompleteCourse" => json!({ "action": "complete_course", "status": "completed" }),
        "ResetQuizSL" => json!({ "action": "retry_quiz" }),
        "jumpToFileUrl" => {
            let url = other
                .and_then(|o| o.attr("open"))
                .unwrap_or_default()
                .trim();
            if !(url.starts_with("http://")
                || url.starts_with("https://")
                || url.starts_with("mailto:"))
            {
                return skip("open a file or an unsupported link");
            }
            json!({ "action": "open_url", "url": url })
        }
        "executeJavaScript" => {
            let code = other.and_then(|o| o.attr("js")).unwrap_or_default();
            if code.trim().is_empty() || code.len() > MAX_JS_BYTES {
                return skip("JavaScript that is empty or too long");
            }
            json!({ "action": "run_javascript", "code": code })
        }
        other => return skip(format!("action {other}")),
    };
    Ok(v)
}

/// The media object a play / pause / stop action names: the first reference in its
/// `audio` or `video` element.
fn media_target(data: &El) -> Option<&str> {
    for child in ["audio", "video"] {
        if let Some(el) = data.child(child) {
            for (k, _) in &el.attrs {
                if k.ends_with('G')
                    && let Some(g) = guid(el, k)
                {
                    return Some(g);
                }
            }
        }
    }
    None
}

fn set_variable(cx: &mut Ctx<'_>, other: Option<&El>) -> Res<Value> {
    let other = other.map_or_else(|| skip("set an unknown variable"), Ok)?;
    let g = guid(other, "varG").map_or_else(|| skip("set an unknown variable"), Ok)?;
    let name = cx
        .user_variable_name(g)
        .map_or_else(|| skip("set a built-in or unknown variable"), Ok)?;
    let kind = cx.variable_kind(g).unwrap_or("text");
    let op = match other.attr("op").unwrap_or("ass") {
        "ass" => "assign",
        "add" | "plus" => "add",
        "sub" | "minus" => "subtract",
        "mul" | "mult" => "multiply",
        "div" | "divide" => "divide",
        "tgl" | "not" | "toggle" => "toggle",
        o => return skip(format!("variable operation {o}")),
    };
    let mut m = Map::new();
    m.insert("action".into(), json!("set_variable"));
    m.insert("variable".into(), json!(name));
    m.insert("op".into(), json!(op));
    if op != "toggle" {
        let value = if flag(other, "useVar") == Some(true) {
            // The source variable is named by GUID in `var1G`, or in `varVal1`.
            let source = guid(other, "var1G")
                .and_then(|g| cx.variable_name(g))
                .or_else(|| {
                    other
                        .attr("varVal1")
                        .and_then(|v| cx.variable_name(v).or_else(|| cx.variable_by_name(v)))
                })
                .map_or_else(|| skip("set from an unknown variable"), Ok)?;
            json!({ "variable": source })
        } else {
            literal(
                kind,
                other.attr("boolVal"),
                num(other, "dblVal"),
                other.attr("varVal1"),
            )
        };
        m.insert("value".into(), value);
    }
    Ok(Value::Object(m))
}

fn literal(kind: &str, b: Option<&str>, n: Option<f64>, s: Option<&str>) -> Value {
    match kind {
        "bool" => json!(matches!(b, Some("True" | "true"))),
        "num" => json!(n.unwrap_or(0.0)),
        _ => json!(s.unwrap_or_default()),
    }
}

/// `condLst`: conditions joined left to right by `andOr`; an OR starts a new group.
fn conditions(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    list: Option<&El>,
    owner: Option<&str>,
) -> Res<Option<Value>> {
    let Some(list) = list else { return Ok(None) };
    let mut groups: Vec<Vec<Value>> = Vec::new();
    for (i, c) in list.children("trigCond").take(64).enumerate() {
        let v = condition(cx, scx, c, owner)?;
        if i == 0 || c.attr("andOr") == Some("or") {
            groups.push(vec![v]);
        } else if let Some(g) = groups.last_mut() {
            g.push(v);
        }
    }
    let mut parts: Vec<Value> = groups
        .into_iter()
        .map(|mut g| {
            if g.len() == 1 {
                g.remove(0)
            } else {
                json!({ "all": g })
            }
        })
        .collect();
    Ok(match parts.len() {
        0 => None,
        1 => Some(parts.remove(0)),
        _ => Some(json!({ "any": parts })),
    })
}

fn condition(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, c: &El, owner: Option<&str>) -> Res<Value> {
    match c.attr("dataType").unwrap_or_default() {
        "state" => state_condition(scx, c, owner),
        "value" | "var" => compare_condition(cx, c),
        other => skip(format!("condition on {other}")),
    }
}

fn state_condition(scx: &SlideCx<'_>, c: &El, owner: Option<&str>) -> Res<Value> {
    let st = c
        .child("shapeState")
        .map_or_else(|| skip("condition on an object state"), Ok)?;
    let obj = match guid(st, "shapeG") {
        Some(g) => object_ref(scx, Some(g), "condition")?,
        None => owner
            .map(str::to_string)
            .map_or_else(|| skip("condition on an object state"), Ok)?,
    };
    let state = state_name(st.attr("name").unwrap_or("Normal"));
    let known = state == "normal"
        || state == "hidden"
        || scx.states.get(&obj).is_some_and(|n| n.contains(&state));
    if !known {
        return skip("condition on a state that was not imported");
    }
    let is = !matches!(st.attr("op"), Some("noteq" | "ne"));
    Ok(json!({ "object_state": { "object": obj, "state": state, "is": is } }))
}

fn compare_condition(cx: &mut Ctx<'_>, c: &El) -> Res<Value> {
    let g = guid(c, "varG").map_or_else(|| skip("condition on an unknown variable"), Ok)?;
    let variable = cx
        .variable_name(g)
        .map_or_else(|| skip("condition on an unsupported built-in variable"), Ok)?;
    let kind = cx.variable_kind(g).unwrap_or("text").to_string();
    let (first, second) = if c.attr("dataType") == Some("var") {
        let other = guid(c, "varG2")
            .and_then(|g2| cx.variable_name(g2))
            .map_or_else(|| skip("condition on an unknown variable"), Ok)?;
        (json!({ "variable": other }), None)
    } else {
        (
            literal(
                &kind,
                c.attr("boolVal"),
                num(c, "floatVal1"),
                c.attr("strVal1"),
            ),
            Some(literal(
                &kind,
                c.attr("boolVal"),
                num(c, "floatVal2"),
                c.attr("strVal2"),
            )),
        )
    };
    let cmp = |op: &str, value: Value| json!({ "compare": { "variable": variable, "op": op, "value": value } });
    Ok(match c.attr("op").unwrap_or("eq") {
        "eq" => cmp("eq", first),
        "noteq" | "ne" => cmp("ne", first),
        "lt" => cmp("lt", first),
        "lte" => cmp("le", first),
        "gt" => cmp("gt", first),
        "gte" => cmp("ge", first),
        "eqIgnore" => cmp("eq_ignore_case", first),
        "noteqIgnore" => json!({ "not": cmp("eq_ignore_case", first) }),
        "contains" | "cont" => cmp("contains", first),
        "btw" => match second {
            Some(hi) => json!({ "all": [cmp("ge", first), cmp("le", hi)] }),
            None => return skip("condition between two variables"),
        },
        other => return skip(format!("condition operator {other}")),
    })
}
