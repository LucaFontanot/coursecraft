//! Imports every `.story` file in the folder named by `STORY_CORPUS` and checks each
//! one yields a valid course. Samples never live in the repository (see
//! `docs/formats/story/README.md`), so this test is ignored by default:
//!
//! ```sh
//! STORY_CORPUS=/path/to/samples cargo test -p coursecraft-story --test corpus -- --ignored --nocapture
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[test]
#[ignore = "needs STORY_CORPUS pointing at local sample files"]
fn every_sample_in_the_corpus_imports() {
    let Ok(dir) = std::env::var("STORY_CORPUS") else {
        panic!("set STORY_CORPUS to a folder of .story files");
    };
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "story"))
        .collect();
    paths.sort();
    assert!(!paths.is_empty(), "no .story files in {dir}");
    let mut failures = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let bytes = std::fs::read(path).unwrap();
        match coursecraft_story::import_story(&bytes, "Sample") {
            Ok(imported) => {
                assert!(
                    imported
                        .course
                        .validate()
                        .iter()
                        .all(|i| i.severity != coursecraft_course::Severity::Error)
                );
                println!("sample {i:02}: {}", imported.report.summary_text());
            }
            Err(e) => failures.push(format!("sample {i:02}: {e}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
