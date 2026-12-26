//! Local strict LTI 1.3 platform for automated conformance testing.
//!
//! Speaks real HTTP on `127.0.0.1:0` and validates every OIDC login redirect,
//! OAuth `client_credentials` token assertion, AGS score POST, class list
//! request and Deep Linking answer against the LTI 1.3 Core, Assignment and
//! Grade Services, Names and Role Provisioning Services and Deep Linking 2.0
//! specifications.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::net::{SocketAddr, TcpListener};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use coursecraft_lti::{LtiError, jwt};
use ring::signature::RsaKeyPair;
use serde::Serialize;
use serde_json::{Value, json};

use crate::http::{Request, Response, parse_form, read_request};

const TEST_KEY: &[u8] = include_bytes!("../tests/fixtures/test_key.pk8");
const SCORE_CONTENT_TYPE: &str = "application/vnd.ims.lis.v1.score+json";
const SCORE_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/score";
const CLASS_SCOPE: &str =
    "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
const CLASS_CONTENT_TYPE: &str = "application/vnd.ims.lti-nrps.v2.membershipcontainer+json";
const LTI_CLAIM: &str = "https://purl.imsglobal.org/spec/lti/claim";
const DEEP_LINK_CLAIM: &str = "https://purl.imsglobal.org/spec/lti-dl/claim";
const ASSERTION_TYPE: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";

/// A structured LTI 1.3 specification violation recorded by [`StrictLtiPlatform`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Violation {
    pub standard: &'static str,
    pub rule: &'static str,
    pub call_index: usize,
    pub element: String,
    pub message: String,
    pub error_code: Option<String>,
}

/// An AGS score POST received by [`StrictLtiPlatform`].
#[derive(Clone, Debug, PartialEq)]
pub struct AgsScoreRecord {
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub payload: Value,
}

struct State {
    client_id: String,
    active_kid: String,
    tool_jwks_url: Option<String>,
    call_counter: usize,
    jwks_requests: usize,
    oidc_requests: usize,
    token_requests: usize,
    last_oidc_params: Option<BTreeMap<String, String>>,
    seen_jtis: HashSet<String>,
    /// Access tokens and the scopes each was issued for.
    issued_tokens: BTreeMap<String, String>,
    /// The issuer in tokens, when it is not the local address.
    issuer: Option<String>,
    /// While set, connections are dropped without an answer.
    offline: bool,
    class_context: String,
    class_members: Vec<Value>,
    class_page_size: usize,
    class_next: Option<String>,
    class_requests: usize,
    queued_score_statuses: VecDeque<u16>,
    scores: Vec<AgsScoreRecord>,
    /// The time of the last score of each line item and learner.
    score_times: BTreeMap<(String, String), String>,
    score_conflicts: usize,
    /// Take the next score but drop the connection instead of answering.
    lose_answer: bool,
    dead_lineitem: Option<String>,
    refuse_tokens: bool,
    violations: Vec<Violation>,
}

/// A local strict LTI 1.3 platform running on `127.0.0.1:0`.
pub struct StrictLtiPlatform {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
    shutdown: Arc<AtomicBool>,
}

impl Drop for StrictLtiPlatform {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }
}

impl StrictLtiPlatform {
    /// Start a strict platform bound to `127.0.0.1:0` for `client_id`.
    ///
    /// # Errors
    /// Returns an I/O error if binding the loopback listener fails.
    pub fn start(client_id: impl Into<String>) -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let state = Arc::new(Mutex::new(State {
            client_id: client_id.into(),
            active_kid: "kid-1".into(),
            tool_jwks_url: None,
            call_counter: 0,
            jwks_requests: 0,
            oidc_requests: 0,
            token_requests: 0,
            last_oidc_params: None,
            seen_jtis: HashSet::new(),
            issued_tokens: BTreeMap::new(),
            issuer: None,
            offline: false,
            class_context: "context-1".into(),
            class_members: Vec::new(),
            class_page_size: 2,
            class_next: None,
            class_requests: 0,
            queued_score_statuses: VecDeque::new(),
            scores: Vec::new(),
            score_times: BTreeMap::new(),
            score_conflicts: 0,
            lose_answer: false,
            dead_lineitem: None,
            refuse_tokens: false,
            violations: Vec::new(),
        }));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_state = Arc::clone(&state);
        let thread_shutdown = Arc::clone(&shutdown);
        std::thread::spawn(move || {
            while !thread_shutdown.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        if lock(&thread_state).offline {
                            continue;
                        }
                        let st = Arc::clone(&thread_state);
                        std::thread::spawn(move || {
                            let _ = stream.set_nonblocking(false);
                            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                            let Ok(request) = read_request(&mut stream) else {
                                return;
                            };
                            let response = handle_request(&st, addr, &request);
                            if request.path.starts_with("/ags/")
                                && std::mem::take(&mut lock(&st).lose_answer)
                            {
                                return;
                            }
                            let _ = response.write(&mut stream);
                        });
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            addr,
            state,
            shutdown,
        })
    }

    #[must_use]
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    #[must_use]
    pub fn issuer(&self) -> String {
        let issuer = lock(&self.state).issuer.clone();
        issuer.unwrap_or_else(|| format!("http://{}", self.addr))
    }

    /// Sign tokens as this issuer, such as an `https` one a real platform has.
    pub fn set_issuer(&self, issuer: impl Into<String>) {
        lock(&self.state).issuer = Some(issuer.into());
    }

    /// Drop every connection without an answer, or answer again.
    pub fn set_offline(&self, offline: bool) {
        lock(&self.state).offline = offline;
    }

    /// Answer 404 for every score of this line item, as for a deleted column.
    pub fn kill_lineitem(&self, id: &str) {
        lock(&self.state).dead_lineitem = Some(format!("/ags/lineitems/{id}/"));
    }

    /// Refuse or grant access tokens, as after a key was changed.
    pub fn refuse_tokens(&self, refuse: bool) {
        lock(&self.state).refuse_tokens = refuse;
    }

    /// Take the next score, but lose the answer on its way to the tool.
    pub fn lose_next_score_answer(&self) {
        lock(&self.state).lose_answer = true;
    }

    /// How many scores were refused with 409 for a time that is not newer.
    #[must_use]
    pub fn score_conflicts_count(&self) -> usize {
        lock(&self.state).score_conflicts
    }

    /// The class list served at `/nrps/<context>/memberships`, two people a page.
    pub fn set_class(&self, context_id: impl Into<String>, members: Vec<Value>) {
        let mut state = lock(&self.state);
        state.class_context = context_id.into();
        state.class_members = members;
    }

    /// Name this address as the next class list page, whatever it is.
    pub fn set_next_class_page(&self, url: impl Into<String>) {
        lock(&self.state).class_next = Some(url.into());
    }

    #[must_use]
    pub fn class_requests_count(&self) -> usize {
        lock(&self.state).class_requests
    }

    /// Build a valid `LtiDeepLinkingRequest` claims payload.
    #[must_use]
    pub fn deep_link_claims(&self, nonce: &str, now_unix: i64, return_url: &str) -> Value {
        let mut claims = self.default_claims(nonce, now_unix, "https://tool.example", None, &[]);
        if let Some(map) = claims.as_object_mut() {
            map.remove(&format!("{LTI_CLAIM}/resource_link"));
            map.remove(&format!("{LTI_CLAIM}/target_link_uri"));
        }
        claims[format!("{LTI_CLAIM}/message_type")] = json!("LtiDeepLinkingRequest");
        claims[format!("{LTI_CLAIM}/roles")] =
            json!(["http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor"]);
        claims[format!("{DEEP_LINK_CLAIM}/deep_linking_settings")] = json!({
            "deep_link_return_url": return_url,
            "accept_types": ["ltiResourceLink"],
            "accept_presentation_document_targets": ["iframe", "window"],
            "accept_multiple": false,
            "data": "platform \"data\" <1>",
        });
        claims
    }

    /// Check a Deep Linking answer as a platform does and return its content items.
    ///
    /// # Errors
    /// Returns the first rule the answer breaks.
    pub fn accept_deep_link_answer(&self, answer: &str) -> Result<Vec<Value>, String> {
        let (jwks_url, client_id) = {
            let state = lock(&self.state);
            (state.tool_jwks_url.clone(), state.client_id.clone())
        };
        let jwks = fetch_text(&jwks_url.ok_or("tool_jwks_url not configured")?)?;
        let claims = verify_tool_jwt(answer, &jwks)
            .map_err(|(rule, element, message)| format!("{rule} {element}: {message}"))?;
        let expected = [
            ("iss".to_string(), json!(client_id)),
            ("aud".to_string(), json!(self.issuer())),
            (
                format!("{LTI_CLAIM}/message_type"),
                json!("LtiDeepLinkingResponse"),
            ),
            (format!("{LTI_CLAIM}/version"), json!("1.3.0")),
            (format!("{LTI_CLAIM}/deployment_id"), json!("deployment-1")),
            (
                format!("{DEEP_LINK_CLAIM}/data"),
                json!("platform \"data\" <1>"),
            ),
        ];
        for (name, value) in expected {
            if claims.get(&name) != Some(&value) {
                return Err(format!("{name}: got {:?}", claims.get(&name)));
            }
        }
        let time = |name: &str| claims.get(name).and_then(Value::as_i64).unwrap_or(0);
        let now = unix_now();
        if time("exp") <= now || time("iat") > now || time("exp") - time("iat") > 3600 {
            return Err("invalid lifetime".into());
        }
        let nonce = claims.get("nonce").and_then(Value::as_str).unwrap_or("");
        if nonce.is_empty() || !lock(&self.state).seen_jtis.insert(nonce.to_string()) {
            return Err("nonce is missing or was used before".into());
        }
        let items = claims
            .get(format!("{DEEP_LINK_CLAIM}/content_items"))
            .and_then(Value::as_array)
            .ok_or("content_items is missing")?;
        if items.iter().any(|item| {
            item.get("type").and_then(Value::as_str) != Some("ltiResourceLink")
                || item.get("url").and_then(Value::as_str).is_none()
        }) {
            return Err("a content item is not a link that launches the tool".into());
        }
        Ok(items.clone())
    }

    #[must_use]
    pub fn jwks_url(&self) -> String {
        format!("http://{}/jwks", self.addr)
    }

    #[must_use]
    pub fn auth_login_url(&self) -> String {
        format!("http://{}/oidc/auth", self.addr)
    }

    #[must_use]
    pub fn auth_token_url(&self) -> String {
        format!("http://{}/oauth/token", self.addr)
    }

    #[must_use]
    pub fn lineitem_url(&self, id: &str) -> String {
        format!("http://{}/ags/lineitems/{id}", self.addr)
    }

    pub fn set_tool_jwks_url(&self, url: impl Into<String>) {
        lock(&self.state).tool_jwks_url = Some(url.into());
    }

    pub fn rotate_key(&self, new_kid: impl Into<String>) {
        lock(&self.state).active_kid = new_kid.into();
    }

    #[must_use]
    pub fn active_kid(&self) -> String {
        lock(&self.state).active_kid.clone()
    }

    pub fn inject_score_status(&self, status: u16) {
        lock(&self.state).queued_score_statuses.push_back(status);
    }

    /// Sign an `id_token` with the currently active `kid`.
    ///
    /// # Errors
    /// Returns [`LtiError`] if RSA signing fails.
    pub fn sign_id_token(&self, claims: &Value) -> Result<String, LtiError> {
        let kid = self.active_kid();
        self.sign_id_token_with_kid(&kid, claims)
    }

    /// Sign an `id_token` with an explicit `kid`.
    ///
    /// # Errors
    /// Returns [`LtiError`] if RSA signing fails.
    pub fn sign_id_token_with_kid(&self, kid: &str, claims: &Value) -> Result<String, LtiError> {
        let header = json!({"alg": "RS256", "typ": "JWT", "kid": kid});
        jwt::sign_rs256(TEST_KEY, &header, claims)
    }

    /// Build a valid LTI 1.3 `LtiResourceLinkRequest` claims payload.
    #[must_use]
    pub fn default_claims(
        &self,
        nonce: &str,
        now_unix: i64,
        target_link_uri: &str,
        lineitem: Option<&str>,
        scopes: &[&str],
    ) -> Value {
        let client_id = lock(&self.state).client_id.clone();
        let mut claims = json!({
            "iss": self.issuer(),
            "aud": client_id,
            "sub": "user-1",
            "name": "Ada Lovelace",
            "exp": now_unix + 600,
            "iat": now_unix - 10,
            "nonce": nonce,
            "https://purl.imsglobal.org/spec/lti/claim/message_type": "LtiResourceLinkRequest",
            "https://purl.imsglobal.org/spec/lti/claim/version": "1.3.0",
            "https://purl.imsglobal.org/spec/lti/claim/deployment_id": "deployment-1",
            "https://purl.imsglobal.org/spec/lti/claim/target_link_uri": target_link_uri,
            "https://purl.imsglobal.org/spec/lti/claim/context": {"id": "context-1"},
            "https://purl.imsglobal.org/spec/lti/claim/resource_link": {"id": "link-1"},
            "https://purl.imsglobal.org/spec/lti/claim/roles": [
                "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner"
            ],
        });
        if let Some(lineitem) = lineitem {
            claims["https://purl.imsglobal.org/spec/lti-ags/claim/endpoint"] = json!({
                "lineitem": lineitem,
                "lineitems": format!("http://{}/ags/lineitems", self.addr),
                "scope": scopes,
            });
        }
        claims
    }

    #[must_use]
    pub fn violations(&self) -> Vec<Violation> {
        lock(&self.state).violations.clone()
    }

    #[must_use]
    pub fn scores(&self) -> Vec<AgsScoreRecord> {
        lock(&self.state).scores.clone()
    }

    #[must_use]
    pub fn token_requests_count(&self) -> usize {
        lock(&self.state).token_requests
    }

    #[must_use]
    pub fn jwks_requests_count(&self) -> usize {
        lock(&self.state).jwks_requests
    }

    #[must_use]
    pub fn oidc_requests_count(&self) -> usize {
        lock(&self.state).oidc_requests
    }

    #[must_use]
    pub fn last_oidc_params(&self) -> Option<BTreeMap<String, String>> {
        lock(&self.state).last_oidc_params.clone()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn unix_now() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

fn record_violation(
    state: &Arc<Mutex<State>>,
    call_index: usize,
    rule: &'static str,
    element: impl Into<String>,
    message: impl Into<String>,
    error_code: Option<&str>,
) {
    lock(state).violations.push(Violation {
        standard: "lti13",
        rule,
        call_index,
        element: element.into(),
        message: message.into(),
        error_code: error_code.map(str::to_string),
    });
}

fn handle_request(state: &Arc<Mutex<State>>, addr: SocketAddr, request: &Request) -> Response {
    let call_index = {
        let mut guard = lock(state);
        guard.call_counter += 1;
        guard.call_counter
    };

    if request.method == "GET" && request.path == "/jwks" {
        return handle_jwks(state, call_index);
    }
    if request.method == "GET" && request.path == "/oidc/auth" {
        return handle_oidc_auth(state, call_index, request);
    }
    if request.method == "POST" && request.path == "/oauth/token" {
        return handle_oauth_token(state, addr, call_index, request);
    }
    if request.method == "POST" && request.path.starts_with("/ags/lineitems/") {
        return handle_ags_score(state, call_index, request);
    }
    if request.method == "GET" && request.path.starts_with("/nrps/") {
        return handle_class_list(state, call_index, request);
    }
    Response::text(404, "not found")
}

fn handle_jwks(state: &Arc<Mutex<State>>, call_index: usize) -> Response {
    let active_kid = {
        let mut guard = lock(state);
        guard.jwks_requests += 1;
        guard.active_kid.clone()
    };
    let Ok(pair) = RsaKeyPair::from_pkcs8(TEST_KEY) else {
        record_violation(
            state,
            call_index,
            "LTI13-PLATFORM-KEY",
            "/jwks",
            "failed to parse platform RSA key",
            Some("500"),
        );
        return Response::text(500, "invalid platform key");
    };
    let public = ring::rsa::PublicKeyComponents::<Vec<u8>>::from(pair.public());
    let jwks = json!({
        "keys": [{
            "kty": "RSA",
            "alg": "RS256",
            "use": "sig",
            "kid": active_kid,
            "n": jwt::base64url_encode(&public.n),
            "e": jwt::base64url_encode(&public.e),
        }]
    });
    Response::json(200, &jwks)
}

fn handle_oidc_auth(state: &Arc<Mutex<State>>, call_index: usize, request: &Request) -> Response {
    let expected_client_id = {
        let mut guard = lock(state);
        guard.oidc_requests += 1;
        guard.last_oidc_params = Some(request.query.clone());
        guard.client_id.clone()
    };

    let exact_checks = [
        ("scope", "openid"),
        ("response_type", "id_token"),
        ("response_mode", "form_post"),
        ("prompt", "none"),
        ("client_id", expected_client_id.as_str()),
    ];
    for (param, expected) in exact_checks {
        if request.query.get(param).map(String::as_str) != Some(expected) {
            record_violation(
                state,
                call_index,
                "LTI13-OIDC-PARAM",
                param,
                format!(
                    "expected {param}={expected:?}, got {:?}",
                    request.query.get(param)
                ),
                Some("400"),
            );
            return Response::text(400, format!("invalid {param}"));
        }
    }
    for param in ["redirect_uri", "state", "nonce", "login_hint"] {
        if request
            .query
            .get(param)
            .is_none_or(|value| value.is_empty())
        {
            record_violation(
                state,
                call_index,
                "LTI13-OIDC-PARAM",
                param,
                format!("missing or empty {param}"),
                Some("400"),
            );
            return Response::text(400, format!("missing {param}"));
        }
    }
    Response::text(200, "oidc ok")
}

fn handle_oauth_token(
    state: &Arc<Mutex<State>>,
    addr: SocketAddr,
    call_index: usize,
    request: &Request,
) -> Response {
    let (expected_client_id, tool_jwks_url) = {
        let mut guard = lock(state);
        guard.token_requests += 1;
        (guard.client_id.clone(), guard.tool_jwks_url.clone())
    };
    if lock(state).refuse_tokens {
        return Response::json(401, &json!({"error": "invalid_client"}));
    }
    let Some(body) = request.body_text() else {
        record_violation(
            state,
            call_index,
            "LTI13-OAUTH-BODY",
            "body",
            "token request body is not UTF-8",
            Some("400"),
        );
        return Response::text(400, "invalid body");
    };
    let form = parse_form(body);
    if form.get("grant_type").map(String::as_str) != Some("client_credentials") {
        record_violation(
            state,
            call_index,
            "LTI13-OAUTH-GRANT",
            "grant_type",
            format!("unexpected grant_type {:?}", form.get("grant_type")),
            Some("400"),
        );
        return Response::text(400, "invalid grant_type");
    }
    if form.get("client_assertion_type").map(String::as_str) != Some(ASSERTION_TYPE) {
        record_violation(
            state,
            call_index,
            "LTI13-OAUTH-ASSERTION-TYPE",
            "client_assertion_type",
            format!(
                "unexpected client_assertion_type {:?}",
                form.get("client_assertion_type")
            ),
            Some("400"),
        );
        return Response::text(400, "invalid client_assertion_type");
    }
    let Some(scope) = form.get("scope").filter(|s| !s.is_empty()).cloned() else {
        record_violation(
            state,
            call_index,
            "LTI13-OAUTH-SCOPE",
            "scope",
            "missing or empty scope",
            Some("400"),
        );
        return Response::text(400, "missing scope");
    };
    let Some(assertion) = form.get("client_assertion") else {
        record_violation(
            state,
            call_index,
            "LTI13-OAUTH-ASSERTION",
            "client_assertion",
            "missing client_assertion",
            Some("400"),
        );
        return Response::text(400, "missing client_assertion");
    };
    let Some(jwks_url) = tool_jwks_url else {
        record_violation(
            state,
            call_index,
            "LTI13-TOOL-JWKS",
            "tool_jwks_url",
            "tool_jwks_url not configured on StrictLtiPlatform",
            Some("500"),
        );
        return Response::text(500, "tool_jwks_url not configured");
    };
    let Ok(jwks_text) = fetch_text(&jwks_url) else {
        record_violation(
            state,
            call_index,
            "LTI13-TOOL-JWKS",
            "tool_jwks_url",
            format!("failed to fetch tool JWKS from {jwks_url}"),
            Some("502"),
        );
        return Response::text(502, "failed to fetch tool JWKS");
    };
    let expected_aud = format!("http://{addr}/oauth/token");
    if let Err((rule, element, message)) = verify_client_assertion(
        state,
        assertion,
        &jwks_text,
        &expected_client_id,
        &expected_aud,
    ) {
        record_violation(state, call_index, rule, element, message, Some("400"));
        return Response::text(400, "invalid client_assertion");
    }

    static TOKEN_SEQ: AtomicUsize = AtomicUsize::new(1);
    let token = format!("lti-tok-{}", TOKEN_SEQ.fetch_add(1, Ordering::SeqCst));
    lock(state)
        .issued_tokens
        .insert(token.clone(), scope.clone());
    Response::json(
        200,
        &json!({
            "access_token": token,
            "token_type": "Bearer",
            "expires_in": 3600,
            "scope": scope,
        }),
    )
}

/// The claims of a token signed with one of the tool's published keys.
fn verify_tool_jwt(
    token: &str,
    tool_jwks: &str,
) -> Result<Value, (&'static str, &'static str, String)> {
    let (header_b64, payload_b64, sig_b64) =
        jwt::split_jwt(token).map_err(|e| ("LTI13-JWT-FORMAT", "token", e.to_string()))?;
    let header_bytes = jwt::base64url_decode(header_b64)
        .map_err(|e| ("LTI13-JWT-HEADER", "header", e.to_string()))?;
    let header: Value = serde_json::from_slice(&header_bytes)
        .map_err(|e| ("LTI13-JWT-HEADER", "header", e.to_string()))?;
    if header.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err((
            "LTI13-JWT-ALG",
            "header.alg",
            format!("expected RS256, got {:?}", header.get("alg")),
        ));
    }
    let kid = header.get("kid").and_then(Value::as_str);
    let jwks: Value =
        serde_json::from_str(tool_jwks).map_err(|e| ("LTI13-TOOL-JWKS", "jwks", e.to_string()))?;
    let keys = jwks.get("keys").and_then(Value::as_array).ok_or((
        "LTI13-TOOL-JWKS",
        "jwks.keys",
        "missing keys array".into(),
    ))?;
    let jwk = keys
        .iter()
        .find(|k| kid.is_none_or(|want| k.get("kid").and_then(Value::as_str) == Some(want)))
        .ok_or((
            "LTI13-TOOL-JWKS",
            "jwks.keys",
            format!("kid {kid:?} not found"),
        ))?;
    let n = jwk.get("n").and_then(Value::as_str).ok_or((
        "LTI13-TOOL-JWKS",
        "jwk.n",
        "missing n".into(),
    ))?;
    let e = jwk.get("e").and_then(Value::as_str).ok_or((
        "LTI13-TOOL-JWKS",
        "jwk.e",
        "missing e".into(),
    ))?;
    let n_bytes =
        jwt::base64url_decode(n).map_err(|err| ("LTI13-TOOL-JWKS", "jwk.n", err.to_string()))?;
    let e_bytes =
        jwt::base64url_decode(e).map_err(|err| ("LTI13-TOOL-JWKS", "jwk.e", err.to_string()))?;
    let sig_bytes = jwt::base64url_decode(sig_b64)
        .map_err(|err| ("LTI13-JWT-SIG", "signature", err.to_string()))?;
    let signing_input = format!("{header_b64}.{payload_b64}");
    jwt::verify_rs256(&n_bytes, &e_bytes, signing_input.as_bytes(), &sig_bytes)
        .map_err(|err| ("LTI13-JWT-SIG", "signature", err.to_string()))?;

    let payload_bytes = jwt::base64url_decode(payload_b64)
        .map_err(|err| ("LTI13-JWT-PAYLOAD", "payload", err.to_string()))?;
    serde_json::from_slice(&payload_bytes)
        .map_err(|err| ("LTI13-JWT-PAYLOAD", "payload", err.to_string()))
}

fn verify_client_assertion(
    state: &Arc<Mutex<State>>,
    assertion: &str,
    tool_jwks: &str,
    expected_client_id: &str,
    expected_aud: &str,
) -> Result<(), (&'static str, &'static str, String)> {
    let claims = verify_tool_jwt(assertion, tool_jwks)?;

    if claims.get("iss").and_then(Value::as_str) != Some(expected_client_id) {
        return Err((
            "LTI13-JWT-ISS",
            "iss",
            format!(
                "expected {expected_client_id:?}, got {:?}",
                claims.get("iss")
            ),
        ));
    }
    if claims.get("sub").and_then(Value::as_str) != Some(expected_client_id) {
        return Err((
            "LTI13-JWT-SUB",
            "sub",
            format!(
                "expected {expected_client_id:?}, got {:?}",
                claims.get("sub")
            ),
        ));
    }
    if claims.get("aud").and_then(Value::as_str) != Some(expected_aud) {
        return Err((
            "LTI13-JWT-AUD",
            "aud",
            format!("expected {expected_aud:?}, got {:?}", claims.get("aud")),
        ));
    }
    let iat = claims.get("iat").and_then(Value::as_i64).ok_or((
        "LTI13-JWT-EXP",
        "iat",
        "missing iat".into(),
    ))?;
    let exp = claims.get("exp").and_then(Value::as_i64).ok_or((
        "LTI13-JWT-EXP",
        "exp",
        "missing exp".into(),
    ))?;
    let now = unix_now();
    if exp <= iat || exp - iat > 300 || exp <= now {
        return Err((
            "LTI13-JWT-EXP",
            "exp",
            format!("invalid lifetime iat={iat}, exp={exp}, now={now}"),
        ));
    }
    let jti = claims
        .get("jti")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or(("LTI13-JWT-JTI", "jti", "missing or empty jti".into()))?;
    let mut guard = lock(state);
    if !guard.seen_jtis.insert(jti.to_string()) {
        return Err(("LTI13-JWT-JTI", "jti", format!("reused jti {jti:?}")));
    }
    Ok(())
}

/// The status a test asked for: of this line item for good, or of the next score.
fn take_injected_status(state: &Arc<Mutex<State>>, path: &str) -> Option<u16> {
    let mut state = lock(state);
    if state
        .dead_lineitem
        .as_deref()
        .is_some_and(|dead| path.starts_with(dead))
    {
        return Some(404);
    }
    state.queued_score_statuses.pop_front()
}

/// Whether the request carries a token issued for `scope`.
fn has_token(state: &Arc<Mutex<State>>, request: &Request, scope: &str) -> bool {
    request
        .headers
        .get("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|token| {
            lock(state)
                .issued_tokens
                .get(token)
                .is_some_and(|scopes| scopes.split(' ').any(|issued| issued == scope))
        })
}

fn handle_class_list(state: &Arc<Mutex<State>>, call_index: usize, request: &Request) -> Response {
    lock(state).class_requests += 1;
    if !has_token(state, request, CLASS_SCOPE) {
        record_violation(
            state,
            call_index,
            "LTI13-NRPS-AUTH",
            "authorization",
            "missing Bearer token with the class list scope",
            Some("401"),
        );
        return Response::text(401, "unauthorized");
    }
    if request.headers.get("accept").map(String::as_str) != Some(CLASS_CONTENT_TYPE) {
        record_violation(
            state,
            call_index,
            "LTI13-NRPS-ACCEPT",
            "accept",
            format!("expected {CLASS_CONTENT_TYPE}"),
            Some("406"),
        );
        return Response::text(406, "not acceptable");
    }
    let state = lock(state);
    let base = state.issuer.clone().unwrap_or_default();
    let page: usize = request
        .query
        .get("page")
        .and_then(|page| page.parse().ok())
        .unwrap_or(0);
    let start = page.saturating_mul(state.class_page_size);
    let members: Vec<&Value> = state
        .class_members
        .iter()
        .skip(start)
        .take(state.class_page_size)
        .collect();
    let mut response = Response::json(
        200,
        &json!({
            "id": format!("{base}{}", request.path),
            "context": {"id": state.class_context},
            "members": members,
        }),
    );
    let more = start.saturating_add(state.class_page_size) < state.class_members.len();
    let next = state.class_next.clone().or_else(|| {
        more.then(|| format!("{base}{}?page={}", request.path, page.saturating_add(1)))
    });
    if let Some(next) = next {
        response
            .headers
            .push(("Link".into(), format!("<{next}>; rel=\"next\"")));
    }
    response
}

fn handle_ags_score(state: &Arc<Mutex<State>>, call_index: usize, request: &Request) -> Response {
    if let Some(status) = take_injected_status(state, &request.path) {
        return Response::text(status, format!("injected status {status}"));
    }
    if request.path.contains("//") {
        record_violation(
            state,
            call_index,
            "LTI13-AGS-DOUBLE-SLASH",
            "url",
            format!("AGS score URL contains '//': {}", request.path),
            Some("400"),
        );
        return Response::text(400, "double slash in AGS URL");
    }
    if !request.path.ends_with("/scores") {
        return Response::text(404, "not found");
    }

    if !has_token(state, request, SCORE_SCOPE) {
        record_violation(
            state,
            call_index,
            "LTI13-AGS-AUTH",
            "authorization",
            "missing or unknown Bearer token",
            Some("401"),
        );
        return Response::text(401, "unauthorized");
    }

    let content_type = request
        .headers
        .get("content-type")
        .map(String::as_str)
        .unwrap_or("");
    let media_type = content_type.split(';').next().map(str::trim).unwrap_or("");
    if !media_type.eq_ignore_ascii_case(SCORE_CONTENT_TYPE) {
        record_violation(
            state,
            call_index,
            "LTI13-AGS-CONTENT-TYPE",
            "content-type",
            format!("expected {SCORE_CONTENT_TYPE}, got {content_type:?}"),
            Some("415"),
        );
        return Response::text(415, "unsupported media type");
    }

    let payload: Value = match serde_json::from_slice(&request.body) {
        Ok(value) => value,
        Err(err) => {
            record_violation(
                state,
                call_index,
                "LTI13-AGS-JSON",
                "body",
                format!("invalid JSON: {err}"),
                Some("400"),
            );
            return Response::text(400, "invalid JSON");
        }
    };

    if let Err((rule, element, message)) = validate_score_payload(&payload) {
        record_violation(state, call_index, rule, element, message, Some("400"));
        return Response::text(400, "invalid AGS score payload");
    }

    let mut state = lock(state);
    let text = |name: &str| {
        let value = payload.get(name).and_then(Value::as_str);
        value.unwrap_or_default().to_string()
    };
    let key = (request.path.clone(), text("userId"));
    let time = text("timestamp");
    if state
        .score_times
        .get(&key)
        .is_some_and(|last| *last >= time)
    {
        state.score_conflicts += 1;
        return Response::text(409, "a result that is not older is already here");
    }
    state.score_times.insert(key, time);
    state.scores.push(AgsScoreRecord {
        path: request.path.clone(),
        query: request.query.clone(),
        payload,
    });
    Response::status(204)
}

fn validate_score_payload(payload: &Value) -> Result<(), (&'static str, &'static str, String)> {
    if payload
        .get("userId")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        return Err((
            "LTI13-AGS-USERID",
            "userId",
            "missing or empty userId".into(),
        ));
    }
    let activity = payload.get("activityProgress").and_then(Value::as_str);
    if !matches!(
        activity,
        Some("Initialized" | "Started" | "InProgress" | "Submitted" | "Completed")
    ) {
        return Err((
            "LTI13-AGS-ACTIVITY-PROGRESS",
            "activityProgress",
            format!("invalid activityProgress {activity:?}"),
        ));
    }
    let grading = payload.get("gradingProgress").and_then(Value::as_str);
    if !matches!(
        grading,
        Some("FullyGraded" | "Pending" | "PendingManual" | "Failed" | "NotReady")
    ) {
        return Err((
            "LTI13-AGS-GRADING-PROGRESS",
            "gradingProgress",
            format!("invalid gradingProgress {grading:?}"),
        ));
    }
    let ts = payload
        .get("timestamp")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !is_rfc3339_like(ts) {
        return Err((
            "LTI13-AGS-TIMESTAMP",
            "timestamp",
            format!("invalid RFC 3339 timestamp {ts:?}"),
        ));
    }
    match (payload.get("scoreGiven"), payload.get("scoreMaximum")) {
        (Some(given), Some(max)) => {
            let Some(g) = given.as_f64() else {
                return Err((
                    "LTI13-AGS-SCORE",
                    "scoreGiven",
                    "scoreGiven is not a number".into(),
                ));
            };
            let Some(m) = max.as_f64() else {
                return Err((
                    "LTI13-AGS-SCORE",
                    "scoreMaximum",
                    "scoreMaximum is not a number".into(),
                ));
            };
            if g < 0.0 || m <= 0.0 {
                return Err((
                    "LTI13-AGS-SCORE",
                    "scoreGiven",
                    format!("invalid score range scoreGiven={g}, scoreMaximum={m}"),
                ));
            }
        }
        (Some(_), None) => {
            return Err((
                "LTI13-AGS-SCORE",
                "scoreMaximum",
                "scoreGiven requires scoreMaximum".into(),
            ));
        }
        (None, Some(_)) => {
            return Err((
                "LTI13-AGS-SCORE",
                "scoreMaximum",
                "scoreMaximum requires scoreGiven".into(),
            ));
        }
        (None, None) => {}
    }
    Ok(())
}

fn is_rfc3339_like(ts: &str) -> bool {
    let Some((date, time)) = ts.split_once('T') else {
        return false;
    };
    let date_parts: Vec<&str> = date.split('-').collect();
    if date_parts.len() != 3
        || date_parts[0].len() != 4
        || date_parts[1].len() != 2
        || date_parts[2].len() != 2
        || !date_parts
            .iter()
            .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    time.ends_with('Z') && time.len() >= 9
}

fn fetch_text(url: &str) -> Result<String, String> {
    let mut response = ureq::get(url)
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| e.to_string())?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?;
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
