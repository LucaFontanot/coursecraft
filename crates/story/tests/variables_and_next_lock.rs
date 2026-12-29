//! Regression tests for `.story` variables, conditional Next locks, player menus,
//! interactive groups, soft edges, credential scrubbing, and hostile archives.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Cursor, Write as _};

use coursecraft_course::{Course, NavMode, PlayerLayout, ResumeMode, Severity};
use coursecraft_story::{Limits, NoteKind, import_story, import_story_with_limits};

const G_SCENE1: &str = "11111111-1111-1111-1111-111111111111";
const G_SLIDE1: &str = "22222222-2222-2222-2222-222222222221";
const G_SLIDE2: &str = "22222222-2222-2222-2222-222222222222";
const G_VAR1: &str = "33333333-3333-3333-3333-333333333331";
const G_VAR2: &str = "33333333-3333-3333-3333-333333333332";
const G_OBJ1: &str = "44444444-4444-4444-4444-444444444441";
const G_OBJ2: &str = "44444444-4444-4444-4444-444444444442";
const G_GRP1: &str = "55555555-5555-5555-5555-555555555551";
const G_TRIG1: &str = "66666666-6666-6666-6666-666666666661";
const G_LINK1: &str = "77777777-7777-7777-7777-777777777771";
const G_HLINK1: &str = "77777777-7777-7777-7777-777777777772";
const G_LAYER1: &str = "88888888-8888-8888-8888-888888888881";

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut w = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }
    buf.into_inner()
}

fn esc(xml: &str) -> String {
    xml.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn assert_course_valid(course: &Course) {
    let errs: Vec<_> = course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "validation errors: {errs:#?}");
}

fn base_rels(slides: &[(&str, &str)]) -> String {
    let mut out = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
    );
    for (id, target) in slides {
        out.push_str(&format!(
            r#"<Relationship Id="{id}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="{target}"/>"#
        ));
    }
    out.push_str("</Relationships>");
    out
}

#[test]
fn out_of_range_random_start_keeps_variable_and_conditional_next() {
    let story_xml = format!(
        r#"<story>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <varLst>
    <var g="{G_VAR1}" name="ScoreCheck" dataType="num" type="user" val="0"
         isRandom="true" randomMin="100000000000000000000" randomMax="200000000000000000000"/>
  </varLst>
  <sceneLst>
    <scene g="{G_SCENE1}" name="Scene 1">
      <sldIdLst><sldId>r1</sldId><sldId>r2</sldId></sldIdLst>
    </scene>
  </sceneLst>
</story>"#
    );
    let slide1 = format!(
        r#"<sld g="{G_SLIDE1}" name="Gate">
  <shapeLst/>
  <trigLst>
    <trig type="user" g="{G_TRIG1}">
      <data event="OnNextButtonClick" action="jumpToSlide" actSubType="next" enabled="true"/>
      <condLst>
        <trigCond andOr="and" op="gte" varG="{G_VAR1}" dataType="value" floatVal1="1"/>
      </condLst>
    </trig>
  </trigLst>
</sld>"#
    );
    let slide2 = format!(r#"<sld g="{G_SLIDE2}" name="End"><shapeLst/></sld>"#);
    let rels = base_rels(&[("r1", "slides/slide1.xml"), ("r2", "slides/slide2.xml")]);
    let bytes = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", slide1.as_bytes()),
        ("story/slides/slide2.xml", slide2.as_bytes()),
    ]);
    let imported = import_story(&bytes, "GateProject").unwrap();
    assert_course_valid(&imported.course);
    let var = imported
        .course
        .variables
        .iter()
        .find(|v| v.name == "ScoreCheck")
        .expect("variable should survive with invalid random_start omitted");
    assert!(var.random_start.is_none());
    assert!(
        imported
            .report
            .notes
            .iter()
            .any(|n| n.kind == NoteKind::Setting && n.detail.contains("ScoreCheck")),
        "expected a setting note for the omitted random range: {:?}",
        imported.report.notes
    );
    assert!(
        imported.course.scenes[0].slides[0]
            .player
            .as_ref()
            .is_some_and(|p| p.next_when.is_some())
    );
}

#[test]
fn reversed_random_start_bounds_keep_variable() {
    let story_xml = format!(
        r#"<story>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <varLst>
    <var g="{G_VAR1}" name="Roll" dataType="num" type="user" val="3"
         isRandom="true" randomMin="10" randomMax="5"/>
  </varLst>
  <sceneLst>
    <scene g="{G_SCENE1}" name="Scene 1"><sldIdLst><sldId>r1</sldId></sldIdLst></scene>
  </sceneLst>
</story>"#
    );
    let slide1 = format!(r#"<sld g="{G_SLIDE1}" name="S1"><shapeLst/></sld>"#);
    let rels = base_rels(&[("r1", "slides/slide1.xml")]);
    let bytes = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", slide1.as_bytes()),
    ]);
    let imported = import_story(&bytes, "Rand").unwrap();
    assert_course_valid(&imported.course);
    assert!(imported.course.variables.iter().any(|v| v.name == "Roll"));
}

#[test]
fn many_conditional_next_triggers_validate() {
    let mut trigs = String::new();
    for i in 0..25 {
        trigs.push_str(&format!(
            r#"<trig type="user" g="66666666-6666-6666-6666-66666666{i:04}">
              <data event="OnNextButtonClick" action="jumpToSlide" actSubType="next" enabled="true"/>
              <condLst><trigCond andOr="and" op="eq" varG="{G_VAR1}" dataType="value" floatVal1="{i}"/></condLst>
            </trig>"#
        ));
    }
    let story_xml = format!(
        r#"<story>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <varLst><var g="{G_VAR1}" name="Step" dataType="num" type="user" val="0"/></varLst>
  <sceneLst><scene g="{G_SCENE1}" name="S1"><sldIdLst><sldId>r1</sldId><sldId>r2</sldId></sldIdLst></scene></sceneLst>
</story>"#
    );
    let slide1 =
        format!(r#"<sld g="{G_SLIDE1}" name="S1"><shapeLst/><trigLst>{trigs}</trigLst></sld>"#);
    let slide2 = format!(r#"<sld g="{G_SLIDE2}" name="S2"><shapeLst/></sld>"#);
    let rels = base_rels(&[("r1", "slides/slide1.xml"), ("r2", "slides/slide2.xml")]);
    let bytes = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", slide1.as_bytes()),
        ("story/slides/slide2.xml", slide2.as_bytes()),
    ]);
    let imported = import_story(&bytes, "ManyNext").unwrap();
    assert_course_valid(&imported.course);
}

#[test]
fn player_menu_deep_nesting_and_hidden_parents_validate() {
    let story_xml = format!(
        r#"<story>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <sceneLst>
    <scene g="{G_SCENE1}" name="Main Scene">
      <sldIdLst><sldId>r1</sldId><sldId>r2</sldId></sldIdLst>
    </scene>
  </sceneLst>
  <toc>
    <deleted><tocSlideEntry refG="{G_SLIDE1}"/></deleted>
    <entryLst>
      <tocSceneEntry refG="{G_SCENE1}">
        <entryLst>
          <tocSlideEntry refG="{G_SLIDE1}" name="Hidden Parent">
            <entryLst>
              <tocSlideEntry refG="{G_SLIDE2}" name="Nested Child">
                <entryLst>
                  <tocSlideEntry refG="{G_SLIDE2}" name="L3">
                    <entryLst>
                      <tocSlideEntry refG="{G_SLIDE2}" name="L4">
                        <entryLst>
                          <tocSlideEntry refG="{G_SLIDE2}" name="L5">
                            <entryLst>
                              <tocSlideEntry refG="{G_SLIDE2}" name="L6">
                                <entryLst>
                                  <tocSlideEntry refG="{G_SLIDE2}" name="L7"/>
                                </entryLst>
                              </tocSlideEntry>
                            </entryLst>
                          </tocSlideEntry>
                        </entryLst>
                      </tocSlideEntry>
                    </entryLst>
                  </tocSlideEntry>
                </entryLst>
              </tocSlideEntry>
            </entryLst>
          </tocSlideEntry>
        </entryLst>
      </tocSceneEntry>
    </entryLst>
  </toc>
</story>"#
    );
    let props_xml = r#"<playerProps>
  <control_options>
    <optiongroups>
      <optiongroup name="menuoptions">
        <options>
          <option name="autonumber" value="true"/>
          <option name="search" value="true"/>
        </options>
      </optiongroup>
    </optiongroups>
  </control_options>
</playerProps>"#;
    let slide1 = format!(r#"<sld g="{G_SLIDE1}" name="One"><shapeLst/></sld>"#);
    let slide2 = format!(r#"<sld g="{G_SLIDE2}" name="Two"><shapeLst/></sld>"#);
    let rels = base_rels(&[("r1", "slides/slide1.xml"), ("r2", "slides/slide2.xml")]);
    let bytes = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", slide1.as_bytes()),
        ("story/slides/slide2.xml", slide2.as_bytes()),
        ("story/playerProps.xml", props_xml.as_bytes()),
    ]);
    let imported = import_story(&bytes, "MenuEdge").unwrap();
    assert_course_valid(&imported.course);
    let menu = imported.course.menu.as_ref().expect("custom menu imported");
    assert!(menu.numbered);
    assert!(menu.search);
}

#[test]
fn interactive_group_on_intersect_validates() {
    let story_xml = format!(
        r#"<story>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <sceneLst><scene g="{G_SCENE1}" name="S1"><sldIdLst><sldId>r1</sldId></sldIdLst></scene></sceneLst>
</story>"#
    );
    let slide1 = format!(
        r#"<sld g="{G_SLIDE1}" name="S1">
  <shapeLst>
    <group g="{G_GRP1}" name="ButtonGroup">
      <trigLst>
        <trig g="66666666-6666-6666-6666-666666660001">
          <data event="OnClick" act="showSubSlide"><sldLayer showG="{G_LAYER1}"/></data>
        </trig>
        <trig g="66666666-6666-6666-6666-666666660002">
          <data event="OnIntersect" act="showSubSlide">
            <shape><intersectLst><g>{G_OBJ2}</g></intersectLst></shape>
            <sldLayer showG="{G_LAYER1}"/>
          </data>
        </trig>
      </trigLst>
    </group>
    <rect g="{G_OBJ1}" parentG="{G_GRP1}" name="Member"><loc l="10" t="10" r="110" b="60"/></rect>
    <rect g="{G_OBJ2}" name="Target"><loc l="200" t="10" r="300" b="60"/></rect>
  </shapeLst>
  <sldLayerLst><sldLayer g="{G_LAYER1}" name="Popup"><shapeLst/></sldLayer></sldLayerLst>
</sld>"#
    );
    let rels = base_rels(&[("r1", "slides/slide1.xml")]);
    let bytes = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", slide1.as_bytes()),
    ]);
    let imported = import_story(&bytes, "Intersect").unwrap();
    assert_course_valid(&imported.course);
}

#[test]
fn large_soft_edge_clamps_and_keeps_shape() {
    let story_xml = format!(
        r#"<story>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <sceneLst><scene g="{G_SCENE1}" name="S1"><sldIdLst><sldId>r1</sldId></sldIdLst></scene></sceneLst>
</story>"#
    );
    let slide1 = format!(
        r#"<sld g="{G_SLIDE1}" name="S1">
  <shapeLst>
    <rect g="{G_OBJ1}" name="SoftCard">
      <loc l="50" t="50" r="350" b="250"/>
      <bG>
        <solidFill><clr><srgbClr val="336699"/></clr></solidFill>
        <softEdge type="soft3" spread="250"/>
      </bG>
    </rect>
  </shapeLst>
</sld>"#
    );
    let rels = base_rels(&[("r1", "slides/slide1.xml")]);
    let bytes = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", slide1.as_bytes()),
    ]);
    let imported = import_story(&bytes, "SoftEdge").unwrap();
    assert_course_valid(&imported.course);
    assert!(
        imported.course.scenes[0].slides[0]
            .objects
            .iter()
            .any(|o| o.name == "SoftCard")
    );
}

#[test]
fn player_settings_and_credential_scrubbing() {
    let publish_doc = esc(r#"<state>
  <lms type="Scorm2004" reporting="PassedIncomplete" url="https://lms.example.invalid" user="admin_token"/>
  <ftp server="ftp.example.invalid" account="acct_token" password="password_token"/>
</state>"#);
    let story_xml = format!(
        r#"<story>
  <propLst>
    <prop id="15"><sz w="1280" h="720"/></prop>
    <prop id="3">{publish_doc}</prop>
    <prop id="18">Author Name</prop>
  </propLst>
  <varLst>
    <var g="{G_VAR1}" name="User Score!" dataType="num" type="user" val="10"/>
    <var g="{G_VAR2}" name="VisitedFlag" dataType="bool" type="user" val="false"/>
  </varLst>
  <sceneLst>
    <scene g="{G_SCENE1}" name="Module 1">
      <sldIdLst><sldId>r1</sldId><sldId>r2</sldId></sldIdLst>
    </scene>
  </sceneLst>
</story>"#
    );
    let doc_text = esc(&format!(
        r#"<Document><Block><Span Style="LinkId:{G_LINK1}" LinkId="{G_LINK1}">Go to slide 2</Span></Block></Document>"#
    ));
    let slide1 = format!(
        r#"<sld g="{G_SLIDE1}" name="Intro" resetMode="y">
  <tmProps min="8000">
    <markers><marker name="First Cue" t="2500"/><marker name="" t="5000"/></markers>
  </tmProps>
  <shapeLst>
    <textBox g="{G_OBJ1}" name="LinkBox" altText="C:\Users\local_acct\Desktop\image.png">
      <loc l="40" t="40" r="400" b="120"/>
      <text>{doc_text}</text>
      <hLinkLst>
        <item id="{G_LINK1}"><txtHlink g="{G_HLINK1}" trigG="{G_TRIG1}" enabled="true"/></item>
      </hLinkLst>
      <trigLst>
        <hlinkTrig g="{G_TRIG1}">
          <data event="OnClick" act="jumpToSlide" enabled="true"><slide jumpG="{G_SLIDE2}"/></data>
        </hlinkTrig>
      </trigLst>
    </textBox>
    <rect g="{G_OBJ2}" name="Card">
      <loc l="100" t="200" r="300" b="300"/>
      <bG><solidFill><clr><srgbClr val="3366CC"/></clr></solidFill></bG>
      <stateLst>
        <state name="Hover">
          <shapeLst>
            <rect g="{G_OBJ2}"><loc l="100" t="200" r="300" b="300"/>
              <bG><solidFill><clr><srgbClr val="FF6600"/></clr></solidFill></bG>
            </rect>
          </shapeLst>
        </state>
      </stateLst>
      <trigLst>
        <trig g="66666666-6666-6666-6666-666666660010">
          <data event="OnClick" act="adjustVar" enabled="true">
            <other varG="{G_VAR2}" op="assign" val="true"/>
          </data>
        </trig>
        <trig g="66666666-6666-6666-6666-666666660011">
          <data event="OnLostFocus" act="showSubSlide" enabled="true">
            <sldLayer showG="{G_LAYER1}"/>
          </data>
        </trig>
      </trigLst>
    </rect>
  </shapeLst>
  <sldLayerLst>
    <sldLayer g="{G_LAYER1}" name="Modal Dialog" presentAs="Dialog" resetMode="n" seek="n">
      <shapeLst/>
    </sldLayer>
  </sldLayerLst>
</sld>"#
    );
    let slide2 = format!(r#"<sld g="{G_SLIDE2}" name="Next Slide"><shapeLst/></sld>"#);
    let props_xml = r#"<playerProps unifiedfontname="Lato">
  <playerType>unified</playerType>
  <themeKind>light</themeKind>
  <textlabels code="de"/>
  <navigationsettings><resumesettings restartresume="Prompt"/></navigationsettings>
  <control_options>
    <optiongroups>
      <optiongroup name="sidebaroptions">
        <options>
          <option name="sidebar_enabled" value="true"/>
          <option name="sidebarpos" value="right"/>
          <optionlist>
            <listitems>
              <listitem name="resources" value="true"/>
              <listitem name="transcript" value="true"/>
            </listitems>
          </optionlist>
        </options>
      </optiongroup>
      <optiongroup name="menuoptions">
        <options><option name="flow" value="restricted"/></options>
      </optiongroup>
      <optiongroup name="controls">
        <options>
          <option name="seekbar" value="true"/>
          <option name="readonly" value="true"/>
          <option name="readonlyOnce" value="true"/>
          <option name="settings" value="true"/>
        </options>
      </optiongroup>
    </optiongroups>
  </control_options>
  <resources>
    <items>
      <item title="Reference Docs" url="https://example.org/ref"/>
      <item title="Script URL" url="javascript:alert(1)"/>
      <item title="Local File" url="C:\Users\local_acct\doc.pdf"/>
    </items>
  </resources>
</playerProps>"#;
    let rels = base_rels(&[("r1", "slides/slide1.xml"), ("r2", "slides/slide2.xml")]);
    let bytes = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", slide1.as_bytes()),
        ("story/slides/slide2.xml", slide2.as_bytes()),
        ("story/playerProps.xml", props_xml.as_bytes()),
    ]);

    let imported = import_story(&bytes, "FullStory").unwrap();
    assert_course_valid(&imported.course);

    assert_eq!(imported.course.language.as_deref(), Some("de"));
    assert_eq!(imported.course.player.layout, PlayerLayout::SidebarRight);
    assert_eq!(imported.course.player.navigation, NavMode::Restricted);
    assert_eq!(imported.course.player.resume, ResumeMode::Ask);
    assert!(imported.course.player.learner_settings);
    assert!(imported.course.player.show_transcript);
    assert_eq!(imported.course.resources.len(), 1);
    assert_eq!(imported.course.resources[0].title, "Reference Docs");

    let s1 = &imported.course.scenes[0].slides[0];
    assert_eq!(s1.cue_points.len(), 2);
    assert_eq!(s1.layers.len(), 1);

    let json = imported.course.to_json().unwrap();
    let report_text = imported.report.summary_text();
    for secret in [
        "password_token",
        "acct_token",
        "admin_token",
        "lms.example.invalid",
        "local_acct",
        "javascript:alert(1)",
    ] {
        assert!(
            !json.contains(secret),
            "token {secret:?} leaked into course JSON"
        );
        assert!(
            !report_text.contains(secret),
            "token {secret:?} leaked into import report"
        );
    }

    let reloaded = Course::from_json(&json).unwrap();
    assert_course_valid(&reloaded);
}

#[test]
fn hostile_archive_cycles_and_traversal_handled_safely() {
    let bomb = zip(&[("story/story.xml", &vec![b' '; 2 * 1024 * 1024])]);
    let tight = Limits {
        max_total_bytes: 128 * 1024,
        ..Limits::default()
    };
    assert!(import_story_with_limits(&bomb, "Bomb", tight).is_err());

    let story_xml = format!(
        r#"<story>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <sceneLst><scene g="{G_SCENE1}" name="Cycle"><sldIdLst><sldId>r1</sldId></sldIdLst></scene></sceneLst>
</story>"#
    );
    let cycle_slide = format!(
        r#"<sld g="{G_SLIDE1}" name="CycleSlide">
  <shapeLst>
    <group g="{G_GRP1}" parentG="55555555-5555-5555-5555-555555555552" name="G1"/>
    <group g="55555555-5555-5555-5555-555555555552" parentG="{G_GRP1}" name="G2"/>
    <rect g="{G_OBJ1}" parentG="{G_GRP1}" name="Child"><loc l="10" t="10" r="100" b="100"/></rect>
  </shapeLst>
</sld>"#
    );
    let rels = base_rels(&[("r1", "slides/slide1.xml")]);
    let cycle_zip = zip(&[
        ("story/story.xml", story_xml.as_bytes()),
        ("story/_rels/story.xml.rels", rels.as_bytes()),
        ("story/slides/slide1.xml", cycle_slide.as_bytes()),
    ]);
    let imported = import_story(&cycle_zip, "Cycle").unwrap();
    assert_course_valid(&imported.course);

    let evil_rels = base_rels(&[
        ("r1", "../../../etc/passwd"),
        ("r2", "slides/missing.xml"),
        ("r3", "slides/slide1.xml"),
    ]);
    let story_missing = format!(
        r#"<story><sceneLst><scene g="{G_SCENE1}" name="S"><sldIdLst><sldId>r1</sldId><sldId>r2</sldId><sldId>r3</sldId></sldIdLst></scene></sceneLst></story>"#
    );
    let ok_slide = format!(r#"<sld g="{G_SLIDE1}" name="OK"><shapeLst/></sld>"#);
    let trav_zip = zip(&[
        ("story/story.xml", story_missing.as_bytes()),
        ("story/_rels/story.xml.rels", evil_rels.as_bytes()),
        ("story/slides/slide1.xml", ok_slide.as_bytes()),
    ]);
    let imported2 = import_story(&trav_zip, "Trav").unwrap();
    assert_course_valid(&imported2.course);
    assert_eq!(imported2.course.scenes[0].slides.len(), 1);

    let bad = zip(&[("story/story.xml", &[0xFF, 0xFE, 0x80, 0xC0])]);
    assert!(import_story(&bad, "Bad").is_err());

    let mut deep = String::from("<story>");
    for _ in 0..300 {
        deep.push_str("<a1>");
    }
    for _ in 0..300 {
        deep.push_str("</a1>");
    }
    deep.push_str("</story>");
    let deep_zip = zip(&[("story/story.xml", deep.as_bytes())]);
    assert!(import_story(&deep_zip, "Deep").is_err());
}
