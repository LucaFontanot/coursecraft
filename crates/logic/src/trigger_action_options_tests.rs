//! Trigger actions with options of their own, as they play.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player};

/// A slide with a button, a cue at 1500 ms, two layers and resources. The layer `l1` has a cue
/// at 700 ms.
fn course(triggers: &[Json]) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "options",
        "title": "Options",
        "resources": [
            { "id": "guide", "title": "Guide", "target": { "kind": "file", "src": "docs/my guide.pdf" } },
            { "id": "site", "title": "Site", "target": { "kind": "url", "url": "https://example.com" } }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "cue_points": [{ "id": "q1", "name": "Chorus", "at_ms": 1500 }],
                "objects": [{
                    "id": "go",
                    "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
                }],
                "layers": [
                    {
                        "id": "l1",
                        "name": "Help",
                        "duration_ms": 2000,
                        "cue_points": [{ "id": "q2", "name": "Tip", "at_ms": 700 }]
                    },
                    { "id": "l2", "name": "More", "duration_ms": 2000 },
                    {
                        "id": "l3",
                        "name": "Beside",
                        "duration_ms": 2000,
                        "hide_other_layers": false
                    }
                ],
                "triggers": triggers
            }]
        }]
    });
    Course::from_json(&raw.to_string()).unwrap()
}

fn on_click(action: Json) -> Json {
    json!({ "when": { "event": "click", "object": "go" }, "action": action })
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).unwrap();
    player.handle(&Input::Start);
    player
}

fn click(player: &mut Player<'_>) -> Vec<Effect> {
    player.handle(&Input::Click {
        object: "go".into(),
    })
}

#[test]
fn a_seek_goes_to_where_the_cue_is_and_to_the_end() {
    for (extra, at) in [
        (json!({ "cue": "q1" }), 1500),
        (json!({ "end": true }), 5000),
    ] {
        let mut action = extra;
        action["action"] = json!("seek_timeline");
        // The stored time is not what counts.
        action["ms"] = json!(9);
        let c = course(&[on_click(action)]);
        let mut p = started(&c);
        click(&mut p);
        assert_eq!(p.state().base.ms, at);
    }
}

#[test]
fn a_seek_finds_the_cue_of_a_layer() {
    let c = course(&[
        on_click(json!({ "action": "show_layer", "layer": "l1" })),
        on_click(json!({
            "action": "seek_timeline", "ms": 0, "cue": "q2", "timeline": { "layer": "l1" }
        })),
    ]);
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(p.state().layer_clocks.get("l1").map(|c| c.ms), Some(700));
    assert_eq!(p.state().base.ms, 0);
}

#[test]
fn show_layer_hides_or_keeps_the_others_over_the_layers_own_setting() {
    // `l2` hides the others by itself, `l3` keeps them.
    for (layer, others, open) in [
        ("l2", None, vec!["l2"]),
        ("l2", Some("keep"), vec!["l1", "l2"]),
        ("l2", Some("hide"), vec!["l2"]),
        ("l3", None, vec!["l1", "l3"]),
        ("l3", Some("hide"), vec!["l3"]),
        ("l3", Some("keep"), vec!["l1", "l3"]),
    ] {
        let mut second = json!({ "action": "show_layer", "layer": layer });
        if let Some(others) = others {
            second["others"] = json!(others);
        }
        let c = course(&[
            on_click(json!({ "action": "show_layer", "layer": "l1" })),
            on_click(second),
        ]);
        let mut p = started(&c);
        click(&mut p);
        assert_eq!(p.state().visible_layers, open, "{layer} {others:?}");
    }
}

#[test]
fn open_file_opens_or_downloads_a_checked_file_of_the_course() {
    let mut c = course(&[on_click(
        json!({ "action": "open_file", "resource": "guide" }),
    )]);
    let fx = click(&mut started(&c));
    assert!(fx.contains(&Effect::OpenUrl {
        url: "media/docs/my%20guide.pdf".into(),
        window: None
    }));
    c.scenes[0].slides[0].triggers[0].action = coursecraft_course::Action::OpenFile {
        resource: "guide".to_owned(),
        download: true,
    };
    let fx = click(&mut started(&c));
    assert!(fx.contains(&Effect::DownloadFile {
        url: "media/docs/my%20guide.pdf".into(),
        name: "my guide.pdf".into()
    }));
}

#[test]
fn open_url_tells_the_host_where_and_the_event_goes_on() {
    let c = course(&[
        on_click(json!({ "action": "open_url", "url": "https://example.com", "window": "same" })),
        on_click(json!({ "action": "show_layer", "layer": "l1" })),
    ]);
    let mut p = started(&c);
    let fx = click(&mut p);
    assert!(fx.contains(&Effect::OpenUrl {
        url: "https://example.com".into(),
        window: Some(coursecraft_course::UrlWindow::Same)
    }));
    assert_eq!(p.state().visible_layers, ["l1"]);
}

#[test]
fn a_restart_that_asks_waits_for_the_answer() {
    let c = course(&[
        on_click(json!({ "action": "show_layer", "layer": "l1" })),
        on_click(json!({ "action": "restart_course", "confirm": true })),
        on_click(json!({ "action": "show_layer", "layer": "l3" })),
    ]);
    let mut p = started(&c);
    let fx = click(&mut p);
    assert!(fx.contains(&Effect::RestartAsked) && !fx.contains(&Effect::Restarted));
    assert!(p.restart_asked());
    assert_eq!(p.state().visible_layers, ["l1", "l3"]);

    // The question holds the learner back, not the course's time.
    assert!(click(&mut p).is_empty());
    assert!(p.handle(&Input::Next).is_empty());
    p.handle(&Input::Tick { ms: 300 });
    assert!(p.restart_asked());

    for no in [
        Input::AnswerRestart { restart: false },
        Input::KeyPressed {
            key: "Escape".into(),
        },
    ] {
        let fx = p.handle(&no);
        assert!(!p.restart_asked() && !fx.contains(&Effect::Restarted));
        assert_eq!(p.state().visible_layers, ["l1", "l3"]);
        click(&mut p);
        assert!(p.restart_asked());
    }

    let fx = p.handle(&Input::AnswerRestart { restart: true });
    assert!(fx.contains(&Effect::Restarted));
    assert!(!p.restart_asked());
    assert!(p.state().visible_layers.is_empty());
    let fx = p.handle(&Input::AnswerRestart { restart: true });
    assert!(!fx.contains(&Effect::Restarted), "nothing was asked");
}

#[test]
fn letting_go_of_a_slider_counts_behind_the_restart_question() {
    let mut c = course(&[
        on_click(json!({ "action": "restart_course", "confirm": true })),
        json!({
            "when": { "event": "slider_released", "object": "dial" },
            "action": { "action": "show_layer", "layer": "l1" }
        }),
    ]);
    c.variables
        .push(serde_json::from_value(json!({ "name": "level", "value": 0 })).unwrap());
    let dial = json!({
        "id": "dial",
        "kind": { "type": "slider", "variable": "level", "min": 0, "max": 10 },
        "frame": { "x": 10.0, "y": 90.0, "w": 200.0, "h": 40.0 }
    });
    c.scenes[0].slides[0]
        .objects
        .push(serde_json::from_value(dial).unwrap());
    let mut p = started(&c);
    click(&mut p);
    assert!(p.restart_asked());
    p.handle(&Input::InputReleased {
        object: "dial".into(),
    });
    assert_eq!(p.state().visible_layers, ["l1"]);
    assert!(p.restart_asked());
}

#[test]
fn an_address_that_is_no_link_is_not_opened() {
    for (url, opens) in [
        ("https://example.com", true),
        ("mailto:someone@example.com", true),
        ("page.html", false),
        ("file:///etc/hosts", false),
        ("javascript:alert(1)", false),
    ] {
        let mut fx = Vec::new();
        crate::run::open_address(url, None, &mut fx);
        assert_eq!(
            fx.iter().any(|fx| matches!(fx, Effect::OpenUrl { .. })),
            opens,
            "{url}"
        );
    }
}
