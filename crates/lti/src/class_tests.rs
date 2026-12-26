//! Deep Linking, class lists and waiting grades.

use serde_json::{Value, json};

use crate::{
    CourseLink, DeepLinkRequest, GradeReport, GradeStatus, LtiError, MAX_PAUSE_SECS, MAX_TRIES,
    Message, ToolConfig, ToolSigningKey, deep_link_response, grade_payload, is_https_url,
    is_instructor, jwt, next_class_page, parse_class_page, retry_pause_secs, tool_jwks,
    validate_id_token, validate_message,
};

const TEST_KEY: &[u8] = include_bytes!("../tests/fixtures/test_key.pk8");
const NOW: i64 = 1_999_999_100;
const NONCE: &str = "nonce-1";
const INSTRUCTOR: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor";
const LEARNER: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner";
const SETTINGS: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/deep_linking_settings";
const SERVICE: &str = "https://purl.imsglobal.org/spec/lti-nrps/claim/namesroleservice";
const CLASS_URL: &str = "https://platform.example/class/7?limit=50";

fn cfg() -> ToolConfig {
    ToolConfig {
        issuer: "https://platform.example".into(),
        client_id: "client-1".into(),
        deployment_id: "deployment-1".into(),
        auth_login_url: "https://platform.example/auth".into(),
        auth_token_url: "https://platform.example/token".into(),
        jwks_url: "https://platform.example/jwks".into(),
        tool_url: "https://tool.example".into(),
        private_key_pkcs8: TEST_KEY.to_vec(),
        key_id: "tool-key".into(),
    }
}

fn claims(message_type: &str) -> Value {
    json!({
        "iss": "https://platform.example",
        "aud": "client-1",
        "sub": "user-1",
        "exp": 2_000_000_000_i64,
        "iat": 1_999_999_000_i64,
        "nonce": NONCE,
        "https://purl.imsglobal.org/spec/lti/claim/message_type": message_type,
        "https://purl.imsglobal.org/spec/lti/claim/version": "1.3.0",
        "https://purl.imsglobal.org/spec/lti/claim/deployment_id": "deployment-1",
        "https://purl.imsglobal.org/spec/lti/claim/context": {"id": "context-1"},
        "https://purl.imsglobal.org/spec/lti/claim/roles": [INSTRUCTOR],
    })
}

fn deep_link_claims() -> Value {
    let mut claims = claims("LtiDeepLinkingRequest");
    claims[SETTINGS] = json!({
        "deep_link_return_url": "https://platform.example/return?id=1",
        "accept_types": ["link", "ltiResourceLink"],
        "accept_presentation_document_targets": ["iframe"],
        "data": "opaque <data>",
    });
    claims
}

fn validate_with_key(claims: &Value, kid: &str) -> Result<Message, LtiError> {
    let cfg = cfg();
    let header = json!({"alg": "RS256", "typ": "JWT", "kid": kid});
    let token = jwt::sign_rs256(TEST_KEY, &header, claims).expect("signed");
    let jwks = tool_jwks(&cfg).expect("jwks");
    validate_message(&cfg, &token, &jwks, NONCE, NOW)
}

fn validate(claims: &Value) -> Result<Message, LtiError> {
    validate_with_key(claims, "tool-key")
}

fn deep_link_request() -> DeepLinkRequest {
    match validate(&deep_link_claims()).expect("message") {
        Message::DeepLinking(request) => request,
        Message::ResourceLink(_) => panic!("not a launch"),
    }
}

#[test]
fn a_deep_linking_request_is_read_from_the_signed_token() {
    let request = deep_link_request();
    assert_eq!(request.return_url, "https://platform.example/return?id=1");
    assert_eq!(request.data.as_deref(), Some("opaque <data>"));
    assert_eq!(request.context_id.as_deref(), Some("context-1"));
    assert!(request.accepts_links);
    assert!(request.accepts_line_item);
    assert!(is_instructor(&request.roles));
}

#[test]
fn a_deep_linking_request_passes_every_check_of_a_launch() {
    let changes: [(&str, &str, Value); 8] = [
        ("issuer", "iss", json!("https://evil.example")),
        ("audience", "aud", json!("other")),
        ("nonce", "nonce", json!("other")),
        ("expiry", "exp", json!(NOW)),
        ("issued in the future", "iat", json!(NOW + 301)),
        (
            "deployment",
            "https://purl.imsglobal.org/spec/lti/claim/deployment_id",
            json!("other"),
        ),
        (
            "version",
            "https://purl.imsglobal.org/spec/lti/claim/version",
            json!("1.1"),
        ),
        (
            "roles",
            "https://purl.imsglobal.org/spec/lti/claim/roles",
            json!("Instructor"),
        ),
    ];
    for (label, claim, value) in changes {
        let mut claims = deep_link_claims();
        claims[claim] = value;
        assert!(
            matches!(validate(&claims), Err(LtiError::InvalidToken(_))),
            "{label}"
        );
    }
    assert!(matches!(
        validate_with_key(&deep_link_claims(), "other-key"),
        Err(LtiError::UnknownKeyId(_))
    ));

    let cfg = cfg();
    let header = json!({"alg": "RS256", "kid": "tool-key"});
    let token = jwt::sign_rs256(TEST_KEY, &header, &deep_link_claims()).expect("signed");
    let (head, _, signature) = jwt::split_jwt(&token).expect("parts");
    let mut changed = deep_link_claims();
    changed[SETTINGS]["deep_link_return_url"] = json!("https://evil.example/");
    let payload = jwt::base64url_encode(changed.to_string().as_bytes());
    let forged = format!("{head}.{payload}.{signature}");
    let jwks = tool_jwks(&cfg).expect("jwks");
    assert!(validate_message(&cfg, &forged, &jwks, NONCE, NOW).is_err());
}

#[test]
fn a_deep_linking_request_is_not_a_launch() {
    let cfg = cfg();
    let header = json!({"alg": "RS256", "kid": "tool-key"});
    let token = jwt::sign_rs256(TEST_KEY, &header, &deep_link_claims()).expect("signed");
    let jwks = tool_jwks(&cfg).expect("jwks");
    assert!(validate_id_token(&cfg, &token, &jwks, NONCE, NOW).is_err());
    assert!(validate(&claims("LtiSubmissionReviewRequest")).is_err());
}

#[test]
fn a_return_address_must_use_https() {
    for bad in [
        "http://platform.example/return",
        "http://127.0.0.1/return",
        "javascript:alert(1)",
        "//platform.example/return",
        "",
    ] {
        let mut claims = deep_link_claims();
        claims[SETTINGS]["deep_link_return_url"] = json!(bad);
        assert!(validate(&claims).is_err(), "{bad}");
    }
    let mut claims = deep_link_claims();
    claims[SETTINGS] = json!(null);
    assert!(validate(&claims).is_err());
}

#[test]
fn https_addresses_are_checked_strictly() {
    assert!(is_https_url("https://a.example/x?y=1"));
    assert!(is_https_url("HTTPS://a.example:8443"));
    for bad in [
        "https://",
        "https:///x",
        "https://:443/x",
        "https://user@a.example/",
        "https://a.example\\@b.example/",
        "https://a.example/x y",
        "https://a.example/\n",
        "ftp://a.example/",
    ] {
        assert!(!is_https_url(bad), "{bad:?}");
    }
    assert!(!is_https_url(&format!(
        "https://a.example/{}",
        "x".repeat(5000)
    )));
}

#[test]
fn the_answer_names_one_course_and_returns_the_data() {
    let cfg = cfg();
    let key = ToolSigningKey::from_pkcs8(TEST_KEY).expect("key");
    let link = CourseLink {
        title: "Fire safety".into(),
        url: "https://tool.example/course-fire/index.html".into(),
        graded_as: Some("course-fire".into()),
    };
    let mut request = deep_link_request();
    let read = |request: &DeepLinkRequest| -> Value {
        let token = deep_link_response(&cfg, &key, request, &link, NOW, "n-2").expect("answer");
        let (_, payload, _) = jwt::split_jwt(&token).expect("parts");
        serde_json::from_slice(&jwt::base64url_decode(payload).expect("base64")).expect("json")
    };
    let answer = read(&request);
    assert_eq!(answer["iss"], "client-1");
    assert_eq!(answer["aud"], "https://platform.example");
    assert_eq!(answer["nonce"], "n-2");
    assert_eq!(answer["exp"], NOW + 300);
    assert_eq!(
        answer["https://purl.imsglobal.org/spec/lti/claim/message_type"],
        "LtiDeepLinkingResponse"
    );
    assert_eq!(
        answer["https://purl.imsglobal.org/spec/lti/claim/deployment_id"],
        "deployment-1"
    );
    assert_eq!(
        answer["https://purl.imsglobal.org/spec/lti-dl/claim/data"],
        "opaque <data>"
    );
    let items = &answer["https://purl.imsglobal.org/spec/lti-dl/claim/content_items"];
    assert_eq!(items.as_array().map(Vec::len), Some(1));
    assert_eq!(items[0]["type"], "ltiResourceLink");
    assert_eq!(items[0]["title"], "Fire safety");
    assert_eq!(items[0]["url"], link.url.as_str());
    assert_eq!(items[0]["lineItem"]["scoreMaximum"], 100);

    request.accepts_line_item = false;
    request.data = None;
    let plain = read(&request);
    let items = &plain["https://purl.imsglobal.org/spec/lti-dl/claim/content_items"];
    assert!(items[0].get("lineItem").is_none());
    assert!(
        plain
            .get("https://purl.imsglobal.org/spec/lti-dl/claim/data")
            .is_none()
    );

    request.accepts_links = false;
    assert!(deep_link_response(&cfg, &key, &request, &link, NOW, "n-3").is_err());
}

#[test]
fn only_an_instructor_of_this_context_is_an_instructor() {
    let is = |role: &str| is_instructor(&[role.to_string()]);
    assert!(is(INSTRUCTOR));
    assert!(is("Instructor"));
    assert!(!is(LEARNER));
    assert!(!is(
        "http://purl.imsglobal.org/vocab/lis/v2/institution/person#Instructor"
    ));
    assert!(!is(
        "http://purl.imsglobal.org/vocab/lis/v2/membership/Instructor#TeachingAssistant"
    ));
    assert!(!is_instructor(&[]));
}

#[test]
fn a_launch_keeps_an_https_class_list_address_only() {
    let mut claims = claims("LtiResourceLinkRequest");
    claims["https://purl.imsglobal.org/spec/lti/claim/resource_link"] = json!({"id": "link-1"});
    claims["https://purl.imsglobal.org/spec/lti/claim/target_link_uri"] =
        json!("https://tool.example/course-fire/index.html");
    for (url, kept) in [
        (CLASS_URL, true),
        ("http://platform.example/class/7", false),
        ("file:///etc/passwd", false),
    ] {
        claims[SERVICE] = json!({"context_memberships_url": url, "service_versions": ["2.0"]});
        let Ok(Message::ResourceLink(resource)) = validate(&claims) else {
            panic!("launch refused for {url}");
        };
        assert_eq!(resource.class_list_url.is_some(), kept, "{url}");
        assert_eq!(
            resource.target_link_uri,
            "https://tool.example/course-fire/index.html"
        );
    }
}

#[test]
fn a_class_page_is_read_and_another_context_is_refused() {
    let page = json!({
        "id": CLASS_URL,
        "context": {"id": "context-1"},
        "members": [
            {"user_id": "u1", "name": "Ada", "roles": [LEARNER]},
            {"user_id": "u2", "given_name": "Alan", "family_name": "T", "roles": ["Learner"]},
            {"user_id": "u3", "roles": ["Learner"], "status": "Inactive"},
            {"user_id": "u4", "name": "Grace", "roles": ["Instructor"], "status": "Active"},
            {"name": "No id", "roles": ["Learner"]},
        ]
    });
    let bytes = page.to_string().into_bytes();
    let members =
        parse_class_page(&bytes, "context-1").unwrap_or_else(|error| panic!("class page: {error}"));
    let read: Vec<(&str, Option<&str>, bool)> = members
        .iter()
        .map(|m| (m.user_id.as_str(), m.name.as_deref(), m.active_learner))
        .collect();
    assert_eq!(
        read,
        [
            ("u1", Some("Ada"), true),
            ("u2", Some("Alan T"), true),
            ("u3", None, false),
            ("u4", Some("Grace"), false),
        ]
    );
    assert!(parse_class_page(&bytes, "context-2").is_err());
    assert!(parse_class_page(br#"{"members":[]}"#, "context-1").is_err());
    assert!(parse_class_page(br#"{"context":{"id":"context-1"}}"#, "context-1").is_err());
    assert!(parse_class_page(b"<html>", "context-1").is_err());
}

#[test]
fn the_next_page_must_be_at_the_signed_address() {
    let next = |header: &str| next_class_page(header, CLASS_URL);
    assert_eq!(
        next(
            r#"<https://platform.example/class/7?a=1,2>; rel="prev", <https://platform.example/class/7?page=2>; rel="next""#
        ),
        Ok(Some("https://platform.example/class/7?page=2".into()))
    );
    assert_eq!(
        next("<https://platform.example/class/7?page=3>;rel=next"),
        Ok(Some("https://platform.example/class/7?page=3".into()))
    );
    assert_eq!(next(""), Ok(None));
    assert_eq!(
        next(r#"<https://evil.example/>; rel="differences""#),
        Ok(None)
    );
    assert_eq!(next("<https://broken"), Ok(None));
    for bad in [
        "https://evil.example/class/7?page=2",
        "http://platform.example/class/7?page=2",
        "https://platform.example/class/8",
        "https://platform.example/class/7?page=2#x",
        "/class/7?page=2",
    ] {
        assert!(next(&format!("<{bad}>; rel=\"next\"")).is_err(), "{bad}");
    }
}

#[test]
fn the_best_of_two_results_wins() {
    let report = |percent, status| GradeReport { percent, status };
    let failed = report(Some(40), GradeStatus::Failed);
    let passed = report(Some(80), GradeStatus::Passed);
    let done = report(None, GradeStatus::Completed);
    assert!(failed.best(passed) == passed);
    assert!(passed.best(failed) == passed);
    assert!(failed.best(done) == report(Some(40), GradeStatus::Completed));
    assert!(done.best(done) == done);
}

#[test]
fn a_grade_payload_says_how_far_the_learner_got() {
    let read = |status, percent| -> Value {
        let text = grade_payload(
            "u1",
            GradeReport { percent, status },
            "2026-01-01T00:00:00Z",
        )
        .expect("payload");
        serde_json::from_str(&text).expect("json")
    };
    let open = read(GradeStatus::Incomplete, None);
    assert_eq!(open["activityProgress"], "InProgress");
    assert_eq!(open["gradingProgress"], "Pending");
    assert!(open.get("scoreGiven").is_none());
    let passed = read(GradeStatus::Passed, Some(90));
    assert_eq!(passed["scoreGiven"], 90);
    assert_eq!(passed["comment"], "passed");
    for (percent, status) in [
        (Some(101), GradeStatus::Passed),
        (None, GradeStatus::Started),
    ] {
        assert!(grade_payload("u1", GradeReport { percent, status }, "t").is_err());
    }
    assert!(GradeStatus::from_report("started").is_none());
}

#[test]
fn pauses_grow_to_a_limit_and_then_stop() {
    assert_eq!(retry_pause_secs(1), Some(30));
    assert_eq!(retry_pause_secs(2), Some(60));
    let mut last = 0;
    for tries in 1..MAX_TRIES {
        let pause = retry_pause_secs(tries).expect("still trying");
        assert!(pause >= last && pause <= MAX_PAUSE_SECS);
        last = pause;
    }
    assert_eq!(last, MAX_PAUSE_SECS);
    assert_eq!(retry_pause_secs(MAX_TRIES), None);
    assert_eq!(retry_pause_secs(u32::MAX), None);
}
