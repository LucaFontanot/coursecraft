//! M76: a Storyline master's and layout's triggers and interactive objects import onto
//! the CourseCraft master, not as copies on every slide. Small packages built here
//! from the format notes; no sample project is ever committed.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write as _;

use coursecraft_course::{Action, Course, Event};
use coursecraft_logic::{Effect, Input, Player};

use crate::import_story;

const VAR_SECTION: &str = "11111111-0000-0000-0000-000000000011";
const VAR_TITLE: &str = "11111111-0000-0000-0000-000000000012";
const VAR_COUNT: &str = "11111111-0000-0000-0000-000000000013";
const SLIDE_1: &str = "22222222-0000-0000-0000-000000000011";
const SLIDE_2: &str = "22222222-0000-0000-0000-000000000012";
const LAYOUT_INTERNAL: &str = "66666666-0000-0000-0000-000000000012";

fn zip(parts: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut out);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, bytes) in parts {
            w.start_file(*name, opts).unwrap();
            w.write_all(bytes).unwrap();
        }
        w.finish().unwrap();
    }
    out.into_inner()
}

fn rels(body: &str) -> Vec<u8> {
    format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{body}</Relationships>"#
    )
    .into_bytes()
}

/// Two slides on one layout. The master draws a footer and, on its timeline start,
/// sets `Title` when `Section` is 1; the layout draws Back and Next buttons and counts
/// each slide start in `Count`. The slides have no triggers of their own except the
/// second, which sets `Title` itself on its start.
fn package() -> Vec<u8> {
    package_with("")
}

/// [`package`] with `extra` triggers after the master's own.
fn package_with(extra: &str) -> Vec<u8> {
    let footer = r#"&lt;Document&gt;&lt;Content&gt;&lt;Block&gt;&lt;Span Text=&quot;Footer&quot; /&gt;&lt;/Block&gt;&lt;/Content&gt;&lt;/Document&gt;"#;
    let master_shapes = format!(
        r#"<textBox g="footer" name="Footer"><loc l="0" t="700" r="200" b="720" /><text>{footer}</text></textBox>"#
    );
    let master_trigs = format!(
        r#"<trigLst><trig type="user"><data event="OnStart" action="adjustVar"><other varG="{VAR_TITLE}" op="ass" varVal1="Indice" /></data><condLst><trigCond dataType="value" op="eq" varG="{VAR_SECTION}" floatVal1="1" andOr="and" /></condLst></trig>{extra}</trigLst>"#
    );
    let layout_shapes = r#"<oval g="back" name="Back"><loc l="0" t="600" r="80" b="640" /><trigLst><trig type="user"><data event="OnClick" action="jumpToSlide" actSubType="prev" /><condLst /></trig></trigLst></oval><oval g="next" name="Next"><loc l="1100" t="600" r="1180" b="640" /><trigLst><trig type="user"><data event="OnClick" action="jumpToSlide" actSubType="next" /><condLst /></trig></trigLst></oval>"#;
    let layout_trigs = format!(
        r#"<trigLst><trig type="user"><data event="OnStart" action="adjustVar"><other varG="{VAR_COUNT}" op="add" dblVal="1" /></data><condLst /></trig></trigLst>"#
    );
    let slide2_trigs = format!(
        r#"<trigLst><trig type="user"><data event="OnStart" action="adjustVar"><other varG="{VAR_TITLE}" op="ass" varVal1="Own" /></data><condLst /></trig></trigLst>"#
    );
    zip(&[
        (
            "_rels/.rels",
            rels(r#"<Relationship Type="main" Target="/story/story.xml" Id="R1" />"#),
        ),
        (
            "story/story.xml",
            format!(
                r#"<story id="p"><varLst>
<var g="{VAR_SECTION}" name="Section" dataType="num" val="1" type="user" />
<var g="{VAR_TITLE}" name="Title" dataType="text" val="Start" type="user" />
<var g="{VAR_COUNT}" name="Count" dataType="num" val="0" type="user" />
</varLst><sceneLst><scene g="s1" name="S"><sldIdLst><sldId>Rs1</sldId><sldId>Rs2</sldId></sldIdLst></scene></sceneLst><propLst><prop id="15"><sz w="1280" h="720" /></prop></propLst></story>"#
            )
            .into_bytes(),
        ),
        (
            "story/_rels/story.xml.rels",
            rels(
                r#"<Relationship Type="slide" Target="/story/slides/slide.xml" Id="Rs1" /><Relationship Type="slide" Target="/story/slides/slide2.xml" Id="Rs2" /><Relationship Type="theme" Target="/story/theme/theme.xml" Id="Rt" />"#,
            ),
        ),
        ("story/theme/theme.xml", b"<theme />".to_vec()),
        (
            "story/theme/_rels/theme.xml.rels",
            rels(
                r#"<Relationship Type="slideMaster" Target="/story/slideMasters/slideMaster.xml" Id="Rm" />"#,
            ),
        ),
        (
            "story/slideMasters/slideMaster.xml",
            format!(r#"<master g="m1" name="Clean"><bg><solidFill><clr><srgbClr val="FFFFFF" /></clr></solidFill></bg><shapeLst>{master_shapes}</shapeLst>{master_trigs}</master>"#).into_bytes(),
        ),
        (
            "story/slideMasters/_rels/slideMaster.xml.rels",
            rels(
                r#"<Relationship Type="slideLayout" Target="/story/slideLayouts/slideLayout.xml" Id="Rl" />"#,
            ),
        ),
        (
            "story/slideLayouts/slideLayout.xml",
            format!(r#"<layout g="66666666-0000-0000-0000-000000000011" internalG="{LAYOUT_INTERNAL}" name="Title Only"><shapeLst>{layout_shapes}</shapeLst>{layout_trigs}</layout>"#).into_bytes(),
        ),
        (
            "story/slides/slide.xml",
            format!(r#"<sld g="{SLIDE_1}" layoutG="{LAYOUT_INTERNAL}" name="One"><shapeLst /></sld>"#)
                .into_bytes(),
        ),
        (
            "story/slides/slide2.xml",
            format!(r#"<sld g="{SLIDE_2}" layoutG="{LAYOUT_INTERNAL}" name="Two"><shapeLst />{slide2_trigs}</sld>"#)
                .into_bytes(),
        ),
        ("[Content_Types].xml", b"<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\" />".to_vec()),
    ])
}

fn import() -> Course {
    import_story(&package(), "T").unwrap().course
}

/// The id of the object named `name`, on the master or on `slide`'s base layer.
fn object_id(c: &Course, slide: usize, name: &str) -> String {
    let s = &c.scenes[0].slides[slide];
    c.masters
        .iter()
        .flat_map(|m| m.objects.iter())
        .chain(s.objects.iter())
        .find(|o| o.name == name)
        .map(|o| o.id.clone())
        .unwrap_or_else(|| panic!("no object named {name}"))
}

#[test]
fn m76_master_on_start_set_variable_stays_on_master() {
    let c = import();
    assert_eq!(c.masters.len(), 1);
    let m = &c.masters[0];
    let starts: Vec<_> = m
        .triggers
        .iter()
        .filter(|t| matches!(t.when, Event::TimelineStarts { .. }))
        .collect();
    assert_eq!(starts.len(), 2, "the master's then the layout's");
    let first = serde_json::to_value(starts[0]).unwrap();
    assert_eq!(first["action"]["action"], "set_variable");
    assert_eq!(first["action"]["variable"], "Title");
    assert_eq!(
        first["condition"]["compare"]["variable"], "Section",
        "the condition comes along: {first}"
    );
    let second = serde_json::to_value(starts[1]).unwrap();
    assert_eq!(second["action"]["variable"], "Count");
    for s in &c.scenes[0].slides {
        assert_eq!(s.master.as_deref(), Some(m.id.as_str()));
        assert!(
            s.triggers.iter().all(|t| !matches!(
                &t.action,
                Action::SetVariable { variable, .. } if variable == "Count"
            )),
            "no slide carries a copy of a master trigger: {:?}",
            s.triggers
        );
    }
    assert!(c.scenes[0].slides[0].triggers.is_empty());
    assert_eq!(c.scenes[0].slides[1].triggers.len(), 1, "its own only");
}

#[test]
fn m76_layout_back_next_buttons_stay_on_master() {
    let c = import();
    let m = &c.masters[0];
    let names: Vec<&str> = m.objects.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Footer", "Back", "Next"]);
    for name in ["Back", "Next"] {
        let id = m
            .objects
            .iter()
            .find(|o| o.name == name)
            .unwrap()
            .id
            .clone();
        let click = m
            .triggers
            .iter()
            .find(|t| matches!(&t.when, Event::Click { object } if *object == id))
            .unwrap_or_else(|| panic!("{name}'s click trigger is on the master"));
        assert!(matches!(click.action, Action::JumpToSlide { .. }));
    }
    for s in &c.scenes[0].slides {
        assert!(
            s.objects.is_empty(),
            "no copies on {}: {:?}",
            s.id,
            s.objects
        );
        assert!(
            s.triggers
                .iter()
                .all(|t| !matches!(t.when, Event::Click { .. })),
            "no copied click triggers on {}",
            s.id
        );
    }
}

#[test]
fn m76_master_and_slide_ids_are_disjoint() {
    let c = import();
    let master_ids: Vec<&str> = c.masters[0].objects.iter().map(|o| o.id.as_str()).collect();
    for s in &c.scenes[0].slides {
        for o in &s.objects {
            assert!(!master_ids.contains(&o.id.as_str()));
        }
    }
}

#[test]
fn m76_imported_course_validates() {
    let c = import();
    let issues = c.validate();
    let errors: Vec<_> = issues
        .iter()
        .filter(|i| i.severity == coursecraft_course::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

/// Start, Next, Back, Next on the imported course, as the effects the player reports.
fn simulate(c: &Course) -> Vec<String> {
    let play = c.for_play();
    let mut p = Player::new(&play).expect("player");
    let mut out = Vec::new();
    let mut record = |fx: Vec<Effect>| {
        for e in fx {
            out.push(serde_json::to_string(&e).unwrap());
        }
    };
    record(p.handle(&Input::Start));
    for (slide, name) in [(0, "Next"), (1, "Back"), (0, "Next")] {
        let object = object_id(c, slide, name);
        record(p.handle(&Input::Click { object }));
    }
    out.push(format!("Title={:?}", p.variable("Title")));
    out.push(format!("Count={:?}", p.variable("Count")));
    out
}

#[test]
fn m76_imported_course_simulates_like_before() {
    // Recorded from the importer that copied master and layout triggers and buttons
    // onto every slide, before M76.
    let expected = [
        r#"{"effect":"slide_entered","slide":"slide1"}"#,
        r#"{"effect":"variable_changed","variable":"Title","value":"Indice"}"#,
        r#"{"effect":"variable_changed","variable":"Count","value":1.0}"#,
        r#"{"effect":"slide_entered","slide":"slide2"}"#,
        r#"{"effect":"variable_changed","variable":"Count","value":2.0}"#,
        r#"{"effect":"variable_changed","variable":"Title","value":"Own"}"#,
        r#"{"effect":"slide_entered","slide":"slide1"}"#,
        r#"{"effect":"variable_changed","variable":"Title","value":"Indice"}"#,
        r#"{"effect":"variable_changed","variable":"Count","value":3.0}"#,
        r#"{"effect":"slide_entered","slide":"slide2"}"#,
        r#"{"effect":"variable_changed","variable":"Count","value":4.0}"#,
        r#"{"effect":"variable_changed","variable":"Title","value":"Own"}"#,
        r#"Title=Some(Text("Own"))"#,
        r#"Count=Some(Number(4.0))"#,
    ];
    let c = import();
    assert!(c.masters_need_play(), "the master plays: {:?}", c.masters);
    assert_eq!(simulate(&c), expected);
}

#[test]
fn m76_master_trigger_naming_a_layer_is_reported_not_kept() {
    let extra = r#"<trig type="user"><data event="OnStart" action="hideSubSlide" actSubType="me" /></trig><trig type="user"><data event="OnStart" action="showSubSlide" actSubType="spec"><sldLayer showG="44444444-0000-0000-0000-000000000099" /></data></trig>"#;
    let imported = import_story(&package_with(extra), "T").unwrap();
    let c = &imported.course;
    let json = serde_json::to_string(&c.masters[0].triggers).unwrap();
    assert!(!json.contains("layer"), "{json}");
    assert_eq!(c.masters[0].triggers.len(), 4, "the other triggers stay");
    let notes: Vec<&str> = imported
        .report
        .notes
        .iter()
        .map(|n| n.detail.as_str())
        .collect();
    assert!(
        notes.contains(&"master or layout trigger that names a layer"),
        "{notes:?}"
    );
    assert!(
        notes.contains(&"show a layer that was not imported"),
        "{notes:?}"
    );
    let errors: Vec<_> = c
        .validate()
        .into_iter()
        .filter(|i| i.severity == coursecraft_course::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}
