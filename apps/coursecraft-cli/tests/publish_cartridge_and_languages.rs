//! CLI tests for Common Cartridge publishing (no player or font scan)
//! and `--each-language` upfront output checks.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("coursecraft_cli_{tag}_{}_{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("mkdir temp");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cli_bin() -> &'static str {
    env!("CARGO_BIN_EXE_coursecraft-cli")
}

fn write_fake_player(dir: &Path) {
    std::fs::create_dir_all(dir).expect("mkdir player");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../coursecraft-player");
    std::fs::copy(root.join("index.html"), dir.join("index.html")).expect("copy index");
    std::fs::copy(root.join("loading_guard.js"), dir.join("loading_guard.js")).expect("copy guard");
    std::fs::write(
        dir.join("coursecraft-player.js"),
        "export function run() {}\n",
    )
    .expect("js");
    std::fs::write(dir.join("coursecraft-player_bg.wasm"), b"\0asm\x01\0\0\0").expect("wasm");
}

#[test]
fn publish_cartridge_does_not_require_web_player() {
    let dir = TempDir::new("cartridge_no_player");
    let course =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello-course/course.json");
    let out = dir.path().join("hello.imscc");

    let output = Command::new(cli_bin())
        .current_dir(dir.path())
        .args([
            "publish",
            course.to_str().unwrap(),
            "--standard",
            "cartridge",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "status={:?}\n{stderr}",
        output.status
    );
    assert!(out.is_file());
}

#[test]
fn batch_publish_cartridge_does_not_require_web_player_and_writes_imscc() {
    let dir = TempDir::new("batch_cartridge_no_player");
    let course =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello-course/course.json");
    let script = dir.path().join("noop.json");
    std::fs::write(&script, "[]").expect("script");
    let out_dir = dir.path().join("out");
    let pub_dir = dir.path().join("pub");

    let output = Command::new(cli_bin())
        .current_dir(dir.path())
        .args([
            "batch",
            script.to_str().unwrap(),
            course.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
            "--publish",
            "cartridge",
            "--publish-dir",
            pub_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "status={:?}\n{stderr}",
        output.status
    );
    assert!(
        pub_dir.join("hello-course.imscc").is_file(),
        "expected .imscc file in {}",
        pub_dir.display()
    );
}

#[test]
fn publish_cartridge_emits_no_font_licence_warning() {
    let dir = TempDir::new("cartridge_fonts");
    let pdir = dir.path().join("player");
    write_fake_player(&pdir);
    let course_path = dir.path().join("ja.json");
    let mut course: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/hello-course/course.json"),
        )
        .expect("read hello"),
    )
    .expect("json");
    course["language"] = "ja".into();
    course["title"] = "日本語テスト".into();
    std::fs::write(&course_path, serde_json::to_string(&course).unwrap()).expect("write");

    let out = dir.path().join("ja.imscc");
    let output = Command::new(cli_bin())
        .args([
            "publish",
            course_path.to_str().unwrap(),
            "--player",
            pdir.to_str().unwrap(),
            "--standard",
            "cartridge",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    assert!(output.status.success(), "cartridge publish failed");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("Font licences are your responsibility"),
        "unexpected font warning:\n{stderr}"
    );
}

#[test]
fn publish_each_language_refuses_conflicts_before_writing() {
    let dir = TempDir::new("each_lang_conflict");
    let pdir = dir.path().join("player");
    write_fake_player(&pdir);

    let course = serde_json::json!({
        "schema_version": 1,
        "id": "ml-conflict",
        "title": "Course",
        "language": "en",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "objects": []
            }]
        }],
        "languages": [{
            "tag": "fr",
            "texts": {
                "course/title": { "source": "Course", "text": "Cours" }
            }
        }]
    });
    let cpath = dir.path().join("ml.json");
    std::fs::write(&cpath, serde_json::to_string(&course).unwrap()).expect("write");

    let out = dir.path().join("conflict.zip");
    std::fs::hard_link(&cpath, dir.path().join("conflict.fr.zip")).expect("hardlink");
    let output = Command::new(cli_bin())
        .args([
            "publish",
            cpath.to_str().unwrap(),
            "--player",
            pdir.to_str().unwrap(),
            "--standard",
            "web",
            "--each-language",
            "-o",
            out.to_str().unwrap(),
        ])
        .output()
        .expect("run cli");
    assert!(!output.status.success());
    assert!(
        !dir.path().join("conflict.en.zip").exists(),
        "conflict.en.zip must not be written when conflict.fr.zip is refused"
    );
}
