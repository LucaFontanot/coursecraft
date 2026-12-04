//! Regression tests for file-handling bugs found in the 0.6.1 Neon review
//! (N48 web folders beside a bare `course.json`, N55 folder saves).

use std::path::{Path, PathBuf};

use coursecraft_control::{ControlHost, HeadlessHost};
use coursecraft_course::Course;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/control-io-fixes")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

const WEB_COURSE: &str = r#"{
  "schema_version": 1,
  "id": "web-course",
  "title": "Web course",
  "scenes": [{
    "id": "sc1",
    "title": "Scene 1",
    "slides": [{
      "id": "s1",
      "title": "Slide 1",
      "duration_ms": 5000,
      "objects": [{
        "id": "site",
        "kind": { "type": "web", "source": { "type": "folder", "path": "web/site" } },
        "frame": { "x": 10, "y": 10, "w": 400, "h": 300 }
      }]
    }]
  }]
}"#;

const IMAGE_COURSE: &str = r#"{
  "schema_version": 1,
  "id": "img-course",
  "title": "Image course",
  "scenes": [{
    "id": "sc1",
    "title": "Scene 1",
    "slides": [{
      "id": "s1",
      "title": "Slide 1",
      "duration_ms": 5000,
      "objects": [{
        "id": "img1",
        "kind": { "type": "image", "src": "pic.png" },
        "frame": { "x": 10, "y": 10, "w": 100, "h": 100 }
      }]
    }]
  }]
}"#;

#[test]
fn bare_course_json_keeps_its_web_folder_when_saved_as_ccraft() {
    let dir = scratch("web-folder");
    std::fs::write(dir.join("course.json"), WEB_COURSE).expect("course");
    let site = dir.join("media/web/site");
    std::fs::create_dir_all(site.join("js")).expect("site");
    std::fs::write(site.join("index.html"), b"<html></html>").expect("index");
    std::fs::write(site.join("js/app.js"), b"// js").expect("js");

    let mut host = HeadlessHost::open_path(&dir.join("course.json")).expect("open");
    let out = dir.join("out.ccraft");
    host.save(Some(&out)).expect("save");

    let project = coursecraft_format::open_project_from(std::fs::File::open(&out).expect("file"))
        .expect("ccraft opens");
    let names: Vec<&str> = project.media.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"web/site/index.html"), "{names:?}");
    assert!(names.contains(&"web/site/js/app.js"), "{names:?}");
}

#[test]
fn folder_save_deletes_media_the_session_dropped_and_skips_unchanged_files() {
    let dir = scratch("folder-record");
    let folder = dir.join("project");
    let course = Course::from_json(IMAGE_COURSE).expect("course");
    let mut record = coursecraft_format::FolderRecord::new();
    coursecraft_format::save_project_folder(
        &folder,
        &course,
        &[("pic.png".to_owned(), b"png".to_vec())],
        &mut record,
    )
    .expect("seed");

    let mut host = HeadlessHost::open_path(&folder).expect("open folder");
    // Something else puts an extra file in the project, then the session drops it.
    std::fs::write(folder.join("media/extra.bin"), b"extra").expect("extra");
    host.media_source.set_in_memory(&[
        ("pic.png".to_owned(), b"png".to_vec()),
        ("extra.bin".to_owned(), b"extra".to_vec()),
    ]);
    host.session.course.player.logo = Some("extra.bin".to_owned());
    host.save(None).expect("first save");
    assert!(folder.join("media/extra.bin").is_file());

    // The course stops referencing it, so the save prunes it and deletes the file.
    host.session.course.player.logo = None;
    host.save(None).expect("second save");
    assert!(
        !folder.join("media/extra.bin").exists(),
        "media the session no longer holds must be deleted from the folder"
    );
    assert!(folder.join("media/pic.png").is_file());
}

#[test]
fn media_symlink_that_leaves_the_media_folder_is_not_served() {
    use coursecraft_render::{MediaFetch, MediaSource};
    let dir = scratch("media-link");
    std::fs::write(dir.join("course.json"), IMAGE_COURSE).expect("course");
    std::fs::create_dir_all(dir.join("media")).expect("media");
    let secret = dir.join("secret.txt");
    std::fs::write(&secret, b"secret").expect("secret");
    let link = dir.join("media/pic.png");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&secret, &link).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&secret, &link).is_ok();
    #[cfg(not(any(unix, windows)))]
    let made = false;
    if !made {
        eprintln!("skipped: this OS refused to create a file symlink");
        return;
    }
    let host = HeadlessHost::open_path(&dir.join("course.json")).expect("open");
    assert!(matches!(
        host.media_source.get("pic.png"),
        MediaFetch::Missing
    ));
}

#[test]
fn m53_b44_headless_undo_after_save_as_preserves_deleted_media() {
    use coursecraft_render::MediaFetch;

    let dir = scratch("b44-undo-save-as");
    let dir_a = dir.join("a");
    let dir_b = dir.join("b");
    std::fs::create_dir_all(dir_a.join("media")).expect("dir_a/media");
    std::fs::create_dir_all(&dir_b).expect("dir_b");

    std::fs::write(dir_a.join("course.json"), IMAGE_COURSE).expect("write course.json");
    let png_bytes = b"\x89PNG\r\n\x1a\npic-bytes".to_vec();
    std::fs::write(dir_a.join("media/pic.png"), &png_bytes).expect("write pic.png");

    let mut host = HeadlessHost::open_path(&dir_a.join("course.json")).expect("open");

    // Delete the image object, Save As to dir_b, then Undo.
    host.run(
        "object.delete",
        &serde_json::json!({ "slide": "s1", "object": "img1" }),
    )
    .expect("delete img1");
    host.save(Some(&dir_b.join("other.json"))).expect("save as");
    host.undo().expect("undo delete");

    match host.media().get("pic.png") {
        MediaFetch::Ready(bytes) => assert_eq!(bytes.as_ref(), png_bytes.as_slice()),
        other => panic!("expected Ready media bytes after undo, got {other:?}"),
    }

    // Saving in-place to dir_b should also write pic.png into dir_b/media/.
    host.save(None).expect("save in dir_b");
    assert_eq!(
        std::fs::read(dir_b.join("media/pic.png")).expect("read dir_b/media/pic.png"),
        png_bytes
    );
}

#[test]
fn m53_b44_ccraft_ignores_sibling_media_folder() {
    use coursecraft_render::MediaFetch;

    let dir = scratch("b44-ccraft-decoy");
    std::fs::create_dir_all(dir.join("media/web/site")).expect("decoy media");
    std::fs::write(dir.join("media/pic.png"), b"decoy-png").expect("decoy pic");
    std::fs::write(dir.join("media/web/site/index.html"), b"decoy-html").expect("decoy html");

    let img_course = Course::from_json(IMAGE_COURSE).expect("image course");
    let ccraft_path = dir.join("empty-img.ccraft");
    let bytes = coursecraft_format::save_project::<Vec<u8>>(&img_course, &[]).expect("save ccraft");
    std::fs::write(&ccraft_path, bytes).expect("write ccraft");

    let host = HeadlessHost::open_path(&ccraft_path).expect("open ccraft");
    assert!(
        matches!(host.media().get("pic.png"), MediaFetch::Missing),
        ".ccraft must not read decoy sibling media/pic.png"
    );

    let web_course = Course::from_json(WEB_COURSE).expect("web course");
    let web_ccraft = dir.join("empty-web.ccraft");
    let web_bytes =
        coursecraft_format::save_project::<Vec<u8>>(&web_course, &[]).expect("save web ccraft");
    std::fs::write(&web_ccraft, web_bytes).expect("write web ccraft");

    let mut web_host = HeadlessHost::open_path(&web_ccraft).expect("open web ccraft");
    web_host.save(None).expect("save web ccraft");
    let reopened =
        coursecraft_format::open_project_from(std::fs::File::open(&web_ccraft).expect("open"))
            .expect("reopen web ccraft");
    assert!(
        reopened.media.is_empty(),
        ".ccraft save must not pull decoy sibling media/web/site: {:?}",
        reopened.media
    );
}
