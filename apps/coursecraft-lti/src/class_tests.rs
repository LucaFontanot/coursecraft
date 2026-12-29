//! Picking a course, the class list, and grades that survive an outage,
//! against the strict platform.

use std::collections::BTreeMap;
use std::fs::TryLockError;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use coursecraft_lti::{GradeReport, GradeStatus, MAX_PAUSE_SECS, MAX_TRIES};
use serde_json::{Value, json};

use crate::courses::{NoCourse, ServedCourse, course_for_target};
use crate::pages::escape;
use crate::sending::send_due;
use crate::server::{Server, Serving, iso_from_unix_ms};
use crate::state::{HandIn, NotTaken, OpenError, Postponed, StateStore, WaitingGrade, class_key};
use crate::strict_platform::StrictLtiPlatform;
use crate::tests::{
    SCORE_SCOPE_URI, TestServer, do_launch, encode, oidc_login, request, set_cookie_starting_with,
    strict_tool_config, temp_course_dir, unix_now,
};
use crate::{Config, state_or_memory};

const TOOL: &str = "https://tool.example";
const LMS: &str = "https://lms.example";
const LEARNER: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner";
const INSTRUCTOR: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor";
const ROLES: &str = "https://purl.imsglobal.org/spec/lti/claim/roles";
const CONTEXT: &str = "https://purl.imsglobal.org/spec/lti/claim/context";
const SERVICE: &str = "https://purl.imsglobal.org/spec/lti-nrps/claim/namesroleservice";

type Headers = BTreeMap<String, String>;

fn courses() -> Vec<ServedCourse> {
    let course = |id: &str, title: &str| {
        let dir = temp_course_dir();
        std::fs::write(dir.join("index.html"), format!("<html>{id}</html>")).expect("index");
        ServedCourse::listed(id, Some(title), dir).expect("course")
    };
    vec![
        course("fire", "Fire <safety>"),
        course("first-aid", "First aid"),
    ]
}

fn start(platform: &StrictLtiPlatform, state: StateStore) -> TestServer {
    start_with(platform, state, TOOL, false)
}

/// A server where instructors see the class list first.
fn start_class_first(platform: &StrictLtiPlatform) -> TestServer {
    start_with(platform, StateStore::memory(), TOOL, true)
}

fn start_with(
    platform: &StrictLtiPlatform,
    state: StateStore,
    tool_url: &str,
    class_list_first: bool,
) -> TestServer {
    start_serving(platform, courses(), state, tool_url, class_list_first)
}

fn start_serving(
    platform: &StrictLtiPlatform,
    courses: Vec<ServedCourse>,
    state: StateStore,
    tool_url: &str,
    class_list_first: bool,
) -> TestServer {
    let serving = Serving {
        courses,
        state,
        class_list_first,
    };
    let server = Server::bind_with(
        strict_tool_config(platform, tool_url),
        serving,
        "127.0.0.1:0",
    )
    .expect("bind");
    let addr = server.local_addr().expect("addr");
    let shared = server.shared();
    shared.set_platform_alias(LMS, &format!("http://{}", platform.addr()));
    std::thread::spawn(move || {
        let _ = server.run();
    });
    platform.set_tool_jwks_url(format!("http://{addr}/.well-known/jwks.json"));
    TestServer { addr, shared }
}

fn start_platform() -> StrictLtiPlatform {
    let platform = StrictLtiPlatform::start("client-1").expect("platform");
    platform.set_issuer(LMS);
    platform
}

/// Launch `target` with claims changed by `change`.
fn launch(
    server: &TestServer,
    platform: &StrictLtiPlatform,
    target: &str,
    change: impl Fn(&mut Value),
) -> (u16, Headers, String) {
    let (state, nonce, cookie) = oidc_login(server, platform, target);
    let lineitem = platform.lineitem_url("1");
    let mut claims = platform.default_claims(
        &nonce,
        unix_now(),
        target,
        Some(&lineitem),
        &[SCORE_SCOPE_URI],
    );
    change(&mut claims);
    let token = platform.sign_id_token(&claims).expect("sign");
    let (status, headers, body) = do_launch(server, &state, &cookie, &token);
    (status, headers, String::from_utf8_lossy(&body).to_string())
}

fn launch_teacher(server: &TestServer, platform: &StrictLtiPlatform, context: &str) -> String {
    let (status, headers, body) = launch(
        server,
        platform,
        "https://tool.example/course-fire/index.html",
        |claims| {
            claims["sub"] = json!("teacher-1");
            claims["name"] = json!("Tess Teacher");
            claims[ROLES] = json!([INSTRUCTOR]);
            claims[CONTEXT] = json!({"id": context});
            claims[SERVICE] = json!({
                "context_memberships_url": format!("{LMS}/nrps/{context}/memberships"),
                "service_versions": ["2.0"],
            });
        },
    );
    assert_eq!(status, 302, "{body}");
    assert_eq!(
        headers.get("location").map(String::as_str),
        Some("/lti/class?course=course-fire")
    );
    cookie(&headers, "cc_lti-fire=")
}

fn cookie(headers: &Headers, prefix: &str) -> String {
    set_cookie_starting_with(headers, prefix)
        .and_then(|line| line.split(';').next().map(str::to_string))
        .expect("session cookie")
}

fn launch_learner(server: &TestServer, platform: &StrictLtiPlatform, user: &str) -> String {
    let (status, headers, body) = launch(
        server,
        platform,
        "https://tool.example/course-fire/index.html",
        |claims| claims["sub"] = json!(user),
    );
    assert_eq!(status, 302, "{body}");
    cookie(&headers, "cc_lti-fire=")
}

fn post_score(server: &TestServer, cookie: &str, referer: Option<&str>, body: &str) -> u16 {
    post_score_text(server, cookie, referer, body).0
}

/// The status and the text the player gets.
fn post_score_text(
    server: &TestServer,
    cookie: &str,
    referer: Option<&str>,
    body: &str,
) -> (u16, String) {
    let mut headers = vec![
        ("Cookie", cookie),
        ("Content-Type", "application/json"),
        ("Origin", TOOL),
    ];
    if let Some(referer) = referer {
        headers.push(("Referer", referer));
    }
    let (status, _, text) = request(server.addr, "POST", "/lti/score", &headers, body);
    (status, String::from_utf8_lossy(&text).to_string())
}

fn class_html(server: &TestServer, cookie: &str) -> (u16, String) {
    let (status, _, body) = request(
        server.addr,
        "GET",
        "/lti/class?course=course-fire",
        &[("Cookie", cookie)],
        "",
    );
    (status, String::from_utf8_lossy(&body).to_string())
}

fn learner(id: &str, name: &str) -> Value {
    json!({"user_id": id, "name": name, "roles": [LEARNER], "status": "Active"})
}

fn start_deep_link(
    server: &TestServer,
    platform: &StrictLtiPlatform,
    change: impl Fn(&mut Value),
) -> (u16, String) {
    let (state, nonce, cookie) = oidc_login(server, platform, TOOL);
    let mut claims =
        platform.deep_link_claims(&nonce, unix_now(), "https://lms.example/back?a=1&b=2");
    change(&mut claims);
    let token = platform.sign_id_token(&claims).expect("sign");
    let (status, _, body) = do_launch(server, &state, &cookie, &token);
    (status, String::from_utf8_lossy(&body).to_string())
}

/// The value of the hidden field `name` in a page.
fn field(html: &str, name: &str) -> String {
    html.split_once(&format!("name=\"{name}\" value=\""))
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(value, _)| value.to_string())
        .unwrap_or_else(|| panic!("no field {name}"))
}

fn pick(server: &TestServer, origin: &str, pick: &str, course: &str) -> (u16, String) {
    let body = format!("pick={}&course={}", encode(pick), encode(course));
    let (status, _, page) = request(
        server.addr,
        "POST",
        "/lti/pick",
        &[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Origin", origin),
        ],
        &body,
    );
    (status, String::from_utf8_lossy(&page).to_string())
}

#[test]
fn an_instructor_picks_a_course_and_the_platform_takes_the_answer() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    let (status, html) = start_deep_link(&server, &platform, |_| {});
    assert_eq!(status, 200, "{html}");
    assert!(html.contains("Fire &lt;safety&gt;"), "{html}");
    assert!(!html.contains("Fire <safety>"));
    assert!(html.contains("First aid"));

    let token = field(&html, "pick");
    assert_eq!(
        pick(&server, "https://evil.example", &token, "course-fire").0,
        403
    );
    assert_eq!(pick(&server, TOOL, &token, "course-other").0, 400);
    let (status, page) = pick(&server, TOOL, &token, "course-fire");
    assert_eq!(status, 200, "{page}");
    assert!(page.contains("action=\"https://lms.example/back?a=1&amp;b=2\""));
    let items = platform
        .accept_deep_link_answer(&field(&page, "JWT"))
        .expect("the platform takes the answer");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["title"], "Fire <safety>");
    assert_eq!(
        items[0]["url"],
        "https://tool.example/course-fire/index.html"
    );

    // The choice is single use.
    assert_eq!(pick(&server, TOOL, &token, "course-fire").0, 400);
}

#[test]
fn only_a_checked_instructor_request_opens_the_picker() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    let settings = "https://purl.imsglobal.org/spec/lti-dl/claim/deep_linking_settings";
    let (status, html) = start_deep_link(&server, &platform, |claims| {
        claims[ROLES] = json!([LEARNER]);
    });
    assert_eq!(status, 403);
    assert!(!html.contains("First aid"));
    let changes: [(&str, Value); 5] = [
        ("iss", json!("https://evil.example")),
        ("aud", json!("other")),
        ("nonce", json!("other")),
        ("exp", json!(1)),
        (
            "https://purl.imsglobal.org/spec/lti/claim/deployment_id",
            json!("other"),
        ),
    ];
    for (claim, value) in changes {
        let (status, _) = start_deep_link(&server, &platform, |claims| {
            claims[claim] = value.clone();
        });
        assert_eq!(status, 400, "{claim}");
    }
    let (status, _) = start_deep_link(&server, &platform, |claims| {
        claims[settings]["deep_link_return_url"] = json!("http://lms.example/back");
    });
    assert_eq!(status, 400, "http return address");
    let (status, _) = start_deep_link(&server, &platform, |claims| {
        claims[settings]["accept_types"] = json!(["file"]);
    });
    assert_eq!(status, 400, "no course links");
}

#[test]
fn a_launch_opens_the_course_in_its_signed_target() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    let aid = "https://tool.example/course-first-aid/index.html";
    let (status, headers, _) = launch(&server, &platform, aid, |_| {});
    assert_eq!(status, 302);
    assert_eq!(
        headers["location"],
        "/course-first-aid/index.html?name=Ada%20Lovelace"
    );
    for gone in ["course-gone", "course"] {
        let target = format!("https://tool.example/{gone}/index.html");
        let (status, headers, _) = launch(&server, &platform, &target, |_| {});
        assert_eq!(status, 404, "{gone}");
        assert!(set_cookie_starting_with(&headers, "cc_lti-").is_none());
    }

    let get = |path: &str| {
        let (status, _, body) = request(server.addr, "GET", path, &[], "");
        (status, String::from_utf8_lossy(&body).to_string())
    };
    assert_eq!(
        get("/course-fire/index.html"),
        (200, "<html>fire</html>".to_string())
    );
    assert_eq!(get("/course-gone/index.html").0, 404);
    assert_eq!(get("/course-fire/../course-first-aid/index.html").0, 404);
}

#[test]
fn a_launch_that_names_no_course_is_never_a_guess() {
    let platform = start_platform();
    let place = |served: Vec<ServedCourse>, role: &str| {
        let server = start_serving(&platform, served, StateStore::memory(), TOOL, false);
        let (status, headers, body) = launch(&server, &platform, TOOL, |claims| {
            claims[ROLES] = json!([role]);
        });
        let session = set_cookie_starting_with(&headers, "cc_lti")
            .is_some_and(|line| !line.starts_with("cc_lti_state="));
        assert_eq!(session, status == 302);
        (status, headers.get("location").cloned(), body)
    };
    let fire = "/course-fire/index.html?name=Ada%20Lovelace";
    let one = vec![courses().remove(0)];
    let (status, location, _) = place(one, LEARNER);
    assert_eq!((status, location.as_deref()), (302, Some(fire)));

    let mut with_course_dir = courses();
    with_course_dir.insert(0, ServedCourse::single(temp_course_dir()));
    let (status, location, _) = place(with_course_dir, LEARNER);
    let old = "/course/index.html?name=Ada%20Lovelace";
    assert_eq!((status, location.as_deref()), (302, Some(old)));

    let (status, _, html) = place(courses(), LEARNER);
    assert_eq!(status, 404);
    assert!(html.contains("Ask your instructor"), "{html}");
    let (status, _, html) = place(courses(), INSTRUCTOR);
    assert_eq!(status, 404);
    assert!(html.contains("pick the course"), "{html}");
}

#[test]
fn two_open_courses_keep_their_own_launches() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    let fire = launch_learner(&server, &platform, "user-fire");
    let (_, headers, _) = launch(
        &server,
        &platform,
        "https://tool.example/course-first-aid/index.html",
        |claims| claims["sub"] = json!("user-aid"),
    );
    let both = format!("{fire}; {}", cookie(&headers, "cc_lti-first-aid="));
    let passed = r#"{"percent":80,"status":"passed"}"#;
    let from = |course: &str| format!("https://tool.example/{course}/index.html?name=Ada");
    assert_eq!(
        post_score(&server, &both, Some(&from("course-first-aid")), passed),
        204
    );
    assert_eq!(
        post_score(&server, &both, Some(&from("course-fire")), passed),
        204
    );
    // With no referrer the server does not guess between the two.
    assert_eq!(post_score(&server, &both, None, passed), 401);
    assert_eq!(post_score(&server, &fire, None, passed), 204);
    let users: Vec<Value> = platform
        .scores()
        .iter()
        .map(|score| score.payload["userId"].clone())
        .collect();
    assert_eq!(
        users,
        [json!("user-aid"), json!("user-fire"), json!("user-fire")]
    );
}

#[test]
fn an_instructor_sees_who_started_finished_and_the_score() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    platform.set_class(
        "context-1",
        vec![
            learner("u-done", "Ada <Ace>"),
            learner("u-open", "Bo"),
            learner("u-none", "Cy"),
            json!({"user_id": "u-left", "name": "Gone", "roles": [LEARNER], "status": "Inactive"}),
            json!({"user_id": "teacher-1", "name": "Tess", "roles": [INSTRUCTOR]}),
        ],
    );
    let done = launch_learner(&server, &platform, "u-done");
    launch_learner(&server, &platform, "u-open");
    let body = r#"{"percent":85,"status":"passed"}"#;
    assert_eq!(post_score(&server, &done, None, body), 204);

    let teacher = launch_teacher(&server, &platform, "context-1");
    let (status, html) = class_html(&server, &teacher);
    assert_eq!(status, 200, "{html}");
    assert!(html.contains("<td>Ada &lt;Ace&gt;</td><td>Finished, passed</td><td>85%</td>"));
    assert!(html.contains("<td>Bo</td><td>In progress</td><td>-</td>"));
    assert!(html.contains("<td>Cy</td><td>Not started</td><td>-</td>"));
    assert!(html.contains("Learners: 3. Finished: 1. Not started: 1."));
    assert!(!html.contains("Gone"));
    assert!(html.contains("/course-fire/index.html?name=Tess%20Teacher"));
    assert_eq!(platform.class_requests_count(), 3);
    assert!(
        platform.violations().is_empty(),
        "{:?}",
        platform.violations()
    );
}

#[test]
fn a_learner_never_sees_the_class_list() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    platform.set_class("context-1", vec![learner("u1", "Secret Name")]);
    let (status, headers, _) = launch(
        &server,
        &platform,
        "https://tool.example/course-fire/index.html",
        |claims| {
            claims[ROLES] = json!([
                LEARNER,
                "http://purl.imsglobal.org/vocab/lis/v2/institution/person#Instructor"
            ]);
            claims[SERVICE] = json!({
                "context_memberships_url": format!("{LMS}/nrps/context-1/memberships"),
            });
        },
    );
    assert_eq!(status, 302);
    assert!(headers["location"].starts_with("/course-fire/"));
    let (status, html) = class_html(&server, &cookie(&headers, "cc_lti-fire="));
    assert_eq!(status, 403);
    assert!(!html.contains("Secret"));
    assert_eq!(class_html(&server, "cc_lti-fire=unknown").0, 401);
    assert_eq!(platform.class_requests_count(), 0);
}

#[test]
fn a_class_list_never_crosses_contexts() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    let done = launch_learner(&server, &platform, "u1");
    let body = r#"{"percent":85,"status":"passed"}"#;
    assert_eq!(post_score(&server, &done, None, body), 204);

    // The same person in another class: the result of the first class stays there.
    platform.set_class("context-2", vec![learner("u1", "Ada")]);
    let teacher = launch_teacher(&server, &platform, "context-2");
    let (status, html) = class_html(&server, &teacher);
    assert_eq!(status, 200, "{html}");
    assert!(html.contains("<td>Ada</td><td>Not started</td><td>-</td>"));

    // A list of another class than the launch is refused.
    platform.set_class("context-3", vec![learner("u9", "Other Person")]);
    let (status, html) = class_html(&server, &teacher);
    assert_eq!(status, 302, "the course opens instead");
    assert!(!html.contains("Other Person"));
}

#[test]
fn a_next_page_elsewhere_gets_no_token() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    platform.set_class("context-1", vec![learner("u1", "Ada")]);
    let teacher = launch_teacher(&server, &platform, "context-1");
    for next in [
        "https://evil.example/nrps/context-1/memberships",
        "https://lms.example/nrps/context-9/memberships",
    ] {
        platform.set_next_class_page(next);
        let before = platform.class_requests_count();
        assert_eq!(class_html(&server, &teacher).0, 302, "{next}");
        assert_eq!(platform.class_requests_count(), before + 1);
    }
}

#[test]
fn an_instructor_gets_the_course_when_the_list_cannot_be_read() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    let fire = "https://tool.example/course-fire/index.html";
    let open = |url: Option<&str>| {
        let (status, headers, _) = launch(&server, &platform, fire, |claims| {
            claims[ROLES] = json!([INSTRUCTOR]);
            if let Some(url) = url {
                claims[SERVICE] = json!({"context_memberships_url": url});
            }
        });
        assert_eq!(status, 302);
        headers
    };
    for url in [
        Some("https://other.example/class"),
        Some("http://lms.example/class"),
        None,
    ] {
        let headers = open(url);
        assert!(headers["location"].starts_with("/course-fire/"), "{url:?}");
        // Asking for the page by hand does not reach an address elsewhere either.
        let cookie = cookie(&headers, "cc_lti-fire=");
        assert_eq!(class_html(&server, &cookie).0, 302, "{url:?}");
    }
    assert_eq!(platform.token_requests_count(), 0);

    // The LMS refuses the token: the class page leads to the course.
    let headers = open(Some("https://lms.example/nrps/context-1/memberships"));
    assert!(headers["location"].starts_with("/lti/class"));
    platform.refuse_tokens(true);
    let (status, answer, _) = request(
        server.addr,
        "GET",
        &headers["location"],
        &[("Cookie", &cookie(&headers, "cc_lti-fire="))],
        "",
    );
    assert_eq!(status, 302);
    assert!(answer["location"].starts_with("/course-fire/index.html"));
}

#[test]
fn an_instructor_opens_the_course_unless_the_class_list_is_asked_for() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    platform.set_class("context-1", vec![learner("u1", "Ada")]);
    let open = |target: &str, role: &str| {
        launch(&server, &platform, target, |claims| {
            claims[ROLES] = json!([role]);
            claims[SERVICE] = json!({
                "context_memberships_url": format!("{LMS}/nrps/context-1/memberships"),
            });
        })
    };
    let (_, headers, _) = open("https://tool.example/course-fire/index.html", INSTRUCTOR);
    assert!(headers["location"].starts_with("/course-fire/"));

    // The picker makes a link of its own for the class list, without a gradebook column.
    let (_, html) = start_deep_link(&server, &platform, |_| {});
    let choice = "class-list:course-first-aid";
    assert!(html.contains(choice), "{html}");
    let (status, page) = pick(&server, TOOL, &field(&html, "pick"), choice);
    assert_eq!(status, 200, "{page}");
    let items = platform
        .accept_deep_link_answer(&field(&page, "JWT"))
        .expect("the platform takes the answer");
    assert_eq!(items[0]["title"], "Class list: First aid");
    assert!(items[0].get("lineItem").is_none());
    let link = items[0]["url"].as_str().expect("url");
    let (status, headers, _) = open(link, INSTRUCTOR);
    assert_eq!(status, 302);
    assert_eq!(headers["location"], "/lti/class?course=course-first-aid");
    let (status, headers, _) = open(link, LEARNER);
    assert_eq!(status, 403);
    assert!(set_cookie_starting_with(&headers, "cc_lti-").is_none());
}

#[test]
fn the_class_page_needs_a_session_of_the_same_course() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    platform.set_class("context-1", vec![learner("u1", "Ada")]);
    let teacher = launch_teacher(&server, &platform, "context-1");
    let moved = teacher.replacen("cc_lti-fire=", "cc_lti-first-aid=", 1);
    let (status, _, _) = request(
        server.addr,
        "GET",
        "/lti/class?course=course-first-aid",
        &[("Cookie", &moved)],
        "",
    );
    assert_eq!(status, 401);
    assert_eq!(platform.class_requests_count(), 0);
}

#[test]
fn pages_that_run_in_a_circle_end() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    platform.set_class("context-1", vec![learner("u1", "Ada")]);
    platform.set_next_class_page("https://lms.example/nrps/context-1/memberships");
    let teacher = launch_teacher(&server, &platform, "context-1");
    let (status, html) = class_html(&server, &teacher);
    assert_eq!(status, 200);
    assert_eq!(platform.class_requests_count(), 1);
    assert!(html.contains("This list is not complete"));
    assert!(html.contains("Learners: 1."));
}

#[test]
fn a_path_prefix_and_the_referrer_find_the_course() {
    let platform = start_platform();
    let tool = "https://tool.example/sub/app";
    let server = start_with(&platform, StateStore::memory(), tool, false);
    let open = |course: &str, user: &str| {
        let target = format!("{tool}/{course}/index.html");
        let (status, headers, _) = launch(&server, &platform, &target, |claims| {
            claims["sub"] = json!(user);
        });
        assert_eq!(status, 302);
        assert!(headers["location"].starts_with(&format!("/sub/app/{course}/")));
        headers
    };
    let fire = cookie(&open("course-fire", "user-fire"), "cc_lti-fire=");
    let aid = cookie(&open("course-first-aid", "user-aid"), "cc_lti-first-aid=");
    let both = format!("{fire}; {aid}");
    let body = r#"{"percent":80,"status":"passed"}"#;
    let from = "https://tool.example/sub/app/course-first-aid/index.html?name=Ada";
    assert_eq!(post_score(&server, &both, Some(from), body), 204);
    assert_eq!(platform.scores()[0].payload["userId"], "user-aid");
    // Outside the prefix there is no course to name.
    let outside = "https://tool.example/course-first-aid/index.html";
    assert_eq!(post_score(&server, &both, Some(outside), body), 401);
}

fn waiting_file(dir: &Path) -> Value {
    let bytes = std::fs::read(dir.join("waiting-grades.json")).expect("waiting grades");
    serde_json::from_slice(&bytes).expect("json")
}

#[test]
fn a_grade_survives_an_outage_and_a_restart() {
    let platform = start_platform();
    let dir = temp_course_dir().join("state");
    let server = start(&platform, StateStore::open(&dir).expect("state"));
    let session = launch_learner(&server, &platform, "u1");

    platform.set_offline(true);
    let failed = r#"{"percent":40,"status":"failed"}"#;
    assert_eq!(post_score(&server, &session, None, failed), 204);
    let passed = r#"{"percent":90,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, passed), 204);
    // A worse result does not replace the better one that waits.
    let worse = r#"{"percent":60,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, worse), 204);

    let file = waiting_file(&dir);
    assert_eq!(file["waiting"].as_array().map(Vec::len), Some(1));
    assert_eq!(file["waiting"][0]["report"]["percent"], 90);
    assert_eq!(file["waiting"][0]["report"]["status"], "passed");
    assert!(!file.to_string().contains("Ada"), "names are not stored");

    // The first server still holds its folder, so the restart reads a copy.
    let copy = temp_course_dir().join("state");
    std::fs::create_dir_all(&copy).expect("copy");
    std::fs::copy(
        dir.join("waiting-grades.json"),
        copy.join("waiting-grades.json"),
    )
    .expect("copy");
    let dir = copy;
    let again = start(&platform, StateStore::open(&dir).expect("state"));
    send_due(&again.shared, unix_now());
    assert_eq!(
        waiting_file(&dir)["waiting"].as_array().map(Vec::len),
        Some(1)
    );
    platform.set_offline(false);
    send_due(&again.shared, unix_now() + 3600);
    let scores = platform.scores();
    assert_eq!(scores.len(), 1);
    assert_eq!(scores[0].payload["userId"], "u1");
    assert_eq!(scores[0].payload["scoreGiven"], 90);
    assert_eq!(waiting_file(&dir)["waiting"], json!([]));
    assert!(
        platform.violations().is_empty(),
        "{:?}",
        platform.violations()
    );

    send_due(&again.shared, unix_now() + 7200);
    assert_eq!(platform.scores().len(), 1, "sent once");
}

#[test]
fn a_busy_platform_is_asked_again_and_a_refusal_is_not() {
    let platform = start_platform();
    let dir = temp_course_dir().join("state");
    let server = start(&platform, StateStore::open(&dir).expect("state"));
    let session = launch_learner(&server, &platform, "u1");
    let body = r#"{"percent":90,"status":"passed"}"#;

    platform.inject_score_status(403);
    let (status, text) = post_score_text(&server, &session, None, body);
    assert_eq!(status, 502);
    assert!(!text.contains("injected"), "{text}");
    assert_eq!(waiting_file(&dir)["waiting"], json!([]));
    assert_eq!(
        waiting_file(&dir)["failed"].as_array().map(Vec::len),
        Some(1)
    );

    platform.inject_score_status(503);
    assert_eq!(post_score(&server, &session, None, body), 204);
    assert_eq!(
        waiting_file(&dir)["waiting"].as_array().map(Vec::len),
        Some(1)
    );

    assert!(platform.scores().is_empty());
    // A better report tries at once, and its success empties the queue.
    let improved = r#"{"percent":92,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, improved), 204);
    assert_eq!(waiting_file(&dir)["waiting"], json!([]));
    assert_eq!(waiting_file(&dir)["failed"], json!([]));
    assert_eq!(platform.scores().len(), 1);

    // A grade that waited before a refusal keeps waiting.
    let better = r#"{"percent":95,"status":"passed"}"#;
    let best = r#"{"percent":98,"status":"passed"}"#;
    platform.inject_score_status(503);
    assert_eq!(post_score(&server, &session, None, better), 204);
    platform.inject_score_status(403);
    assert_eq!(post_score(&server, &session, None, best), 502);
    send_due(&server.shared, unix_now() + 3600);
    assert_eq!(platform.scores().len(), 2);
}

#[test]
fn a_refused_new_score_is_marked_on_the_class_page() {
    let platform = start_platform();
    let server = start_class_first(&platform);
    platform.set_class("context-1", vec![learner("u1", "Ada")]);
    let session = launch_learner(&server, &platform, "u1");
    let body = r#"{"percent":90,"status":"passed"}"#;
    platform.inject_score_status(403);
    assert_eq!(post_score(&server, &session, None, body), 502);
    let teacher = launch_teacher(&server, &platform, "context-1");
    let (_, html) = class_html(&server, &teacher);
    assert!(html.contains("not in the gradebook"), "{html}");
    // It is not tried again by itself; the next score takes it along.
    send_due(&server.shared, unix_now() + 3600);
    assert!(platform.scores().is_empty());
    assert_eq!(post_score(&server, &session, None, body), 204);
    let (_, html) = class_html(&server, &teacher);
    assert!(!html.contains("not in the gradebook"), "{html}");
}

#[test]
fn without_a_state_folder_the_player_hears_of_the_failure() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    let session = launch_learner(&server, &platform, "u1");
    platform.set_offline(true);
    let body = r#"{"percent":90,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, body), 502);
    platform.set_offline(false);
    send_due(&server.shared, unix_now() + 3600);
    assert_eq!(
        platform.scores().len(),
        1,
        "still sent while the server runs"
    );
}

fn grade(percent: u8, earned_ms: i64) -> WaitingGrade {
    WaitingGrade::new(
        "https://lms.example/items/1",
        "u1",
        report(percent),
        earned_ms,
    )
    .of_class(Some("class".into()), "course-fire")
}

fn report(percent: u8) -> GradeReport {
    GradeReport {
        percent: Some(percent),
        status: GradeStatus::Passed,
    }
}

/// Hand in a grade that is to be sent now.
fn sending(store: &StateStore, grade: WaitingGrade) -> WaitingGrade {
    match store.hand_in(grade) {
        HandIn::Send { grade, .. } => grade,
        HandIn::Waits { .. } => panic!("an earlier grade is being sent"),
    }
}

#[test]
fn a_waiting_grade_is_given_up_after_the_last_try() {
    let store = StateStore::memory();
    let first = sending(&store, grade(80, 0));
    store.postpone(&first, 0, NotTaken::Later);
    assert!(store.take_due(29).is_none());
    let mut now = 30;
    let mut last = Postponed::Later { stored: false };
    for _ in 1..MAX_TRIES {
        let due = store
            .take_due(now)
            .unwrap_or_else(|| panic!("due at {now}"));
        assert!(store.take_due(now).is_none(), "one send at a time");
        last = store.postpone(&due, now, NotTaken::Refused);
        now += MAX_PAUSE_SECS;
    }
    assert_eq!(last, Postponed::GivenUp);
    assert!(store.take_due(now).is_none());
    let missing = |course: &str| store.not_in_gradebook("class", course);
    assert!(missing("course-fire").contains("u1"));
    assert!(missing("course-first-aid").is_empty());
    assert!(store.not_in_gradebook("other", "course-fire").is_empty());

    // A later, lower result takes the given up one along, and clears the mark.
    let again = sending(&store, grade(50, 9));
    assert!(again.report == report(80));
    store.sent(&again, now);
    assert!(missing("course-fire").is_empty());
}

#[test]
fn a_better_grade_during_a_send_goes_next() {
    let store = StateStore::memory();
    let first = sending(&store, grade(60, 0));
    assert!(matches!(
        store.hand_in(grade(90, 5)),
        HandIn::Waits { stored: false }
    ));
    store.sent(&first, 10);
    let next = store
        .take_due(10)
        .unwrap_or_else(|| panic!("the better one"));
    assert!(next.report == report(90));
    assert_eq!(next.earned_ms, 5);
    store.sent(&next, 11);
    assert!(store.take_due(i64::MAX).is_none());
}

#[test]
fn state_files_are_private_and_damaged_ones_are_set_aside() {
    let dir = temp_course_dir().join("state");
    let store = StateStore::open(&dir).expect("state");
    let class = class_key(LMS, "d", "context/../1");
    assert!(class.len() == 64 && class.bytes().all(|b| b.is_ascii_hexdigit()));
    store
        .record(&class, "course", "u1", report(70))
        .expect("record");
    store
        .record(&class, "course", "u1", report(50))
        .expect("record");
    assert_eq!(
        store.postpone(&grade(80, 0), 0, NotTaken::Later),
        Postponed::Later { stored: true }
    );
    let results = store.results(&class, "course").expect("results");
    assert!(results.get("u1") == Some(&report(70)));
    assert!(
        store
            .results(&class, "course-x")
            .expect("results")
            .is_empty()
    );

    let class_file = dir.join("classes").join(format!("{class}.json"));
    #[cfg(unix)]
    for file in [&class_file, &dir.join("waiting-grades.json")] {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(file).expect("file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    drop(store);
    // Only files our own writes left behind go; anything else stays.
    let ours = [
        dir.join("waiting-grades.json.tmp-12-3"),
        dir.join("classes").join(format!("{class}.json.tmp-1-0")),
    ];
    let others = [
        dir.join("waiting-grades.json.tmp-mine"),
        dir.join("notes.tmp-1-2"),
        dir.join("classes").join("short.json.tmp-1-2"),
    ];
    for file in ours.iter().chain(&others) {
        std::fs::write(file, "x").expect("file");
    }
    std::fs::write(&class_file, "{broken").expect("damage");
    std::fs::write(dir.join("waiting-grades.json"), "{broken").expect("damage");
    let store = StateStore::open(&dir).expect("opens");
    assert!(store.results(&class, "course").expect("empty").is_empty());
    let aside = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("waiting-grades.json.unreadable-")
        })
        .count();
    assert_eq!(aside, 1);
    assert!(ours.iter().all(|file| !file.exists()));
    assert!(others.iter().all(|file| file.exists()));
}

#[test]
fn one_server_at_a_time_holds_a_state_folder() {
    let dir = temp_course_dir().join("state");
    let first = StateStore::open(&dir).expect("state");
    let Err(OpenError::InUse(message)) = StateStore::open(&dir) else {
        panic!("a second server must not start");
    };
    assert!(message.contains("another server is using"), "{message}");
    drop(first);
    assert!(StateStore::open(&dir).is_ok());

    // The default folder is held too: no silent run without it.
    let home = temp_course_dir();
    let config = config(&home, json!({}));
    let _held = StateStore::open(&home.join("lti-state")).expect("state");
    assert!(config.server().is_err());
}

#[test]
fn two_configuration_files_in_one_folder_both_start() {
    let home = temp_course_dir();
    let first = config(&home, json!({}));
    std::fs::copy(home.join("lti.json"), home.join("second.json")).expect("copy");
    let second = Config::load(&home.join("second.json")).expect("load");
    let _first = first.server().expect("the first starts");
    let _second = second.server().expect("the second starts");
    assert!(home.join("lti-state").is_dir());
    assert!(home.join("second-state").is_dir());
}

#[test]
fn a_disk_without_locks_stops_only_a_named_folder() {
    let dir = temp_course_dir().join("state");
    let open = || {
        StateStore::open_with(&dir, |_| {
            Err(TryLockError::Error(ErrorKind::Unsupported.into()))
        })
    };
    assert!(matches!(open(), Err(OpenError::NoLocks(_))));
    assert!(state_or_memory(open(), true).is_err());
    let store = state_or_memory(open(), false).expect("runs in memory");
    let first = sending(&store, grade(80, 0));
    assert_eq!(
        store.postpone(&first, 0, NotTaken::Later),
        Postponed::Later { stored: false }
    );
}

#[test]
fn a_crash_after_a_send_leaves_the_better_grade() {
    let dir = temp_course_dir().join("state");
    let store = StateStore::open(&dir).expect("state");
    let first = sending(&store, grade(60, 0));
    store.postpone(&first, 0, NotTaken::Later);
    let better = sending(&store, grade(90, 5));
    assert!(better.report == report(90));
    // The server ends before it hears whether the LMS took the grade.
    drop(store);
    let store = StateStore::open(&dir).expect("state");
    let due = store.take_due(0).expect("due");
    assert!(due.report == report(90));
    assert!(!due.may_be_taken());
}

#[test]
fn only_the_exact_unanswered_result_may_be_taken() {
    let dir = temp_course_dir().join("state");
    let store = StateStore::open(&dir).expect("state");
    let first = sending(&store, grade(60, 0));
    store.postpone(&first, 0, NotTaken::Unanswered);
    drop(store);
    // A restart keeps the flag, and so does a clear "busy" afterwards.
    let store = StateStore::open(&dir).expect("state");
    let again = store.take_due(0).expect("due");
    assert!(again.may_be_taken());
    store.postpone(&again, 0, NotTaken::Later);
    let again = store.take_due(MAX_PAUSE_SECS).expect("due");
    assert!(again.may_be_taken());
    // A better one that arrives meanwhile was never posted.
    assert!(matches!(
        store.hand_in(grade(90, 5)),
        HandIn::Waits { stored: true }
    ));
    store.postpone(&again, 0, NotTaken::Unanswered);
    drop(store);

    // A file written before the flag existed can still be read.
    let mut file = waiting_file(&dir);
    file["waiting"][0]
        .as_object_mut()
        .expect("grade")
        .remove("unanswered");
    std::fs::write(dir.join("waiting-grades.json"), file.to_string()).expect("old file");
    let store = StateStore::open(&dir).expect("state");
    let better = store.take_due(0).expect("due");
    assert!(better.report == report(90));
    assert!(!better.may_be_taken());
}

#[test]
fn a_conflict_is_overcome_only_when_our_own_result_caused_it() {
    let store = StateStore::memory();
    let first = sending(&store, grade(60, 0));
    store.sent(&first, 0);
    // The same second as our 60: the LMS cannot tell which is newer.
    let better = sending(&store, grade(90, 5));
    assert!(matches!(
        store.postpone(&better, 0, NotTaken::Conflict),
        Postponed::Later { .. }
    ));
    let better = store.take_due(MAX_PAUSE_SECS).expect("due");
    assert_eq!(better.earned_ms, 1_000, "just after ours, not now");
    // Still a conflict: something newer came from elsewhere, such as the teacher.
    assert_eq!(
        store.postpone(&better, 0, NotTaken::Conflict),
        Postponed::GivenUp
    );
    assert!(store.take_due(i64::MAX).is_none());
}

#[test]
fn a_newer_result_in_the_lms_is_never_overwritten() {
    let platform = start_platform();
    let before = start(&platform, StateStore::memory());
    let session = launch_learner(&before, &platform, "u1");
    before.shared.state.stamp((unix_now() + 600) * 1000);
    let there = r#"{"percent":60,"status":"passed"}"#;
    assert_eq!(post_score(&before, &session, None, there), 204);

    // To another server that result came from elsewhere.
    let dir = temp_course_dir().join("state");
    let after = start(&platform, StateStore::open(&dir).expect("state"));
    let session = launch_learner(&after, &platform, "u1");
    let high = r#"{"percent":90,"status":"passed"}"#;
    assert_eq!(post_score(&after, &session, None, high), 502);
    send_due(&after.shared, unix_now() + 7200);
    assert_eq!(platform.score_conflicts_count(), 1);
    assert_eq!(platform.scores().len(), 1);
    // The class list shows it as not in the gradebook.
    let file = waiting_file(&dir);
    assert_eq!(file["waiting"], json!([]));
    assert_eq!(file["failed"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_failed_write_is_told_to_the_player() {
    let platform = start_platform();
    let dir = temp_course_dir().join("state");
    let server = start(&platform, StateStore::open(&dir).expect("state"));
    let session = launch_learner(&server, &platform, "u1");
    // A folder in the place of the file makes the final rename fail.
    std::fs::create_dir_all(dir.join("waiting-grades.json").join("x")).expect("folder");
    platform.set_offline(true);
    let body = r#"{"percent":90,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, body), 502);
    let left = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().contains(".tmp-"));
    assert!(!left, "the half written file is removed");
}

/// Let the folder take no new file, as a full disk does, or take them again.
/// The files that are there stay.
#[cfg(unix)]
fn set_writable(dir: &std::path::Path, writable: bool) {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = if writable { 0o700 } else { 0o500 };
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).expect("permissions");
}

/// A store whose file holds 60 percent while the LMS has taken 90.
#[cfg(unix)]
fn store_behind_its_grades(dir: &std::path::Path) -> StateStore {
    let store = StateStore::open(dir).expect("state");
    let HandIn::Send { grade: first, .. } = store.hand_in(grade(60, 1_000)) else {
        panic!("the first grade is sent");
    };
    assert_eq!(
        store.postpone(&first, 0, NotTaken::Later),
        Postponed::Later { stored: true }
    );
    set_writable(dir, false);
    let HandIn::Send { grade: better, .. } = store.hand_in(grade(90, 5_000)) else {
        panic!("the better grade is sent");
    };
    store.sent(&better, 0);
    set_writable(dir, true);
    assert_eq!(waiting_file(dir)["waiting"][0]["report"]["percent"], 60);
    store
}

#[cfg(unix)]
#[test]
fn a_server_that_stops_writes_what_a_failed_write_left_out() {
    let dir = temp_course_dir().join("state");
    drop(store_behind_its_grades(&dir));
    let reopened = StateStore::open(&dir).expect("state");
    assert!(reopened.take_due(0).is_none(), "the older grade is gone");
}

#[cfg(unix)]
#[test]
fn a_later_save_writes_what_a_failed_write_left_out() {
    let dir = temp_course_dir().join("state");
    let store = store_behind_its_grades(&dir);
    let other = WaitingGrade::new(LMS, "u2", report(70), 9_000);
    assert_eq!(
        store.postpone(&other, 0, NotTaken::Later),
        Postponed::Later { stored: true }
    );
    let file = waiting_file(&dir);
    assert_eq!(file["waiting"].as_array().map(Vec::len), Some(1));
    assert_eq!(file["waiting"][0]["user_id"], "u2");
}

#[cfg(unix)]
#[test]
fn the_sending_loop_writes_what_a_failed_write_left_out() {
    let platform = start_platform();
    let dir = temp_course_dir().join("state");
    let server = start(&platform, StateStore::open(&dir).expect("state"));
    let session = launch_learner(&server, &platform, "u1");
    platform.set_offline(true);
    let first = r#"{"percent":60,"status":"failed"}"#;
    assert_eq!(post_score(&server, &session, None, first), 204);
    platform.set_offline(false);
    set_writable(&dir, false);
    let better = r#"{"percent":90,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, better), 204);
    // Nothing can be written yet.
    send_due(&server.shared, unix_now());
    assert_eq!(waiting_file(&dir)["waiting"][0]["report"]["percent"], 60);
    set_writable(&dir, true);
    send_due(&server.shared, unix_now());
    assert_eq!(waiting_file(&dir)["waiting"], json!([]));
}

#[test]
fn a_taken_score_whose_answer_was_lost_counts_as_sent() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    let session = launch_learner(&server, &platform, "u1");
    let body = r#"{"percent":90,"status":"passed"}"#;
    platform.lose_next_score_answer();
    assert_eq!(post_score(&server, &session, None, body), 502);
    assert_eq!(platform.scores().len(), 1);
    send_due(&server.shared, unix_now() + 3600);
    assert_eq!(platform.score_conflicts_count(), 1);
    // The grade no longer waits.
    send_due(&server.shared, unix_now() + 7 * 24 * 3600);
    assert_eq!(platform.score_conflicts_count(), 1);
    assert_eq!(platform.scores().len(), 1);

    // A conflict on a result that never arrived does not count as sent.
    let session = launch_learner(&server, &platform, "u2");
    platform.inject_score_status(409);
    let other = r#"{"percent":95,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, other), 502);
    assert_eq!(platform.scores().len(), 1);
}

#[test]
fn a_dead_column_does_not_hold_up_good_grades() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    platform.set_offline(true);
    let state = &server.shared.state;
    for (column, user) in [("dead", "u1"), ("dead", "u2"), ("good", "u3")] {
        let lineitem = platform.lineitem_url(column);
        let grade = WaitingGrade::new(&lineitem, user, report(80), unix_now() * 1000);
        state.postpone(&grade, 0, NotTaken::Later);
    }
    platform.set_offline(false);
    platform.kill_lineitem("dead");
    send_due(&server.shared, unix_now());
    let scores = platform.scores();
    assert_eq!(scores.len(), 1);
    assert_eq!(scores[0].payload["userId"], "u3");
}

#[test]
fn a_refused_token_keeps_the_grade() {
    let platform = start_platform();
    let dir = temp_course_dir().join("state");
    let server = start(&platform, StateStore::open(&dir).expect("state"));
    let session = launch_learner(&server, &platform, "u1");
    platform.refuse_tokens(true);
    let body = r#"{"percent":90,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, body), 204);
    platform.refuse_tokens(false);
    send_due(&server.shared, unix_now() + 3600);
    assert_eq!(platform.scores().len(), 1);
}

#[test]
fn grades_of_an_unknown_address_are_kept() {
    let platform = start_platform();
    let server = start(&platform, StateStore::memory());
    let state = &server.shared.state;
    state.postpone(
        &grade_at("https://moved.example/items/1"),
        0,
        NotTaken::Later,
    );
    state.postpone(&grade_at(&platform.lineitem_url("1")), 0, NotTaken::Later);
    let now = unix_now();
    send_due(&server.shared, now);
    assert_eq!(platform.scores().len(), 1, "the other grade is sent");
    let kept = state.take_due(now + MAX_PAUSE_SECS);
    let kept = kept.unwrap_or_else(|| panic!("still waiting"));
    assert_eq!(kept.lineitem, "https://moved.example/items/1");
}

fn grade_at(lineitem: &str) -> WaitingGrade {
    WaitingGrade::new(lineitem, "u1", report(80), unix_now() * 1000)
}

#[test]
fn every_result_gets_a_later_time() {
    let store = StateStore::memory();
    assert_eq!(store.stamp(1_000), 1_000);
    assert_eq!(store.stamp(1_000), 1_001);
    assert_eq!(store.stamp(900), 1_002);
    assert_eq!(store.stamp(2_000), 2_000);
    assert_eq!(iso_from_unix_ms(1_002), "1970-01-01T00:00:01.002Z");
}

fn config(dir: &Path, extra: Value) -> Config {
    let mut value = json!({
        "issuer": LMS,
        "client_id": "client-1",
        "deployment_id": "deployment-1",
        "auth_login_url": "https://lms.example/auth",
        "auth_token_url": "https://lms.example/token",
        "jwks_url": "https://lms.example/jwks",
        "tool_url": TOOL,
        "private_key_file": "key.pk8",
        "key_id": "tool-key",
        "listen": "127.0.0.1:0"
    });
    for (name, setting) in extra.as_object().into_iter().flatten() {
        value[name.as_str()] = setting.clone();
    }
    std::fs::write(
        dir.join("key.pk8"),
        include_bytes!("../tests/fixtures/test_key.pk8"),
    )
    .expect("key");
    let path = dir.join("lti.json");
    std::fs::write(&path, value.to_string()).expect("config");
    Config::load(&path).expect("load")
}

fn segments(config: &Config) -> Vec<String> {
    config
        .served_courses()
        .expect("courses")
        .iter()
        .map(|course| course.segment().to_string())
        .collect()
}

#[test]
fn an_old_configuration_serves_its_one_course() {
    let dir = temp_course_dir();
    let old = config(&dir, json!({"course_dir": "./published"}));
    std::fs::create_dir_all(dir.join("published")).expect("published");
    std::fs::write(
        dir.join("published/course.json"),
        r#"{"title": "From the package", "scenes": []}"#,
    )
    .expect("course");
    assert_eq!(segments(&old), ["course"]);
    assert_eq!(
        old.served_courses().expect("courses")[0].title(),
        "From the package"
    );
    assert_eq!(segments(&config(&dir, json!({}))), ["course"]);
    assert!(old.server().is_ok());
    assert!(dir.join("lti-state").is_dir());
}

#[test]
fn listed_courses_are_checked() {
    let dir = temp_course_dir();
    let listed = json!([{"id": "a", "dir": "a"}, {"id": "b-2", "title": "B", "dir": "b"}]);
    let only = config(&dir, json!({"courses": listed.clone()}));
    assert_eq!(segments(&only), ["course-a", "course-b-2"]);
    let both = config(&dir, json!({"course_dir": "one", "courses": listed}));
    assert_eq!(segments(&both), ["course", "course-a", "course-b-2"]);
    for bad in ["", "A", "a/b", "..", "a b", "a;x"] {
        let config = config(&dir, json!({"courses": [{"id": bad, "dir": "a"}]}));
        assert!(config.served_courses().is_err(), "{bad:?}");
    }
    let twice = json!({"courses": [{"id": "a", "dir": "a"}, {"id": "a", "dir": "b"}]});
    assert!(config(&dir, twice).served_courses().is_err());
}

#[test]
fn a_state_folder_inside_a_course_is_refused() {
    let dir = temp_course_dir();
    std::fs::create_dir_all(dir.join("published")).expect("published");
    let named = config(&dir, json!({"state_dir": "published/state"}));
    assert!(named.server().is_err());
    assert!(!dir.join("published/state").exists());
    // An older file named no folder, so the server runs without one.
    let old = config(&dir, json!({"course_dir": "."}));
    assert!(old.server().is_ok());
    assert!(!dir.join("lti-state").exists());
}

#[test]
fn targets_find_their_course_or_none() {
    let listed = |id: &str| ServedCourse::listed(id, None, PathBuf::from("none")).expect("course");
    let find = |courses: &[ServedCourse], target: &str| {
        course_for_target(courses, "https://tool.example/lti/", target)
            .map(|target| (target.course.segment().to_string(), target.class_list))
    };
    let course = |segment: &str| Ok((segment.to_string(), false));
    let with_course_dir = [ServedCourse::single(PathBuf::from("none")), listed("a")];
    let tool = "https://tool.example/lti";
    let elsewhere = "https://evil.example/course-a/index.html";
    let old = "https://tool.example/lti/course/index.html";
    for (target, found) in [
        ("https://tool.example/lti/course-a?x", course("course-a")),
        (old, course("course")),
        (tool, course("course")),
        (elsewhere, course("course")),
        (
            "https://tool.example/lti/course-b/index.html",
            Err(NoCourse::Gone),
        ),
        (
            "https://tool.example/lti/lti/class?course=course-a",
            Ok(("course-a".to_string(), true)),
        ),
        (
            "https://tool.example/lti/lti/class?course=course-b",
            Err(NoCourse::Gone),
        ),
        ("https://tool.example/lti/lti/class", Err(NoCourse::Unnamed)),
    ] {
        assert_eq!(find(&with_course_dir, target), found, "{target}");
    }
    // Only one course: a link that names none can mean no other.
    let one = [listed("a")];
    assert_eq!(find(&one, tool), course("course-a"));
    // A link to the old course names one that is not served.
    assert_eq!(find(&one, old), Err(NoCourse::Gone));
    // Several courses and none for older links: no guess.
    let several = [listed("a"), listed("b")];
    assert_eq!(find(&several, tool), Err(NoCourse::Unnamed));
    assert_eq!(find(&several, elsewhere), Err(NoCourse::Unnamed));
    assert_eq!(find(&several, old), Err(NoCourse::Gone));
}

#[test]
fn html_text_is_escaped() {
    assert_eq!(escape("<a b='c\">&"), "&lt;a b=&#39;c&quot;&gt;&amp;");
}

#[cfg(unix)]
#[test]
fn an_older_grade_left_by_a_hard_stop_is_refused_and_given_up() {
    let platform = start_platform();
    let dir = temp_course_dir().join("state");
    let server = start(&platform, StateStore::open(&dir).expect("state"));
    let session = launch_learner(&server, &platform, "u1");
    platform.set_offline(true);
    let first = r#"{"percent":60,"status":"failed"}"#;
    assert_eq!(post_score(&server, &session, None, first), 204);
    platform.set_offline(false);
    set_writable(&dir, false);
    let better = r#"{"percent":90,"status":"passed"}"#;
    assert_eq!(post_score(&server, &session, None, better), 204);

    // A killed server writes nothing more: a restart reads the file as it is now.
    let copy = temp_course_dir().join("state");
    std::fs::create_dir_all(&copy).expect("copy");
    std::fs::copy(
        dir.join("waiting-grades.json"),
        copy.join("waiting-grades.json"),
    )
    .expect("copy");
    set_writable(&dir, true);
    let left = waiting_file(&copy)["waiting"][0].clone();
    assert_eq!(left["report"]["percent"], 60);
    let class = left["class"].as_str().expect("class").to_owned();
    let course = left["course"].as_str().expect("course").to_owned();

    let again = start(&platform, StateStore::open(&copy).expect("state"));
    send_due(&again.shared, unix_now() + 3600);
    assert_eq!(platform.score_conflicts_count(), 1, "the 60 was sent again");
    let taken: Vec<_> = platform
        .scores()
        .iter()
        .map(|score| score.payload["scoreGiven"].clone())
        .collect();
    assert_eq!(taken, [json!(90)]);
    let file = waiting_file(&copy);
    assert_eq!(file["waiting"], json!([]), "given up");
    assert_eq!(file["failed"][0]["report"]["percent"], 60);
    // Given up, so the class page counts it as missing although the LMS has 90.
    assert_eq!(
        again.shared.state.not_in_gradebook(&class, &course),
        std::collections::BTreeSet::from(["u1".to_owned()])
    );
}
