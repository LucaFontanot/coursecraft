//! Tests for Milestone 50 step s2: Trigger, state, and variable fixes.

use crate::BottomTab;
use crate::test_harness::TestHarness;
use crate::triggers::{ActionTag, EventKindTag, TriggerFormState, describe_with_course};
use coursecraft_course::{
    Action, Course, Cue, Event, ObjectKind, SlideTarget, Trigger, Value, ValueSource, VarOp,
    VariableDef,
};

fn blank_course() -> Course {
    Course::from_json(
        r##"{
            "schema_version": 1,
            "id": "m50_s2",
            "title": "M50 S2",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc1",
                "title": "Introduction Scene",
                "slides": [
                    { "id": "s1", "title": "Welcome Slide", "duration_ms": 5000 },
                    { "id": "s2", "title": "Quiz Overview", "duration_ms": 5000 }
                ]
            }]
        }"##,
    )
    .expect("valid course")
}

fn course_with_two_buttons_and_media() -> Course {
    Course::from_json(
        r##"{
            "schema_version": 1,
            "id": "m50_s2_objs",
            "title": "M50 S2 Objs",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc1",
                "title": "Introduction Scene",
                "slides": [{
                    "id": "s1",
                    "title": "Welcome Slide",
                    "duration_ms": 5000,
                    "objects": [
                        {
                            "id": "b1",
                            "name": "First",
                            "kind": { "type": "button", "label": "First", "fill": "#2F6FEB" },
                            "frame": { "x": 10, "y": 10, "w": 100, "h": 40 }
                        },
                        {
                            "id": "b2",
                            "name": "Second",
                            "kind": { "type": "button", "label": "Second", "fill": "#2F6FEB" },
                            "frame": { "x": 120, "y": 10, "w": 100, "h": 40 }
                        }
                    ]
                }]
            }]
        }"##,
    )
    .expect("valid course")
}

#[test]
fn m50_s2_triggers_tab_keeps_execution_order_and_allows_up_down_when_selected() {
    let mut c = course_with_two_buttons_and_media();
    let slide = &mut c.scenes[0].slides[0];
    slide.triggers.push(Trigger {
        when: Event::Click {
            object: "b1".into(),
        },
        condition: None,
        action: Action::PauseTimeline,
        disabled: false,
    });
    slide.triggers.push(Trigger {
        when: Event::Click {
            object: "b2".into(),
        },
        condition: None,
        action: Action::ResumeTimeline,
        disabled: false,
    });
    slide.triggers.push(Trigger {
        when: Event::Click {
            object: "b1".into(),
        },
        condition: None,
        action: Action::PrintSlide,
        disabled: false,
    });

    let mut h = TestHarness::new_with_size(c, (1280.0, 800.0));
    h.editor.selection.slide = "s1".into();
    h.editor.selection.object = Some("b2".into());
    h.editor.ui.bottom_tab = BottomTab::Triggers;
    h.idle_frame();
    h.idle_frame();

    let y1 = h
        .find_text("Pause timeline when the user clicks First")
        .expect("row 1")
        .y;
    let y2 = h
        .find_text("Resume timeline when the user clicks Second")
        .expect("row 2")
        .y;
    let y3 = h
        .find_text("Print slide when the user clicks First")
        .expect("row 3")
        .y;
    assert!(y1 < y2 && y2 < y3, "y1={y1} y2={y2} y3={y3}");

    // Click the middle row to show action buttons, then click Move trigger up (ArrowUp).
    let row2_pos = h
        .find_text("Resume timeline when the user clicks Second")
        .expect("row 2");
    h.hover_at(row2_pos);
    h.idle_frame();
    if let Some(up_pos) = h.find_icon(coursecraft_render::Icon::ArrowUp) {
        h.click_at(up_pos);
        h.idle_frame();
        assert_eq!(
            h.editor.session.course.slide("s1").unwrap().triggers[0].action,
            Action::ResumeTimeline,
            "middle row should move up past unselected row"
        );
    }
}

#[test]
fn m50_s2_trigger_descriptions_show_slide_scene_titles_and_cue_names() {
    let mut c = Course::from_json(
        r##"{
            "schema_version": 1,
            "id": "m50_s2_desc",
            "title": "M50 S2 Desc",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc1",
                "title": "Introduction Scene",
                "slides": [
                    {
                        "id": "s1",
                        "title": "Welcome Slide",
                        "duration_ms": 5000,
                        "objects": [{
                            "id": "vid1",
                            "name": "Demo Video",
                            "kind": { "type": "video", "src": "clip.mp4" },
                            "frame": { "x": 0, "y": 0, "w": 320, "h": 180 }
                        }]
                    },
                    { "id": "s2", "title": "Quiz Overview", "duration_ms": 5000 }
                ]
            }]
        }"##,
    )
    .expect("valid course");
    let slide = &mut c.scenes[0].slides[0];
    if let ObjectKind::Video { cues, .. } = &mut slide.objects[0].kind {
        cues.push(Cue {
            id: "cue_1".into(),
            at_ms: 1500.0,
            name: "Intro Beat".into(),
            pause: false,
        });
    }

    let jump_slide = Trigger {
        when: Event::TimelineStarts { layer: None },
        condition: None,
        action: Action::JumpToSlide {
            target: SlideTarget::Id("s2".into()),
        },
        disabled: false,
    };
    let jump_scene = Trigger {
        when: Event::TimelineStarts { layer: None },
        condition: None,
        action: Action::JumpToSlide {
            target: SlideTarget::Scene("sc1".into()),
        },
        disabled: false,
    };
    let lightbox = Trigger {
        when: Event::CueReached {
            object: "vid1".into(),
            cue: "cue_1".into(),
        },
        condition: None,
        action: Action::LightboxSlide { slide: "s2".into() },
        disabled: false,
    };

    let slide = &c.scenes[0].slides[0];
    let d1 = describe_with_course(&jump_slide, slide, &c);
    let d2 = describe_with_course(&jump_scene, slide, &c);
    let d3 = describe_with_course(&lightbox, slide, &c);

    assert!(d1.contains("Jump to slide Quiz Overview"), "got: {d1}");
    assert!(d2.contains("Jump to scene Introduction Scene"), "got: {d2}");
    assert!(
        d3.contains("Show slide Quiz Overview in a lightbox"),
        "got: {d3}"
    );
    assert!(
        d3.contains("cue \"Intro Beat\" is reached on Demo Video"),
        "got: {d3}"
    );
}

#[test]
fn m50_s2_layer_empty_state_and_dynamic_bool_checkbox_labels() {
    let c = Course::from_json(
        r##"{
            "schema_version": 1,
            "id": "m50_s2_layer",
            "title": "M50 S2 Layer",
            "slide_size": { "w": 1280, "h": 720 },
            "variables": [{ "name": "flag", "value": true }],
            "scenes": [{
                "id": "sc1",
                "title": "Scene 1",
                "slides": [{
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 5000,
                    "layers": [{ "id": "l1", "name": "Feedback" }]
                }]
            }]
        }"##,
    )
    .expect("valid course");

    let mut h = TestHarness::new_with_size(c, (1280.0, 800.0));
    h.editor.selection.slide = "s1".into();
    h.editor.selection.layer = Some("l1".into());
    h.editor.ui.bottom_tab = BottomTab::Triggers;
    h.idle_frame();
    h.idle_frame();

    assert!(
        h.find_text_containing("No triggers on this layer yet.")
            .is_some(),
        "layer empty state should say 'on this layer yet'"
    );

    let slide = h.editor.session.course.slide("s1").unwrap();
    let mut form = TriggerFormState::new_for_owner(slide, Some("l1"), &h.editor.session.course);
    form.action_tag = ActionTag::SetVariable;
    form.set_var_name = "flag".into();
    form.set_var_op = VarOp::Assign;
    form.set_var_use_var = false;
    form.set_var_val_bool = true;
    h.editor.ui.trigger_form = Some(form);
    h.idle_frame();
    h.idle_frame();

    assert!(
        h.find_text("True").is_some(),
        "expected dynamic 'True' label"
    );
    assert!(
        h.find_text("true / false").is_none(),
        "static 'true / false' label must be gone"
    );
}

#[test]
fn m50_s2_media_and_marker_pickers_filter_and_timer_remaining_listed() {
    let c = Course::from_json(
        r##"{
            "schema_version": 1,
            "id": "m50_s2_pickers",
            "title": "M50 S2 Pickers",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc1",
                "title": "Scene 1",
                "slides": [{
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 5000,
                    "objects": [
                        {
                            "id": "btn1",
                            "name": "Plain Button",
                            "kind": { "type": "button", "label": "Plain Button", "fill": "#2F6FEB" },
                            "frame": { "x": 10, "y": 10, "w": 100, "h": 40 }
                        },
                        {
                            "id": "aud1",
                            "name": "Narration Audio",
                            "kind": { "type": "audio", "src": "sound.mp3" },
                            "frame": { "x": 0, "y": 0, "w": 100, "h": 40 }
                        },
                        {
                            "id": "mrk1",
                            "name": "Info Marker",
                            "kind": { "type": "marker", "title": "Info", "body": "Details" },
                            "frame": { "x": 20, "y": 20, "w": 32, "h": 32 }
                        },
                        {
                            "id": "tmr1",
                            "name": "Countdown",
                            "kind": { "type": "timer", "duration_ms": 10000 },
                            "frame": { "x": 0, "y": 0, "w": 100, "h": 40 }
                        }
                    ]
                }]
            }]
        }"##,
    )
    .expect("valid course");

    let slide = c.slide("s1").unwrap();
    let form = TriggerFormState::new_for_owner(slide, None, &c);
    assert_eq!(
        form.media_object, "aud1",
        "media_object should default to first media object, not Plain Button"
    );

    let mut h = TestHarness::new_with_size(c, (1280.0, 800.0));
    h.editor.selection.slide = "s1".into();
    let slide = h.editor.session.course.slide("s1").unwrap();
    let mut form = TriggerFormState::new_for_owner(slide, None, &h.editor.session.course);
    form.action_tag = ActionTag::PlayMedia;
    form.media_object = "btn1".into();
    form.event_tag = EventKindTag::MarkerOpened;
    form.event_object = "btn1".into();
    h.editor.ui.trigger_form = Some(form);
    h.idle_frame();
    h.idle_frame();

    let updated = h.editor.ui.trigger_form.as_ref().unwrap();
    assert_eq!(updated.media_object, "aud1");
    assert_eq!(updated.event_object, "mrk1");
    assert_eq!(
        coursecraft_course::timer_remaining_variable("tmr1"),
        "Timer.tmr1.Remaining"
    );

    // Ensure Timer.tmr1.Remaining is accepted in a Compare condition and keeps Number ops.
    let cond = coursecraft_course::Condition::Compare {
        variable: "Timer.tmr1.Remaining".into(),
        op: coursecraft_course::CmpOp::Le,
        value: ValueSource::Constant(Value::Number(0.0)),
    };
    let trig = Trigger {
        when: Event::VariableChanges {
            variable: "Timer.tmr1.Remaining".into(),
        },
        condition: Some(cond),
        action: Action::PauseTimeline,
        disabled: false,
    };
    let s = describe_with_course(
        &trig,
        h.editor.session.course.slide("s1").unwrap(),
        &h.editor.session.course,
    );
    assert!(s.contains("Timer.tmr1.Remaining"), "got: {s}");
}

#[test]
fn m50_s2_state_delete_blocker_checks_interactive_group_triggers() {
    let c = Course::from_json(
        r##"{
            "schema_version": 1,
            "id": "m50_s2_grp",
            "title": "M50 S2 Grp",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc1",
                "title": "Scene 1",
                "slides": [{
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 5000,
                    "objects": [
                        {
                            "id": "b1",
                            "name": "One",
                            "group": "grp1",
                            "kind": { "type": "button", "label": "One", "fill": "#2F6FEB" },
                            "frame": { "x": 10, "y": 10, "w": 100, "h": 40 },
                            "states": [{ "name": "active" }]
                        },
                        {
                            "id": "b2",
                            "name": "Two",
                            "group": "grp1",
                            "kind": { "type": "button", "label": "Two", "fill": "#2F6FEB" },
                            "frame": { "x": 120, "y": 10, "w": 100, "h": 40 }
                        }
                    ],
                    "groups": [{
                        "id": "grp1",
                        "name": "Card",
                        "interactive": true
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "b2" },
                        "action": { "action": "change_state", "object": "grp1", "state": "active" }
                    }]
                }]
            }]
        }"##,
    )
    .expect("valid course");

    let slide = c.slide("s1").unwrap();
    let blocker = crate::states::state_delete_blocker(slide, "b1", "active", "normal");
    assert_eq!(
        blocker.as_deref(),
        Some("Cannot delete 'active': referenced by a trigger")
    );
}

#[test]
fn m50_s2_variables_add_rejects_spaces_without_wiping_input() {
    let mut c = blank_course();
    c.variables.push(VariableDef {
        name: "score".into(),
        value: Value::Number(0.0),
    });

    let mut h = TestHarness::new_with_size(c, (1280.0, 800.0));
    h.editor.ui.bottom_tab = BottomTab::Variables;
    h.editor.ui.variables.new_name = "bad name".into();
    h.idle_frame();
    h.idle_frame();

    assert!(
        h.find_text("Use only letters, numbers, '_' or '-'")
            .is_some(),
        "inline validation hint should appear for space in variable name"
    );
    if let Some(add_pos) = h.find_text("+ Add") {
        h.click_at(add_pos);
        h.idle_frame();
    }
    assert_eq!(h.editor.ui.variables.new_name, "bad name");
    assert_eq!(h.editor.session.course.variables.len(), 1);
}

#[test]
fn m50_s2_check_course_trigger_link_opens_triggers_tab() {
    let mut c = blank_course();
    c.scenes[0].slides[0].triggers.push(Trigger {
        when: Event::Click {
            object: "missing_obj".into(),
        },
        condition: None,
        action: Action::PauseTimeline,
        disabled: false,
    });

    let mut h = TestHarness::new_with_size(c, (1280.0, 800.0));
    h.editor.ui.bottom_tab = BottomTab::Timeline;
    h.editor.ui.show_validation_window = true;
    h.idle_frame();
    h.idle_frame();

    let issue_pos = h
        .find_text_containing("missing_obj")
        .expect("broken trigger issue in Check Course dialog");
    h.click_at(issue_pos);
    h.idle_frame();
    h.idle_frame();

    assert_eq!(h.editor.ui.bottom_tab, BottomTab::Triggers);
}
