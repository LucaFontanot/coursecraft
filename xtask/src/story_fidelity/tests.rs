use std::io::Write as _;

use serde_json::json;

use super::*;

const CARD: &str = "Private card";
const FOLDER: &str = "Private project";
const SCENE: &str = "Private scene";
const SLIDE: &str = "Private slide";

/// A new empty folder, outside any repository.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("story-fidelity-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A made-up project of one scene and two slides; the first holds a card at `left`, or nothing.
fn story(left: Option<u32>) -> Vec<u8> {
    let shape = left.map_or(String::new(), |l| {
        format!(
            r#"<oval g="c1" name="{CARD}"><loc l="{l}" t="100" r="{}" b="220" /><bG><solidFill><clr><srgbClr val="0070C0" /></clr></solidFill></bG></oval>"#,
            l + 160
        )
    });
    let slide = |g: &str, shapes: &str| {
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?><sld g="{g}" name="{SLIDE}"><tmProps min="4000" /><shapeLst>{shapes}</shapeLst></sld>"#
        )
    };
    let project = format!(
        r#"<?xml version="1.0" encoding="utf-8"?><story id="p"><sceneLst><scene g="s1" name="{SCENE}"><sldIdLst><sldId>RslideA</sldId><sldId>RslideB</sldId></sldIdLst></scene></sceneLst><propLst><prop id="15"><sz w="640" h="360" /></prop></propLst></story>"#
    );
    let parts = [
        ("story/story.xml", project),
        ("_rels/.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="main" Target="/story/story.xml" Id="R1" /></Relationships>"#.to_owned()),
        ("story/_rels/story.xml.rels", r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Type="slide" Target="/story/slides/slide.xml" Id="RslideA" /><Relationship Type="slide" Target="/story/slides/slide2.xml" Id="RslideB" /></Relationships>"#.to_owned()),
        ("story/slides/slide.xml", slide("22222222-0000-0000-0000-000000000001", &shape)),
        ("story/slides/slide2.xml", slide("22222222-0000-0000-0000-000000000002", "")),
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types" />"#.to_owned()),
    ];
    let mut out = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut out);
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
    out.into_inner()
}

/// A folder with one project whose first slide has a picture drawn from the project itself.
fn samples(name: &str) -> PathBuf {
    let folder = scratch(name);
    let project = folder.join(FOLDER);
    std::fs::create_dir_all(project.join("reference")).unwrap();
    std::fs::write(project.join("made-up.story"), story(Some(100))).unwrap();
    let (course, media) = import_project(&project).unwrap();
    let drawn = draw(&course, &course.scenes[0].slides[0], 640, &media).unwrap();
    assert_eq!((drawn.width, drawn.height), (640, 360));
    let png = coursecraft_render::encode_png(&drawn).unwrap();
    std::fs::write(project.join("reference/1.1.png"), png).unwrap();
    folder
}

fn replace_story(folder: &Path, left: Option<u32>) {
    std::fs::write(folder.join(FOLDER).join("made-up.story"), story(left)).unwrap();
}

fn measured(folder: &Path) -> ProjectResult {
    measure_project(1, &folder.join(FOLDER), None).unwrap()
}

fn first_score(folder: &Path) -> f64 {
    match &measured(folder).slides[0].outcome {
        Outcome::Compared(s) => s.score,
        other => panic!("not compared: {other:?}"),
    }
}

fn project(slides: &[(&str, Outcome)]) -> ProjectResult {
    ProjectResult {
        number: 1,
        key: baseline::project_key(FOLDER),
        slides: slides
            .iter()
            .map(|(position, outcome)| SlideResult {
                position: (*position).to_owned(),
                outcome: outcome.clone(),
            })
            .collect(),
        unused_pictures: 0,
        error: None,
    }
}

fn scored(score: f64) -> Outcome {
    Outcome::Compared(Score {
        score,
        mean: score,
        changed: score,
    })
}

#[test]
fn the_arguments_say_what_to_do() {
    let parse = |args: &[&str]| options(args.iter().map(|a| (*a).to_string()));
    assert!(parse(&[]).is_err_and(|e| e.starts_with("usage")));
    assert!(parse(&["a", "b"]).is_err_and(|e| e.starts_with("usage")));
    assert!(parse(&["a", "--unknown"]).is_err_and(|e| e.starts_with("usage")));
    assert!(parse(&["a", "--write"]).is_err_and(|e| e.starts_with("usage")));
    assert!(parse(&["a", "--update-baseline"]).is_err_and(|e| e.contains("--baseline")));
    assert_eq!(
        parse(&[
            "a",
            "--write",
            "out",
            "--baseline",
            "b.json",
            "--update-baseline"
        ]),
        Ok(Options {
            folder: "a".into(),
            write: Some("out".into()),
            baseline: Some("b.json".into()),
            update: true,
        })
    );
}

#[test]
fn the_same_slide_scores_zero_and_a_missing_picture_does_not_fail() {
    let folder = samples("same");
    let result = measured(&folder);
    assert_eq!(result.error, None);
    let positions: Vec<&str> = result.slides.iter().map(|s| s.position.as_str()).collect();
    assert_eq!(positions, ["1.1", "1.2"]);
    assert_eq!(result.slides[0].outcome, scored(0.0));
    assert_eq!(result.slides[1].outcome, Outcome::NoPicture);
    let options = Options {
        folder: folder.clone(),
        ..Options::default()
    };
    assert_eq!(execute(&options), Ok(()));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_moved_and_a_missing_object_score_worse() {
    let folder = samples("moved");
    replace_story(&folder, Some(130));
    assert!(first_score(&folder) > 0.01);
    replace_story(&folder, None);
    assert!(first_score(&folder) > 0.01);
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_picture_that_cannot_be_used_is_refused() {
    let folder = scratch("pictures");
    let slide = Size { w: 640, h: 360 };
    let load = |bytes: &[u8]| {
        let path = folder.join("picture.png");
        std::fs::write(&path, bytes).unwrap();
        load_reference(&path, slide)
    };
    let good = |width: u32, height: u32| {
        let pixels = vec![255; (width * height * 4) as usize];
        coursecraft_render::encode_png(&RgbaImage {
            width,
            height,
            pixels,
        })
        .unwrap()
    };
    let picture = good(320, 180);
    assert!(load(&picture).unwrap().is_some());

    assert!(load(b"").is_err());
    assert!(load(b"not a picture").is_err_and(|e| e.contains("PNG")));
    assert!(load(&picture[..20]).is_err());
    assert!(load(&picture[..40]).is_err(), "cut off after its header");
    assert!(
        load(&good(320, 240)).is_err_and(|e| e.contains("crop")),
        "a picture with the player around the slide"
    );
    for side in [0u32, 1, 5_000, u32::MAX] {
        let mut absurd = picture.clone();
        absurd[16..20].copy_from_slice(&side.to_be_bytes());
        absurd[20..24].copy_from_slice(&side.to_be_bytes());
        assert!(load(&absurd).is_err_and(|e| e.contains("pixels")), "{side}");
    }
    std::fs::create_dir(folder.join("folder.png")).unwrap();
    assert!(load_reference(&folder.join("folder.png"), slide).is_err());
    assert_eq!(load_reference(&folder.join("none.png"), slide), Ok(None));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_broken_project_or_picture_leaves_the_others_compared() {
    let folder = samples("broken");
    std::fs::write(folder.join(FOLDER).join("reference/1.2.png"), b"broken").unwrap();
    std::fs::write(folder.join(FOLDER).join("reference/7.1.png"), b"extra").unwrap();
    std::fs::create_dir(folder.join("A empty")).unwrap();
    std::fs::create_dir(folder.join("B damaged")).unwrap();
    std::fs::write(folder.join("B damaged/p.story"), b"damaged").unwrap();
    let result = measured(&folder);
    assert_eq!(result.slides[0].outcome, scored(0.0));
    assert!(matches!(
        result.slides[1].outcome,
        Outcome::PictureRefused(_)
    ));
    assert_eq!(result.unused_pictures, 1);
    let options = Options {
        folder: folder.clone(),
        ..Options::default()
    };
    assert_eq!(execute(&options), Ok(()));
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn a_slide_is_drawn_when_everything_has_come_in() {
    let course = |duration: u32| {
        let text = json!({
            "schema_version": 1, "id": "c", "title": "Course",
            "scenes": [{ "id": "scene", "title": "Scene", "slides": [{
                "id": "slide", "title": "Slide", "duration_ms": duration,
                "objects": [
                    { "id": "a", "kind": { "type": "text", "text": "One" },
                      "frame": { "x": 0, "y": 0, "w": 90, "h": 40 },
                      "timing": { "start_ms": 2000 } },
                    { "id": "b", "kind": { "type": "text", "text": "Two\nThree" },
                      "frame": { "x": 0, "y": 90, "w": 90, "h": 40 },
                      "timing": { "start_ms": 1000 },
                      "entrance": { "effect": { "type": "fade" }, "duration_ms": 600,
                                    "sequence": "by_paragraph", "paragraph_starts_ms": [0, 700] } }
                ]
            }] }]
        });
        Course::from_json(&text.to_string()).unwrap()
    };
    let settled = |c: &Course| settled_ms(c, &c.scenes[0].slides[0]);
    assert_eq!(settled(&course(5_000)), 2_300);
    assert_eq!(settled(&course(2_100)), 2_099, "before the timeline ends");
}

#[test]
fn the_baseline_finds_worse_and_better_slides() {
    let mut stored = Baseline::default();
    let before = [
        ("1.1", scored(0.05)),
        ("1.2", scored(0.05)),
        ("1.3", scored(0.05)),
        ("1.4", scored(0.05)),
        ("1.5", scored(0.05)),
    ];
    stored.update(&[project(&before)]);
    let same = stored.judge(&[project(&before)]);
    assert_eq!(same, baseline::Verdict::default());

    let now = [
        ("1.1", scored(0.06)),
        ("1.2", scored(0.04)),
        ("1.3", scored(0.0501)),
        ("1.4", Outcome::NotDrawn("reason".into())),
        ("1.5", Outcome::NoPicture),
        ("1.6", scored(0.5)),
    ];
    let verdict = stored.judge(&[project(&now)]);
    assert_eq!(verdict.worse.len(), 2, "{:?}", verdict.worse);
    assert!(verdict.worse[0].contains("slide 1.1"));
    assert!(verdict.worse[1].contains("slide 1.4"));
    assert_eq!(verdict.better.len(), 1);
    assert!(verdict.better[0].contains("slide 1.2"));
    assert_eq!((verdict.new, verdict.not_compared), (1, 1));

    let gone = stored.judge(&[project(&before[..3])]);
    assert_eq!(gone.worse.len(), 1);
    assert!(gone.worse[0].contains("2 slides"));

    let mut failed = project(&[]);
    failed.error = Some("cannot import".into());
    assert_eq!(stored.judge(&[failed]).worse.len(), 1);
}

/// A white slide of 960 x 540 with a square of `side` pixels in one colour.
fn with_square(side: usize, rgb: [u8; 3]) -> RgbaImage {
    let (width, height) = (960_usize, 540_usize);
    let mut pixels = vec![255_u8; width * height * 4];
    for y in 200..200 + side {
        for x in 300..300 + side {
            let at = (y * width + x) * 4;
            pixels[at..at + 3].copy_from_slice(&rgb);
        }
    }
    RgbaImage {
        width: 960,
        height: 540,
        pixels,
    }
}

#[test]
fn a_small_icon_or_a_pale_card_that_goes_missing_is_worse() {
    let empty = with_square(0, [0; 3]);
    for (side, rgb) in [(24, [20, 60, 200]), (80, [235, 235, 235])] {
        let missing = compare(&with_square(side, rgb), &empty).expect("same size");
        let mut stored = Baseline::default();
        stored.update(&[project(&[("1.1", scored(0.0))])]);
        let verdict = stored.judge(&[project(&[("1.1", scored(missing.score()))])]);
        assert_eq!(verdict.worse.len(), 1, "{side} px: {}", missing.score());
    }
}

#[test]
fn a_project_the_run_did_not_see_is_counted() {
    let mut stored = Baseline::default();
    stored.update(&[project(&[("1.1", scored(0.1))])]);
    assert_eq!(stored.judge(&[]).absent, 1);
}

#[test]
fn an_updated_baseline_keeps_what_the_run_could_not_compare() {
    let mut stored = Baseline::default();
    stored.update(&[project(&[
        ("1.1", scored(0.1)),
        ("1.2", scored(0.1)),
        ("1.3", scored(0.1)),
    ])]);
    stored.update(&[project(&[
        ("1.1", scored(0.3)),
        ("1.2", Outcome::NoPicture),
    ])]);
    let mut wanted = Baseline::default();
    wanted.update(&[project(&[("1.1", scored(0.3)), ("1.2", scored(0.1))])]);
    assert_eq!(stored, wanted);
}

#[test]
fn a_run_writes_a_baseline_without_names_and_fails_when_a_slide_gets_worse() {
    let folder = samples("baseline");
    let out = scratch("baseline-out");
    let path = out.join("scores.json");
    let run = |update: bool| {
        execute(&Options {
            folder: folder.clone(),
            write: None,
            baseline: Some(path.clone()),
            update,
        })
    };
    assert!(run(false).is_err_and(|e| e.contains("--update-baseline")));
    assert_eq!(run(true), Ok(()));
    let text = std::fs::read_to_string(&path).unwrap();
    for name in ["Private", "made-up", "1.1"] {
        assert!(!text.contains(name), "{name} in {text}");
    }
    assert_eq!(run(false), Ok(()));
    replace_story(&folder, None);
    assert!(run(false).is_err_and(|e| e.contains("worse")));
    assert_eq!(run(true), Ok(()));
    assert_eq!(run(false), Ok(()));

    for broken in ["", "{}", r#"{"version":1,"projects":{"a":{"b":7}}}"#] {
        std::fs::write(&path, broken).unwrap();
        assert!(run(true).is_err(), "{broken:?} is not written over");
    }
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn the_report_shows_the_pictures_and_loads_nothing_from_the_network() {
    let folder = samples("report");
    replace_story(&folder, Some(130));
    let out = scratch("report-out");
    let options = Options {
        folder: folder.clone(),
        write: Some(out.clone()),
        ..Options::default()
    };
    assert_eq!(execute(&options), Ok(()));
    let html = std::fs::read_to_string(out.join("index.html")).unwrap();
    assert!(!html.contains("http") && !html.contains("Private"));
    for kind in ["reference", "ours", "difference"] {
        let name = format!("pictures/1-1.1-{kind}.png");
        assert!(html.contains(&name));
        let picture = decode_png(&std::fs::read(out.join(&name)).unwrap()).unwrap();
        assert_eq!((picture.width, picture.height), (640, 360));
    }
    assert!(execute(&options).is_err(), "a used folder is refused");
    let _ = std::fs::remove_dir_all(folder);
    let _ = std::fs::remove_dir_all(out);
}

#[test]
fn a_report_inside_the_repository_is_refused() {
    let inside = Path::new(env!("CARGO_MANIFEST_DIR")).join("not-there");
    assert!(Report::create(&inside).is_err_and(|e| e.contains("repository")));
}
