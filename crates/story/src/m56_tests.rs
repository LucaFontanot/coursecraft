//! What the importer maps because CourseCraft already has the feature: revisit, seek,
//! cue points, swipes, dialog layers, text direction, glow, soft edges, object
//! intersections, text links, publish settings, the start scene, the player's logo,
//! resources and language; and what is only reported: autofit and media that starts inside
//! its file. Every package is made up here.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{
    Autofit, Event, LayerPresentation, Link, LmsStatus, MAX_CUES, Object, ObjectKind, PlayerLayout,
    ResourceTarget, ResumeMode, RevisitMode, SeekMode, TextDirection,
};

use crate::hash::md5_hex;
use crate::tests::{ASSET, PNG_1X1, SLIDE_A, SLIDE_B, esc, zip};
use crate::{Imported, import_story};

const SCENE_A: &str = "66666666-0000-0000-0000-000000000001";
const SCENE_B: &str = "66666666-0000-0000-0000-000000000002";
const LAYER: &str = "44444444-0000-0000-0000-000000000009";
const NAMED: &str = "44444444-0000-0000-0000-00000000000a";
const LINK: &str = "77777777-0000-0000-0000-000000000001";
const LINK_TRIGGER: &str = "77777777-0000-0000-0000-000000000002";
const NIL: &str = "00000000-0000-0000-0000-000000000000";

/// Two scenes of one slide each.
#[derive(Default)]
struct Project<'a> {
    /// Attributes of the `story` element.
    story: &'a str,
    /// More settings in `propLst`.
    settings: &'a str,
    /// The player menu, `toc`.
    menu: &'a str,
    /// Attributes of the first slide.
    slide: &'a str,
    /// The first slide's `shapeLst`.
    shapes: &'a str,
    /// The rest of the first slide.
    rest: &'a str,
    /// `story/playerProps.xml`.
    player: Option<&'a str>,
    /// The media library's one file; the test picture when unset.
    media: Option<&'a [u8]>,
}

impl Project<'_> {
    fn import(&self) -> Imported {
        let media = self.media.unwrap_or(PNG_1X1);
        let story = format!(
            r#"<story {attrs}><mediaLst><mediaLst><media g="{ASSET}" type="{kind}" bytes="{bytes}"><md5Checksum><stream>{hash}</stream></md5Checksum></media></mediaLst></mediaLst>
<sceneLst><scene g="{SCENE_A}" name="One"><sldIdLst><sldId>RslideA</sldId></sldIdLst></scene>
<scene g="{SCENE_B}" name="Two"><sldIdLst><sldId>RslideB</sldId></sldIdLst></scene></sceneLst>
<propLst><prop id="15"><sz w="1280" h="720" /></prop>{settings}</propLst>{menu}</story>"#,
            attrs = self.story,
            kind = if self.media.is_some() { "Mp3" } else { "Png" },
            bytes = media.len(),
            hash = md5_hex(media),
            settings = self.settings,
            menu = self.menu,
        );
        let slide = format!(
            r#"<sld g="{SLIDE_A}" name="First" {}><shapeLst>{}</shapeLst>{}</sld>"#,
            self.slide, self.shapes, self.rest
        );
        let mut parts = vec![
            ("story/story.xml", story.into_bytes()),
            (
                "_rels/.rels",
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="main" Target="/story/story.xml" Id="R1" /></Relationships>"#.to_vec(),
            ),
            (
                "story/_rels/story.xml.rels",
                br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="slide" Target="/story/slides/slide.xml" Id="RslideA" /><Relationship Type="slide" Target="/story/slides/slide2.xml" Id="RslideB" /></Relationships>"#.to_vec(),
            ),
            ("story/slides/slide.xml", slide.into_bytes()),
            (
                "story/slides/slide2.xml",
                format!(r#"<sld g="{SLIDE_B}" name="Second"><shapeLst /></sld>"#).into_bytes(),
            ),
            ("story/media/Rfile.bin", media.to_vec()),
            (
                "[Content_Types].xml",
                br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types" />"#
                    .to_vec(),
            ),
        ];
        if let Some(player) = self.player {
            parts.push(("story/playerProps.xml", player.as_bytes().to_vec()));
        }
        import_story(&zip(&parts), "T").unwrap()
    }
}

fn shapes(shapes: &str) -> Vec<Object> {
    let imported = Project {
        shapes,
        ..Project::default()
    }
    .import();
    imported.course.scenes[0].slides[0].objects.clone()
}

fn text(words: &str) -> String {
    format!(
        "<text>{}</text>",
        esc(&format!(
            r#"<Document><Content><Block><Span Text="{words}"><Style FontSize="18" /></Span></Block></Content></Document>"#
        ))
    )
}

fn noted(imported: &Imported, what: &str) -> bool {
    imported
        .report
        .notes
        .iter()
        .any(|n| n.detail.contains(what))
}

#[test]
fn a_slide_keeps_its_revisit_rule_cue_points_and_place_in_the_menu() {
    let imported = Project {
        slide: r#"resetMode="y" hideToc="true""#,
        rest: r#"<tmProps min="5000"><markers nextId="3"><marker g="m2" id="2" name="Second part" t="3000" /><marker g="m1" id="1" name=" " t="1250" /><marker g="m3" id="3" name="No time" /></markers></tmProps>"#,
        ..Project::default()
    }
    .import();
    let slide = &imported.course.scenes[0].slides[0];
    assert_eq!(slide.revisit, RevisitMode::Reset);
    assert!(slide.hide_from_menu);
    let cues: Vec<(&str, &str, u32)> = slide
        .cue_points
        .iter()
        .map(|c| (c.id.as_str(), c.name.as_str(), c.at_ms))
        .collect();
    assert_eq!(
        cues,
        [("cue1", "Cue 2", 1250), ("cue2", "Second part", 3000)],
        "in time order; a marker without a time is left out"
    );
    let plain = &imported.course.scenes[1].slides[0];
    assert_eq!(plain.revisit, RevisitMode::Auto);
    assert!(plain.cue_points.is_empty() && !plain.hide_from_menu);
}

#[test]
fn a_layer_keeps_seek_revisit_cue_points_and_its_dialog() {
    let layers = format!(
        r#"<sldLayerLst><sldLayer g="{LAYER}" name="Help" seek="n" resetMode="n" presentAs="Dialog" labeledBy="{NAMED}" describedBy="{SLIDE_B}"><tmProps min="2000"><markers><marker name="Here" t="500" /></markers></tmProps>
<shapeLst><textBox g="{NAMED}"><loc l="0" t="0" r="100" b="40" />{}</textBox></shapeLst></sldLayer>
<sldLayer g="{SCENE_A}" name="Plain" seek="auto" resetMode="auto" presentAs="Layer"><shapeLst /></sldLayer></sldLayerLst>"#,
        text("Help")
    );
    let imported = Project {
        rest: &layers,
        ..Project::default()
    }
    .import();
    let layers = &imported.course.scenes[0].slides[0].layers;
    let help = &layers[0];
    assert_eq!(help.allow_seek, SeekMode::No);
    assert_eq!(help.revisit, RevisitMode::Resume);
    assert_eq!(help.cue_points[0].at_ms, 500);
    assert_eq!(help.presentation, LayerPresentation::Dialog);
    assert_eq!(
        help.dialog_label.as_deref(),
        Some(help.objects[0].id.as_str())
    );
    assert_eq!(help.dialog_description, None, "not an object of the layer");
    let plain = &layers[1];
    assert_eq!(plain.allow_seek, SeekMode::Auto);
    assert_eq!(plain.revisit, RevisitMode::Auto);
    assert_eq!(plain.presentation, LayerPresentation::Standard);
}

#[test]
fn swipes_a_slide_turns_off_stay_off() {
    let imported = Project {
        rest: r#"<navData prev="true" prevGesture="false" next="true" nextGesture="true" menu="true" />"#,
        ..Project::default()
    }
    .import();
    let player = imported.course.scenes[0].slides[0]
        .player
        .as_ref()
        .expect("overrides");
    assert_eq!(player.swipe_prev, Some(false));
    assert_eq!(player.swipe_next, None);
    assert_eq!(player.show_nav, None);
}

#[test]
fn text_keeps_its_direction_and_the_size_it_was_saved_with() {
    let place = r#"<loc l="0" t="0" r="100" b="40" />"#;
    let shapes = format!(
        r#"<textBox g="a" autoFit="shrink" textDir="rot270">{place}{one}</textBox>
<textBox g="b" autoFit="resize" textDir="horz">{place}{one}</textBox>
<textBox g="c" autoFit="def" textDir="not">{place}{one}</textBox>
<rect g="d" autoFit="shrink">{place}</rect>"#,
        one = text("Words")
    );
    let imported = Project {
        shapes: &shapes,
        ..Project::default()
    }
    .import();
    let look = |o: &Object| match &o.kind {
        ObjectKind::Text { autofit, style, .. } => (*autofit, style.direction),
        other => panic!("no text: {other:?}"),
    };
    let looks: Vec<_> = imported.course.scenes[0].slides[0]
        .objects
        .iter()
        .take(3)
        .map(look)
        .collect();
    assert_eq!(
        looks,
        [
            (Autofit::None, TextDirection::Vertical270),
            (Autofit::None, TextDirection::Horizontal),
            (Autofit::None, TextDirection::Horizontal),
        ]
    );
    assert!(
        noted(&imported, "2 texts set to shrink or to resize"),
        "a shape without text is not counted: {:?}",
        imported.report.notes
    );
}

#[test]
fn glow_and_soft_edges_import_when_they_are_on() {
    let shape = |g: &str, effects: &str| {
        format!(
            r#"<rect g="{g}"><loc l="0" t="0" r="100" b="40" /><bG><solidFill><clr><srgbClr val="0070C0" /></clr></solidFill>{effects}</bG></rect>"#
        )
    };
    let on = r#"<glow type="accent5_7" spread="7"><clr><srgbClr val="FF8800" /></clr></glow><softEdge type="soft3" spread="3" />"#;
    let off = r#"<glow type="none" spread="0"><clr><srgbClr val="FF8800" /></clr></glow><softEdge type="none" spread="0" />"#;
    let objects = shapes(&format!("{}{}", shape("a", on), shape("b", off)));
    let glow = objects[0].glow.as_ref().expect("a glow");
    assert_eq!(glow.color.0, "#FF8800");
    assert!((glow.size - 7.0).abs() < 0.01);
    let soft = |o: &Object| match &o.kind {
        ObjectKind::Shape { soft_edge, .. } => *soft_edge,
        other => panic!("not a shape: {other:?}"),
    };
    assert_eq!(soft(&objects[0]), Some(3.0));
    assert!(objects[1].glow.is_none());
    assert_eq!(soft(&objects[1]), None);
}

#[test]
fn sound_that_may_start_inside_its_file_is_reported_not_trimmed() {
    let sound = |start: u32| {
        let shapes = format!(
            r#"<sound g="a" assetG="{ASSET}"><tmCtxLst><sndTmCtx start="0" dur="2000" assetStart="{start}" /></tmCtxLst><sndProps volume="100" /></sound>"#
        );
        let imported = Project {
            shapes: &shapes,
            media: Some(b"ID3 made-up sound"),
            ..Project::default()
        }
        .import();
        match &imported.course.scenes[0].slides[0].objects[0].kind {
            ObjectKind::Audio { trim, .. } => assert!(trim.is_none()),
            other => panic!("not a sound: {other:?}"),
        }
        noted(&imported, "start inside its file")
    };
    assert!(!sound(0));
    assert!(sound(1500));
}

#[test]
fn meeting_an_object_makes_one_trigger_per_listed_object() {
    let slide = |listed: &str| {
        let shapes = format!(
            r#"<rect g="{NAMED}"><loc l="0" t="0" r="50" b="50" /><trigLst><trig type="user"><data event="OnIntersect" action="jumpToSlide" actSubType="next"><shape><intersectLst>{listed}</intersectLst></shape></data></trig></trigLst></rect>
<rect g="{LINK}"><loc l="200" t="0" r="250" b="50" /></rect><rect g="{LAYER}"><loc l="400" t="0" r="450" b="50" /></rect>"#
        );
        Project {
            shapes: &shapes,
            ..Project::default()
        }
        .import()
    };
    let imported = slide(&format!("<g>{LINK}</g><g>{LAYER}</g><g>{LINK}</g>"));
    let s = &imported.course.scenes[0].slides[0];
    let pairs: Vec<(&str, &str)> = s
        .triggers
        .iter()
        .map(|t| match &t.when {
            Event::ObjectsIntersect { a, b } => (a.as_str(), b.as_str()),
            other => panic!("not an intersection: {other:?}"),
        })
        .collect();
    let id = |i: usize| s.objects[i].id.as_str();
    assert_eq!(pairs, [(id(0), id(1)), (id(0), id(2))]);

    let gone = slide(&format!("<g>{SCENE_B}</g>"));
    assert!(gone.course.scenes[0].slides[0].triggers.is_empty());
    assert!(noted(&gone, "OnIntersect"));
}

/// A text box whose word "here" is a link with `data` as its trigger's `data` element.
fn linked(enabled: bool, data: &str) -> String {
    let words = esc(&format!(
        r#"<Document><Content><Block><Span Text="Read "><Style FontSize="18" LinkId="{NIL}" /></Span><Span Text="here"><Style FontSize="18" LinkId="{LINK}" /></Span></Block></Content></Document>"#
    ));
    format!(
        r#"<textBox g="{NAMED}"><loc l="0" t="0" r="300" b="40" /><text>{words}</text><hLinkLst><item id="{LINK}"><txtHlink g="{LAYER}" enabled="{enabled}" trigG="{LINK_TRIGGER}" /></item></hLinkLst><trigLst><hlinkTrig g="{LINK_TRIGGER}" type="user">{data}<condLst /></hlinkTrig></trigLst></textBox>"#
    )
}

#[test]
fn text_links_open_a_web_address_or_a_slide() {
    let link = |shapes: &str| {
        let imported = Project {
            shapes,
            ..Project::default()
        }
        .import();
        let ObjectKind::Text { text, runs, .. } =
            &imported.course.scenes[0].slides[0].objects[0].kind
        else {
            panic!("not a text");
        };
        assert_eq!(text, "Read here");
        let first = runs.first().and_then(|r| r.link.clone());
        assert_eq!(first, None, "the nil id names no link");
        (runs.get(1).and_then(|r| r.link.clone()), imported)
    };
    let web = r#"<data event="OnClick" action="jumpToFileUrl"><other open="https://example.org/a" /></data>"#;
    assert_eq!(
        link(&linked(true, web)).0,
        Some(Link::Url {
            url: "https://example.org/a".into()
        })
    );
    let slide = format!(
        r#"<data event="OnClick" action="jumpToSlide" actSubType="spec"><slide jumpG="{SLIDE_B}" /></data>"#
    );
    assert_eq!(
        link(&linked(true, &slide)).0,
        Some(Link::Slide {
            slide: "slide2".into()
        })
    );
    let (off, imported) = link(&linked(false, web));
    assert_eq!(off, None, "a link turned off");
    assert!(noted(&imported, "text link"));
    let file = r#"<data event="OnClick" action="jumpToFileUrl"><other open="notes.txt" /></data>"#;
    let (none, imported) = link(&linked(true, file));
    assert_eq!(none, None);
    assert!(noted(&imported, "text link"));
}

#[test]
fn text_that_is_all_link_keeps_the_link_on_a_run() {
    let shapes = linked(
        true,
        r#"<data event="OnClick" action="jumpToFileUrl"><other open="mailto:someone@example.org" /></data>"#,
    )
    .replace(&esc(&format!(r#"<Span Text="Read "><Style FontSize="18" LinkId="{NIL}" /></Span>"#)), "");
    let objects = self::shapes(&shapes);
    let ObjectKind::Text { text, runs, .. } = &objects[0].kind else {
        panic!("not a text");
    };
    assert_eq!(text, "here");
    assert_eq!(runs.len(), 1);
    assert!(matches!(&runs[0].link, Some(Link::Url { url }) if url.starts_with("mailto:")));
}

/// Project setting 3 with `lms` in its escaped document.
fn publish(lms: &str) -> String {
    format!(
        r#"<prop id="3">{}</prop>"#,
        esc(&format!(
            r#"<state><ftp server="files.example.org" user="made-up-user" password="made-up-password" />{lms}</state>"#
        ))
    )
}

#[test]
fn the_publish_window_starts_from_the_projects_lms_settings() {
    let settings = publish(
        r#"<lms type="Scorm2004" edition="Edition4" reporting="CompletedIncomplete"><LrsData endpoint="https://lrs.example.org" password="made-up-secret" /></lms>"#,
    );
    let imported = Project {
        settings: &settings,
        ..Project::default()
    }
    .import();
    let last = imported.course.editor.last_publish.as_ref().unwrap();
    assert_eq!(last.standard, "scorm2004");
    assert_eq!(last.lms_status, LmsStatus::CompletedIncomplete);
    assert!(last.external_lrs.is_none());
    assert!(noted(&imported, "starts with SCORM 2004"));
    assert!(noted(&imported, "If you publish as SCORM 1.2"));
    assert!(noted(&imported, "reported as incomplete, not as failed"));
    let json = serde_json::to_string(&imported.course).unwrap();
    for private in ["made-up", "example.org"] {
        assert!(!json.contains(private), "{private} is never imported");
        assert!(!noted(&imported, private));
    }
}

#[test]
fn an_unknown_publish_standard_or_status_is_reported() {
    let import = |lms: &str| {
        let settings = publish(lms);
        Project {
            settings: &settings,
            ..Project::default()
        }
        .import()
    };
    let other = import(r#"<lms type="Other" reporting="PassedIncomplete" />"#);
    assert!(other.course.editor.last_publish.is_none());
    assert!(noted(&other, "publish standard Other"));
    let status = import(r#"<lms type="Scorm1_2" reporting="Other" />"#);
    let last = status.course.editor.last_publish.as_ref().unwrap();
    assert_eq!(last.standard, "scorm12");
    assert_eq!(last.lms_status, LmsStatus::Auto);
    assert!(noted(&status, "LMS status Other"));
    assert!(!noted(&status, "not as failed"));
    let known = import(r#"<lms type="Scorm1_2" reporting="PassedIncomplete" />"#);
    assert!(noted(&known, "The LMS is told only passed or incomplete"));
    assert!(!noted(&known, "If you publish"));
}

#[test]
fn the_course_starts_in_the_projects_start_scene() {
    let start = |scene: &str| {
        let story = format!(r#"pG="{scene}""#);
        let imported = Project {
            story: &story,
            ..Project::default()
        }
        .import();
        let told = noted(&imported, "The course starts on slide 2");
        (imported.course.start_slide, told)
    };
    assert_eq!(start(SCENE_B), (Some("slide2".to_string()), true));
    assert_eq!(
        start(SCENE_A),
        (None, false),
        "the first scene is the default"
    );
    assert_eq!(start(LINK), (None, false), "a scene that is not there");
}

#[test]
fn the_players_tabs_show_or_hide_the_menu_and_the_notes() {
    let import = |menu: bool, notes: bool| {
        let player = format!(
            r#"<player><control_options><optiongroups><optiongroup name="sidebaroptions"><options><optionlist name="tabs"><listitems><listitem name="outline" value="{menu}" group="sidebar" /><listitem name="transcript" value="{notes}" group="sidebar" /></listitems></optionlist></options></optiongroup></optiongroups></control_options></player>"#
        );
        let player = Project {
            player: Some(&player),
            ..Project::default()
        }
        .import()
        .course
        .player;
        (player.show_menu, player.show_transcript)
    };
    assert_eq!(import(true, false), (true, false));
    assert_eq!(import(false, true), (false, true));
}

#[test]
fn the_players_logo_and_language_import() {
    let import = |shown: bool, asset: &str, code: &str| {
        let player = format!(
            r#"<player><control_options><optiongroups><optiongroup name="sidebaroptions"><options><option name="logo_enabled" value="{shown}"><options /></option></options></optiongroup></optiongroups></control_options><textlabels code="{code}"><strings /></textlabels><logo assetguid="{asset}" /></player>"#
        );
        Project {
            player: Some(&player),
            ..Project::default()
        }
        .import()
    };
    let shown = import(true, ASSET, "it-IT");
    assert_eq!(shown.course.player.logo.as_deref(), Some("Rfile.png"));
    assert_eq!(shown.course.language.as_deref(), Some("it-IT"));
    assert_eq!(shown.media.len(), 1);
    assert_eq!(shown.report.media, 1);
    let hidden = import(false, ASSET, "en-US");
    assert_eq!(hidden.course.player.logo, None);
    assert_eq!(hidden.course.language, None, "the default says nothing");
    assert!(hidden.media.is_empty());
    let unset = import(true, NIL, "not a code");
    assert_eq!(unset.course.player.logo, None);
    assert_eq!(unset.course.language, None);
}

#[test]
fn player_resources_with_a_web_address_import() {
    let import = |tab: &str, items: &str| {
        let player = format!(
            r#"<player><control_options><optiongroups><optiongroup name="sidebaroptions"><options><optionlist name="tabs"><listitems><listitem name="resources" value="{tab}" /></listitems></optionlist></options></optiongroup></optiongroups></control_options><resources description="Read more"><items>{items}</items></resources></player>"#
        );
        Project {
            player: Some(&player),
            ..Project::default()
        }
        .import()
    };
    let web = r#"<item guid="a" title=" A page " url="https://example.org/a" originalurl="https://example.org/a" />"#;
    let file = r#"<item guid="b" title="A file" url="notes" /><item guid="c" title=" " url="https://example.org/b" />"#;
    let imported = import("true", &format!("{file}{web}"));
    let list: Vec<(&str, &str)> = imported
        .course
        .resources
        .iter()
        .map(|r| match &r.target {
            ResourceTarget::Url { url } => (r.title.as_str(), url.as_str()),
            other => panic!("not an address: {other:?}"),
        })
        .collect();
    assert_eq!(list, [("A page", "https://example.org/a")]);
    let left = |i: &Imported| {
        i.report
            .notes
            .iter()
            .filter(|n| n.detail.starts_with("player resource without"))
            .count()
    };
    assert_eq!(left(&imported), 2);
    let hidden = import("false", web);
    assert!(hidden.course.resources.is_empty());
    assert!(noted(&hidden, "hides its Resources tab"));
    assert!(import("false", "").report.notes.is_empty());
}

#[test]
fn a_project_without_these_features_imports_as_before() {
    let shapes = format!(
        r#"<textBox g="{NAMED}" autoFit="def" textDir="not"><loc l="0" t="0" r="100" b="40" /><bG><glow type="none" spread="0"><clr><srgbClr val="FF8800" /></clr></glow><softEdge type="none" spread="0" /></bG>{}</textBox>"#,
        text("Words")
    );
    let story = format!(r#"pG="{SCENE_A}""#);
    let layer = format!(
        r#"<tmProps min="5000"><markers nextId="1" /></tmProps><navData prev="true" prevGesture="true" next="true" nextGesture="true" menu="true" /><sldLayerLst><sldLayer g="{LAYER}" name="Plain" seek="auto" resetMode="auto" presentAs="Layer"><shapeLst /></sldLayer></sldLayerLst>"#
    );
    let imported = Project {
        story: &story,
        slide: r#"resetMode="auto" hideToc="false""#,
        shapes: &shapes,
        rest: &layer,
        player: Some(
            r#"<player><textlabels code="en-US"><strings /></textlabels><resources description=""><items /></resources></player>"#,
        ),
        ..Project::default()
    }
    .import();
    assert!(
        imported.report.notes.is_empty(),
        "{:?}",
        imported.report.notes
    );
    let json = serde_json::to_string(&imported.course).unwrap();
    for key in [
        "revisit",
        "allow_seek",
        "hide_from_menu",
        "cue_points",
        "presentation",
        "swipe_prev",
        "swipe_next",
        "autofit",
        "direction",
        "glow",
        "soft_edge",
        "trim",
        "link",
        "language",
        "start_slide",
        "last_publish",
        "logo",
        "resources",
        "show_transcript",
    ] {
        assert!(!json.contains(&format!("\"{key}\":")), "{key} in {json}");
    }
}

#[test]
fn cue_points_and_links_past_the_limit_are_reported() {
    let marker = |i: usize| format!(r#"<marker name="Part {i}" t="{i}" />"#);
    let import = |count: usize| {
        let markers: String = (1..=count).map(marker).collect();
        let rest = format!(r#"<tmProps min="5000"><markers>{markers}</markers></tmProps>"#);
        Project {
            rest: &rest,
            ..Project::default()
        }
        .import()
    };
    let full = import(MAX_CUES);
    assert!(full.report.notes.is_empty());
    let over = import(MAX_CUES + 1);
    assert_eq!(over.course.scenes[0].slides[0].cue_points.len(), MAX_CUES);
    assert!(noted(&over, "cue points after the first"));

    let web = r#"<data event="OnClick" action="jumpToFileUrl"><other open="https://example.org/a" /></data>"#;
    let item = format!(
        r#"<item id="{LINK}"><txtHlink g="{LAYER}" enabled="true" trigG="{LINK_TRIGGER}" /></item>"#
    );
    let shapes = linked(true, web).replace(&item, &item.repeat(1_001));
    let imported = Project {
        shapes: &shapes,
        ..Project::default()
    }
    .import();
    assert!(noted(&imported, "text links after the first"));
    let ObjectKind::Text { runs, .. } = &imported.course.scenes[0].slides[0].objects[0].kind else {
        panic!("not a text");
    };
    assert!(runs.iter().any(|r| r.link.is_some()));
}

#[test]
fn a_slide_keeps_its_own_navigation_rules() {
    let player = |slide: &str| {
        Project {
            slide,
            ..Project::default()
        }
        .import()
        .course
        .scenes[0]
            .slides[0]
            .player
            .clone()
    };
    let own =
        player(r#"advMode="auto" includeInSlideCounts="false" showInReview="false""#).unwrap();
    assert!(own.auto_advance && own.uncounted && own.skip_in_review);
    assert!(player(r#"advMode="user" includeInSlideCounts="true" showInReview="true""#).is_none());
    assert!(player("").is_none());
}

#[test]
fn the_players_side_resume_rule_and_settings_button_import() {
    let import = |side: &str, resume: &str, settings: bool| {
        let player = format!(
            r#"<player><control_options><optiongroups><optiongroup name="sidebaroptions"><options><option name="sidebar_enabled" value="true"><options><option name="sidebarpos" value="{side}"><options /></option><option name="closed" value="false"><options /></option></options></option></options></optiongroup><optiongroup name="controls"><options><option name="settings" value="{settings}"><options /></option></options></optiongroup></optiongroups></control_options><navigationsettings><resumesettings restartresume="{resume}" /></navigationsettings></player>"#
        );
        let player = Project {
            player: Some(&player),
            ..Project::default()
        }
        .import()
        .course
        .player;
        (player.layout, player.resume, player.learner_settings)
    };
    assert_eq!(
        import("right", "Prompt", true),
        (PlayerLayout::SidebarRight, ResumeMode::Ask, true)
    );
    assert_eq!(
        import("left", "Never", false),
        (PlayerLayout::Sidebar, ResumeMode::Never, false)
    );
    assert_eq!(
        import("elsewhere", "Something", false),
        (PlayerLayout::Classic, ResumeMode::Always, false),
        "values nobody has seen are not guessed"
    );
}

#[test]
fn the_players_own_colours_and_font_import() {
    let color = |link: &str| {
        format!(
            r#"<fill type="linear" rotation="0"><colors><color rgb="x" alpha="100" stop="0">{link}</color></colors></fill>"#
        )
    };
    let import = |kind: &str, link: &str| {
        let player = format!(
            r#"<player fontname="Classic Sans" unifiedfontname="Modern Sans"><playerType>unified</playerType><themeKind>{kind}</themeKind><customColors><dark><accent name="brandhighlight">{accent}</accent></dark><light><pageBackground>{accent}</pageBackground></light></customColors></player>"#,
            accent = color(link)
        );
        Project {
            player: Some(&player),
            ..Project::default()
        }
        .import()
    };
    let link = r#"<themecolor><srgbClr val="33AA55" /></themecolor>"#;
    let dark = import("dark", link);
    let look = &dark.course.theme.player;
    assert_eq!(look.accent.as_ref().map(|c| c.0.as_str()), Some("#33AA55"));
    assert!(look.ground.is_none(), "the light kind's colour");
    assert_eq!(look.font.as_deref(), Some("Modern Sans"));
    assert!(!noted(&dark, "own colours"));

    let light = import("light", link);
    let look = &light.course.theme.player;
    assert_eq!(look.ground.as_ref().map(|c| c.0.as_str()), Some("#33AA55"));
    assert!(look.accent.is_none());

    let plain = import("dark", "");
    assert!(plain.course.theme.player.accent.is_none());
    assert!(noted(&plain, "own colours"), "told, not guessed");
}

/// A player with these menu options and one tab of its own.
fn menu_player(numbered: bool, search: bool) -> String {
    format!(
        r#"<player><control_options><optiongroups><optiongroup name="menuoptions"><options><option name="autonumber" value="{numbered}"><options /></option></options></optiongroup><optiongroup name="controls"><options><option name="search" value="{search}"><options /></option></options></optiongroup></optiongroups></control_options><links><items><link id="x" /></items></links></player>"#
    )
}

fn toc(entries: &str) -> String {
    format!(r#"<toc g="{LINK}"><entryLst>{entries}</entryLst><deleted /></toc>"#)
}

fn toc_slide(slide: &str, name: &str, under: &str) -> String {
    format!(r#"<tocSlideEntry refG="{slide}"{name}><entryLst>{under}</entryLst></tocSlideEntry>"#)
}

fn toc_scene(scene: &str, under: &str) -> String {
    format!(r#"<tocSceneEntry refG="{scene}"><entryLst>{under}</entryLst></tocSceneEntry>"#)
}

#[test]
fn a_menu_like_the_scenes_makes_no_menu_of_its_own() {
    let menu = toc(&format!(
        "{}{}",
        toc_scene(SCENE_A, &toc_slide(SLIDE_A, r#" name="First""#, "")),
        toc_scene(SCENE_B, &toc_slide(SLIDE_B, "", ""))
    ));
    let player = menu_player(false, true);
    let imported = Project {
        menu: &menu,
        player: Some(&player),
        ..Project::default()
    }
    .import();
    assert!(imported.course.menu.is_none());
    assert!(noted(&imported, "search field"));
    assert!(noted(&imported, "1 player tabs of its own"));
}

#[test]
fn a_nested_or_numbered_menu_becomes_the_courses_own() {
    let menu = toc(&toc_scene(
        SCENE_A,
        &toc_slide(
            SLIDE_B,
            r#" name="Start here""#,
            &toc_slide(SLIDE_A, "", ""),
        ),
    ));
    let player = menu_player(true, true);
    let imported = Project {
        menu: &menu,
        player: Some(&player),
        ..Project::default()
    }
    .import();
    let own = imported.course.menu.as_ref().unwrap();
    assert!(own.numbered && own.search);
    let rows: Vec<(&str, Option<&str>, u8)> = own
        .entries
        .iter()
        .map(|e| (e.title.as_str(), e.slide.as_deref(), e.level))
        .collect();
    assert_eq!(
        rows,
        [
            ("One", None, 0),
            ("Start here", Some("slide2"), 1),
            ("", Some("slide1"), 2)
        ]
    );
    assert!(
        imported
            .course
            .validate()
            .iter()
            .all(|i| !i.path.contains("menu")),
    );

    let numbered = Project {
        player: Some(&player),
        ..Project::default()
    }
    .import();
    let own = numbered.course.menu.as_ref().unwrap();
    assert!(own.numbered);
    assert_eq!(own.entries.len(), 4, "two scenes with a slide each");
}

#[test]
fn a_menu_without_one_of_the_slides_comes_in_as_it_is() {
    let forgets = toc(&toc_scene(SCENE_A, &toc_slide(SLIDE_A, "", "")));
    let imported = Project {
        menu: &forgets,
        ..Project::default()
    }
    .import();
    let own = imported.course.menu.as_ref().unwrap();
    let slides: Vec<Option<&str>> = own.entries.iter().map(|e| e.slide.as_deref()).collect();
    assert_eq!(slides, [None, Some("slide1")]);
    assert_eq!(imported.course.slides_missing_from_menu(), ["slide2"]);
    assert!(noted(&imported, "menu of your own"));
}

#[test]
fn a_menu_that_cannot_come_in_whole_says_why() {
    let gone = toc(&format!(
        "{}{}",
        toc_slide(SLIDE_B, "", ""),
        toc_slide(NIL, r#" name="Gone""#, &toc_slide(SLIDE_A, "", ""))
    ));
    let imported = Project {
        menu: &gone,
        ..Project::default()
    }
    .import();
    let own = imported.course.menu.as_ref().unwrap();
    let rows: Vec<(Option<&str>, u8)> = own
        .entries
        .iter()
        .map(|e| (e.slide.as_deref(), e.level))
        .collect();
    assert_eq!(rows, [(Some("slide2"), 0), (Some("slide1"), 0)]);
    assert!(noted(&imported, "did not come in: 1"));

    let many = toc(&toc_slide(SLIDE_A, "", "").repeat(coursecraft_course::MAX_MENU_ENTRIES + 1));
    let player = menu_player(true, false);
    for player in [None, Some(player.as_str())] {
        let imported = Project {
            menu: &many,
            player,
            ..Project::default()
        }
        .import();
        assert!(noted(&imported, "too many entries"));
        let menu = imported.course.menu.as_ref();
        assert_eq!(menu.map(|m| m.entries.len()), player.map(|_| 4));
        assert!(!noted(&imported, "The player's menu came in"));
    }
}

#[test]
fn a_menu_that_nests_without_end_stops_at_the_last_level() {
    let mut deep = toc_slide(SLIDE_B, "", "");
    for _ in 0..12 {
        deep = toc_slide(SLIDE_A, "", &deep);
    }
    let menu = toc(&deep);
    let imported = Project {
        menu: &menu,
        ..Project::default()
    }
    .import();
    let own = imported.course.menu.as_ref().unwrap();
    assert!(
        own.entries
            .iter()
            .all(|e| e.level <= coursecraft_course::MAX_MENU_LEVEL)
    );
    assert!(noted(&imported, "deeper than"));
}
