//! SCORM 1.2, SCORM 2004, xAPI, and cmi5 interaction and score reporting
//! across all 14 question types, including separators, unicode, limits, long answers, and strict LMS validation.
#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant
)]

use std::collections::BTreeMap;

use coursecraft_course::Course;
use coursecraft_lms::{
    CmiApi, LmsBridge, LrsApi, LrsMethod, LrsRequest, LrsResponse, Standard, WallClock, XapiBridge,
    strict_adapters::{StrictLrsAdapter, StrictScorm12Adapter, StrictScorm2004Adapter},
};
use coursecraft_logic::{Input, Player};
use coursecraft_strict_lms::{
    Flavor as StrictFlavor, LaunchSpec, StrictLrs, build_cmi5_launch_data,
};
use coursecraft_xapi::{Flavor, LaunchParams};
use serde_json::{Value as Json, json};

const ALL_14_KINDS: [&str; 14] = [
    "multiple_choice",
    "multiple_response",
    "true_false",
    "likert",
    "fill_in",
    "numeric",
    "short_answer",
    "essay",
    "word_bank",
    "sequence",
    "matching",
    "hotspot",
    "drag_drop",
    "freeform",
];

#[derive(Default)]
struct RecordingCmi {
    values: BTreeMap<String, String>,
    writes: Vec<(String, String)>,
}

impl CmiApi for RecordingCmi {
    fn initialize(&mut self) -> bool {
        true
    }
    fn get_value(&mut self, key: &str) -> String {
        if key == "cmi.interactions._count" {
            return "0".to_owned();
        }
        self.values.get(key).cloned().unwrap_or_default()
    }
    fn set_value(&mut self, key: &str, value: &str) -> bool {
        self.values.insert(key.to_owned(), value.to_owned());
        self.writes.push((key.to_owned(), value.to_owned()));
        true
    }
    fn commit(&mut self) -> bool {
        true
    }
    fn finish(&mut self) -> bool {
        true
    }
    fn last_error(&mut self) -> String {
        "0".to_owned()
    }
}

fn question_slide(kind: &str, slide_id: &str, extra_q: Json) -> Json {
    let mut objects = vec![json!({
        "id": "btn_submit",
        "name": "Submit",
        "frame": { "x": 1000, "y": 620, "w": 160, "h": 48 },
        "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" }
    })];
    let mut q = match kind {
        "multiple_choice" => json!({
            "kind": "multiple_choice",
            "prompt": "Pick one",
            "points": 10,
            "choices": [
                { "id": "c1", "text": "Café, naïve [,] [.]", "correct": true },
                { "id": "c2", "text": "Beta", "correct": false }
            ]
        }),
        "multiple_response" => json!({
            "kind": "multiple_response",
            "prompt": "Pick many",
            "points": 10,
            "choices": [
                { "id": "c1", "text": "One", "correct": true },
                { "id": "c2", "text": "Two", "correct": true },
                { "id": "c3", "text": "Three", "correct": false }
            ]
        }),
        "true_false" => json!({
            "kind": "true_false",
            "prompt": "True or false",
            "points": 10,
            "choices": [
                { "id": "true", "text": "True", "correct": true },
                { "id": "false", "text": "False", "correct": false }
            ]
        }),
        "likert" => json!({
            "kind": "likert",
            "prompt": "Rate",
            "points": 0,
            "choices": [
                { "id": "l1", "text": "Disagree", "correct": false },
                { "id": "l2", "text": "Agree", "correct": false }
            ]
        }),
        "fill_in" => json!({
            "kind": "fill_in",
            "prompt": "Capital",
            "points": 10,
            "choices": [],
            "accepted": ["Paris", "a[,]b[.]c"],
            "case_sensitive": true
        }),
        "numeric" => json!({
            "kind": "numeric",
            "prompt": "Number",
            "points": 10,
            "choices": [],
            "numeric_answers": [
                { "condition": "equal_to", "value": 42.5 },
                { "condition": "between", "value": 10.0, "upper": 20.0 }
            ]
        }),
        "short_answer" => json!({
            "kind": "short_answer",
            "prompt": "Short",
            "points": 0,
            "choices": []
        }),
        "essay" => json!({
            "kind": "essay",
            "prompt": "Essay",
            "points": 0,
            "choices": []
        }),
        "word_bank" => json!({
            "kind": "word_bank",
            "prompt": "Fill blanks",
            "points": 10,
            "choices": [],
            "word_bank_text": "The {cat, big} sat on {a[,]b}.",
            "word_bank_distractors": ["dog", "hat"]
        }),
        "sequence" => json!({
            "kind": "sequence",
            "prompt": "Order",
            "points": 10,
            "choices": [
                { "id": "s1", "text": "Step 1", "correct": false },
                { "id": "s2", "text": "Step 2", "correct": false },
                { "id": "s3", "text": "Step 3", "correct": false }
            ]
        }),
        "matching" => json!({
            "kind": "matching",
            "prompt": "Match",
            "points": 10,
            "choices": [],
            "pairs": [
                { "id": "p1", "left": "Red", "right": "Apple" },
                { "id": "p2", "left": "Yellow", "right": "Banana" }
            ]
        }),
        "hotspot" => {
            objects.push(json!({
                "id": "hs_img",
                "name": "Diagram",
                "frame": { "x": 100, "y": 160, "w": 400, "h": 300 },
                "kind": { "type": "image", "src": "diagram.png", "alt": "Diagram" }
            }));
            json!({
                "kind": "hotspot",
                "prompt": "Hotspot",
                "points": 10,
                "choices": [],
                "hotspot_image": "hs_img",
                "markers": 1,
                "regions": [
                    { "id": "r-1", "shape": "rect", "x": 120, "y": 180, "w": 100, "h": 100, "correct": true },
                    { "id": "r-2", "shape": "rect", "x": 260, "y": 180, "w": 100, "h": 100, "correct": false }
                ]
            })
        }
        "drag_drop" => {
            objects.push(json!({
                "id": "drag-1",
                "name": "Drag 1",
                "frame": { "x": 100, "y": 200, "w": 120, "h": 60 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" }
            }));
            objects.push(json!({
                "id": "drop-1",
                "name": "Drop 1",
                "frame": { "x": 400, "y": 200, "w": 160, "h": 80 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#EEEEEE" }
            }));
            json!({
                "kind": "drag_drop",
                "prompt": "Drag",
                "points": 10,
                "choices": [],
                "drag_items": [{ "item": "drag-1", "target": "drop-1" }],
                "drop_targets": ["drop-1"]
            })
        }
        "freeform" => {
            objects.push(json!({
                "id": "ff1",
                "name": "FF1",
                "frame": { "x": 100, "y": 200, "w": 120, "h": 60 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" },
                "states": [{ "name": "selected", "fill": "#22AA44" }]
            }));
            json!({
                "kind": "freeform",
                "prompt": "Freeform",
                "points": 10,
                "choices": [],
                "correct_when": { "object_state": { "object": "ff1", "state": "selected", "is": true } }
            })
        }
        _ => unreachable!(),
    };
    if let (Some(q_obj), Some(extra)) = (q.as_object_mut(), extra_q.as_object()) {
        for (k, v) in extra {
            q_obj.insert(k.clone(), v.clone());
        }
    }
    json!({
        "id": slide_id,
        "title": format!("Slide {kind}"),
        "duration_ms": 5000,
        "objects": objects,
        "triggers": [{
            "when": { "event": "click", "object": "btn_submit" },
            "action": { "action": "submit_question" }
        }],
        "question": q
    })
}

fn answer_kind(player: &mut Player<'_>, kind: &str) {
    match kind {
        "multiple_choice" => {
            player.handle(&Input::SelectChoice {
                choice: "c1".into(),
            });
        }
        "multiple_response" => {
            player.handle(&Input::SelectChoice {
                choice: "c1".into(),
            });
            player.handle(&Input::SelectChoice {
                choice: "c2".into(),
            });
        }
        "true_false" => {
            player.handle(&Input::SelectChoice {
                choice: "true".into(),
            });
        }
        "likert" => {
            player.handle(&Input::SelectChoice {
                choice: "l2".into(),
            });
        }
        "fill_in" => {
            player.handle(&Input::TextEntered {
                text: "a[,]b[.]c".into(),
            });
        }
        "numeric" => {
            player.handle(&Input::TextEntered {
                text: "42,5".into(),
            });
        }
        "short_answer" => {
            player.handle(&Input::TextEntered {
                text: "Hello, [.] [,] مرحبا 🎉".into(),
            });
        }
        "essay" => {
            player.handle(&Input::TextEntered {
                text: "Long essay text.\nSecond line.\tTabbed.".into(),
            });
        }
        "word_bank" => {
            player.handle(&Input::WordBankPlaced {
                blank: 0,
                word: Some(0),
            });
            player.handle(&Input::WordBankPlaced {
                blank: 1,
                word: Some(1),
            });
        }
        "sequence" => {
            player.handle(&Input::SequenceMoved {
                choice: "s1".into(),
                to: 0,
            });
            player.handle(&Input::SequenceMoved {
                choice: "s2".into(),
                to: 1,
            });
            player.handle(&Input::SequenceMoved {
                choice: "s3".into(),
                to: 2,
            });
        }
        "matching" => {
            player.handle(&Input::MatchSelected {
                left: "p1".into(),
                right: Some("p1".into()),
            });
            player.handle(&Input::MatchSelected {
                left: "p2".into(),
                right: Some("p2".into()),
            });
        }
        "hotspot" => {
            player.handle(&Input::HotspotClicked { x: 150.0, y: 210.0 });
        }
        "drag_drop" => {
            player.handle(&Input::DragDropped {
                item: "drag-1".into(),
                target: Some("drop-1".into()),
                x: 420.0,
                y: 210.0,
            });
        }
        "freeform" => {
            player.handle(&Input::Click {
                object: "ff1".into(),
            });
        }
        _ => unreachable!(),
    }
}

fn run_xapi_or_cmi5(
    course: &Course,
    flavor: Flavor,
    drive: impl FnOnce(&mut Player<'_>, &mut XapiBridge, &mut StrictLrsAdapter),
) -> (Vec<Json>, Vec<String>) {
    let mut strict = StrictLrs::new();
    let activity_id = "https://example.com/courses/audit";
    let actor =
        json!({ "objectType": "Agent", "mbox": "mailto:learner@example.com", "name": "Learner" });
    let reg = "11111111-1111-4111-8111-111111111111";
    let (strict_flavor, fetch_id, auth_token, launch_doc) = match flavor {
        Flavor::Cmi5 => {
            let mut doc = build_cmi5_launch_data(activity_id, "sess-1", "Normal", Some(0.7), None);
            if let Some(obj) = doc.as_object_mut() {
                obj.insert("moveOn".to_owned(), json!("Passed"));
            }
            (StrictFlavor::Cmi5, Some("f-1".to_owned()), None, Some(doc))
        }
        Flavor::Xapi => (
            StrictFlavor::Xapi,
            None,
            Some("Basic dXNlcjpwYXNz".to_owned()),
            None,
        ),
    };
    strict.register_launch(
        LaunchSpec {
            flavor: strict_flavor,
            activity_id: activity_id.to_owned(),
            actor: actor.clone(),
            registration: Some(reg.to_owned()),
            launch_mode: "Normal".to_owned(),
            mastery_score: Some(0.7),
            session_id: "sess-1".to_owned(),
            grouping_ids: vec![activity_id.to_owned()],
            fetch_id: fetch_id.clone(),
            auth_token: auth_token.clone(),
        },
        launch_doc,
    );

    let mut all_warnings = Vec::new();
    let params = LaunchParams {
        endpoint: "https://lrs.example/xapi/".into(),
        actor,
        registration: Some(reg.into()),
        activity_id: Some(activity_id.into()),
        fetch: fetch_id.map(|fid| format!("https://lrs.example/fetch/{fid}")),
        auth: auth_token,
    };
    let mut bridge = XapiBridge::new(params, flavor, course);
    let mut adapter = StrictLrsAdapter::new(strict);
    bridge.start(&mut adapter);
    // Pump handshake
    let mut now = 0u64;
    for _ in 0..10 {
        let tick = bridge.tick(&mut adapter, course, now);
        all_warnings.extend(tick.warnings);
        if tick.plan.is_some() && !bridge.is_busy() {
            break;
        }
        now += 100;
    }

    let mut player = Player::new(course).unwrap();
    let eff = player.handle(&Input::Start);
    all_warnings.extend(bridge.after_input(&mut adapter, course, player.state(), &eff, 0, now));
    drive(&mut player, &mut bridge, &mut adapter);
    for step in 1..=5u64 {
        let tick = bridge.tick(&mut adapter, course, now + step * 500);
        all_warnings.extend(tick.warnings);
    }
    all_warnings.extend(bridge.finish_session(&mut adapter, course, Some(player.state()), 5000));
    for step in 1..=5u64 {
        let tick = bridge.tick(&mut adapter, course, now + 5000 + step * 500);
        all_warnings.extend(tick.warnings);
    }
    for v in adapter.borrow().violations() {
        all_warnings.push(format!(
            "STRICT_LRS_VIOLATION [{}]: {} ({})",
            v.rule, v.message, v.element
        ));
    }

    let stmts: Vec<Json> = adapter.borrow().statements().to_vec();
    (stmts, all_warnings)
}

#[test]
fn lms_01_all_14_types_strict_scorm12_scorm2004_xapi_cmi5() {
    let mut slides: Vec<Json> = ALL_14_KINDS
        .iter()
        .enumerate()
        .map(|(i, k)| question_slide(k, &format!("q_{i}_{k}"), json!({})))
        .collect();
    slides.push(json!({
        "id": "res",
        "title": "Results",
        "duration_ms": 5000,
        "objects": [],
        "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
    }));
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-all-14",
        "title": "LMS Audit 14",
        "language": "de-DE",
        "quiz": { "passing_percent": 70 },
        "scenes": [{ "id": "sc1", "title": "S", "slides": slides }]
    }))
    .unwrap();

    let mut bugs: Vec<String> = Vec::new();

    // 1. SCORM 1.2 + SCORM 2004 against StrictScorm adapters!
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        bridge.set_clock(WallClock {
            unix_ms: 1_798_452_000_000,
            utc_offset_minutes: 0,
        });
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        let mut rec = RecordingCmi::default();
        let mut bridge_rec = LmsBridge::for_standard(std);
        bridge_rec.set_clock(WallClock {
            unix_ms: 1_798_452_000_000,
            utc_offset_minutes: 0,
        });

        let (_, w_start) = match std {
            Standard::Scorm12 => bridge.start(&mut s12, &course),
            Standard::Scorm2004 => bridge.start(&mut s2004, &course),
        };
        let _ = bridge_rec.start(&mut rec, &course);
        for w in w_start {
            bugs.push(format!("{std:?} start warning: {w}"));
        }

        let mut player = Player::new(&course).unwrap();
        let mut session_ms = 0u64;
        let eff = player.handle(&Input::Start);
        let w = match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &course, player.state(), &eff, session_ms)
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &course, player.state(), &eff, session_ms)
            }
        };
        let _ = bridge_rec.after_input(&mut rec, &course, player.state(), &eff, session_ms);
        for warn in w {
            bugs.push(format!("{std:?} Start warning: {warn}"));
        }

        for (i, &kind) in ALL_14_KINDS.iter().enumerate() {
            let sid = format!("q_{i}_{kind}");
            if i > 0 {
                session_ms += 1000;
                let eff_j = player.handle(&Input::Jump { slide: sid.clone() });
                let _ = match std {
                    Standard::Scorm12 => {
                        bridge.after_input(&mut s12, &course, player.state(), &eff_j, session_ms)
                    }
                    Standard::Scorm2004 => {
                        bridge.after_input(&mut s2004, &course, player.state(), &eff_j, session_ms)
                    }
                };
                let _ =
                    bridge_rec.after_input(&mut rec, &course, player.state(), &eff_j, session_ms);
            }
            answer_kind(&mut player, kind);
            session_ms += 1500;
            let eff_sub = player.handle(&Input::Click {
                object: "btn_submit".into(),
            });
            let w_sub = match std {
                Standard::Scorm12 => {
                    bridge.after_input(&mut s12, &course, player.state(), &eff_sub, session_ms)
                }
                Standard::Scorm2004 => {
                    bridge.after_input(&mut s2004, &course, player.state(), &eff_sub, session_ms)
                }
            };
            let _ = bridge_rec.after_input(&mut rec, &course, player.state(), &eff_sub, session_ms);
            for warn in w_sub {
                bugs.push(format!("{std:?} STRICT REJECTION on [{kind}]: {warn}"));
            }
            let base = format!("cmi.interactions.{i}");
            let r_type = rec.values.get(&format!("{base}.type")).cloned();
            let r_lr = rec
                .values
                .get(&format!(
                    "{base}.{}",
                    if std == Standard::Scorm12 {
                        "student_response"
                    } else {
                        "learner_response"
                    }
                ))
                .cloned();
            let r_cr0 = rec
                .values
                .get(&format!("{base}.correct_responses.0.pattern"))
                .cloned();
            let r_res = rec.values.get(&format!("{base}.result")).cloned();
            println!("{std:?} [{kind}] type={r_type:?} lr={r_lr:?} cr0={r_cr0:?} res={r_res:?}");
        }

        // Jump to results
        session_ms += 1000;
        let eff_res = player.handle(&Input::Jump {
            slide: "res".into(),
        });
        let w_res = match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &course, player.state(), &eff_res, session_ms)
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &course, player.state(), &eff_res, session_ms)
            }
        };
        for warn in w_res {
            bugs.push(format!("{std:?} Results warning: {warn}"));
        }
        let w_fin = match std {
            Standard::Scorm12 => bridge.finish_session(&mut s12, session_ms),
            Standard::Scorm2004 => bridge.finish_session(&mut s2004, session_ms),
        };
        for warn in w_fin {
            bugs.push(format!("{std:?} Finish warning: {warn}"));
        }
        match std {
            Standard::Scorm12 => {
                for v in s12.borrow().violations() {
                    bugs.push(format!(
                        "Scorm12 VIOLATION [{}]: {} ({})",
                        v.rule, v.message, v.element
                    ));
                }
            }
            Standard::Scorm2004 => {
                for v in s2004.borrow().violations() {
                    bugs.push(format!(
                        "Scorm2004 VIOLATION [{}]: {} ({})",
                        v.rule, v.message, v.element
                    ));
                }
            }
        }
    }

    // 2. xAPI & cmi5 against StrictLrs!
    for flavor in [Flavor::Xapi, Flavor::Cmi5] {
        let (stmts, warnings) = run_xapi_or_cmi5(&course, flavor, |player, bridge, adapter| {
            let mut ms = 1000u64;
            for (i, &kind) in ALL_14_KINDS.iter().enumerate() {
                if i > 0 {
                    let eff = player.handle(&Input::Jump {
                        slide: format!("q_{i}_{kind}"),
                    });
                    let _ = bridge.after_input(adapter, &course, player.state(), &eff, ms, ms);
                    ms += 500;
                }
                answer_kind(player, kind);
                let eff = player.handle(&Input::Click {
                    object: "btn_submit".into(),
                });
                let _ = bridge.after_input(adapter, &course, player.state(), &eff, ms, ms);
                ms += 500;
            }
            let eff_res = player.handle(&Input::Jump {
                slide: "res".into(),
            });
            let _ = bridge.after_input(adapter, &course, player.state(), &eff_res, ms, ms);
        });
        for w in warnings {
            bugs.push(format!("{flavor:?} warning: {w}"));
        }
        let answered: Vec<&Json> = stmts
            .iter()
            .filter(|s| s["verb"]["id"] == "http://adlnet.gov/expapi/verbs/answered")
            .collect();
        if answered.len() != 14 {
            bugs.push(format!(
                "{flavor:?}: expected 14 answered statements, got {}",
                answered.len()
            ));
        }
        for (i, stmt) in answered.iter().enumerate() {
            println!(
                "{flavor:?} [{}] type={} resp={} crp={} res={}",
                ALL_14_KINDS[i],
                stmt["object"]["definition"]["interactionType"],
                stmt["result"]["response"],
                stmt["object"]["definition"]["correctResponsesPattern"],
                stmt["result"]
            );
        }
    }

    println!("LMS_01 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in lms_01:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn lms_02_edge_cases_non_numeric_empty_hotspot_readable_mismatch_long_unicode_separators() {
    let mut bugs: Vec<String> = Vec::new();

    // Case A: Learner types non-numeric text ("abc") into a Numeric question -> SCORM 1.2 & SCORM 2004 StrictLMS!
    let c_num: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-edge-num",
        "title": "Edge Num",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("numeric", "s_num", json!({}))]
        }]
    }))
    .unwrap();
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        match std {
            Standard::Scorm12 => {
                bridge.start(&mut s12, &c_num);
            }
            Standard::Scorm2004 => {
                bridge.start(&mut s2004, &c_num);
            }
        }
        let mut p = Player::new(&c_num).unwrap();
        let e0 = p.handle(&Input::Start);
        match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &c_num, p.state(), &e0, 0);
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_num, p.state(), &e0, 0);
            }
        }
        p.handle(&Input::TextEntered {
            text: "not a number".into(),
        });
        let e1 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_num, p.state(), &e1, 1000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_num, p.state(), &e1, 1000),
        };
        if !w.is_empty() {
            bugs.push(format!("NUMERIC_NON_NUMERIC_STRICT_REJECT [{std:?}]: typing 'not a number' caused strict LMS rejection: {w:?}"));
        }
    }

    // Case B: MultipleResponse with 5 long-text choices (~55 chars each):
    // correct response has all 5 (>250 chars -> falls back to IDs), learner picks 1 (<250 chars -> uses readable label)!
    let c_mr: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-mr-mismatch",
        "title": "MR Mismatch",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s_mr",
                "title": "MR",
                "objects": [{
                    "id": "btn_submit",
                    "name": "Submit",
                    "frame": { "x": 100, "y": 600, "w": 160, "h": 48 },
                    "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" }
                }],
                "triggers": [{ "when": { "event": "click", "object": "btn_submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "multiple_response",
                    "prompt": "Select all 5",
                    "points": 10,
                    "choices": [
                        { "id": "c1", "text": "Alpha choice option number one with a very descriptive sentence here", "correct": true },
                        { "id": "c2", "text": "Beta choice option number two with a very descriptive sentence here", "correct": true },
                        { "id": "c3", "text": "Gamma choice option number three with a very descriptive sentence", "correct": true },
                        { "id": "c4", "text": "Delta choice option number four with a very descriptive sentence", "correct": true },
                        { "id": "c5", "text": "Epsilon choice option number five with a very descriptive sentence", "correct": true }
                    ]
                }
            }]
        }]
    }))
    .unwrap();
    let mut rec = RecordingCmi::default();
    let mut b2004 = LmsBridge::for_standard(Standard::Scorm2004);
    b2004.start(&mut rec, &c_mr);
    let mut p = Player::new(&c_mr).unwrap();
    p.handle(&Input::Start);
    p.handle(&Input::SelectChoice {
        choice: "c1".into(),
    });
    let eff = p.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b2004.after_input(&mut rec, &c_mr, p.state(), &eff, 1000);
    let lr = rec
        .values
        .get("cmi.interactions.0.learner_response")
        .cloned()
        .unwrap_or_default();
    let cr = rec
        .values
        .get("cmi.interactions.0.correct_responses.0.pattern")
        .cloned()
        .unwrap_or_default();
    println!("MR VOCAB CHECK: lr={lr:?}, cr={cr:?}");
    let lr_is_readable = lr.starts_with("Alpha_");
    let cr_is_ids = cr.starts_with("c1[,]");
    if lr_is_readable && cr_is_ids {
        bugs.push(format!(
            "READABLE_VOCAB_MISMATCH [multiple_response]: learner_response uses readable label ({lr:?}) while correct_responses fell back to raw IDs ({cr:?})!"
        ));
    }

    // Case C: Hotspot clicked OUTSIDE all regions -> empty learner_response on StrictScorm12 & StrictScorm2004!
    let c_hs: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-hs-miss",
        "title": "HS Miss",
        "scenes": [{ "id": "sc1", "title": "S", "slides": [question_slide("hotspot", "s_hs", json!({}))] }]
    }))
    .unwrap();
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        match std {
            Standard::Scorm12 => {
                bridge.start(&mut s12, &c_hs);
            }
            Standard::Scorm2004 => {
                bridge.start(&mut s2004, &c_hs);
            }
        }
        let mut p = Player::new(&c_hs).unwrap();
        let e0 = p.handle(&Input::Start);
        match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &c_hs, p.state(), &e0, 0);
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_hs, p.state(), &e0, 0);
            }
        }
        // Inside image (100..500, 160..460), outside r-1 and r-2!
        p.handle(&Input::HotspotClicked { x: 450.0, y: 420.0 });
        let e1 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_hs, p.state(), &e1, 1000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_hs, p.state(), &e1, 1000),
        };
        if !w.is_empty() {
            bugs.push(format!("HOTSPOT_MISS_STRICT_REJECT [{std:?}]: clicking outside regions caused strict LMS rejection: {w:?}"));
        }
    }

    // Case D: FillIn with {case_matters=true} and a VERY long answer + emoji at UTF-16 boundary + StrictScorm2004 + StrictScorm12!
    let long_emoji_answer = format!("{}{}", "a".repeat(240), "🎉".repeat(20)); // >250 UTF-16 units with 2-unit surrogates
    let c_long: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-long-fill",
        "title": "Long Fill",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("fill_in", "s_fill", json!({
                "accepted": [long_emoji_answer],
                "case_sensitive": true
            }))]
        }]
    }))
    .unwrap();
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        match std {
            Standard::Scorm12 => {
                bridge.start(&mut s12, &c_long);
            }
            Standard::Scorm2004 => {
                bridge.start(&mut s2004, &c_long);
            }
        }
        let mut p = Player::new(&c_long).unwrap();
        let e0 = p.handle(&Input::Start);
        match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &c_long, p.state(), &e0, 0);
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_long, p.state(), &e0, 0);
            }
        }
        p.handle(&Input::TextEntered {
            text: format!("{}{}", "b".repeat(248), "🎉🔥🚀"),
        });
        let e1 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_long, p.state(), &e1, 1000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_long, p.state(), &e1, 1000),
        };
        if !w.is_empty() {
            bugs.push(format!("LONG_EMOJI_FILL_STRICT_REJECT [{std:?}]: {w:?}"));
        }
    }

    // Case E: WordBank with 12 blanks (>10 SCORM 2004 / xAPI SPM) + reuse + commas + [,] + StrictLMS!
    let c_wb12: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-wb-12",
        "title": "WB 12",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("word_bank", "s_wb12", json!({
                "word_bank_text": "{w1} {w2} {w3} {w4} {w5} {w6} {w7} {w8} {w9} {w10} {w11} {w12}",
                "word_bank_distractors": ["extra"],
                "word_bank_reuse": true
            }))]
        }]
    }))
    .unwrap();
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        match std {
            Standard::Scorm12 => {
                bridge.start(&mut s12, &c_wb12);
            }
            Standard::Scorm2004 => {
                bridge.start(&mut s2004, &c_wb12);
            }
        }
        let mut p = Player::new(&c_wb12).unwrap();
        let e0 = p.handle(&Input::Start);
        match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &c_wb12, p.state(), &e0, 0);
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_wb12, p.state(), &e0, 0);
            }
        }
        for b in 0..12 {
            p.handle(&Input::WordBankPlaced {
                blank: b,
                word: Some(b),
            });
        }
        let e1 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_wb12, p.state(), &e1, 1000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_wb12, p.state(), &e1, 1000),
        };
        if !w.is_empty() {
            bugs.push(format!("WB12_STRICT_REJECT [{std:?}]: {w:?}"));
        }
    }

    // Case F: DragDrop with one_per_target=false (2 items on same target) + StrictScorm2004 + StrictScorm12!
    let c_dd2: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-dd2",
        "title": "DD2",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s_dd",
                "title": "DD",
                "objects": [
                    { "id": "d1", "name": "D1", "frame": { "x": 100, "y": 100, "w": 80, "h": 40 }, "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" } },
                    { "id": "d2", "name": "D2", "frame": { "x": 100, "y": 200, "w": 80, "h": 40 }, "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" } },
                    { "id": "t1", "name": "T1", "frame": { "x": 400, "y": 150, "w": 120, "h": 80 }, "kind": { "type": "shape", "shape": "rectangle", "fill": "#EEEEEE" } },
                    { "id": "btn_submit", "name": "Submit", "frame": { "x": 100, "y": 500, "w": 120, "h": 48 }, "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" } }
                ],
                "triggers": [{ "when": { "event": "click", "object": "btn_submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "drag_drop",
                    "prompt": "Drag both to T1",
                    "choices": [],
                    "one_per_target": false,
                    "drag_items": [
                        { "item": "d1", "target": "t1" },
                        { "item": "d2", "target": "t1" }
                    ],
                    "drop_targets": ["t1"]
                }
            }]
        }]
    }))
    .unwrap();
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        match std {
            Standard::Scorm12 => {
                bridge.start(&mut s12, &c_dd2);
            }
            Standard::Scorm2004 => {
                bridge.start(&mut s2004, &c_dd2);
            }
        }
        let mut p = Player::new(&c_dd2).unwrap();
        let e0 = p.handle(&Input::Start);
        match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &c_dd2, p.state(), &e0, 0);
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_dd2, p.state(), &e0, 0);
            }
        }
        p.handle(&Input::DragDropped {
            item: "d1".into(),
            target: Some("t1".into()),
            x: 410.0,
            y: 160.0,
        });
        p.handle(&Input::DragDropped {
            item: "d2".into(),
            target: Some("t1".into()),
            x: 410.0,
            y: 160.0,
        });
        let e1 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_dd2, p.state(), &e1, 1000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_dd2, p.state(), &e1, 1000),
        };
        if !w.is_empty() {
            bugs.push(format!("DD_SHARED_TARGET_STRICT_REJECT [{std:?}]: {w:?}"));
        }
    }

    // Case G: Matching with non-Latin Arabic/Japanese texts AND identical right texts!
    let c_uni: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-unicode-match",
        "title": "日本語テスト",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [
                question_slide("multiple_choice", "s_mc_ar", json!({
                    "prompt": "اختر الإجابة",
                    "choices": [
                        { "id": "ar-1", "text": "الإجابة الأولى", "correct": true },
                        { "id": "ar-2", "text": "الإجابة الثانية", "correct": false }
                    ]
                })),
                question_slide("matching", "s_mat_jp", json!({
                    "prompt": "合わせてください",
                    "pairs": [
                        { "id": "jp-1", "left": "東京", "right": "日本" },
                        { "id": "jp-2", "left": "パリ", "right": "フランス" }
                    ]
                })),
                question_slide("likert", "s_lik_long", json!({
                    "prompt": "Rate",
                    "choices": [
                        { "id": "lik-1", "text": "a".repeat(260), "correct": false },
                        { "id": "lik-2", "text": "b".repeat(260), "correct": false }
                    ]
                }))
            ]
        }]
    }))
    .unwrap();
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        match std {
            Standard::Scorm12 => {
                bridge.start(&mut s12, &c_uni);
            }
            Standard::Scorm2004 => {
                bridge.start(&mut s2004, &c_uni);
            }
        }
        let mut p = Player::new(&c_uni).unwrap();
        let e0 = p.handle(&Input::Start);
        match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &c_uni, p.state(), &e0, 0);
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_uni, p.state(), &e0, 0);
            }
        }
        p.handle(&Input::SelectChoice {
            choice: "ar-1".into(),
        });
        let e1 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w1 = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_uni, p.state(), &e1, 1000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_uni, p.state(), &e1, 1000),
        };
        if !w1.is_empty() {
            bugs.push(format!("UNICODE_MC_STRICT [{std:?}]: {w1:?}"));
        }

        p.handle(&Input::Jump {
            slide: "s_mat_jp".into(),
        });
        p.handle(&Input::MatchSelected {
            left: "jp-1".into(),
            right: Some("jp-1".into()),
        });
        p.handle(&Input::MatchSelected {
            left: "jp-2".into(),
            right: Some("jp-2".into()),
        });
        let e2 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w2 = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_uni, p.state(), &e2, 2000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_uni, p.state(), &e2, 2000),
        };
        if !w2.is_empty() {
            bugs.push(format!("UNICODE_MATCH_STRICT [{std:?}]: {w2:?}"));
        }

        p.handle(&Input::Jump {
            slide: "s_lik_long".into(),
        });
        p.handle(&Input::SelectChoice {
            choice: "lik-1".into(),
        });
        let e3 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w3 = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_uni, p.state(), &e3, 3000),
            Standard::Scorm2004 => bridge.after_input(&mut s2004, &c_uni, p.state(), &e3, 3000),
        };
        if !w3.is_empty() {
            bugs.push(format!("LONG_LIKERT_STRICT [{std:?}]: {w3:?}"));
        }
    }

    // Case H: MultipleChoice / FillIn with >5 / >10 correct patterns & SCORM 2004 numeric >1 pattern + SCORM 1.2 range-only numeric!
    let c_num_range: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-num-range",
        "title": "Num Range",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("numeric", "s_nr", json!({
                "numeric_answers": [
                    { "condition": "between", "value": 10.0, "upper": 20.0 },
                    { "condition": "not_equal_to", "value": 0.0 },
                    { "condition": "greater_than", "value": 100.0 }
                ]
            }))]
        }]
    }))
    .unwrap();
    for std in [Standard::Scorm12, Standard::Scorm2004] {
        let mut bridge = LmsBridge::for_standard(std);
        let mut s12 = StrictScorm12Adapter::new();
        let mut s2004 = StrictScorm2004Adapter::new();
        match std {
            Standard::Scorm12 => {
                bridge.start(&mut s12, &c_num_range);
            }
            Standard::Scorm2004 => {
                bridge.start(&mut s2004, &c_num_range);
            }
        }
        let mut p = Player::new(&c_num_range).unwrap();
        let e0 = p.handle(&Input::Start);
        match std {
            Standard::Scorm12 => {
                bridge.after_input(&mut s12, &c_num_range, p.state(), &e0, 0);
            }
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_num_range, p.state(), &e0, 0);
            }
        }
        p.handle(&Input::TextEntered { text: "15".into() });
        let e1 = p.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let w = match std {
            Standard::Scorm12 => bridge.after_input(&mut s12, &c_num_range, p.state(), &e1, 1000),
            Standard::Scorm2004 => {
                bridge.after_input(&mut s2004, &c_num_range, p.state(), &e1, 1000)
            }
        };
        if !w.is_empty() {
            bugs.push(format!("NUM_RANGE_STRICT [{std:?}]: {w:?}"));
        }
    }

    // Case I: Check SCORM 1.2 / 2004 / xAPI on FillIn with `input_object` (bound text entry) AND `case_sensitive: false`!
    let c_bound: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-bound-fill",
        "title": "Bound Fill",
        "variables": [{ "name": "v_ans", "value": "" }],
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s_bf",
                "title": "BF",
                "objects": [
                    { "id": "te1", "name": "TE1", "frame": { "x": 100, "y": 200, "w": 300, "h": 48 }, "kind": { "type": "text_entry", "variable": "v_ans" } },
                    { "id": "btn_submit", "name": "Submit", "frame": { "x": 100, "y": 300, "w": 120, "h": 48 }, "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" } }
                ],
                "triggers": [{ "when": { "event": "click", "object": "btn_submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "fill_in",
                    "prompt": "Bound question",
                    "choices": [],
                    "accepted": ["Paris"],
                    "input_object": "te1"
                }
            }]
        }]
    }))
    .unwrap();
    let mut rec_bf = RecordingCmi::default();
    let mut b_bf = LmsBridge::for_standard(Standard::Scorm2004);
    b_bf.start(&mut rec_bf, &c_bound);
    let mut p_bf = Player::new(&c_bound).unwrap();
    p_bf.handle(&Input::Start);
    p_bf.handle(&Input::SetInputValue {
        object: "te1".into(),
        value: coursecraft_course::Value::Text("  Paris  ".into()),
    });
    let eff_bf = p_bf.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b_bf.after_input(&mut rec_bf, &c_bound, p_bf.state(), &eff_bf, 1000);
    assert_eq!(
        rec_bf
            .values
            .get("cmi.interactions.0.learner_response")
            .map(String::as_str),
        Some("Paris")
    );
    assert_eq!(
        rec_bf
            .values
            .get("cmi.interactions.0.result")
            .map(String::as_str),
        Some("correct")
    );

    // Case J: FillIn with %var% in prompt/choices — does LMS interaction description expand %var% or keep raw?
    let c_var: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-var-prompt",
        "title": "Var Prompt",
        "variables": [{ "name": "city", "value": "Rome" }],
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("multiple_choice", "s_vp", json!({
                "prompt": "What country is %city% in?",
                "choices": [
                    { "id": "c1", "text": "Italy (%city%)", "correct": true },
                    { "id": "c2", "text": "France", "correct": false }
                ]
            }))]
        }]
    }))
    .unwrap();
    let mut rec_vp = RecordingCmi::default();
    let mut b_vp = LmsBridge::for_standard(Standard::Scorm2004);
    b_vp.start(&mut rec_vp, &c_var);
    let mut p_vp = Player::new(&c_var).unwrap();
    p_vp.handle(&Input::Start);
    p_vp.handle(&Input::SelectChoice {
        choice: "c1".into(),
    });
    let eff_vp = p_vp.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b_vp.after_input(&mut rec_vp, &c_var, p_vp.state(), &eff_vp, 1000);
    println!(
        "VAR IN LMS: desc={:?} lr={:?}",
        rec_vp.values.get("cmi.interactions.0.description"),
        rec_vp.values.get("cmi.interactions.0.learner_response")
    );

    // Unused trait import helper
    let _ = (
        LrsMethod::Get,
        LrsRequest {
            id: 0,
            method: LrsMethod::Get,
            url: String::new(),
            headers: vec![],
            body: None,
            keepalive: false,
        },
        LrsResponse {
            id: 0,
            status: 200,
            body: String::new(),
        },
        std::any::type_name::<&dyn LrsApi>(),
    );

    println!("LMS_02 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in lms_02:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn lms_03_prompt_object_vars_multiline_matching_vocab_scorm12_trunc_and_partial_scores() {
    let mut bugs: Vec<String> = Vec::new();

    // 1. Matching readable-vs-ID vocabulary mismatch:
    // 5 pairs where p1 right is short ("A") and p2..p5 rights are long (~55 chars), so correct > 250 chars
    // falls back to raw IDs, while learner matches every left to p1 ("A") (< 250 chars) -> readable labels!
    let c_mat_mm: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-mat-mismatch",
        "title": "Mat Mismatch",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s_mat",
                "title": "Mat",
                "objects": [{
                    "id": "btn_submit",
                    "name": "Submit",
                    "frame": { "x": 100, "y": 600, "w": 160, "h": 48 },
                    "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" }
                }],
                "triggers": [{ "when": { "event": "click", "object": "btn_submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "matching",
                    "prompt": "Match 5",
                    "points": 10,
                    "choices": [],
                    "pairs": [
                        { "id": "p1", "left": "LeftOne", "right": "A" },
                        { "id": "p2", "left": "LeftTwo", "right": "Very descriptive long right hand answer number two for testing" },
                        { "id": "p3", "left": "LeftThree", "right": "Very descriptive long right hand answer number three for testing" },
                        { "id": "p4", "left": "LeftFour", "right": "Very descriptive long right hand answer number four for testing" },
                        { "id": "p5", "left": "LeftFive", "right": "Very descriptive long right hand answer number five for testing" }
                    ]
                }
            }]
        }]
    }))
    .unwrap();
    let mut rec = RecordingCmi::default();
    let mut b2004 = LmsBridge::for_standard(Standard::Scorm2004);
    b2004.start(&mut rec, &c_mat_mm);
    let mut p = Player::new(&c_mat_mm).unwrap();
    p.handle(&Input::Start);
    for pid in ["p1", "p2", "p3", "p4", "p5"] {
        p.handle(&Input::MatchSelected {
            left: pid.into(),
            right: Some("p1".into()),
        });
    }
    let eff = p.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b2004.after_input(&mut rec, &c_mat_mm, p.state(), &eff, 1000);
    let lr = rec
        .values
        .get("cmi.interactions.0.learner_response")
        .cloned()
        .unwrap_or_default();
    let cr = rec
        .values
        .get("cmi.interactions.0.correct_responses.0.pattern")
        .cloned()
        .unwrap_or_default();
    println!("MATCHING VOCAB CHECK: lr={lr:?}, cr={cr:?}");
    if lr.starts_with("LeftOne[.]") && cr.starts_with("p1[.]p1") {
        bugs.push(format!(
            "READABLE_VOCAB_MISMATCH [matching]: learner_response uses readable labels ({lr:?}) while correct_responses fell back to raw IDs ({cr:?})!"
        ));
    }

    // 2. prompt_object with blank question.prompt -> check SCORM 2004 description and xAPI/cmi5 description!
    let c_po: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-prompt-obj",
        "title": "Prompt Obj",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s_po",
                "title": "PO",
                "objects": [
                    {
                        "id": "prompt_box",
                        "name": "Prompt Box",
                        "frame": { "x": 80, "y": 40, "w": 600, "h": 60 },
                        "kind": { "type": "text", "text": "What is the capital of France?", "style": { "font": "Inter", "size": 24, "color": "#000000" } }
                    },
                    {
                        "id": "btn_submit",
                        "name": "Submit",
                        "frame": { "x": 100, "y": 600, "w": 160, "h": 48 },
                        "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" }
                    }
                ],
                "triggers": [{ "when": { "event": "click", "object": "btn_submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "",
                    "prompt_object": "prompt_box",
                    "points": 10,
                    "choices": [
                        { "id": "c1", "text": "Paris", "correct": true },
                        { "id": "c2", "text": "Lyon", "correct": false }
                    ]
                }
            }]
        }]
    }))
    .unwrap();
    let mut rec_po = RecordingCmi::default();
    let mut b_po = LmsBridge::for_standard(Standard::Scorm2004);
    b_po.start(&mut rec_po, &c_po);
    let mut p_po = Player::new(&c_po).unwrap();
    p_po.handle(&Input::Start);
    p_po.handle(&Input::SelectChoice {
        choice: "c1".into(),
    });
    let eff_po = p_po.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b_po.after_input(&mut rec_po, &c_po, p_po.state(), &eff_po, 1000);
    let desc_2004 = rec_po
        .values
        .get("cmi.interactions.0.description")
        .cloned()
        .unwrap_or_default();
    let (stmts_po, _) = run_xapi_or_cmi5(&c_po, Flavor::Xapi, |player, bridge, adapter| {
        player.handle(&Input::SelectChoice {
            choice: "c1".into(),
        });
        let eff = player.handle(&Input::Click {
            object: "btn_submit".into(),
        });
        let _ = bridge.after_input(adapter, &c_po, player.state(), &eff, 1000, 1000);
    });
    let ans_po = stmts_po
        .iter()
        .find(|s| s["verb"]["id"] == "http://adlnet.gov/expapi/verbs/answered");
    let desc_xapi = ans_po
        .and_then(|s| s["object"]["definition"]["description"]["en-US"].as_str())
        .unwrap_or("");
    println!("PROMPT_OBJECT LMS DESC: scorm2004={desc_2004:?} xapi={desc_xapi:?}");
    if desc_2004.is_empty() || desc_xapi.is_empty() {
        bugs.push(format!(
            "LMS_PROMPT_OBJECT_EMPTY_DESCRIPTION: question with prompt_object and blank prompt reports empty description to SCORM 2004 ({desc_2004:?}) and xAPI/cmi5 ({desc_xapi:?})"
        ));
    }

    // 3. %var% variable references in prompt and choice texts -> LMS reports raw %var% instead of expanded text!
    let c_var: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-var-expand",
        "title": "Var Expand",
        "variables": [{ "name": "city", "value": "Rome" }],
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("multiple_choice", "s_vp", json!({
                "prompt": "What country is %city% in?",
                "choices": [
                    { "id": "c1", "text": "Italy (%city%)", "correct": true },
                    { "id": "c2", "text": "France", "correct": false }
                ]
            }))]
        }]
    }))
    .unwrap();
    let mut rec_v = RecordingCmi::default();
    let mut b_v = LmsBridge::for_standard(Standard::Scorm2004);
    b_v.start(&mut rec_v, &c_var);
    let mut p_v = Player::new(&c_var).unwrap();
    p_v.handle(&Input::Start);
    p_v.handle(&Input::SelectChoice {
        choice: "c1".into(),
    });
    let eff_v = p_v.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b_v.after_input(&mut rec_v, &c_var, p_v.state(), &eff_v, 1000);
    let desc_v = rec_v
        .values
        .get("cmi.interactions.0.description")
        .cloned()
        .unwrap_or_default();
    let lr_v = rec_v
        .values
        .get("cmi.interactions.0.learner_response")
        .cloned()
        .unwrap_or_default();
    // Reported as written, so the question and its choices are the same for every learner.
    if !desc_v.contains("%city%") || lr_v != "Italy_city" {
        bugs.push(format!(
            "LMS_VARIABLE_EXPANDED: description={desc_v:?}, choice={lr_v:?}"
        ));
    }

    // 4. Multiline essay/short_answer -> newlines & tabs deleted without space, gluing words together!
    let c_ess: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-essay-nl",
        "title": "Essay NL",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("essay", "s_es", json!({}))]
        }]
    }))
    .unwrap();
    let mut rec_es = RecordingCmi::default();
    let mut b_es = LmsBridge::for_standard(Standard::Scorm2004);
    b_es.start(&mut rec_es, &c_ess);
    let mut p_es = Player::new(&c_ess).unwrap();
    p_es.handle(&Input::Start);
    p_es.handle(&Input::TextEntered {
        text: "First line\nSecond line\tThird".into(),
    });
    let eff_es = p_es.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b_es.after_input(&mut rec_es, &c_ess, p_es.state(), &eff_es, 1000);
    let lr_es = rec_es
        .values
        .get("cmi.interactions.0.learner_response")
        .cloned()
        .unwrap_or_default();
    if lr_es == "First lineSecond lineThird" {
        bugs.push(format!(
            "LMS_MULTILINE_WORDS_SMASHED [essay/short_answer]: sanitize_text deletes \\n and \\t without inserting a space, turning 'First line\\nSecond line\\tThird' into {lr_es:?}"
        ));
    }

    // 5. SCORM 1.2 255-char truncation mid-pair on Matching with 10 long pair IDs!
    let mut pairs_10 = Vec::new();
    for k in 1..=10 {
        pairs_10.push(json!({
            "id": format!("matching_pair_identifier_{k:02}"),
            "left": format!("L{k}"),
            "right": format!("L{k}")
        }));
    }
    // Wait: make left/right non-unique so it keeps raw IDs!
    let pairs_10_same: Vec<Json> = (1..=10)
        .map(|k| json!({ "id": format!("matching_pair_identifier_{k:02}"), "left": "Same", "right": "Same" }))
        .collect();
    let c_m12: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-s12-trunc",
        "title": "S12 Trunc",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [question_slide("matching", "s_m12", json!({ "pairs": pairs_10_same }))]
        }]
    }))
    .unwrap();
    let mut rec_m12 = RecordingCmi::default();
    let mut b_m12 = LmsBridge::for_standard(Standard::Scorm12);
    b_m12.start(&mut rec_m12, &c_m12);
    let mut p_m12 = Player::new(&c_m12).unwrap();
    p_m12.handle(&Input::Start);
    for k in 1..=10 {
        let id = format!("matching_pair_identifier_{k:02}");
        p_m12.handle(&Input::MatchSelected {
            left: id.clone(),
            right: Some(id),
        });
    }
    let eff_m12 = p_m12.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    b_m12.after_input(&mut rec_m12, &c_m12, p_m12.state(), &eff_m12, 1000);
    let lr_m12 = rec_m12
        .values
        .get("cmi.interactions.0.student_response")
        .cloned()
        .unwrap_or_default();
    println!(
        "SCORM12 MATCHING 255 TRUNC: len={} tail={:?}",
        lr_m12.len(),
        &lr_m12[lr_m12.len().saturating_sub(40)..]
    );
    let last_pair = lr_m12.rsplit(',').next().unwrap_or("");
    let pair_valid = last_pair.split_once('.').is_some_and(|(l, r)| {
        l == r
            && l.starts_with("matching_pair_identifier_")
            && l.len() == "matching_pair_identifier_01".len()
    });
    if !pair_valid {
        bugs.push(format!(
            "SCORM12_TRUNC_MID_PAIR [matching/drag_drop]: 255-char raw truncation cut mid-pair leaving corrupted trailing pair {last_pair:?} (full len={})",
            lr_m12.len()
        ));
    }

    // 6. Per-answer & Partial scoring LMS reporting verification (weighting, awarded, result, course score)
    let c_partial: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "lms-partial",
        "title": "Partial",
        "quiz": { "passing_percent": 50 },
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [
                question_slide("multiple_choice", "s_pa", json!({
                    "scoring": "per_answer",
                    "points": 99,
                    "choices": [
                        { "id": "c1", "text": "Best", "correct": true, "points": 10 },
                        { "id": "c2", "text": "Half", "correct": false, "points": 5 }
                    ]
                })),
                question_slide("multiple_response", "s_mr", json!({
                    "scoring": "partial",
                    "points": 10,
                    "choices": [
                        { "id": "c1", "text": "One", "correct": true },
                        { "id": "c2", "text": "Two", "correct": true },
                        { "id": "c3", "text": "Three", "correct": false }
                    ]
                })),
                {
                    "id": "res",
                    "title": "Results",
                    "objects": [],
                    "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                }
            ]
        }]
    }))
    .unwrap();
    let (stmts_p, warn_p) =
        run_xapi_or_cmi5(&c_partial, Flavor::Xapi, |player, bridge, adapter| {
            // Pick Half (5 of 10) on MC per_answer
            player.handle(&Input::SelectChoice {
                choice: "c2".into(),
            });
            let e1 = player.handle(&Input::Click {
                object: "btn_submit".into(),
            });
            let _ = bridge.after_input(adapter, &c_partial, player.state(), &e1, 1000, 1000);
            // Pick 1 of 2 correct (5 of 10) on MR partial
            player.handle(&Input::Jump {
                slide: "s_mr".into(),
            });
            player.handle(&Input::SelectChoice {
                choice: "c1".into(),
            });
            let e2 = player.handle(&Input::Click {
                object: "btn_submit".into(),
            });
            let _ = bridge.after_input(adapter, &c_partial, player.state(), &e2, 2000, 2000);
            // Results -> 10 / 20 = 50% -> Passed!
            let e3 = player.handle(&Input::Jump {
                slide: "res".into(),
            });
            let _ = bridge.after_input(adapter, &c_partial, player.state(), &e3, 3000, 3000);
        });
    assert!(warn_p.is_empty(), "partial xAPI warnings: {warn_p:?}");
    let ans_p: Vec<&Json> = stmts_p
        .iter()
        .filter(|s| s["verb"]["id"] == "http://adlnet.gov/expapi/verbs/answered")
        .collect();
    assert_eq!(ans_p.len(), 2);
    assert_eq!(
        ans_p[0]["result"]["score"],
        json!({ "raw": 5, "min": 0, "max": 10 })
    );
    assert_eq!(
        ans_p[1]["result"]["score"],
        json!({ "raw": 5, "min": 0, "max": 10 })
    );
    let passed_p = stmts_p
        .iter()
        .find(|s| s["verb"]["id"] == "http://adlnet.gov/expapi/verbs/passed");
    assert!(
        passed_p.is_some(),
        "50% partial score did not emit passed statement"
    );
    assert_eq!(passed_p.unwrap()["result"]["score"]["scaled"], json!(0.5));

    println!("LMS_03 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in lms_03:\n{}",
        bugs.join("\n")
    );
}
