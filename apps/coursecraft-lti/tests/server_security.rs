//! Regression tests for LTI server hardening, HTTP parsing, routing and retry backoff.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use coursecraft_lti_server::Config;
use coursecraft_lti_server::http::read_request;
use coursecraft_lti_server::strict_platform::StrictLtiPlatform;
use serde_json::{Value, json};

const TEST_KEY: &[u8] = include_bytes!("fixtures/test_key.pk8");
const SCORE_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/score";

fn temp_dir(label: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "coursecraft-lti-reg-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64
}

fn encode_form(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(b))
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn raw_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, BTreeMap<String, Vec<String>>, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).expect("connect");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("timeout");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    let _ = stream.write_all(req.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();

    let mut response = Vec::new();
    let _ = stream.read_to_end(&mut response);
    let split = response
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("http response separator");
    let head = String::from_utf8_lossy(&response[..split]);
    let mut lines = head.lines();
    let status_line = lines.next().expect("status line");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("u16");
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            map.entry(k.trim().to_ascii_lowercase())
                .or_default()
                .push(v.trim().to_string());
        }
    }
    (status, map, response[split + 4..].to_vec())
}

fn write_config(dir: &Path, platform: &StrictLtiPlatform, tool_url: &str, extra: Value) -> PathBuf {
    std::fs::write(dir.join("key.pk8"), TEST_KEY).expect("key");
    let mut cfg = json!({
        "issuer": platform.issuer(),
        "client_id": "client-1",
        "deployment_id": "deployment-1",
        "auth_login_url": platform.auth_login_url(),
        "auth_token_url": platform.auth_token_url(),
        "jwks_url": platform.jwks_url(),
        "tool_url": tool_url,
        "private_key_file": "key.pk8",
        "key_id": "tool-key",
        "listen": "127.0.0.1:0"
    });
    if let Some(obj) = extra.as_object() {
        for (k, v) in obj {
            cfg[k] = v.clone();
        }
    }
    let path = dir.join("lti.json");
    std::fs::write(&path, cfg.to_string()).expect("lti.json");
    path
}

fn start_from_config(path: &Path, platform: &StrictLtiPlatform) -> SocketAddr {
    let config = Config::load(path).expect("load");
    let server = config.server().expect("server");
    let addr = server.local_addr().expect("local_addr");
    std::thread::spawn(move || {
        let _ = server.run();
    });
    platform.set_tool_jwks_url(format!("http://{addr}/.well-known/jwks.json"));
    addr
}

fn oidc_login(
    server_addr: SocketAddr,
    platform: &StrictLtiPlatform,
    target: &str,
) -> (String, String, String) {
    let q = format!(
        "/lti/login?iss={}&login_hint=user-1&target_link_uri={}",
        encode_form(&platform.issuer()),
        encode_form(target)
    );
    let (status, headers, body) = raw_http(server_addr, "GET", &q, &[], "");
    assert_eq!(
        status,
        302,
        "login body: {}",
        String::from_utf8_lossy(&body)
    );
    let location = &headers["location"][0];
    let query = location.split_once('?').expect("query").1;
    let params = coursecraft_lti_server::http::parse_form(query);
    let state = params["state"].clone();
    let nonce = params["nonce"].clone();
    let state_cookie = headers["set-cookie"]
        .iter()
        .find(|c| c.starts_with("cc_lti_state="))
        .expect("state cookie")
        .split(';')
        .next()
        .expect("cookie kv")
        .to_string();
    (state, nonce, state_cookie)
}

fn do_launch(
    server_addr: SocketAddr,
    platform: &StrictLtiPlatform,
    target: &str,
    modify: impl FnOnce(&mut Value),
) -> (u16, BTreeMap<String, Vec<String>>, String) {
    let (state, nonce, state_cookie) = oidc_login(server_addr, platform, target);
    let lineitem = platform.lineitem_url("1");
    let mut claims =
        platform.default_claims(&nonce, unix_now(), target, Some(&lineitem), &[SCORE_SCOPE]);
    modify(&mut claims);
    let token = platform.sign_id_token(&claims).expect("sign");
    let body = format!(
        "state={}&id_token={}",
        encode_form(&state),
        encode_form(&token)
    );
    let (status, headers, bytes) = raw_http(
        server_addr,
        "POST",
        "/lti/launch",
        &[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Cookie", &state_cookie),
        ],
        &body,
    );
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

fn find_cookie(headers: &BTreeMap<String, Vec<String>>, prefix: &str) -> Option<String> {
    headers.get("set-cookie")?.iter().find_map(|c| {
        c.starts_with(prefix)
            .then(|| c.split(';').next().unwrap_or_default().to_string())
    })
}

#[test]
fn state_dir_resolving_inside_course_dir_is_refused() {
    let dir = temp_dir("state-inside-course");
    let published = dir.join("published");
    std::fs::create_dir_all(&published).expect("published");
    std::fs::write(published.join("index.html"), "<html>ok</html>").expect("index");

    let platform = StrictLtiPlatform::start("client-1").expect("platform");
    let cfg_path = write_config(
        &dir,
        &platform,
        "https://tool.example",
        json!({
            "course_dir": "./published",
            "state_dir": "./newdir/../published/lti-state"
        }),
    );
    let cfg = Config::load(&cfg_path).expect("load");
    assert!(
        cfg.server().is_err(),
        "state_dir resolving inside course_dir via non-existent parent + .. must be refused"
    );
    assert!(!dir.join("newdir").exists());
    assert!(!published.join("lti-state").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn slow_client_dribbling_headers_or_body_times_out() {
    // Verify total-request deadline across multiple slow header reads using a short timeout.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let sender = std::thread::spawn(move || {
        let mut client = TcpStream::connect(addr).expect("connect");
        for byte in b"GET /lti/health HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n" {
            if client.write_all(&[*byte]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    });
    let (mut server_stream, _) = listener.accept().expect("accept");
    server_stream
        .set_read_timeout(Some(Duration::from_millis(250)))
        .expect("timeout");
    let start = Instant::now();
    let res = read_request(&mut server_stream);
    let elapsed = start.elapsed();
    let _ = sender.join();
    assert!(
        res.is_err(),
        "slow header dribble must time out across reads, got: {res:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "expected deadline enforcement near 250ms, took {elapsed:?}"
    );

    // Verify total-request deadline across slow body reads as well.
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    let sender = std::thread::spawn(move || {
        let mut client = TcpStream::connect(addr).expect("connect");
        let _ = client.write_all(
            b"POST /lti/score HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 10\r\n\r\n",
        );
        for byte in b"0123456789" {
            if client.write_all(&[*byte]).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
    });
    let (mut server_stream, _) = listener.accept().expect("accept");
    server_stream
        .set_read_timeout(Some(Duration::from_millis(250)))
        .expect("timeout");
    let res = read_request(&mut server_stream);
    let _ = sender.join();
    assert!(
        res.is_err(),
        "slow body dribble must time out across reads, got: {res:?}"
    );
}

#[test]
fn duplicate_singleton_headers_and_signed_content_length_are_rejected() {
    let cases: &[(&str, &[u8])] = &[
        (
            "duplicate differing Content-Length",
            b"POST /lti/score HTTP/1.1\r\n\
              Host: 127.0.0.1\r\n\
              Content-Length: 2000000\r\n\
              Content-Length: 2\r\n\
              \r\n\
              {}",
        ),
        (
            "duplicate Origin",
            b"POST /lti/score HTTP/1.1\r\n\
              Host: 127.0.0.1\r\n\
              Origin: https://evil.example\r\n\
              Origin: https://tool.example\r\n\
              Content-Length: 2\r\n\
              \r\n\
              {}",
        ),
        (
            "duplicate Host",
            b"GET /lti/health HTTP/1.1\r\n\
              Host: a.example\r\n\
              Host: b.example\r\n\
              \r\n",
        ),
        (
            "signed Content-Length",
            b"POST /lti/score HTTP/1.1\r\n\
              Host: 127.0.0.1\r\n\
              Content-Length: +2\r\n\
              \r\n\
              {}",
        ),
    ];

    for (label, raw) in cases {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let payload = raw.to_vec();
        let sender = std::thread::spawn(move || {
            let mut client = TcpStream::connect(addr).expect("connect");
            client.write_all(&payload).expect("write");
        });
        let (mut server_stream, _) = listener.accept().expect("accept");
        let parsed = read_request(&mut server_stream);
        sender.join().expect("join");
        assert!(
            parsed.is_err(),
            "expected {label} to be rejected, got: {parsed:?}"
        );
    }
}

#[test]
fn non_improving_scores_preserve_backoff_during_outage() {
    let dir = temp_dir("retry-backoff");
    let published = dir.join("published");
    std::fs::create_dir_all(&published).expect("published");
    std::fs::write(published.join("index.html"), "<html>ok</html>").expect("index");

    let platform = StrictLtiPlatform::start("client-1").expect("platform");
    let tool_url = "https://tool.example";
    let cfg_path = write_config(
        &dir,
        &platform,
        tool_url,
        json!({"course_dir": "./published"}),
    );
    let addr = start_from_config(&cfg_path, &platform);

    let (status, headers, _) = do_launch(
        addr,
        &platform,
        "https://tool.example/course/index.html",
        |c| c["sub"] = json!("u-backoff"),
    );
    assert_eq!(status, 302);
    let session = find_cookie(&headers, "cc_lti=").expect("cookie");

    // Queue 2 failures: the initial 90% score consumes the first; if lower/equal
    // scores stayed quiet, the second 503 remains queued until a strictly better score arrives.
    platform.inject_score_status(503);
    platform.inject_score_status(503);

    let post = |body: &str| {
        raw_http(
            addr,
            "POST",
            "/lti/score",
            &[
                ("Cookie", &session),
                ("Content-Type", "application/json"),
                ("Origin", tool_url),
            ],
            body,
        )
        .0
    };

    assert_eq!(post(r#"{"percent":90,"status":"passed"}"#), 204);

    let read_waiting = || -> Value {
        let bytes = std::fs::read(dir.join("lti-state/waiting-grades.json")).expect("waiting");
        serde_json::from_slice(&bytes).expect("json")
    };
    let after_first = read_waiting();
    assert_eq!(after_first["waiting"][0]["tries"], 1);
    let first_next_try = after_first["waiting"][0]["next_try"].as_i64().expect("i64");

    // Lower and equal scores during backoff must not reset tries or hit the LMS.
    for body in [
        r#"{"percent":40,"status":"incomplete"}"#,
        r#"{"percent":90,"status":"passed"}"#,
        r#"{"percent":50,"status":"failed"}"#,
    ] {
        assert_eq!(post(body), 204);
    }
    let after_non_improving = read_waiting();
    assert_eq!(after_non_improving["waiting"][0]["tries"], 1);
    assert_eq!(
        after_non_improving["waiting"][0]["next_try"].as_i64(),
        Some(first_next_try)
    );
    assert!(platform.scores().is_empty());

    // A strictly better score tries immediately (consuming the second 503), and a further
    // improvement succeeds once the LMS is healthy again.
    assert_eq!(post(r#"{"percent":95,"status":"passed"}"#), 204);
    assert!(platform.scores().is_empty());
    assert_eq!(post(r#"{"percent":98,"status":"passed"}"#), 204);
    assert_eq!(platform.scores().len(), 1);
    assert_eq!(platform.scores()[0].payload["scoreGiven"], 98);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn target_link_uri_matches_normalized_origin_and_default_port() {
    let dir = temp_dir("target-origin");
    let old_dir = dir.join("old");
    let aid_dir = dir.join("first-aid");
    std::fs::create_dir_all(&old_dir).expect("old");
    std::fs::create_dir_all(&aid_dir).expect("aid");
    std::fs::write(old_dir.join("index.html"), "<html>OLD</html>").expect("old index");
    std::fs::write(aid_dir.join("index.html"), "<html>FIRST AID</html>").expect("aid index");

    let platform = StrictLtiPlatform::start("client-1").expect("platform");
    let cfg_path = write_config(
        &dir,
        &platform,
        "https://tool.example/lti",
        json!({
            "course_dir": "./old",
            "courses": [{"id": "first-aid", "title": "First Aid", "dir": "./first-aid"}]
        }),
    );
    let addr = start_from_config(&cfg_path, &platform);

    for target in [
        "https://TOOL.EXAMPLE/lti/course-first-aid/index.html",
        "https://tool.example:443/lti/course-first-aid/index.html",
        "HTTPS://Tool.Example:443/lti/course-first-aid/index.html",
    ] {
        let (status, headers, body) = do_launch(addr, &platform, target, |_| {});
        let location = headers
            .get("location")
            .and_then(|v| v.first())
            .cloned()
            .unwrap_or_default();
        assert_eq!(status, 302, "{body}");
        assert!(
            location.starts_with("/lti/course-first-aid/index.html"),
            "target {target} redirected to {location:?} instead of course-first-aid"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn static_course_path_preserves_literal_plus() {
    let dir = temp_dir("plus-path");
    let published = dir.join("published");
    std::fs::create_dir_all(&published).expect("published");
    std::fs::write(published.join("c++.txt"), "cpp-content").expect("c++");

    let platform = StrictLtiPlatform::start("client-1").expect("platform");
    let cfg_path = write_config(
        &dir,
        &platform,
        "https://tool.example",
        json!({"course_dir": "./published"}),
    );
    let addr = start_from_config(&cfg_path, &platform);

    for path in ["/course/c++.txt", "/course/c%2B%2B.txt"] {
        let (status, _, body) = raw_http(addr, "GET", path, &[], "");
        assert_eq!(
            status,
            200,
            "expected {path} to serve c++.txt, got {status}: {}",
            String::from_utf8_lossy(&body)
        );
        assert_eq!(body, b"cpp-content");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
