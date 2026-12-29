//! Regression tests for control server commands, JSON pointers, and scoped write roots.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;
use std::path::PathBuf;

use coursecraft_control::{ControlHost, ControlServer, HeadlessHost, dispatch, scoped_write_roots};
use coursecraft_engine::Session;
use serde_json::{Value as Json, json};

const CODE_UNAUTHORIZED: i32 = -32001;
const CODE_FORBIDDEN: i32 = -32003;
const CODE_NOT_FOUND: i32 = -32004;

fn rpc(method: &str, params: Json, token: &str) -> Json {
    let mut map = params.as_object().cloned().unwrap_or_default();
    map.insert("token".to_owned(), json!(token));
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": method,
        "params": Json::Object(map),
    })
}

#[test]
fn course_get_pointer_exposes_languages_shown_and_build_id() {
    let mut session = Session::blank("Multi-language course");
    session
        .execute("language.add", &json!({ "language": "fr" }))
        .expect("add French");
    let mut host = HeadlessHost::new(session, None);

    let full = dispatch(&mut host, &rpc("course.get", json!({}), "tok"), "tok");
    let expected_langs = full["result"]["languages"].clone();
    assert!(
        expected_langs.is_array() && !expected_langs.as_array().unwrap().is_empty(),
        "full course.get must include languages, got: {full}"
    );

    let langs_ptr = dispatch(
        &mut host,
        &rpc("course.get", json!({ "pointer": "/languages" }), "tok"),
        "tok",
    );
    assert_eq!(langs_ptr["result"], expected_langs);

    let first_lang = dispatch(
        &mut host,
        &rpc("course.get", json!({ "pointer": "/languages/0" }), "tok"),
        "tok",
    );
    assert_eq!(first_lang["result"], expected_langs[0]);

    let shown_ptr = dispatch(
        &mut host,
        &rpc("course.get", json!({ "pointer": "/shown" }), "tok"),
        "tok",
    );
    assert_eq!(shown_ptr["result"], full["result"]["shown"]);

    let build_id_ptr = dispatch(
        &mut host,
        &rpc("course.get", json!({ "pointer": "/build_id" }), "tok"),
        "tok",
    );
    assert_eq!(build_id_ptr["result"], full["result"]["build_id"]);
}

#[test]
fn render_slide_phone_nonexistent_slide_returns_not_found() {
    let session = Session::blank("Phone Slide Check");
    let mut host = HeadlessHost::new(session, None);

    let desktop = dispatch(
        &mut host,
        &rpc(
            "render.slide",
            json!({ "slide": "does-not-exist", "device": "desktop" }),
            "tok",
        ),
        "tok",
    );
    assert_eq!(desktop["error"]["code"], json!(CODE_NOT_FOUND));

    let phone = dispatch(
        &mut host,
        &rpc(
            "render.slide",
            json!({ "slide": "does-not-exist", "device": "phone" }),
            "tok",
        ),
        "tok",
    );
    assert_eq!(phone["error"]["code"], json!(CODE_NOT_FOUND));
}

#[test]
fn package_check_catches_missing_translated_media() {
    let mut session = Session::blank("Translated Media Check");
    let slide_id = session.course.scenes[0].slides[0].id.clone();
    let img_res = session
        .execute(
            "object.add",
            &json!({
                "slide": slide_id,
                "kind": { "type": "image", "src": "en.png", "alt": "Hero" },
                "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 100.0 }
            }),
        )
        .expect("add image");
    let obj_id = img_res["id"].as_str().unwrap().to_owned();
    session
        .execute("language.add", &json!({ "language": "fr" }))
        .expect("add fr");
    session
        .execute(
            "language.set_file",
            &json!({
                "language": "fr",
                "slot": format!("slide/{slide_id}/object/{obj_id}/image"),
                "src": "fr.png"
            }),
        )
        .expect("set fr image");

    let dir = std::env::temp_dir().join(format!(
        "coursecraft-pkgcheck-translated-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let zip_path = dir.join("pkg.zip");
    {
        let file = std::fs::File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        zip.start_file("coursecraft-package.json", opts).unwrap();
        zip.write_all(br#"{"standard":"web"}"#).unwrap();
        zip.start_file("index.html", opts).unwrap();
        zip.write_all(b"<!doctype html><meta name=\"coursecraft-standard\" content=\"web\">")
            .unwrap();
        zip.start_file("course.json", opts).unwrap();
        zip.write_all(session.course.to_json().unwrap().as_bytes())
            .unwrap();
        zip.start_file("media/en.png", opts).unwrap();
        zip.write_all(&[0x89, b'P', b'N', b'G']).unwrap();
        zip.finish().unwrap();
    }

    let mut host = HeadlessHost::new(Session::blank("Host"), None);
    let resp = dispatch(
        &mut host,
        &rpc(
            "package.check",
            json!({ "path": zip_path.to_string_lossy() }),
            "tok",
        ),
        "tok",
    );
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(resp["result"]["ready"], json!(false));
}

#[test]
fn write_roots_refuse_app_owned_files_while_keeping_data_dir_writable_for_agents() {
    let dir = std::env::temp_dir().join(format!(
        "coursecraft-write-roots-test-{}",
        std::process::id()
    ));
    let config_dir = dir.join("config");
    let project_dir = dir.join("project");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::create_dir_all(&project_dir).unwrap();

    let server = ControlServer::start(Some(&config_dir)).expect("start server");
    assert!(server.local_addr().ip().is_loopback());

    let proj_path = project_dir.join("deck.ccraft");
    let roots = scoped_write_roots(Some(&proj_path), Some(&config_dir));
    let mut host = HeadlessHost::new(Session::blank("Write Roots"), Some(proj_path))
        .with_allowed_roots(roots)
        .with_app_data_dir(Some(config_dir.clone()));

    // Wrong token is rejected.
    let bad_tok = dispatch(
        &mut host,
        &rpc("session.info", json!({}), "wrong"),
        server.token(),
    );
    assert_eq!(bad_tok["error"]["code"], json!(CODE_UNAUTHORIZED));

    // Path outside allowed roots and `..` traversal are rejected.
    for path in [
        PathBuf::from("/var/coursecraft-forbidden-test/out.ccraft"),
        project_dir.join("sub").join("..").join("escape.ccraft"),
        config_dir.join("sub").join("..").join("control.json"),
    ] {
        let resp = dispatch(
            &mut host,
            &rpc(
                "file.save",
                json!({ "path": path.to_string_lossy() }),
                server.token(),
            ),
            server.token(),
        );
        assert_eq!(
            resp["error"]["code"],
            json!(CODE_FORBIDDEN),
            "expected FORBIDDEN for {}",
            path.display()
        );
    }

    // Normal agent-created files inside config_dir remain writable.
    let agent_png = config_dir.join("agent-preview.png");
    let allowed_render = dispatch(
        &mut host,
        &rpc(
            "render.slide",
            json!({ "path": agent_png.to_string_lossy() }),
            server.token(),
        ),
        server.token(),
    );
    assert!(
        allowed_render.get("result").is_some(),
        "agent file in config_dir should remain writable: {allowed_render}"
    );
    assert!(agent_png.is_file());

    let agent_export = config_dir.join("exports").join("course.ccraft");
    let allowed_save = dispatch(
        &mut host,
        &rpc(
            "file.save",
            json!({ "path": agent_export.to_string_lossy() }),
            server.token(),
        ),
        server.token(),
    );
    assert!(
        allowed_save.get("result").is_some(),
        "agent subfolder file in config_dir should remain writable: {allowed_save}"
    );

    // CourseCraft's own files and folders (exact, mixed case, temp/corrupt/backup variants,
    // autosaves, and protected directories) must be refused.
    let refused_rel_paths = [
        "control.json",
        "CONTROL.JSON",
        "control.json.tmp-123-0",
        ".control.json",
        "control.json~",
        "prefs.json",
        "Prefs.Json",
        "prefs.json.corrupt-1",
        "prefs.json.part",
        "ai_settings.json",
        "AI_SETTINGS.JSON",
        "ai-settings.json",
        "ai.json",
        "last-crash.txt",
        "portable.txt",
        "coursecraft-write-check",
        "untitled-100-1.autosave.ccraft",
        "untitled-100-1.autosave.ccraft.owner",
        "deck.autosave.ccraft.tmp-1",
        "versions/v1.ccraft",
        "Versions/v1.ccraft",
        "theme-packs/brand.cctheme",
        "Theme-Packs/brand.cctheme",
        "templates/starter.ccraft",
        "clipboard-media/img.png",
        "models/voice.onnx",
        "voices/en.bin",
        "dictionaries/en.dic",
        "updates/pkg.zip",
    ];
    for rel in refused_rel_paths {
        let target = config_dir.join(rel);
        let resp = dispatch(
            &mut host,
            &rpc(
                "render.slide",
                json!({ "path": target.to_string_lossy() }),
                server.token(),
            ),
            server.token(),
        );
        assert_eq!(
            resp["error"]["code"],
            json!(CODE_FORBIDDEN),
            "app-owned path '{rel}' must be refused, got: {resp}"
        );
    }

    // Symlinks pointing at CourseCraft's own files or directories must also be refused.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let control_json = config_dir.join("control.json");
        assert!(control_json.is_file());
        let link_to_control = project_dir.join("innocent.png");
        symlink(&control_json, &link_to_control).expect("symlink to control.json");
        let resp = dispatch(
            &mut host,
            &rpc(
                "render.slide",
                json!({ "path": link_to_control.to_string_lossy() }),
                server.token(),
            ),
            server.token(),
        );
        assert_eq!(
            resp["error"]["code"],
            json!(CODE_FORBIDDEN),
            "symlink to control.json must be refused: {resp}"
        );

        let theme_packs = config_dir.join("theme-packs");
        std::fs::create_dir_all(&theme_packs).unwrap();
        let link_to_themes = project_dir.join("theme-alias");
        symlink(&theme_packs, &link_to_themes).expect("symlink to theme-packs");
        let target_through_link = link_to_themes.join("sneaky.png");
        let resp = dispatch(
            &mut host,
            &rpc(
                "render.slide",
                json!({ "path": target_through_link.to_string_lossy() }),
                server.token(),
            ),
            server.token(),
        );
        assert_eq!(
            resp["error"]["code"],
            json!(CODE_FORBIDDEN),
            "symlink into theme-packs must be refused: {resp}"
        );
    }

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
    let _ = <HeadlessHost as ControlHost>::info;
}

#[test]
fn project_and_temp_folders_may_use_app_dir_names_while_app_data_and_autosaves_stay_protected() {
    let dir = std::env::temp_dir().join(format!(
        "coursecraft-project-templates-test-{}",
        std::process::id()
    ));
    let config_dir = dir.join("config");
    let project_dir = dir.join("author-project");
    let temp_sub = dir.join("temp-work");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&config_dir).unwrap();
    std::fs::create_dir_all(project_dir.join("templates")).unwrap();
    std::fs::create_dir_all(project_dir.join("versions")).unwrap();
    std::fs::create_dir_all(project_dir.join("models")).unwrap();
    std::fs::create_dir_all(temp_sub.join("templates")).unwrap();

    let proj_path = project_dir.join("deck.ccraft");
    let roots = vec![project_dir.clone(), config_dir.clone(), temp_sub.clone()];
    let mut host = HeadlessHost::new(Session::blank("Author Project"), Some(proj_path))
        .with_allowed_roots(roots.clone())
        .with_app_data_dir(Some(config_dir.clone()));

    // Author's own project folder and temp folder may use names like templates/, versions/,
    // models/, or prefs.json.
    for allowed in [
        project_dir.join("templates").join("a.ccraft"),
        project_dir.join("versions").join("v1.ccraft"),
        project_dir.join("models").join("diagram.png"),
        project_dir.join("prefs.json"),
        temp_sub.join("templates").join("scratch.ccraft"),
    ] {
        assert!(
            coursecraft_control::check_write_path_with_app_data(
                &allowed,
                &roots,
                Some(&config_dir),
            )
            .is_ok(),
            "author/temp path should be allowed: {}",
            allowed.display()
        );
    }

    // Saving a course into <project>/templates/a.ccraft succeeds through dispatch.
    let template_save = project_dir.join("templates").join("a.ccraft");
    let ok = dispatch(
        &mut host,
        &rpc(
            "file.save",
            json!({ "path": template_save.to_string_lossy() }),
            "tok",
        ),
        "tok",
    );
    assert!(
        ok.get("result").is_some(),
        "saving to <project>/templates/a.ccraft must succeed: {ok}"
    );
    assert!(template_save.is_file());

    // Autosaves stay protected everywhere (project folder, temp folder, config folder).
    for autosave in [
        project_dir.join("deck.autosave.ccraft"),
        project_dir.join("DECK.AUTOSAVE.CCRAFT.owner"),
        project_dir.join("sub").join("work.autosave.ccraft.tmp-1"),
        temp_sub.join("temp.autosave.ccraft"),
        config_dir.join("untitled.autosave.ccraft"),
    ] {
        assert!(
            coursecraft_control::check_write_path_with_app_data(
                &autosave,
                &roots,
                Some(&config_dir),
            )
            .is_err(),
            "autosave path must stay refused everywhere: {}",
            autosave.display()
        );
    }

    // When a project lies inside or equals the app data folder, protection inside the
    // app data folder still holds.
    let nested_proj_dir = config_dir.join("my-course");
    std::fs::create_dir_all(&nested_proj_dir).unwrap();
    let nested_roots = scoped_write_roots(Some(&nested_proj_dir), Some(&config_dir));
    assert!(
        coursecraft_control::check_write_path_with_app_data(
            &config_dir.join("templates").join("a.ccraft"),
            &nested_roots,
            Some(&config_dir),
        )
        .is_err(),
        "protected dir inside app_data_dir must stay refused when project is inside app_data_dir"
    );
    assert!(
        coursecraft_control::check_write_path_with_app_data(
            &nested_proj_dir.join("control.json"),
            &nested_roots,
            Some(&config_dir),
        )
        .is_err(),
        "protected filename under app_data_dir must stay refused when project is inside app_data_dir"
    );
    assert!(
        coursecraft_control::check_write_path_with_app_data(
            &nested_proj_dir.join("course.ccraft"),
            &nested_roots,
            Some(&config_dir),
        )
        .is_ok(),
        "ordinary course file in a non-protected subfolder of app_data_dir stays allowed"
    );

    // Same when the project folder equals app_data_dir.
    let same_roots = scoped_write_roots(Some(&config_dir), Some(&config_dir));
    assert!(
        coursecraft_control::check_write_path_with_app_data(
            &config_dir.join("PREFS.JSON"),
            &same_roots,
            Some(&config_dir),
        )
        .is_err()
    );
    assert!(
        coursecraft_control::check_write_path_with_app_data(
            &config_dir.join("Versions").join("v1.ccraft"),
            &same_roots,
            Some(&config_dir),
        )
        .is_err()
    );

    let _ = std::fs::remove_dir_all(&dir);
}
