//! M112 s10: sample course validation/simulation, strict multi-standard publish,
//! and screen-reader chart table verification.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use coursecraft_course::{CompletionStatus, Course, ObjectKind};
use coursecraft_logic::{Effect, Input, Player};
use coursecraft_publish::{PackageFile, PackageInput, PackageStandard, build_package_standard};
use coursecraft_render::{AccessRole, PlayerFrame, build_access_tree, compose};
use coursecraft_scorm::Standard;
use coursecraft_strict_lms::{PackageStandardKind, validate_cmi5_xml, validate_package};
use coursecraft_xapi::Flavor;

use crate::load_project_any;

fn sample_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/completion-and-charts")
}

fn load_sample() -> (Course, Vec<(String, Vec<u8>)>) {
    let loaded = load_project_any(&sample_path()).expect("load completion-and-charts sample");
    (loaded.course, loaded.media)
}

fn load_inputs(file: &str) -> Vec<Input> {
    let path = sample_path().join(file);
    let raw = std::fs::read_to_string(&path).expect("read inputs");
    serde_json::from_str(&raw).expect("parse inputs")
}

fn run_inputs(course: &Course, inputs: &[Input]) -> Vec<Effect> {
    let mut player = Player::new(course).expect("player");
    let mut effects = Vec::new();
    for input in inputs {
        effects.extend(player.handle(input));
    }
    effects
}

fn fake_player() -> Vec<PackageFile> {
    vec![
        PackageFile {
            path: "index.html".to_owned(),
            bytes: Arc::from(
                &b"<!doctype html><html><head></head><body><canvas></canvas></body></html>"[..],
            ),
        },
        PackageFile {
            path: "player.js".to_owned(),
            bytes: Arc::from(&b"// player"[..]),
        },
        PackageFile {
            path: "player.wasm".to_owned(),
            bytes: Arc::from(&b"\0asm\x01\0\0\0"[..]),
        },
    ]
}

fn strict_files(files: &[PackageFile]) -> Vec<(&str, &[u8])> {
    files
        .iter()
        .map(|f| (f.path.as_str(), f.bytes.as_ref()))
        .collect()
}

fn find_text<'a>(files: &'a [PackageFile], name: &str) -> &'a str {
    let file = files
        .iter()
        .find(|f| f.path == name)
        .unwrap_or_else(|| panic!("missing package file {name}"));
    std::str::from_utf8(&file.bytes).expect("utf8")
}

#[test]
fn m112_s10_sample_course_validates_cleanly_and_simulates_pass_and_fail() {
    let (course, media) = load_sample();
    let mut issues = course.validate();
    issues.retain(|i| i.severity != coursecraft_course::Severity::Note);
    assert!(
        issues.is_empty(),
        "sample course must validate with 0 errors and 0 warnings, got: {issues:?}"
    );
    assert_eq!(course.slides().count(), 5);
    assert!(media.iter().any(|(name, _)| name == "clip.mp4"));

    // Pass trace: quiz submitted while held -> Score(100, Incomplete) with no Completion,
    // then remaining rules satisfied -> Score(100, Passed) + Completion(Passed).
    let pass_effects = run_inputs(&course, &load_inputs("pass.inputs.json"));
    let score_idx = pass_effects
        .iter()
        .position(|e| {
            matches!(
                e,
                Effect::Score {
                    percent: 100,
                    status: CompletionStatus::Incomplete,
                    ..
                }
            )
        })
        .expect("expected held Score(100, Incomplete)");
    assert!(
        !pass_effects[..=score_idx]
            .iter()
            .any(|e| matches!(e, Effect::Completion { .. })),
        "no Completion may be emitted while quiz result is held: {:?}",
        &pass_effects[..=score_idx]
    );
    let release_score_idx = pass_effects[score_idx + 1..]
        .iter()
        .position(|e| {
            matches!(
                e,
                Effect::Score {
                    percent: 100,
                    status: CompletionStatus::Passed,
                    ..
                }
            )
        })
        .map(|i| score_idx + 1 + i)
        .expect("expected released Score(100, Passed)");
    assert!(
        pass_effects[release_score_idx..].iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed
            }
        )),
        "expected Completion(Passed) on release: {pass_effects:?}"
    );

    // Fail trace: failed quiz held -> remaining rules release Score(0, Failed) +
    // Completion(Failed) (never Completed), then retry + pass -> Passed.
    let fail_effects = run_inputs(&course, &load_inputs("fail.inputs.json"));
    let held_fail_idx = fail_effects
        .iter()
        .position(|e| {
            matches!(
                e,
                Effect::Score {
                    percent: 0,
                    status: CompletionStatus::Incomplete,
                    ..
                }
            )
        })
        .expect("expected held Score(0, Incomplete)");
    let released_fail_idx = fail_effects[held_fail_idx + 1..]
        .iter()
        .position(|e| {
            matches!(
                e,
                Effect::Score {
                    percent: 0,
                    status: CompletionStatus::Failed,
                    ..
                }
            )
        })
        .map(|i| held_fail_idx + 1 + i)
        .expect("expected released Score(0, Failed)");
    assert!(
        fail_effects[released_fail_idx..].iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Failed
            }
        )),
        "expected Completion(Failed) on release: {fail_effects:?}"
    );
    assert!(
        !fail_effects.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Completed
            }
        )),
        "a failed quiz must never report Completed: {fail_effects:?}"
    );
    assert!(
        fail_effects[released_fail_idx..].iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Passed
            }
        )),
        "retry + pass must emit Completion(Passed): {fail_effects:?}"
    );

    // Every chart slide emits semantic Table / ColumnHeader / Cell nodes.
    let chart_slides: Vec<&str> = course
        .slides()
        .filter(|s| {
            s.objects
                .iter()
                .any(|o| matches!(o.kind, ObjectKind::Chart { .. }))
        })
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(chart_slides, vec!["intro", "charts_mix"]);

    for sid in chart_slides {
        let mut player = Player::new(&course).expect("player");
        player.handle(&Input::Start);
        player.handle(&Input::GoTo {
            slide: sid.to_owned(),
        });
        let frame = PlayerFrame::new();
        let items = compose(&player);
        let tree = build_access_tree(&player, &frame, &items, false, false);
        let tables = tree
            .nodes
            .iter()
            .filter(|n| n.role == AccessRole::Table)
            .count();
        let headers = tree
            .nodes
            .iter()
            .filter(|n| n.role == AccessRole::ColumnHeader)
            .count();
        let cells = tree
            .nodes
            .iter()
            .filter(|n| n.role == AccessRole::Cell)
            .count();
        assert_eq!(tables, 2, "slide {sid} should emit 2 chart tables");
        assert!(headers >= 4, "slide {sid} missing column headers");
        assert!(cells >= 8, "slide {sid} missing table cells");
        if sid == "intro" {
            assert!(
                tree.nodes
                    .iter()
                    .any(|n| n.role == AccessRole::Cell && n.label == "No data"),
                "intro column chart null gap must emit 'No data' cell"
            );
        } else {
            assert!(
                tree.nodes.iter().any(|n| {
                    n.role == AccessRole::Table
                        && n.label.contains("Time allocation doughnut chart")
                }),
                "charts_mix doughnut chart must use custom alt text"
            );
        }
    }
}

#[test]
fn m112_s10_sample_course_publishes_all_standards_with_strict_manifests() {
    let (course, media) = load_sample();
    let course_json = course.to_json_compact().expect("compact json");
    let media_map: BTreeMap<String, Arc<[u8]>> = media
        .into_iter()
        .map(|(k, v)| (k, Arc::from(v.into_boxed_slice())))
        .collect();
    let media_fn = |src: &str| media_map.get(src).cloned();
    let player_files = fake_player();
    let input = PackageInput {
        course: &course,
        course_json: &course_json,
        player_files: &player_files,
        media: &media_fn,
        transcoder: None,
        progress: None,
        cancel: None,
    };

    // SCORM 1.2: strict valid and no <adlcp:masteryscore> under ALL.
    let scorm12 =
        build_package_standard(&input, PackageStandard::Scorm(Standard::Scorm12)).expect("scorm12");
    let s12_xml = find_text(&scorm12, "imsmanifest.xml");
    assert!(
        !s12_xml.contains("masteryscore"),
        "SCORM 1.2 must omit masteryscore under ALL: {s12_xml}"
    );
    let errs = validate_package(PackageStandardKind::Scorm12, &strict_files(&scorm12));
    assert!(errs.is_empty(), "SCORM 1.2 strict errors: {errs:?}");

    // SCORM 2004: strict valid.
    let scorm2004 = build_package_standard(&input, PackageStandard::Scorm(Standard::Scorm2004))
        .expect("scorm2004");
    let errs = validate_package(PackageStandardKind::Scorm2004, &strict_files(&scorm2004));
    assert!(errs.is_empty(), "SCORM 2004 strict errors: {errs:?}");

    // cmi5: moveOn="CompletedAndPassed" under ALL + strict valid.
    let cmi5 = build_package_standard(&input, PackageStandard::Xapi(Flavor::Cmi5)).expect("cmi5");
    let cmi5_xml = find_text(&cmi5, "cmi5.xml");
    assert!(
        cmi5_xml.contains("moveOn=\"CompletedAndPassed\""),
        "cmi5 must emit CompletedAndPassed under ALL: {cmi5_xml}"
    );
    let cmi5_errs = validate_cmi5_xml(cmi5_xml);
    assert!(cmi5_errs.is_empty(), "cmi5.xml errors: {cmi5_errs:?}");
    let errs = validate_package(PackageStandardKind::Cmi5, &strict_files(&cmi5));
    assert!(errs.is_empty(), "cmi5 strict errors: {errs:?}");

    // xAPI: strict valid.
    let xapi = build_package_standard(&input, PackageStandard::Xapi(Flavor::Xapi)).expect("xapi");
    let errs = validate_package(PackageStandardKind::Xapi, &strict_files(&xapi));
    assert!(errs.is_empty(), "xAPI strict errors: {errs:?}");

    // Web: strict valid.
    let web = build_package_standard(&input, PackageStandard::Web).expect("web");
    let errs = validate_package(PackageStandardKind::Web, &strict_files(&web));
    assert!(errs.is_empty(), "Web strict errors: {errs:?}");
}
