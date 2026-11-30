//! M26 bug-hunt integration tests for A13: PowerPoint import & visual fidelity.
//!
//! Ordered P1 -> P2 -> P3.

use std::path::PathBuf;

use coursecraft_course::{FillStyle, ListKind, ObjectKind, Severity, ShapeKind};
use coursecraft_logic::{Effect, Input, Player};
use coursecraft_pptx::import_pptx;

fn fidelity_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/pptx/tests/fidelity")
}

// ============================================================================
// P1
// ============================================================================

#[test]
fn a13_2_fidelity_pptx_structural_invariants() {
    let dir = fidelity_dir();
    let pptx_bytes = std::fs::read(dir.join("fidelity.pptx")).expect("read fidelity.pptx");
    let imported = import_pptx(&pptx_bytes, "Fidelity").expect("import fidelity.pptx");
    let slides = &imported.course.scenes[0].slides;
    // 19 visible slides (Slides 1-18 + Slide 20; hidden slide 19 skipped).
    assert_eq!(slides.len(), 19);

    // S01: solid bg + basic shapes
    assert!(slides[0].background.is_some());
    assert!(slides[0].objects.iter().any(|o| matches!(
        o.kind,
        ObjectKind::Shape {
            shape: ShapeKind::Heart,
            ..
        }
    )));

    // S06: linear/radial/picture fills
    assert!(slides[5].objects.iter().any(|o| matches!(
        &o.kind,
        ObjectKind::Shape {
            fill_style: Some(FillStyle::Linear { stops, .. }),
            ..
        } if stops.len() >= 3
    )));

    // S10: bullets & numbering
    assert!(slides[9].objects.iter().any(|o| {
        match &o.kind {
            ObjectKind::Text { paragraphs, .. } => paragraphs
                .iter()
                .any(|p| p.level >= 2 || matches!(p.list, ListKind::Number)),
            _ => false,
        }
    }));

    // S14: table with header_row & merged cell
    assert!(slides[13].objects.iter().any(|o| match &o.kind {
        ObjectKind::Table {
            rows, header_row, ..
        } => {
            *header_row
                && rows
                    .iter()
                    .flat_map(|r| r.cells.iter())
                    .any(|c| c.col_span > 1 || c.row_span > 1)
        }
        _ => false,
    }));

    // S15: video with poster
    assert!(slides[14].objects.iter().any(|o| matches!(
        &o.kind,
        ObjectKind::Video {
            poster: Some(_),
            ..
        }
    )));
}

#[test]
fn a13_3_fidelity_pptx_validates_plays_and_publishes() {
    let dir = fidelity_dir();
    let pptx_bytes = std::fs::read(dir.join("fidelity.pptx")).expect("read fidelity.pptx");
    let imported = import_pptx(&pptx_bytes, "Fidelity").expect("import fidelity.pptx");

    let errors: Vec<_> = imported
        .course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "validation errors: {errors:?}");

    let mut player = Player::new(&imported.course).expect("player");
    let effs = player.handle(&Input::Start);
    assert!(!effs.iter().any(|e| matches!(e, Effect::Warning { .. })));
    for _ in 0..17 {
        let e1 = player.handle(&Input::Tick { ms: 500 });
        let e2 = player.handle(&Input::Next);
        assert!(!e1.iter().any(|e| matches!(e, Effect::Warning { .. })));
        assert!(!e2.iter().any(|e| matches!(e, Effect::Warning { .. })));
    }

    let ccraft_path = std::env::temp_dir().join("m26-bughunt-fid.ccraft");
    let media_refs: Vec<(String, Vec<u8>)> = imported
        .media
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let bytes =
        coursecraft_format::save_project(&imported.course, &media_refs).expect("save .ccraft");
    std::fs::write(&ccraft_path, &bytes).unwrap();
    let _ = coursecraft_format::open_project(&bytes).expect("reopen .ccraft");

    let player_dist = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/player-dist");
    // Publishing needs a built web player; CI runs the gate without one.
    if player_dist.join("index.html").exists() {
        let work_dir = std::env::temp_dir().join("m26-bughunt-fid-pub");
        let _ = std::fs::remove_dir_all(&work_dir);
        std::fs::create_dir_all(work_dir.join("media")).unwrap();
        let json_path = work_dir.join("course.json");
        std::fs::write(&json_path, imported.course.to_json().unwrap()).unwrap();
        for (name, bytes) in &imported.media {
            std::fs::write(work_dir.join("media").join(name), bytes).unwrap();
        }
        let out_zip = std::env::temp_dir().join("m26-bughunt-fid-web.zip");
        let bin = env!("CARGO_BIN_EXE_coursecraft-cli");
        assert!(
            std::process::Command::new(bin)
                .args([
                    "publish",
                    json_path.to_str().unwrap(),
                    "-o",
                    out_zip.to_str().unwrap(),
                    "--standard",
                    "web",
                    "--player",
                    player_dist.to_str().unwrap(),
                ])
                .status()
                .unwrap()
                .success()
        );
        let _ = std::fs::remove_dir_all(&work_dir);
        let _ = std::fs::remove_file(&out_zip);
    }
    let _ = std::fs::remove_file(&ccraft_path);
}

#[test]
fn a13_9_fidelity_pptx_editable_in_session_and_roundtrips() {
    let dir = fidelity_dir();
    let pptx_bytes = std::fs::read(dir.join("fidelity.pptx")).expect("read fidelity.pptx");
    let imported = import_pptx(&pptx_bytes, "Fidelity").expect("import fidelity.pptx");
    let mut sess = coursecraft_engine::Session::new(imported.course);

    // Edit text on S08
    let s8 = &sess.course.scenes[0].slides[7];
    let s8_id = s8.id.clone();
    let txt_id = s8
        .objects
        .iter()
        .find(|o| matches!(o.kind, ObjectKind::Text { .. }))
        .map(|o| o.id.clone())
        .expect("S08 text");
    sess.execute(
        "text.style_range",
        &serde_json::json!({ "slide": s8_id, "object": txt_id, "start": 0, "end": 0, "size": 28.0 }),
    )
    .expect("style_range on imported text");
    assert!(sess.undo().is_ok());
    assert!(sess.redo().is_ok());
}

// ============================================================================
// P3
// ============================================================================

#[test]
fn a13_10_cli_import_validate_render_export_pdf_pipeline() {
    let dir = fidelity_dir();
    let pptx_path = dir.join("fidelity.pptx");
    let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m26-cli-fid-test");
    std::fs::create_dir_all(&out_dir).unwrap();
    let ccraft = out_dir.join("fid.ccraft");
    let png = out_dir.join("s16.png");
    let pdf = out_dir.join("fid.pdf");

    let bin = env!("CARGO_BIN_EXE_coursecraft-cli");
    assert!(
        std::process::Command::new(bin)
            .args([
                "import-pptx",
                pptx_path.to_str().unwrap(),
                "-o",
                ccraft.to_str().unwrap()
            ])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        std::process::Command::new(bin)
            .args(["validate", ccraft.to_str().unwrap()])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        std::process::Command::new(bin)
            .args([
                "render",
                ccraft.to_str().unwrap(),
                "--slide",
                "slide16",
                "-o",
                png.to_str().unwrap(),
            ])
            .status()
            .unwrap()
            .success()
    );
    assert!(
        std::process::Command::new(bin)
            .args([
                "export-pdf",
                ccraft.to_str().unwrap(),
                "-o",
                pdf.to_str().unwrap()
            ])
            .status()
            .unwrap()
            .success()
    );
    let pdf_bytes = std::fs::read(&pdf).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-"));
}
