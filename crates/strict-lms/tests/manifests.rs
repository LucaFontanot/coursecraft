//! Strict manifest and package structure tests (Cases A5.1–A5.4).

use coursecraft_scorm::{ManifestSpec, manifest_scorm12, manifest_scorm2004};
use coursecraft_strict_lms::{
    PackageStandardKind, validate_cmi5_xml, validate_package, validate_scorm12_manifest,
    validate_scorm2004_manifest, validate_tincan_xml,
};
use coursecraft_xapi::{MoveOn, PackageSpec, cmi5_xml, tincan_xml};

#[test]
fn a5_1_scorm12_manifest_catches_self_listing_and_bad_ncname() {
    let spec = ManifestSpec {
        identifier: "coursecraft.hello".to_owned(),
        title: "Hello".to_owned(),
        launch: "index.html".to_owned(),
        files: vec!["index.html".to_owned(), "course.json".to_owned()],
        mastery_score: Some(80),
    };
    let xml = manifest_scorm12(&spec).expect("scorm12 xml");
    let pkg_files = ["index.html", "course.json", "imsmanifest.xml"];
    let v = validate_scorm12_manifest(&xml, Some(&pkg_files));
    assert!(v.is_empty(), "expected 0 violations, got: {v:?}");

    // Exposes BUG-A7: imsmanifest.xml listing itself.
    let mut bad_spec = spec.clone();
    bad_spec.files.push("imsmanifest.xml".to_owned());
    let bad_xml = manifest_scorm12(&bad_spec).expect("bad xml");
    let v_self = validate_scorm12_manifest(&bad_xml, Some(&pkg_files));
    assert!(v_self.iter().any(|x| x.rule == "MANIFEST-SELF-LISTED"));

    // Exposes BUG-A7: leading digit in identifier is invalid XML NCName.
    let mut digit_spec = spec;
    digit_spec.identifier = "123-course".to_owned();
    assert!(matches!(
        manifest_scorm12(&digit_spec),
        Err(coursecraft_scorm::ScormError::BadIdentifier(_))
    ));
    let digit_xml = xml.replace(
        "identifier=\"coursecraft.hello\"",
        "identifier=\"123-course\"",
    );
    let v_id = validate_scorm12_manifest(&digit_xml, Some(&pkg_files));
    assert!(v_id.iter().any(|x| x.rule == "MANIFEST-NCNAME"));
}

#[test]
fn a5_2_scorm2004_manifest_validates_cleanly() {
    let spec = ManifestSpec {
        identifier: "coursecraft.showcase".to_owned(),
        title: "Showcase".to_owned(),
        launch: "index.html".to_owned(),
        files: vec![
            "index.html".to_owned(),
            "course.json".to_owned(),
            "coursecraft-package.json".to_owned(),
        ],
        mastery_score: Some(80),
    };
    let xml = manifest_scorm2004(&spec).expect("2004 xml");
    let files: Vec<(&str, &[u8])> = vec![
        ("index.html", b"<html/>"),
        ("course.json", b"{}"),
        ("coursecraft-package.json", br#"{"standard":"scorm2004"}"#),
        ("imsmanifest.xml", xml.as_bytes()),
    ];
    let v = validate_package(PackageStandardKind::Scorm2004, &files);
    assert!(v.is_empty(), "expected 0 violations, got: {v:?}");

    // Rejects missing marker or masteryscore leak.
    let v_direct = validate_scorm2004_manifest(
        &xml.replace(
            "</metadata>",
            "</metadata><adlcp:masteryscore>80</adlcp:masteryscore>",
        ),
        None,
    );
    assert!(
        v_direct
            .iter()
            .any(|x| x.rule == "MANIFEST-2004-MASTERYSCORE")
    );
}

#[test]
fn a5_3_cmi5_and_tincan_xml_validate_cleanly() {
    let spec = PackageSpec {
        course_id: "hello-course".to_owned(),
        title: "Hello Course".to_owned(),
        mastery_score: Some(80),
        move_on: MoveOn::Auto,
        language: None,
    };
    let cmi5 = cmi5_xml(&spec);
    assert!(validate_cmi5_xml(&cmi5).is_empty());

    let tincan = tincan_xml(&spec);
    assert!(validate_tincan_xml(&tincan).is_empty());

    let cmi5_files: Vec<(&str, &[u8])> = vec![
        ("index.html", b"<html/>"),
        ("coursecraft-package.json", br#"{"standard":"cmi5"}"#),
        ("cmi5.xml", cmi5.as_bytes()),
    ];
    assert!(validate_package(PackageStandardKind::Cmi5, &cmi5_files).is_empty());

    let xapi_files: Vec<(&str, &[u8])> = vec![
        ("index.html", b"<html/>"),
        ("coursecraft-package.json", br#"{"standard":"xapi"}"#),
        ("tincan.xml", tincan.as_bytes()),
    ];
    assert!(validate_package(PackageStandardKind::Xapi, &xapi_files).is_empty());
}

#[test]
fn a5_4_lti_and_web_packages_forbid_manifests_and_templates() {
    let web_files: Vec<(&str, &[u8])> = vec![
        ("index.html", b"<html/>"),
        ("coursecraft-package.json", br#"{"standard":"web"}"#),
        ("course.json", br#"{"id":"c1"}"#),
    ];
    assert!(validate_package(PackageStandardKind::Web, &web_files).is_empty());

    let lti_bad: Vec<(&str, &[u8])> = vec![
        ("index.html", b"<html/>"),
        ("coursecraft-package.json", br#"{"standard":"lti"}"#),
        ("course.json", br#"{"id":"c1","templates":[{"id":"t1"}]}"#),
        ("imsmanifest.xml", b"<manifest/>"),
    ];
    let v = validate_package(PackageStandardKind::Lti, &lti_bad);
    assert!(v.iter().any(|x| x.rule == "PKG-UNEXPECTED-MANIFEST"));
    assert!(v.iter().any(|x| x.rule == "PKG-TEMPLATES-NOT-STRIPPED"));
}

#[test]
fn m55b_b07_strict_lms_accepts_encoded_scorm_package_with_literal_zip_entries() {
    let media_video = "media/my video #2 (final).mp4";
    let media_pct = "media/100%done.png";
    let media_utf8 = "media/café.png";

    for (std_kind, make_xml, pkg_json) in [
        (
            PackageStandardKind::Scorm12,
            manifest_scorm12 as fn(&ManifestSpec) -> Result<String, coursecraft_scorm::ScormError>,
            br#"{"standard":"scorm12"}"#.as_slice(),
        ),
        (
            PackageStandardKind::Scorm2004,
            manifest_scorm2004
                as fn(&ManifestSpec) -> Result<String, coursecraft_scorm::ScormError>,
            br#"{"standard":"scorm2004"}"#.as_slice(),
        ),
    ] {
        let spec = ManifestSpec {
            identifier: "coursecraft.encoded".to_owned(),
            title: "Encoded".to_owned(),
            launch: "index.html".to_owned(),
            files: vec![
                "index.html".to_owned(),
                "coursecraft-package.json".to_owned(),
                media_video.to_owned(),
                media_pct.to_owned(),
                media_utf8.to_owned(),
            ],
            mastery_score: Some(80),
        };
        let xml = make_xml(&spec).expect("scorm xml");
        assert!(xml.contains("media/my%20video%20%232%20%28final%29.mp4"));
        assert!(xml.contains("media/100%25done.png"));
        assert!(xml.contains("media/caf%C3%A9.png"));

        let files: Vec<(&str, &[u8])> = vec![
            ("index.html", b"<html/>"),
            ("coursecraft-package.json", pkg_json),
            (media_video, b"vid"),
            (media_pct, b"png"),
            (media_utf8, b"png"),
            ("imsmanifest.xml", xml.as_bytes()),
        ];
        let v = validate_package(std_kind, &files);
        assert!(v.is_empty(), "expected 0 violations, got: {v:?}");
    }

    // Also verify encoded launch href.
    let launch_spec = ManifestSpec {
        identifier: "coursecraft.encoded_launch".to_owned(),
        title: "Encoded Launch".to_owned(),
        launch: "start page #1.html".to_owned(),
        files: vec!["start page #1.html".to_owned()],
        mastery_score: None,
    };
    let xml_12 = manifest_scorm12(&launch_spec).expect("scorm12 launch xml");
    let pkg_files = ["start page #1.html", "imsmanifest.xml"];
    let v_12 = validate_scorm12_manifest(&xml_12, Some(&pkg_files));
    assert!(v_12.is_empty(), "expected 0 violations, got: {v_12:?}");

    let xml_2004 = manifest_scorm2004(&launch_spec).expect("scorm2004 launch xml");
    let v_2004 = validate_scorm2004_manifest(&xml_2004, Some(&pkg_files));
    assert!(v_2004.is_empty(), "expected 0 violations, got: {v_2004:?}");
}

#[test]
fn m55b_b07_strict_lms_rejects_unencoded_malformed_traversal_and_encoded_self_listing() {
    let base_spec = ManifestSpec {
        identifier: "coursecraft.hello".to_owned(),
        title: "Hello".to_owned(),
        launch: "index.html".to_owned(),
        files: vec!["index.html".to_owned(), "media/video.mp4".to_owned()],
        mastery_score: None,
    };
    let base_xml = manifest_scorm12(&base_spec).expect("base xml");

    // 1. Unencoded space in <file href> (both with Some and None).
    let unencoded_xml = base_xml.replace("media/video.mp4", "media/my video.mp4");
    let pkg_files = ["index.html", "media/my video.mp4", "imsmanifest.xml"];
    assert!(
        validate_scorm12_manifest(&unencoded_xml, Some(&pkg_files))
            .iter()
            .any(|v| v.rule == "MANIFEST-FILE-HREF")
    );
    assert!(
        validate_scorm12_manifest(&unencoded_xml, None)
            .iter()
            .any(|v| v.rule == "MANIFEST-FILE-HREF")
    );

    // 2. Malformed %ZZ and trailing % in <file href> and <resource href>.
    for bad in ["media/%ZZ.mp4", "media/bad%"] {
        let bad_file_xml = base_xml.replace("media/video.mp4", bad);
        assert!(
            validate_scorm12_manifest(&bad_file_xml, None)
                .iter()
                .any(|v| v.rule == "MANIFEST-FILE-HREF"),
            "expected MANIFEST-FILE-HREF for {bad}"
        );
        let bad_res_xml = base_xml.replace("href=\"index.html\"", &format!("href=\"{bad}\""));
        assert!(
            validate_scorm12_manifest(&bad_res_xml, None)
                .iter()
                .any(|v| v.rule == "MANIFEST-RESOURCE-HREF"),
            "expected MANIFEST-RESOURCE-HREF for {bad}"
        );
    }

    // 3. Invalid UTF-8 escape %FF in <file href>.
    let bad_utf8_xml = base_xml.replace("media/video.mp4", "media/%FF.mp4");
    assert!(
        validate_scorm12_manifest(&bad_utf8_xml, None)
            .iter()
            .any(|v| v.rule == "MANIFEST-FILE-HREF")
    );

    // 4. %2F and %2e%2e traversal in <resource href> and <file href>.
    for traversal in [
        "media%2Fvideo.mp4",
        "media%2F..%2Fsecret.mp4",
        "media/%2e%2e/secret.mp4",
    ] {
        let bad_file_xml = base_xml.replace("media/video.mp4", traversal);
        assert!(
            validate_scorm12_manifest(&bad_file_xml, None)
                .iter()
                .any(|v| v.rule == "MANIFEST-FILE-HREF"),
            "expected MANIFEST-FILE-HREF for {traversal}"
        );
        let bad_res_xml = base_xml.replace("href=\"index.html\"", &format!("href=\"{traversal}\""));
        assert!(
            validate_scorm12_manifest(&bad_res_xml, None)
                .iter()
                .any(|v| v.rule == "MANIFEST-RESOURCE-HREF"),
            "expected MANIFEST-RESOURCE-HREF for {traversal}"
        );
    }

    // 5. %69msmanifest.xml self-listing (MANIFEST-SELF-LISTED).
    let self_listed_xml = base_xml.replace("media/video.mp4", "%69msmanifest.xml");
    let pkg_self = ["index.html", "imsmanifest.xml"];
    assert!(
        validate_scorm12_manifest(&self_listed_xml, Some(&pkg_self))
            .iter()
            .any(|v| v.rule == "MANIFEST-SELF-LISTED")
    );
}
