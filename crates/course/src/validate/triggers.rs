use crate::{
    Action, Condition, Course, Event, Group, Layer, Object, ObjectKind, QuestionKind, Slide,
    SlideTarget, TimelineTarget, URL_WINDOW_RANGE, UrlWindow, ValueKind, ValueSource, VarOp,
};

use super::{Ctx, MAX_CONDITION_DEPTH};

enum TargetRef<'a> {
    Object(&'a Object),
    InteractiveGroup(&'a Group),
}

fn check_object_ref(cx: &mut Ctx<'_>, slide: &Slide, id: &str) -> Option<()> {
    if slide.object(id).is_none() {
        cx.err(format!("object {id:?} is not on slide {:?}", slide.id));
        return None;
    }
    Some(())
}

fn check_object_or_interactive_group_ref<'a>(
    cx: &mut Ctx<'_>,
    slide: &'a Slide,
    id: &str,
) -> Option<TargetRef<'a>> {
    if let Some((o, _)) = slide.object(id) {
        return Some(TargetRef::Object(o));
    }
    if let Some((g, _)) = slide.interactive_group(id) {
        return Some(TargetRef::InteractiveGroup(g));
    }
    if slide.group(id).is_some() || !slide.group_members(id).is_empty() {
        cx.err(format!(
            "group {id:?} on slide {:?} is not an interactive group",
            slide.id
        ));
    } else {
        cx.err(format!("object {id:?} is not on slide {:?}", slide.id));
    }
    None
}

pub(super) fn check_layer_ref(cx: &mut Ctx<'_>, slide: &Slide, id: &str) {
    if slide.layer(id).is_none() {
        cx.err(format!("layer {id:?} is not on slide {:?}", slide.id));
    }
}

pub(super) fn check_trigger(
    course: &Course,
    cx: &mut Ctx<'_>,
    slide: &Slide,
    owner: Option<&Layer>,
    t: &crate::Trigger,
) {
    cx.with_field("when", |cx| check_event(course, cx, slide, &t.when));
    if cx.should_stop() {
        return;
    }
    cx.with_field("action", |cx| {
        check_action(course, cx, slide, owner, &t.action);
        warn_if_leaving_again(cx, t);
    });
    if cx.should_stop() {
        return;
    }
    if let Some(c) = &t.condition {
        cx.with_field("condition", |cx| check_condition(course, cx, slide, c, 1));
    }
}

fn check_timeline_reaches_event(
    cx: &mut Ctx<'_>,
    slide: &Slide,
    ms: u32,
    layer: Option<&str>,
    cue: Option<&str>,
) {
    let target_layer = layer.and_then(|l| slide.layer(l));
    if let Some(l) = layer
        && target_layer.is_none()
    {
        check_layer_ref(cx, slide, l);
        return;
    }
    let (len, cues) = match target_layer {
        Some(l) => (l.duration_ms, l.cue_points.as_slice()),
        None => (slide.duration_ms, slide.cue_points.as_slice()),
    };
    if let Some(cue_id) = cue {
        match cues.iter().find(|c| c.id == cue_id) {
            Some(c) if c.at_ms > len => {
                if !cx.skip_warnings {
                    cx.warn(format!(
                        "timeline_reaches cue {cue_id:?} ({} ms) is past the timeline end ({len} ms) and never fires",
                        c.at_ms
                    ));
                }
            }
            Some(_) => {}
            None => cx.err(format!("cue {cue_id:?} is not defined on this timeline")),
        }
    } else if !cx.skip_warnings && ms > len {
        cx.warn(format!(
            "timeline_reaches {ms} ms is past the timeline end ({len} ms) and never fires"
        ));
    }
}

fn warn_if_not_draggable(cx: &mut Ctx<'_>, slide: &Slide, object: &str) {
    if !cx.skip_warnings
        && let Some((o, _)) = slide.object(object)
        && o.drag.is_none()
        && !slide.question.as_ref().is_some_and(|q| {
            q.kind == QuestionKind::DragDrop && q.drag_items.iter().any(|d| d.item == o.id)
        })
    {
        cx.warn(format!(
            "object {object:?} is not draggable; dropped_on trigger never fires"
        ));
    }
}

fn check_media_event(course: &Course, cx: &mut Ctx<'_>, slide: &Slide, object: &str, event: &str) {
    if object == crate::BACKGROUND_AUDIO_ID {
        if course.background_audio.is_none() {
            cx.err("the course has no background audio");
        }
        return;
    }
    if check_object_ref(cx, slide, object).is_some()
        && !cx.skip_warnings
        && let Some((o, _)) = slide.object(object)
        && !matches!(
            o.kind,
            ObjectKind::Audio { .. } | ObjectKind::Video { .. } | ObjectKind::Lottie { .. }
        )
    {
        cx.warn(format!(
            "object {object:?} is not a media object; {event} trigger never fires"
        ));
    }
}

fn check_media_reaches_event(cx: &mut Ctx<'_>, slide: &Slide, object: &str, ms: u32) {
    if object == crate::BACKGROUND_AUDIO_ID {
        cx.err(
            "media_reaches needs an audio or video object on the slide, not the background audio",
        );
        return;
    }
    if check_object_ref(cx, slide, object).is_none() || cx.skip_warnings {
        return;
    }
    let Some((o, _)) = slide.object(object) else {
        return;
    };
    let (ObjectKind::Audio { trim, cuts, .. } | ObjectKind::Video { trim, cuts, .. }) = &o.kind
    else {
        cx.warn(format!(
            "object {object:?} is not an audio or video object; media_reaches trigger never fires"
        ));
        return;
    };
    let at = f64::from(ms);
    let map = crate::ClipMap::new(*trim, cuts, None);
    let past_end = map.effective_end_ms().is_some_and(|end| at > end as f64);
    if past_end || map.removed_at_f64(at).is_some() {
        cx.warn(format!(
            "media_reaches {ms} ms is in a part of {object:?} that does not play; the trigger never fires"
        ));
    }
}

/// Whether the player ever gives the keyboard focus to `object`: the controls,
/// and everything a pointer trigger makes clickable.
fn can_take_focus(slide: &Slide, object: &Object) -> bool {
    object.kind.input_kind().is_some()
        || object.drag.is_some()
        || matches!(
            object.kind,
            ObjectKind::Button { .. }
                | ObjectKind::Hotspot { .. }
                | ObjectKind::Marker { .. }
                | ObjectKind::ScrollPanel { .. }
                | ObjectKind::Video { .. }
                | ObjectKind::Image { zoomable: true, .. }
        )
        || slide
            .triggers
            .iter()
            .chain(slide.layers.iter().flat_map(|l| l.triggers.iter()))
            .filter(|t| !t.disabled)
            .any(|t| match &t.when {
                Event::Click { object: o }
                | Event::DoubleClick { object: o }
                | Event::RightClick { object: o }
                | Event::HoverStart { object: o, .. }
                | Event::HoverEnd { object: o } => *o == object.id,
                _ => false,
            })
}

fn check_focus_event(cx: &mut Ctx<'_>, slide: &Slide, object: &str) {
    if let Some(TargetRef::Object(o)) = check_object_or_interactive_group_ref(cx, slide, object)
        && !cx.skip_warnings
        && (o.decorative || !can_take_focus(slide, o))
    {
        cx.warn(format!(
            "object {object:?} never takes the keyboard focus; focus trigger never fires"
        ));
    }
}

fn check_slider_event(cx: &mut Ctx<'_>, slide: &Slide, object: &str) {
    if check_object_ref(cx, slide, object).is_some()
        && !cx.skip_warnings
        && let Some((o, _)) = slide.object(object)
        && !matches!(o.kind, ObjectKind::Slider { .. } | ObjectKind::Dial { .. })
    {
        cx.warn(format!(
            "object {object:?} is not a slider or a dial; slider_released trigger never fires"
        ));
    }
}

fn check_open_file(course: &Course, cx: &mut Ctx<'_>, resource: &str) {
    if course.file_resource(resource).is_some() {
        return;
    }
    if course.resources.iter().any(|r| r.id == resource) {
        cx.err(format!(
            "resource {resource:?} is a link, not a file; use open_url for a link"
        ));
    } else {
        cx.err(format!("resource {resource:?} does not exist"));
    }
}

/// Actions that leave the slide do nothing in a `slide_left` trigger: the
/// learner is already on the way to another slide.
fn warn_if_leaving_again(cx: &mut Ctx<'_>, t: &crate::Trigger) {
    if !cx.skip_warnings && t.when == Event::SlideLeft && action_leaves(&t.action) {
        cx.warn("a slide_left trigger cannot open another slide, restart or exit; the action is ignored");
    }
}

fn action_leaves(action: &Action) -> bool {
    matches!(
        action,
        Action::JumpToSlide { .. }
            | Action::LightboxSlide { .. }
            | Action::CloseLightbox
            | Action::RestartCourse { confirm: false }
            | Action::RetryQuiz
            | Action::ReviewQuiz
            | Action::ExitReview
            | Action::ExitCourse
    )
}

fn check_marker_event(cx: &mut Ctx<'_>, slide: &Slide, object: &str) {
    if check_object_ref(cx, slide, object).is_some()
        && !cx.skip_warnings
        && let Some((o, _)) = slide.object(object)
        && !matches!(o.kind, ObjectKind::Marker { .. })
    {
        cx.warn(format!(
            "object {object:?} is not a marker; marker trigger never fires"
        ));
    }
}

fn check_event(course: &Course, cx: &mut Ctx<'_>, slide: &Slide, e: &Event) {
    match e {
        Event::TimelineStarts { layer } | Event::TimelineEnds { layer } => {
            if let Some(l) = layer {
                check_layer_ref(cx, slide, l);
            }
        }
        Event::TimelineReaches { ms, layer, cue } => {
            check_timeline_reaches_event(cx, slide, *ms, layer.as_deref(), cue.as_deref());
        }
        Event::MediaEnds { object } => {
            check_media_event(course, cx, slide, object, "media_ends");
        }
        Event::Click { object }
        | Event::DoubleClick { object }
        | Event::ClickOutside { object }
        | Event::HoverStart { object, .. }
        | Event::HoverEnd { object } => {
            let _ = check_object_or_interactive_group_ref(cx, slide, object);
        }
        Event::MarkerOpened { object } | Event::MarkerClosed { object } => {
            check_marker_event(cx, slide, object);
        }
        Event::RightClick { object } => {
            let _ = check_object_or_interactive_group_ref(cx, slide, object);
        }
        Event::FocusGained { object } | Event::FocusLost { object } => {
            check_focus_event(cx, slide, object);
        }
        Event::MediaStarts { object } => {
            check_media_event(course, cx, slide, object, "media_starts");
        }
        Event::MediaPauses { object } => {
            check_media_event(course, cx, slide, object, "media_pauses");
        }
        Event::MediaReaches { object, ms } => {
            check_media_reaches_event(cx, slide, object, *ms);
        }
        Event::SliderReleased { object } => check_slider_event(cx, slide, object),
        Event::LayerShown { layer } | Event::LayerHidden { layer } => {
            check_layer_ref(cx, slide, layer);
        }
        Event::SlideLeft => {}
        Event::PlayerButtonPressed { button, .. } => {
            super::player_buttons::check_player_button_event(course, cx, slide, *button);
        }
        Event::CueReached { object, cue } => {
            if check_object_ref(cx, slide, object).is_some()
                && let Some((o, _)) = slide.object(object)
            {
                match &o.kind {
                    ObjectKind::Video { cues, .. } => {
                        if !cues.iter().any(|c| c.id == *cue) {
                            cx.err(format!(
                                "cue {cue:?} is not defined on video object {object:?}"
                            ));
                        }
                    }
                    _ => cx.err(format!("object {object:?} is not a video")),
                }
            }
        }
        Event::StateChanges { object, to } => {
            match check_object_or_interactive_group_ref(cx, slide, object) {
                Some(TargetRef::Object(o)) => {
                    if let Some(to) = to
                        && !o.has_state(to)
                        && !crate::BUILTIN_STATES.contains(&to.as_str())
                        && !crate::is_auto_builtin_state(to)
                    {
                        cx.err(format!("state {to:?} is not defined on object {object:?}"));
                    }
                }
                Some(TargetRef::InteractiveGroup(g)) => {
                    if let Some(to) = to
                        && !slide.group_has_state(&g.id, to)
                        && !crate::BUILTIN_STATES.contains(&to.as_str())
                        && !crate::is_auto_builtin_state(to)
                    {
                        cx.err(format!(
                            "state {to:?} is not defined on interactive group {:?}",
                            g.id
                        ));
                    }
                }
                None => {}
            }
        }
        Event::VariableChanges { variable } => {
            if crate::is_timer_remaining_variable_on(slide, variable) {
                // `Timer.<id>.Remaining` fires once per whole-second change.
            } else if crate::builtin_variable_kind(variable).is_some() {
                // Built-ins fire when their value changes (clocks once a second).
            } else if course.variable(variable).is_none() {
                cx.err(format!("variable {variable:?} does not exist"));
            }
        }
        Event::TimerEnds { timer } => {
            if check_object_ref(cx, slide, timer).is_some()
                && let Some((o, _)) = slide.object(timer)
                && !matches!(o.kind, ObjectKind::Timer { .. })
            {
                cx.err(format!("object {timer:?} is not a timer"));
            }
        }
        Event::KeyPressed { key, object } => {
            if !crate::is_valid_trigger_key(key) {
                cx.err(format!(
                    "invalid key {key:?}; must be a-z, 0-9, arrow_up, arrow_down, arrow_left, arrow_right, enter, space, or escape"
                ));
            }
            if !cx.should_stop()
                && let Some(obj) = object
            {
                let _ = check_object_or_interactive_group_ref(cx, slide, obj);
            }
        }
        Event::DroppedOn { object, target } => {
            if check_object_ref(cx, slide, object).is_some() {
                warn_if_not_draggable(cx, slide, object);
            }
            if !cx.should_stop() {
                let _ = check_object_ref(cx, slide, target);
            }
        }
        Event::ObjectsIntersect { a, b } | Event::ObjectsStopIntersecting { a, b } => {
            let _ = check_object_ref(cx, slide, a);
            if !cx.should_stop() {
                let _ = check_object_ref(cx, slide, b);
            }
        }
        Event::Submit => {
            if !cx.skip_warnings && slide.question.is_none() {
                cx.warn("submit trigger on a slide without a question never fires");
            }
        }
        Event::ChoiceSelected { choice } => match &slide.question {
            None => {
                if !cx.skip_warnings {
                    cx.warn("choice_selected trigger on a slide without a question never fires");
                }
            }
            Some(q) => {
                if let Some(id) = choice
                    && !q.choices.iter().any(|c| &c.id == id)
                {
                    cx.err(format!(
                        "choice {id:?} is not a choice of this slide's question"
                    ));
                }
            }
        },
        Event::AnimationCompletes { object, path } => {
            if check_object_ref(cx, slide, object).is_some()
                && let (Some(path_id), Some((obj, _))) = (path, slide.object(object))
                && !obj.motion_paths.iter().any(|mp| mp.id == *path_id)
            {
                cx.err(format!(
                    "motion path {path_id:?} is not defined on object {object:?}"
                ));
            }
        }
    }
}

pub(super) fn check_action(
    course: &Course,
    cx: &mut Ctx<'_>,
    slide: &Slide,
    owner: Option<&Layer>,
    a: &Action,
) {
    match a {
        Action::JumpToSlide {
            target: SlideTarget::Id(id),
        } => {
            if course.play_slide(id).is_none() {
                cx.err(format!("slide {id:?} does not exist"));
            }
        }
        Action::JumpToSlide {
            target: SlideTarget::Scene(id),
        } => match course.scenes.iter().find(|s| s.id == *id) {
            None => cx.err(format!("scene {id:?} does not exist")),
            Some(sc) if sc.slides.is_empty() => {
                if !cx.skip_warnings {
                    cx.warn(format!("scene {id:?} has no slides"));
                }
            }
            Some(_) => {}
        },
        Action::SeekTimeline {
            ms,
            cue,
            end,
            timeline,
        } => {
            let to = match (cue, end) {
                (Some(_), true) => {
                    cx.err("seek_timeline goes to a cue or to the end, not both");
                    return;
                }
                (Some(cue), false) => SeekTo::Cue(cue),
                (None, true) => SeekTo::End,
                (None, false) => SeekTo::Time(*ms),
            };
            check_seek(cx, slide, owner, to, timeline.as_ref());
        }
        Action::SetFocus { object } => {
            if let Some(TargetRef::Object(o)) =
                check_object_or_interactive_group_ref(cx, slide, object)
                && !cx.skip_warnings
                && (o.decorative || !can_take_focus(slide, o))
            {
                cx.warn(format!(
                    "object {object:?} never takes the keyboard focus; set_focus does nothing"
                ));
            }
        }
        Action::StopAllMedia | Action::ResetObjectStates => {}
        Action::JumpToSlide { .. }
        | Action::PauseTimeline {
            timeline: None | Some(TimelineTarget::Slide),
        }
        | Action::ResumeTimeline {
            timeline: None | Some(TimelineTarget::Slide),
        }
        | Action::SubmitResults
        | Action::RetryQuiz
        | Action::ReviewQuiz
        | Action::ExitReview
        | Action::PrintSlide
        | Action::PrintResults
        | Action::CompleteCourse { .. }
        | Action::ExitCourse
        | Action::RestartCourse { .. }
        | Action::CloseLightbox => {}
        Action::LightboxSlide { slide: target } => {
            if target == &slide.id {
                cx.err("lightbox_slide cannot open the slide it is already on");
            } else if course.play_slide(target).is_none() {
                cx.err(format!("slide {target:?} does not exist"));
            }
        }
        Action::ShowLayer { layer, .. } => check_layer_ref(cx, slide, layer),
        Action::PauseTimeline {
            timeline: Some(TimelineTarget::Layer(l)),
        }
        | Action::ResumeTimeline {
            timeline: Some(TimelineTarget::Layer(l)),
        } => check_layer_ref(cx, slide, l),
        Action::HideLayer { layer: Some(l) } => check_layer_ref(cx, slide, l),
        Action::HideLayer { layer: None } => {
            if owner.is_none() {
                cx.err("hide_layer without `layer` hides the trigger's own layer, but this trigger is on the base layer");
            }
        }
        Action::ChangeState { object, state } => {
            match check_object_or_interactive_group_ref(cx, slide, object) {
                Some(TargetRef::Object(o)) if !o.has_state(state) => {
                    cx.err(format!(
                        "state {state:?} is not defined on object {object:?}"
                    ));
                }
                Some(TargetRef::InteractiveGroup(g)) if !slide.group_has_state(&g.id, state) => {
                    cx.err(format!(
                        "state {state:?} is not defined on interactive group {:?}",
                        g.id
                    ));
                }
                _ => {}
            }
        }
        Action::SetVariable {
            variable,
            op,
            value,
        } => check_set_variable(course, cx, slide, variable, *op, value.as_ref()),
        Action::PlayMedia { object }
        | Action::PauseMedia { object }
        | Action::ToggleMedia { object }
        | Action::StopMedia { object } => {
            if object == crate::BACKGROUND_AUDIO_ID {
                if course.background_audio.is_none() {
                    cx.err("the course has no background audio");
                }
            } else if check_object_ref(cx, slide, object).is_some()
                && let Some((o, _)) = slide.object(object)
                && !matches!(
                    o.kind,
                    ObjectKind::Audio { .. } | ObjectKind::Video { .. } | ObjectKind::Lottie { .. }
                )
            {
                cx.err(format!("object {object:?} is not a media object"));
            }
        }
        Action::StartTimer { timer }
        | Action::PauseTimer { timer }
        | Action::ResetTimer { timer } => {
            if check_object_ref(cx, slide, timer).is_some()
                && let Some((o, _)) = slide.object(timer)
                && !matches!(o.kind, ObjectKind::Timer { .. })
            {
                cx.err(format!("object {timer:?} is not a timer"));
            }
        }
        Action::SubmitQuestion => {
            if slide.question.is_none() {
                cx.err("submit_question on a slide without a question");
            }
        }
        Action::OpenUrl { url, window } => check_open_url(cx, url, window.as_ref()),
        Action::OpenFile { resource, .. } => check_open_file(course, cx, resource),
        Action::RunJavaScript { code } => {
            if code.len() > crate::MAX_JAVASCRIPT_BYTES {
                cx.err(format!(
                    "run_javascript code must be at most {} bytes",
                    crate::MAX_JAVASCRIPT_BYTES
                ));
            }
            cx.warn("Uses JavaScript, which runs in the published web and desktop players (not in editor preview)");
        }
        Action::MoveOnPath { object, path } => {
            if check_object_ref(cx, slide, object).is_some()
                && let Some((obj, _)) = slide.object(object)
                && !obj.motion_paths.iter().any(|mp| mp.id == *path)
            {
                cx.err(format!(
                    "motion path {path:?} is not defined on object {object:?}"
                ));
            }
        }
        Action::MoveToStart {
            object,
            duration_ms,
            ..
        } => {
            check_object_ref(cx, slide, object);
            if *duration_ms > 60_000 {
                cx.err("move_to_start duration_ms must be 0..=60000");
            }
        }
        Action::Emphasize { object, emphasis } => check_emphasize(cx, slide, object, emphasis),
    }
}

fn check_open_url(cx: &mut Ctx<'_>, url: &str, window: Option<&UrlWindow>) {
    if let Some(UrlWindow::Popup { width, height }) = window
        && !(URL_WINDOW_RANGE.contains(width) && URL_WINDOW_RANGE.contains(height))
    {
        cx.err(format!(
            "the width and height of an open_url window must be {} to {} pixels",
            URL_WINDOW_RANGE.start(),
            URL_WINDOW_RANGE.end()
        ));
    }
    if !(url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:")) {
        cx.err("open_url only allows http(s):// and mailto: links");
    }
}

/// Where a `seek_timeline` goes.
enum SeekTo<'a> {
    Time(u32),
    Cue(&'a str),
    End,
}

fn check_seek(
    cx: &mut Ctx<'_>,
    slide: &Slide,
    owner: Option<&Layer>,
    to: SeekTo<'_>,
    timeline: Option<&TimelineTarget>,
) {
    let layer = match timeline {
        Some(TimelineTarget::Layer(id)) => {
            check_layer_ref(cx, slide, id);
            match slide.layer(id) {
                Some(layer) => Some(layer),
                None => return,
            }
        }
        Some(TimelineTarget::Slide) => None,
        None => owner,
    };
    let (duration, cues) = match layer {
        Some(layer) => (layer.duration_ms, &layer.cue_points),
        None => (slide.duration_ms, &slide.cue_points),
    };
    let ms = match to {
        SeekTo::End => return,
        SeekTo::Time(ms) => ms,
        SeekTo::Cue(id) => match cues.iter().find(|cue| cue.id == id) {
            Some(cue) => cue.at_ms,
            None => {
                cx.err(format!("cue {id:?} is not defined on this timeline"));
                return;
            }
        },
    };
    if ms > duration && !cx.skip_warnings {
        cx.warn(format!(
            "seek_timeline to {ms} ms is past the end of the timeline ({duration} ms); it goes to the end"
        ));
    }
}

fn check_emphasize(cx: &mut Ctx<'_>, slide: &Slide, object: &str, emphasis: &crate::Emphasis) {
    if check_object_ref(cx, slide, object).is_some()
        && slide
            .object(object)
            .is_some_and(|(o, _)| matches!(o.kind, crate::ObjectKind::Spotlight { .. }))
    {
        cx.err(format!(
            "object {object:?} is a spotlight, which takes no emphasis"
        ));
    }
    if emphasis.effect.def().is_none() && !cx.skip_warnings {
        cx.warn(format!(
            "unknown emphasis effect `{}`; it plays as `{}`",
            emphasis.effect.id,
            crate::FALLBACK_EMPHASIS
        ));
    }
    if emphasis.duration_ms == 0 || emphasis.duration_ms > 60000 {
        cx.err("emphasis duration_ms must be 1..=60000");
    }
    if emphasis.repeat == 0 || emphasis.repeat > crate::MAX_EMPHASIS_REPEAT {
        cx.err(format!(
            "emphasis repeat must be 1..={}",
            crate::MAX_EMPHASIS_REPEAT
        ));
    }
}

fn resolve_var_kind(course: &Course, slide: Option<&Slide>, name: &str) -> Option<ValueKind> {
    crate::builtin_variable_kind(name)
        .or_else(|| {
            if let Some(slide) = slide
                && crate::is_timer_remaining_variable_on(slide, name)
            {
                Some(ValueKind::Number)
            } else {
                None
            }
        })
        .or_else(|| course.variable(name).map(|def| def.value.kind()))
}

fn check_set_variable(
    course: &Course,
    cx: &mut Ctx<'_>,
    slide: &Slide,
    variable: &str,
    op: VarOp,
    value: Option<&ValueSource>,
) {
    if crate::builtin_variable_kind(variable).is_some()
        || crate::timer_id_for_remaining_variable(variable).is_some()
    {
        cx.err("read-only built-in variable");
        return;
    }
    let Some(def) = course.variable(variable) else {
        cx.err(format!("variable {variable:?} does not exist"));
        return;
    };
    let kind = def.value.kind();
    match op {
        VarOp::Toggle => {
            if kind != ValueKind::Bool {
                cx.err(format!(
                    "toggle needs a true/false variable; {variable:?} is {kind:?}"
                ));
            }
        }
        VarOp::Append => {
            if kind != ValueKind::Text {
                cx.err(format!(
                    "append needs a text variable; {variable:?} is {kind:?}"
                ));
            }
            match value {
                None => cx.err("append needs a value"),
                Some(ValueSource::Constant(_)) => {}
                Some(ValueSource::Variable { variable: src }) => {
                    if resolve_var_kind(course, Some(slide), src).is_none() {
                        cx.err(format!("variable {src:?} does not exist"));
                    }
                }
                Some(ValueSource::Random { random }) => check_random(course, cx, slide, random),
            }
        }
        VarOp::Absolute => {
            if kind != ValueKind::Number {
                cx.err(format!(
                    "{op:?} needs a number variable; {variable:?} is {kind:?}"
                ));
            }
        }
        VarOp::Assign => match value {
            None => cx.err("assign needs a value"),
            Some(ValueSource::Constant(v)) => {
                if v.kind() != kind {
                    cx.err(format!("{variable:?} is {kind:?}, value is {:?}", v.kind()));
                }
            }
            Some(ValueSource::Variable { variable: src }) => {
                match resolve_var_kind(course, Some(slide), src) {
                    None => cx.err(format!("variable {src:?} does not exist")),
                    Some(src_kind) if src_kind != kind => cx.err(format!(
                        "{variable:?} is {kind:?}, source variable {src:?} is {src_kind:?}"
                    )),
                    Some(_) => {}
                }
            }
            Some(ValueSource::Random { random }) => {
                if kind != ValueKind::Number {
                    cx.err(format!(
                        "a random value needs a number variable; {variable:?} is {kind:?}"
                    ));
                }
                check_random(course, cx, slide, random);
            }
        },
        VarOp::Add
        | VarOp::Subtract
        | VarOp::Multiply
        | VarOp::Divide
        | VarOp::Modulo
        | VarOp::Min
        | VarOp::Max
        | VarOp::Round => {
            if kind != ValueKind::Number {
                cx.err(format!(
                    "{op:?} needs a number variable; {variable:?} is {kind:?}"
                ));
            }
            match value {
                Some(ValueSource::Constant(crate::Value::Number(n))) if n.is_finite() => {
                    if op.divides() && *n == 0.0 {
                        cx.err("divide by zero");
                    }
                    if op == VarOp::Round
                        && (n.fract() != 0.0
                            || !(0.0..=f64::from(crate::MAX_ROUND_DECIMALS)).contains(n))
                    {
                        cx.err(format!(
                            "round needs a whole number of decimals from 0 to {}",
                            crate::MAX_ROUND_DECIMALS
                        ));
                    }
                }
                Some(ValueSource::Variable { variable: src }) => {
                    match resolve_var_kind(course, Some(slide), src) {
                        None => cx.err(format!("variable {src:?} does not exist")),
                        Some(src_kind) if src_kind != ValueKind::Number => cx.err(format!(
                            "{op:?} needs a number variable; {src:?} is {src_kind:?}"
                        )),
                        Some(_) => {}
                    }
                }
                Some(ValueSource::Random { random }) => {
                    check_random(course, cx, slide, random);
                    if op.divides()
                        && random
                            .whole_bounds()
                            .is_some_and(|(lo, hi)| lo <= 0 && hi >= 0)
                    {
                        cx.warn("the random range includes 0; dividing by 0 leaves the variable unchanged");
                    }
                }
                None if op == VarOp::Round => {}
                _ => cx.err(format!("{op:?} needs a finite number value")),
            }
        }
    }
}

fn check_random(course: &Course, cx: &mut Ctx<'_>, slide: &Slide, random: &crate::RandomRange) {
    for name in [&random.min, &random.max]
        .into_iter()
        .filter_map(crate::RandomBound::as_variable)
    {
        match resolve_var_kind(course, Some(slide), name) {
            None => cx.err(format!("variable {name:?} does not exist")),
            Some(ValueKind::Number) => {}
            Some(kind) => cx.err(format!(
                "a random range needs number variables; {name:?} is {kind:?}"
            )),
        }
    }
    // A variable end is only known in play.
    if random.whole_bounds_with(|_| Some(0.0)).is_none() {
        cx.err(format!(
            "random range bounds must be finite numbers within ±{}",
            crate::RANDOM_BOUND_LIMIT
        ));
    }
}

pub(super) fn check_course_condition(
    course: &Course,
    cx: &mut Ctx<'_>,
    c: &Condition,
    depth: usize,
) {
    if depth > MAX_CONDITION_DEPTH {
        cx.err(format!(
            "condition nested deeper than {MAX_CONDITION_DEPTH}"
        ));
        return;
    }
    match c {
        Condition::All(list) | Condition::Any(list) => {
            if list.is_empty() {
                cx.err("empty condition group");
            }
            for (i, item) in list.iter().enumerate() {
                cx.with_index(i, |cx| check_course_condition(course, cx, item, depth + 1));
                if cx.should_stop() {
                    return;
                }
            }
        }
        Condition::Not(inner) => {
            cx.with_field("not", |cx| {
                check_course_condition(course, cx, inner, depth + 1)
            });
        }
        Condition::Compare {
            variable,
            op,
            value,
        } => {
            check_compare_condition(course, None, cx, variable, *op, value);
        }
        Condition::ObjectState { .. } => {
            cx.err("course-level tracking cannot test object states; use a variable instead");
        }
        // The runtime remembers visited objects per slide, and only those a condition
        // on that slide names, so there is no answer for the course as a whole.
        Condition::ObjectVisited { .. } => {
            cx.err("course-level tracking cannot test visited objects; use a variable instead");
        }
    }
}

fn check_compare_condition(
    course: &Course,
    slide: Option<&Slide>,
    cx: &mut Ctx<'_>,
    variable: &str,
    op: crate::CmpOp,
    value: &ValueSource,
) {
    if slide.is_none() && crate::timer_id_for_remaining_variable(variable).is_some() {
        cx.err(format!(
            "course-level tracking cannot read slide-scoped timer variable {variable:?}"
        ));
        return;
    }
    if slide.is_none()
        && let ValueSource::Variable { variable: rhs } = value
        && crate::timer_id_for_remaining_variable(rhs).is_some()
    {
        cx.err(format!(
            "course-level tracking cannot read slide-scoped timer variable {rhs:?}"
        ));
        return;
    }
    let kind = resolve_var_kind(course, slide, variable);
    match kind {
        None => cx.err(format!("variable {variable:?} does not exist")),
        Some(kind) => {
            match value {
                _ if op == crate::CmpOp::IsEmpty => {}
                ValueSource::Constant(v) => {
                    if v.kind() != kind {
                        cx.err(format!(
                            "{variable:?} is {kind:?}, compared with {:?}",
                            v.kind()
                        ));
                    }
                }
                ValueSource::Variable { variable: rhs } => {
                    match resolve_var_kind(course, slide, rhs) {
                        None => cx.err(format!("variable {rhs:?} does not exist")),
                        Some(rhs_kind) if rhs_kind != kind => {
                            if !cx.skip_warnings {
                                cx.warn(format!(
                                    "{variable:?} is {kind:?}, compared with {rhs:?} ({rhs_kind:?})"
                                ));
                            }
                        }
                        Some(_) => {}
                    }
                }
                ValueSource::Random { .. } => {
                    cx.err("a condition cannot compare with a random value");
                }
            }
            let ordered = matches!(
                op,
                crate::CmpOp::Lt | crate::CmpOp::Le | crate::CmpOp::Gt | crate::CmpOp::Ge
            );
            if ordered && kind != ValueKind::Number {
                cx.err(format!("{op:?} only compares numbers"));
            }
            if op.text_only() && kind != ValueKind::Text {
                let msg = if op == crate::CmpOp::Contains {
                    "contains only applies to text".to_owned()
                } else {
                    format!("{op:?} only applies to text")
                };
                cx.err(msg);
            }
        }
    }
}

pub(super) fn check_condition(
    course: &Course,
    cx: &mut Ctx<'_>,
    slide: &Slide,
    c: &Condition,
    depth: usize,
) {
    if depth > MAX_CONDITION_DEPTH {
        cx.err(format!(
            "condition nested deeper than {MAX_CONDITION_DEPTH}"
        ));
        return;
    }
    match c {
        Condition::All(list) | Condition::Any(list) => {
            if list.is_empty() {
                cx.warn("empty condition group");
            }
            for (i, c) in list.iter().enumerate() {
                cx.with_index(i, |cx| check_condition(course, cx, slide, c, depth + 1));
                if cx.should_stop() {
                    return;
                }
            }
        }
        Condition::Not(inner) => {
            cx.with_field("not", |cx| {
                check_condition(course, cx, slide, inner, depth + 1)
            });
        }
        Condition::Compare {
            variable,
            op,
            value,
        } => {
            check_compare_condition(course, Some(slide), cx, variable, *op, value);
        }
        Condition::ObjectVisited { object, .. } => {
            check_object_or_interactive_group_ref(cx, slide, object);
        }
        Condition::ObjectState { object, state, .. } => {
            match check_object_or_interactive_group_ref(cx, slide, object) {
                Some(TargetRef::Object(o)) if !o.has_state(state) => {
                    cx.err(format!(
                        "state {state:?} is not defined on object {object:?}"
                    ));
                }
                Some(TargetRef::InteractiveGroup(g)) if !slide.group_has_state(&g.id, state) => {
                    cx.err(format!(
                        "state {state:?} is not defined on interactive group {:?}",
                        g.id
                    ));
                }
                _ => {}
            }
        }
    }
}
