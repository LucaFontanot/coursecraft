//! Routes, sessions and the accept loop for the LTI tool server.

use std::collections::BTreeMap;
use std::io::{ErrorKind, Read as _, Seek as _, SeekFrom};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use coursecraft_lti::{
    GradeReport, GradeStatus, Launch, LtiError, Message, ResourceLaunch, ToolConfig,
    ToolSigningKey, client_assertion_with_key, is_instructor, login_redirect, token_request_body,
    tool_jwks_with_key, validate_message,
};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};

use crate::class_page::{can_read_class, class_page};
use crate::courses::{NoCourse, ServedCourse, Target, course_for_path, course_for_target};
use crate::http::{
    REQUEST_READ_TIMEOUT, Request, Response, content_type_for, parse_form, percent_decode_path,
    read_request,
};
use crate::pages::page;
use crate::pick::{PendingPick, offer, picked};
use crate::sending::{score, start_sender};
use crate::state::{StateStore, class_key};

const MAX_CONNECTIONS: usize = 64;
const WRITE_TIMEOUT: Duration = Duration::from_secs(30);
const NETWORK_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
pub(crate) const LOGIN_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_LOGINS: usize = 10_000;
const SESSION_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_SESSIONS: usize = 10_000;
const JWKS_TTL: Duration = Duration::from_secs(60 * 60);
const JWKS_REFRESH_COOLDOWN: Duration = Duration::from_secs(60);
const TOKEN_REFRESH_MARGIN: Duration = Duration::from_secs(60);
const STATE_COOKIE: &str = "cc_lti_state";
pub(crate) const SCORE_SCOPE: &str = "https://purl.imsglobal.org/spec/lti-ags/scope/score";
const MAX_PLATFORM_BODY: u64 = 2 * 1024 * 1024;

struct PendingLogin {
    nonce: String,
    expires: Instant,
}

/// What a platform access token is valid for: one platform, endpoint, client and scope set.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct TokenCacheKey {
    issuer: String,
    token_url: String,
    client_id: String,
    scopes: Vec<String>,
}

impl TokenCacheKey {
    /// Build the key from the tool configuration and the (unsorted) scopes asked for.
    pub(crate) fn new(cfg: &ToolConfig, scopes: &[String]) -> Self {
        let mut scopes = scopes.to_vec();
        scopes.sort();
        scopes.dedup();
        Self {
            issuer: cfg.issuer.clone(),
            token_url: cfg.auth_token_url.clone(),
            client_id: cfg.client_id.clone(),
            scopes,
        }
    }
}

struct CachedToken {
    token: String,
    expires: Instant,
}

#[derive(Clone)]
pub(crate) struct Session {
    pub(crate) launch: Launch,
    pub(crate) created: Instant,
    /// The path segment of the launched course.
    pub(crate) course: String,
    /// The `https` class list address of the signed launch.
    pub(crate) class_list_url: Option<String>,
}

struct JwksCache {
    jwks: String,
    expires: Instant,
    last_kid_refresh: Option<Instant>,
}

/// State shared by every connection thread.
pub struct Shared {
    pub(crate) cfg: ToolConfig,
    pub(crate) signing_key: ToolSigningKey,
    jwks_json: String,
    /// Never empty.
    pub(crate) courses: Vec<ServedCourse>,
    pub(crate) state: StateStore,
    /// An instructor's launch opens the class list, not the course.
    class_list_first: bool,
    pub(crate) picks: Mutex<BTreeMap<String, PendingPick>>,
    logins: Mutex<BTreeMap<String, PendingLogin>>,
    sessions: Mutex<BTreeMap<String, Session>>,
    tokens: Mutex<BTreeMap<TokenCacheKey, CachedToken>>,
    jwks: Mutex<Option<JwksCache>>,
    /// Test only: an `https` origin and the local address that plays it.
    #[cfg(test)]
    platform_alias: Mutex<Option<(String, String)>>,
}

impl Shared {
    /// The path the browser uses for `relative`, below the tool's own prefix.
    pub(crate) fn tool_path(&self, relative: &str) -> String {
        let prefix = tool_path_prefix(&self.cfg.tool_url);
        if prefix.is_empty() {
            format!("/{relative}")
        } else {
            format!("/{prefix}/{relative}")
        }
    }

    /// The path of a course's first page, with the learner's name for the player.
    pub(crate) fn course_location(&self, course: &ServedCourse, name: Option<&str>) -> String {
        let base = self.tool_path(&format!("{}/index.html", course.segment()));
        match name.filter(|name| !name.trim().is_empty()) {
            Some(name) => format!("{base}?name={}", encode_query(name)),
            None => base,
        }
    }

    /// The session behind a cookie, unless it is unknown or too old.
    fn live_session(&self, cookie: &str) -> Option<Session> {
        let mut sessions = lock(&self.sessions);
        let session = sessions.get(cookie)?;
        if session.created + SESSION_TTL <= Instant::now() {
            sessions.remove(cookie);
            return None;
        }
        Some(session.clone())
    }

    /// The live session of `course` in this browser.
    pub(crate) fn session_of(&self, course: &ServedCourse, request: &Request) -> Option<Session> {
        self.live_session(request.cookie(&course.cookie_name())?)
            .filter(|session| session.course == course.segment())
    }

    /// The session a score belongs to.
    ///
    /// The `Referer` tells which course sent it. Without one, a browser with
    /// several courses open gives no answer rather than a wrong one.
    pub(crate) fn score_session(&self, request: &Request) -> Option<Session> {
        if let Some(course) = self.referring_course(request) {
            return self.session_of(course, request);
        }
        let mut found = self
            .courses
            .iter()
            .filter_map(|course| self.session_of(course, request));
        let session = found.next()?;
        found.next().is_none().then_some(session)
    }

    fn referring_course(&self, request: &Request) -> Option<&ServedCourse> {
        let (_, rest) = request.headers.get("referer")?.split_once("://")?;
        let path = rest.get(rest.find('/')?..)?;
        let prefix = tool_path_prefix(&self.cfg.tool_url);
        let path = if prefix.is_empty() {
            path
        } else {
            path.strip_prefix('/')?.strip_prefix(prefix)?
        };
        course_for_path(&self.courses, path).map(|(course, _)| course)
    }

    /// The stored name of the class a launch belongs to, if it has a context.
    pub(crate) fn class_of(&self, launch: &Launch) -> Option<String> {
        let context = launch.context_id.as_deref()?;
        Some(class_key(&self.cfg.issuer, &launch.deployment_id, context))
    }

    /// Remember how far a learner got, for the class list.
    pub(crate) fn record_result(&self, session: &Session, report: GradeReport) {
        let Some(class) = self.class_of(&session.launch) else {
            return;
        };
        let saved = self
            .state
            .record(&class, &session.course, &session.launch.subject, report);
        if let Err(error) = saved {
            eprintln!("coursecraft-lti: class progress could not be saved: {error}");
        }
    }

    #[cfg(not(test))]
    pub(crate) fn platform_address(&self, url: &str) -> String {
        url.to_string()
    }

    #[cfg(test)]
    pub(crate) fn platform_address(&self, url: &str) -> String {
        match lock(&self.platform_alias).as_ref() {
            Some((origin, local)) => url.replacen(origin.as_str(), local, 1),
            None => url.to_string(),
        }
    }
}

/// What a server offers and where it remembers results.
pub(crate) struct Serving {
    pub(crate) courses: Vec<ServedCourse>,
    pub(crate) state: StateStore,
    pub(crate) class_list_first: bool,
}

/// A bound LTI server. Call [`Server::run`] to accept connections.
pub struct Server {
    listener: TcpListener,
    shared: Arc<Shared>,
}

impl Server {
    /// Bind `listen` and serve one course, remembering nothing after the run.
    ///
    /// # Errors
    /// Returns the bind error, such as an address already in use, or an invalid
    /// signing key.
    pub fn bind(cfg: ToolConfig, course_dir: PathBuf, listen: &str) -> std::io::Result<Self> {
        let serving = Serving {
            courses: vec![ServedCourse::single(course_dir)],
            state: StateStore::memory(),
            class_list_first: false,
        };
        Self::bind_with(cfg, serving, listen)
    }

    /// Bind `listen` and serve what `serving` holds.
    pub(crate) fn bind_with(
        cfg: ToolConfig,
        serving: Serving,
        listen: &str,
    ) -> std::io::Result<Self> {
        if serving.courses.is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "no course to serve",
            ));
        }
        let signing_key = ToolSigningKey::from_pkcs8(&cfg.private_key_pkcs8)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;
        let jwks_json = tool_jwks_with_key(&signing_key, &cfg.key_id)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e.to_string()))?;
        let listener = TcpListener::bind(listen)?;
        Ok(Self {
            listener,
            shared: Arc::new(Shared {
                cfg,
                signing_key,
                jwks_json,
                courses: serving.courses,
                state: serving.state,
                class_list_first: serving.class_list_first,
                picks: Mutex::new(BTreeMap::new()),
                logins: Mutex::new(BTreeMap::new()),
                sessions: Mutex::new(BTreeMap::new()),
                tokens: Mutex::new(BTreeMap::new()),
                jwks: Mutex::new(None),
                #[cfg(test)]
                platform_alias: Mutex::new(None),
            }),
        })
    }

    /// The address actually bound, useful when `listen` used port 0.
    ///
    /// # Errors
    /// Returns the underlying `local_addr` error.
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// A handle to the state behind the server, for tests.
    #[must_use]
    pub fn shared(&self) -> Arc<Shared> {
        Arc::clone(&self.shared)
    }

    /// Accept connections forever, one thread per connection.
    ///
    /// # Errors
    /// Returns only an unrecoverable listener error, or a failure to start the
    /// thread that sends waiting grades; individual connection errors are ignored.
    pub fn run(self) -> std::io::Result<()> {
        start_sender(Arc::downgrade(&self.shared))?;
        let active = Arc::new(AtomicUsize::new(0));
        for connection in self.listener.incoming() {
            let mut stream = match connection {
                Ok(stream) => stream,
                Err(_) => continue,
            };
            if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
                let _ = Response::status(503).write(&mut stream);
                continue;
            }
            active.fetch_add(1, Ordering::SeqCst);
            let shared = Arc::clone(&self.shared);
            let finished = Arc::clone(&active);
            let spawned = std::thread::Builder::new()
                .name("coursecraft-lti".into())
                .spawn(move || {
                    handle_connection(&mut stream, &shared);
                    finished.fetch_sub(1, Ordering::SeqCst);
                });
            if spawned.is_err() {
                active.fetch_sub(1, Ordering::SeqCst);
            }
        }
        Ok(())
    }
}

fn handle_connection(stream: &mut TcpStream, shared: &Shared) {
    let _ = stream.set_read_timeout(Some(REQUEST_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
    let _ = stream.set_nodelay(true);

    // Last line of defence: a bug in one connection must not take the server
    // down. The handler itself is written to be panic-free.
    let outcome = catch_unwind(AssertUnwindSafe(|| match read_request(stream) {
        Ok(request) => {
            let response = handle(shared, &request);
            (request.method, request.path, response)
        }
        Err(error) => ("-".into(), "-".into(), read_error_response(error)),
    }));
    let (method, path, response) = match outcome {
        Ok(outcome) => outcome,
        Err(_) => (
            "-".into(),
            "-".into(),
            Response::text(500, "internal server error"),
        ),
    };
    // One line per request, deliberately without the body.
    eprintln!("{method} {path} {}", response.status);
    let _ = response.write(stream);
}

fn read_error_response(error: crate::http::ReadError) -> Response {
    match error {
        crate::http::ReadError::TooLarge => Response::text(413, "request is too large"),
        crate::http::ReadError::BadRequest(message) => Response::text(400, message),
        crate::http::ReadError::Io(error) => Response::text(400, error.to_string()),
    }
}

fn handle(shared: &Shared, request: &Request) -> Response {
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/.well-known/jwks.json") => jwks_response(shared),
        ("GET" | "POST", "/lti/login") => login(shared, request),
        ("POST", "/lti/launch") => launch(shared, request),
        ("POST", "/lti/score") => score(shared, request),
        ("GET", "/lti/health") => Response::text(200, "ok"),
        ("POST", "/lti/pick") => picked(shared, request),
        ("GET", "/lti/class") => class_page(shared, request),
        (
            _,
            "/.well-known/jwks.json"
            | "/lti/login"
            | "/lti/launch"
            | "/lti/score"
            | "/lti/health"
            | "/lti/pick"
            | "/lti/class",
        ) => Response::text(405, "method not allowed"),
        (method, path) => match course_for_path(&shared.courses, path) {
            Some((served, file)) if method == "GET" => course(served, request, file),
            Some(_) => Response::text(405, "method not allowed"),
            None => Response::text(404, "not found"),
        },
    }
}

fn jwks_response(shared: &Shared) -> Response {
    Response::file(shared.jwks_json.as_bytes().to_vec(), "application/json")
}

fn login(shared: &Shared, request: &Request) -> Response {
    let mut params = request.query.clone();
    if request.method == "POST"
        && let Some(text) = request.body_text()
    {
        for (key, value) in parse_form(text) {
            params.insert(key, value);
        }
    }
    let (Some(iss), Some(login_hint), Some(target_link_uri)) = (
        params.get("iss"),
        params.get("login_hint"),
        params.get("target_link_uri"),
    ) else {
        return Response::text(400, "iss, login_hint and target_link_uri are required");
    };
    let login_request = coursecraft_lti::LoginRequest {
        iss: iss.clone(),
        login_hint: login_hint.clone(),
        target_link_uri: target_link_uri.clone(),
        lti_message_hint: params.get("lti_message_hint").cloned(),
        client_id: params.get("client_id").cloned(),
    };
    let state = match random_token() {
        Ok(token) => token,
        Err(error) => return Response::text(500, error.to_string()),
    };
    let nonce = match random_token() {
        Ok(token) => token,
        Err(error) => return Response::text(500, error.to_string()),
    };
    let url = match login_redirect(&shared.cfg, &login_request, &state, &nonce) {
        Ok(url) => url,
        Err(error) => return Response::text(400, error.to_string()),
    };
    let now = Instant::now();
    {
        let mut logins = lock(&shared.logins);
        logins.retain(|_, pending| pending.expires > now);
        while logins.len() >= MAX_LOGINS {
            let Some(oldest) = logins
                .iter()
                .min_by_key(|(_, pending)| pending.expires)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            logins.remove(&oldest);
        }
        logins.insert(
            state.clone(),
            PendingLogin {
                nonce,
                expires: now + LOGIN_TTL,
            },
        );
    }
    let mut response = Response::redirect(&url);
    response.set_state_cookie(
        &state_cookie_value(&state),
        &cookie_path(&shared.cfg.tool_url),
    );
    response
}

fn launch(shared: &Shared, request: &Request) -> Response {
    let form = request.body_text().map(parse_form).unwrap_or_default();
    let (Some(state), Some(id_token)) = (form.get("state"), form.get("id_token")) else {
        return Response::text(400, "state and id_token are required");
    };
    let expected_cookie = state_cookie_value(state);
    let Some(cookie) = request.cookie(STATE_COOKIE) else {
        return Response::text(400, "missing state cookie");
    };
    if !constant_time_eq(cookie.as_bytes(), expected_cookie.as_bytes()) {
        return Response::text(400, "invalid state cookie");
    }
    let now = Instant::now();
    let pending = {
        let mut logins = lock(&shared.logins);
        logins.remove(state)
    };
    let Some(pending) = pending else {
        return Response::text(400, "unknown or expired state");
    };
    if pending.expires <= now {
        return Response::text(400, "unknown or expired state");
    }
    let mut response = match read_message(shared, id_token, &pending.nonce) {
        Ok(Message::ResourceLink(resource)) => open_link(shared, resource),
        Ok(Message::DeepLinking(request)) => offer(shared, request),
        Err(response) => return response,
    };
    // The login state is single use: drop the binding cookie once the token was accepted.
    response.clear_state_cookie(&cookie_path(&shared.cfg.tool_url));
    response
}

/// Validate the platform's token, fetching its keys again once for an unknown key id.
/// The answer to a launch when the platform's keys cannot be read. What the
/// platform said stays in the log.
fn no_platform_keys(message: &str) -> Response {
    eprintln!("coursecraft-lti: the keys of the LMS could not be read: {message}");
    Response::text(
        502,
        "the keys of the LMS could not be read; try again later",
    )
}

fn read_message(shared: &Shared, id_token: &str, nonce: &str) -> Result<Message, Response> {
    let now_unix = unix_now();
    let validate = |jwks: &str| validate_message(&shared.cfg, id_token, jwks, nonce, now_unix);
    let jwks = platform_jwks(shared).map_err(|message| no_platform_keys(&message))?;
    let result = match validate(&jwks) {
        Err(LtiError::UnknownKeyId(kid)) => {
            match refresh_platform_jwks(shared).map_err(|message| no_platform_keys(&message))? {
                Some(fresh) => validate(&fresh),
                None => Err(LtiError::UnknownKeyId(kid)),
            }
        }
        result => result,
    };
    result.map_err(|error| Response::text(400, error.to_string()))
}

/// The page for a launch whose course is not known for certain.
fn no_course(reason: NoCourse, instructor: bool) -> Response {
    let (title, log) = match reason {
        NoCourse::Gone => (
            "This course is no longer offered here",
            "a launch was refused: its link names a course that is not served",
        ),
        NoCourse::Unnamed => (
            "This link does not say which course to open",
            "a launch was refused: its link names no course and several are served; pick the course again in the LMS, or set course_dir",
        ),
    };
    eprintln!("coursecraft-lti: {log}");
    let advice = if instructor {
        "<p>Add the tool again in the LMS and pick the course.</p>"
    } else {
        "<p>Ask your instructor to pick the course again in the LMS.</p>"
    };
    page(404, title, advice)
}

/// Start a session for a launched link and send the browser to its course.
///
/// An instructor goes to the class list instead when the link or the
/// configuration asks for it and the list can be read.
fn open_link(shared: &Shared, resource: ResourceLaunch) -> Response {
    let instructor = is_instructor(&resource.launch.roles);
    let target = course_for_target(
        &shared.courses,
        &shared.cfg.tool_url,
        &resource.target_link_uri,
    );
    let Target { course, class_list } = match target {
        Ok(target) => target,
        Err(reason) => return no_course(reason, instructor),
    };
    if class_list && !instructor {
        return page(
            403,
            "Not allowed",
            "<p>This link is for instructors only.</p>",
        );
    }
    let id = match random_token() {
        Ok(id) => id,
        Err(error) => return Response::text(500, error.to_string()),
    };
    let session = Session {
        launch: resource.launch,
        created: Instant::now(),
        course: course.segment().to_string(),
        class_list_url: resource.class_list_url,
    };
    let wants_class = instructor && (class_list || shared.class_list_first);
    let location = if wants_class && can_read_class(shared, &session) {
        shared.tool_path(&course.class_list_path())
    } else {
        shared.course_location(course, session.launch.name.as_deref())
    };
    if !instructor {
        shared.record_result(
            &session,
            GradeReport {
                percent: None,
                status: GradeStatus::Started,
            },
        );
    }
    insert_session(&mut lock(&shared.sessions), id.clone(), session);
    let mut response = Response::redirect(&location);
    response.set_session_cookie(
        &course.cookie_name(),
        &id,
        &cookie_path(&shared.cfg.tool_url),
    );
    response
}

pub(crate) fn insert_session(
    sessions: &mut BTreeMap<String, Session>,
    id: String,
    session: Session,
) {
    let now = session.created;
    sessions.retain(|_, session| session.created + SESSION_TTL > now);
    while sessions.len() >= MAX_SESSIONS {
        let Some(oldest) = sessions
            .iter()
            .min_by_key(|(_, session)| session.created)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        sessions.remove(&oldest);
    }
    sessions.insert(id, session);
}

fn state_cookie_value(state: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, state.as_bytes());
    URL_SAFE_NO_PAD.encode(digest.as_ref())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub(crate) fn tool_path_prefix(tool_url: &str) -> &str {
    let after_scheme = tool_url
        .split_once("://")
        .map_or(tool_url, |(_, rest)| rest);
    let raw_path = after_scheme.split_once('/').map_or("", |(_, path)| path);
    let path = raw_path.split(['?', '#']).next().unwrap_or("");
    path.trim_matches('/')
}

fn cookie_path(tool_url: &str) -> String {
    let prefix = tool_path_prefix(tool_url);
    if prefix.is_empty() {
        "/".to_string()
    } else {
        format!("/{prefix}")
    }
}

fn encode_query(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn platform_jwks(shared: &Shared) -> Result<String, String> {
    let now = Instant::now();
    {
        let cache = lock(&shared.jwks);
        if let Some(entry) = cache.as_ref()
            && entry.expires > now
        {
            return Ok(entry.jwks.clone());
        }
    }
    let jwks = http_get(&shared.cfg.jwks_url)?;
    let now = Instant::now();
    let mut cache = lock(&shared.jwks);
    *cache = Some(JwksCache {
        jwks: jwks.clone(),
        expires: now + JWKS_TTL,
        last_kid_refresh: None,
    });
    Ok(jwks)
}

fn refresh_platform_jwks(shared: &Shared) -> Result<Option<String>, String> {
    let now = Instant::now();
    {
        let cache = lock(&shared.jwks);
        if let Some(entry) = cache.as_ref()
            && entry
                .last_kid_refresh
                .is_some_and(|last| last + JWKS_REFRESH_COOLDOWN > now)
        {
            return Ok(None);
        }
    }
    let jwks = http_get(&shared.cfg.jwks_url)?;
    let now = Instant::now();
    let mut cache = lock(&shared.jwks);
    *cache = Some(JwksCache {
        jwks: jwks.clone(),
        expires: now + JWKS_TTL,
        last_kid_refresh: Some(now),
    });
    Ok(Some(jwks))
}

const COURSE_CACHE_CONTROL: &str = "public, max-age=3600";

fn course(served: &ServedCourse, request: &Request, relative: &str) -> Response {
    let relative = if relative.is_empty() {
        "index.html"
    } else {
        relative
    };
    let Some(relative) = percent_decode_path(relative) else {
        return Response::text(404, "not found");
    };
    if !is_safe_relative_path(&relative) {
        return Response::text(404, "not found");
    }
    let Ok(canonical_course_dir) = std::fs::canonicalize(served.dir()) else {
        return Response::text(404, "not found");
    };
    let file = served.dir().join(&relative);
    let Ok(canonical_file) = std::fs::canonicalize(&file) else {
        return Response::text(404, "not found");
    };
    if !canonical_file.starts_with(&canonical_course_dir) {
        return Response::text(404, "not found");
    }
    let Ok(meta) = std::fs::metadata(&canonical_file) else {
        return Response::text(404, "not found");
    };
    if !meta.is_file() {
        return Response::text(404, "not found");
    }
    let size = meta.len();
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let etag = format!("\"{size:x}-{mtime_nanos:x}\"");

    if let Some(inm) = request.headers.get("if-none-match")
        && etag_matches(inm, &etag)
    {
        let mut response = Response::status(304);
        response.headers.push(("ETag".into(), etag));
        response
            .headers
            .push(("Cache-Control".into(), COURSE_CACHE_CONTROL.into()));
        return response;
    }

    let content_type = content_type_for(&relative);

    if let Some(range_header) = request.headers.get("range")
        && !range_header.contains(',')
        && let Some(parsed) = parse_byte_range(range_header, size)
    {
        let (start, end) = match parsed {
            Ok(bounds) => bounds,
            Err(()) => {
                let mut response = Response::status(416);
                response
                    .headers
                    .push(("Content-Range".into(), format!("bytes */{size}")));
                return response;
            }
        };
        let len = end.saturating_sub(start).saturating_add(1);
        let Ok(mut opened) = std::fs::File::open(&canonical_file) else {
            return Response::text(404, "not found");
        };
        if opened.seek(SeekFrom::Start(start)).is_err() {
            return Response::text(500, "failed to seek course file");
        }
        let mut buf = Vec::with_capacity(usize::try_from(len).unwrap_or(0).min(1024 * 1024));
        if opened.take(len).read_to_end(&mut buf).is_err() {
            return Response::text(500, "failed to read course file");
        }
        let mut response = Response::file(buf, content_type);
        response.status = 206;
        response.headers.push((
            "Content-Range".into(),
            format!("bytes {start}-{end}/{size}"),
        ));
        response
            .headers
            .push(("Accept-Ranges".into(), "bytes".into()));
        response.headers.push(("ETag".into(), etag));
        response
            .headers
            .push(("Cache-Control".into(), COURSE_CACHE_CONTROL.into()));
        return response;
    }

    match std::fs::read(&canonical_file) {
        Ok(bytes) => {
            let mut response = Response::file(bytes, content_type);
            response
                .headers
                .push(("Accept-Ranges".into(), "bytes".into()));
            response.headers.push(("ETag".into(), etag));
            response
                .headers
                .push(("Cache-Control".into(), COURSE_CACHE_CONTROL.into()));
            response
        }
        Err(_) => Response::text(404, "not found"),
    }
}

fn etag_matches(header: &str, etag: &str) -> bool {
    let trimmed = header.trim();
    if trimmed == "*" {
        return true;
    }
    trimmed.split(',').any(|candidate| candidate.trim() == etag)
}

/// Parse a single `Range: bytes=...` header. Returns `None` if the header is
/// not a `bytes=` range, `Err(())` if unsatisfiable, or `Ok((start, end))` inclusive.
fn parse_byte_range(header: &str, size: u64) -> Option<Result<(u64, u64), ()>> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let (start_str, end_str) = spec.split_once('-')?;
    let start_str = start_str.trim();
    let end_str = end_str.trim();
    if size == 0 {
        return Some(Err(()));
    }
    if start_str.is_empty() {
        let suffix: u64 = end_str.parse().ok()?;
        if suffix == 0 {
            return Some(Err(()));
        }
        let start = size.saturating_sub(suffix);
        return Some(Ok((start, size - 1)));
    }
    let start: u64 = start_str.parse().ok()?;
    if start >= size {
        return Some(Err(()));
    }
    let end = if end_str.is_empty() {
        size - 1
    } else {
        let end: u64 = end_str.parse().ok()?;
        if end < start {
            return Some(Err(()));
        }
        end.min(size - 1)
    };
    Some(Ok((start, end)))
}

pub(crate) fn is_json_content_type(request: &Request) -> bool {
    let Some(raw) = request.headers.get("content-type") else {
        return false;
    };
    let mut parts = raw.split(';');
    let Some(media_type) = parts.next().map(str::trim) else {
        return false;
    };
    if !media_type.eq_ignore_ascii_case("application/json") {
        return false;
    }
    parts.all(|param| {
        let trimmed = param.trim();
        trimmed.is_empty()
            || trimmed
                .get(..8)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case("charset="))
    })
}

/// Parse an RFC 6454 `Origin` header value into (scheme, host, port) with default ports
/// normalized. Rejects `null`, empty values, credentials, backslashes, control characters
/// and anything with a path, query or fragment.
pub(crate) fn parse_origin_header(raw: &str) -> Option<(String, String, u16)> {
    if raw.is_empty()
        || raw.eq_ignore_ascii_case("null")
        || raw.contains(['@', '\\'])
        || raw.chars().any(char::is_control)
    {
        return None;
    }
    let (_, rest) = raw.split_once("://")?;
    if rest.contains(['/', '?', '#']) {
        return None;
    }
    parse_origin(raw)
}

pub(crate) fn parse_origin(url: &str) -> Option<(String, String, u16)> {
    if url.contains('\\') || url.chars().any(char::is_control) {
        return None;
    }
    let uri: ureq::http::Uri = url.parse().ok()?;
    let scheme = uri.scheme_str()?.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = uri.authority()?;
    if authority.as_str().contains('@') {
        return None;
    }
    let host = authority.host().to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let default_port = if scheme == "https" { 443 } else { 80 };
    let port = match authority.as_str().get(host.len()..)? {
        "" => default_port,
        rest => parse_port_text(rest.strip_prefix(':')?)?,
    };
    Some((scheme, host, port))
}

/// A written port: 1 to 5 ASCII digits, no sign, no leading zero, 1..=65535.
fn parse_port_text(text: &str) -> Option<u16> {
    if text.is_empty()
        || text.len() > 5
        || text.starts_with('0')
        || !text.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    text.parse().ok()
}

fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")
}

pub(crate) fn validate_lineitem_url(lineitem: &str, cfg: &ToolConfig) -> Result<(), Response> {
    let Some((scheme, host, port)) = parse_origin(lineitem) else {
        return Err(Response::json(
            400,
            &json!({ "error": "invalid lineitem URL" }),
        ));
    };
    if scheme != "https" && !(scheme == "http" && is_loopback_host(&host)) {
        return Err(Response::json(
            403,
            &json!({ "error": "lineitem URL must use https or loopback http" }),
        ));
    }
    let origin = (scheme, host, port);
    let trusted = [
        cfg.auth_token_url.as_str(),
        cfg.issuer.as_str(),
        cfg.auth_login_url.as_str(),
        cfg.jwks_url.as_str(),
    ]
    .into_iter()
    .filter_map(parse_origin)
    .any(|allowed| allowed == origin);
    if !trusted {
        return Err(Response::json(
            403,
            &json!({ "error": "lineitem URL origin does not match configured platform" }),
        ));
    }
    Ok(())
}

/// Refuse a cookie-authenticated or form request that another site makes the browser send.
pub(crate) fn check_origin(shared: &Shared, request: &Request) -> Result<(), Response> {
    let Some(expected_origin) = parse_origin(&shared.cfg.tool_url) else {
        return Err(Response::text(403, "forbidden: invalid tool origin"));
    };
    let Some(origin) = request.headers.get("origin") else {
        return Err(Response::text(403, "forbidden: origin required"));
    };
    if parse_origin_header(origin).as_ref() != Some(&expected_origin) {
        return Err(Response::text(403, "forbidden: cross-site origin"));
    }
    Ok(())
}

/// An access token of the platform for `scopes`, from the cache when it still lives.
///
/// Every failure is worth another try: a refusal here says that the
/// registration or the key is wrong, not the grade, and it can be put right.
pub(crate) fn platform_token(
    shared: &Shared,
    scopes: &[String],
    now: Instant,
) -> Result<String, String> {
    let cache_key = TokenCacheKey::new(&shared.cfg, scopes);
    {
        let tokens = lock(&shared.tokens);
        if let Some(entry) = tokens.get(&cache_key)
            && entry.expires > now
        {
            return Ok(entry.token.clone());
        }
    }
    let jti = random_token().map_err(|error| error.to_string())?;
    let assertion = client_assertion_with_key(&shared.cfg, &shared.signing_key, unix_now(), &jti)
        .map_err(|error| error.to_string())?;
    let body = token_request_body(&shared.cfg, &assertion, &cache_key.scopes);
    let (status, bytes) = http_post(
        &shared.cfg.auth_token_url,
        "application/x-www-form-urlencoded",
        body.as_bytes(),
        None,
    )
    .map_err(|error| format!("no access token: {}", error.message))?;
    if !(200..300).contains(&status) {
        eprintln!(
            "coursecraft-lti: the LMS gave no access token (status {status}: {:?}); check the key and the registration",
            body_text(&bytes)
        );
        return Err(format!("no access token: the LMS answered {status}"));
    }
    // A page instead of a token is how a platform under maintenance often answers.
    let value: Value = serde_json::from_slice(&bytes)
        .map_err(|_| "no access token: the answer is not JSON".to_string())?;
    let Some(token) = value.get("access_token").and_then(Value::as_str) else {
        eprintln!("coursecraft-lti: the LMS answered a token request without an access token");
        return Err("no access token in the answer".into());
    };
    let token = token.to_string();
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(3600);
    let expires = token_expiry(now, expires_in);
    {
        let mut tokens = lock(&shared.tokens);
        tokens.insert(
            cache_key,
            CachedToken {
                token: token.clone(),
                expires,
            },
        );
    }
    Ok(token)
}

/// Drop a cached token the platform no longer takes.
pub(crate) fn forget_token(shared: &Shared, scopes: &[String]) {
    lock(&shared.tokens).remove(&TokenCacheKey::new(&shared.cfg, scopes));
}

/// Longest a cached platform token is trusted, whatever `expires_in` says.
const TOKEN_MAX_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// When to stop using a token the platform said lives `expires_in` seconds.
/// The platform controls that number, so it is clamped and the sum is checked
/// instead of trusting `Instant + Duration` not to overflow.
pub(crate) fn token_expiry(now: Instant, expires_in: u64) -> Instant {
    let ttl = Duration::from_secs(expires_in.saturating_sub(TOKEN_REFRESH_MARGIN.as_secs()))
        .min(TOKEN_MAX_TTL);
    now.checked_add(ttl).unwrap_or(now)
}

fn http_get(url: &str) -> Result<String, String> {
    let mut response = ureq::get(url)
        .config()
        .timeout_global(Some(NETWORK_TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .call()
        .map_err(|error| error.to_string())?;
    let status = response.status().as_u16();
    let bytes = read_platform_body(&mut response)?;
    if !(200..300).contains(&status) {
        return Err(format!("status {status}: {:?}", body_text(&bytes)));
    }
    String::from_utf8(bytes).map_err(|_| "platform response is not UTF-8".to_string())
}

/// A platform's answer to a request with an access token.
pub(crate) struct PlatformAnswer {
    pub(crate) status: u16,
    /// The `Link` headers, which name further pages.
    pub(crate) links: Vec<String>,
    pub(crate) body: Vec<u8>,
}

pub(crate) fn http_get_with_token(
    url: &str,
    accept: &str,
    token: &str,
) -> Result<PlatformAnswer, String> {
    let mut response = ureq::get(url)
        .header("Accept", accept)
        .header("Authorization", &format!("Bearer {token}"))
        .config()
        .timeout_global(Some(NETWORK_TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .call()
        .map_err(|error| error.to_string())?;
    let links = response
        .headers()
        .get_all("link")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .map(str::to_string)
        .collect();
    Ok(PlatformAnswer {
        status: response.status().as_u16(),
        links,
        body: read_platform_body(&mut response)?,
    })
}

/// A POST without a readable answer.
pub(crate) struct PostError {
    pub(crate) message: String,
    /// The platform may have received it, and only its answer was lost.
    pub(crate) may_have_arrived: bool,
}

/// Whether a failed request may have reached the platform. In doubt it did
/// not: a result sent twice does no harm, a lost one does.
fn may_have_arrived(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::Timeout(phase) => {
            !matches!(phase, ureq::Timeout::Resolve | ureq::Timeout::Connect)
        }
        ureq::Error::Io(error) => matches!(
            error.kind(),
            ErrorKind::UnexpectedEof
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::TimedOut
        ),
        ureq::Error::Protocol(_) => true,
        _ => false,
    }
}

pub(crate) fn http_post(
    url: &str,
    content_type: &str,
    body: &[u8],
    bearer: Option<&str>,
) -> Result<(u16, Vec<u8>), PostError> {
    let mut request = ureq::post(url).header("Content-Type", content_type);
    if let Some(token) = bearer {
        request = request.header("Authorization", &format!("Bearer {token}"));
    }
    let mut response = request
        .config()
        .timeout_global(Some(NETWORK_TIMEOUT))
        // Shorter, so a host that is down does not look like a lost answer.
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .http_status_as_error(false)
        .max_redirects(0)
        .build()
        .send(body)
        .map_err(|error| PostError {
            may_have_arrived: may_have_arrived(&error),
            message: error.to_string(),
        })?;
    let status = response.status().as_u16();
    let bytes = read_platform_body(&mut response).map_err(|message| PostError {
        may_have_arrived: true,
        message,
    })?;
    Ok((status, bytes))
}

fn read_platform_body(response: &mut ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, String> {
    let mut reader = response.body_mut().as_reader().take(MAX_PLATFORM_BODY);
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

pub(crate) fn body_text(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.chars().take(500).collect()
}

pub(crate) fn random_token() -> Result<String, LtiError> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| LtiError::Key("random generation failed".into()))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub(crate) fn unix_now() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_secs()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

pub(crate) fn unix_now_ms() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

/// An RFC 3339 time with milliseconds, so two results of one second keep their order.
pub(crate) fn iso_from_unix_ms(milliseconds: i64) -> String {
    let seconds = iso_from_unix(milliseconds.div_euclid(1000));
    format!(
        "{}.{:03}Z",
        seconds.trim_end_matches('Z'),
        milliseconds.rem_euclid(1000)
    )
}

fn iso_from_unix(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let remainder = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        remainder / 3600,
        (remainder % 3600) / 60,
        remainder % 60
    )
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days.saturating_add(719_468);
    let era = if z >= 0 { z } else { z.saturating_sub(146_096) } / 146_097;
    let day_of_era = z.saturating_sub(era.saturating_mul(146_097));
    let year_of_era = (day_of_era
        .saturating_sub(day_of_era / 1460)
        .saturating_add(day_of_era / 36_524)
        .saturating_sub(day_of_era / 146_096))
        / 365;
    let year = year_of_era.saturating_add(era.saturating_mul(400));
    let day_of_year = day_of_era.saturating_sub(
        year_of_era
            .saturating_mul(365)
            .saturating_add(year_of_era / 4)
            .saturating_sub(year_of_era / 100),
    );
    let month_prime = (day_of_year.saturating_mul(5).saturating_add(2)) / 153;
    let day = day_of_year
        .saturating_sub((month_prime.saturating_mul(153).saturating_add(2)) / 5)
        .saturating_add(1);
    let month = if month_prime < 10 {
        month_prime.saturating_add(3)
    } else {
        month_prime.saturating_sub(9)
    };
    (
        if month <= 2 {
            year.saturating_add(1)
        } else {
            year
        },
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

/// The same rule package paths use: no absolute paths, drive letters, URL
/// schemes, backslashes, control characters, or `.`/`..` segments.
fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.starts_with('/') || path.contains('\\') || path.contains(':') {
        return false;
    }
    if path.chars().any(char::is_control) {
        return false;
    }
    for segment in path.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return false;
        }
    }
    true
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
impl Shared {
    pub(crate) fn pending_logins(&self) -> usize {
        lock(&self.logins).len()
    }

    pub(crate) fn insert_pending_login(&self, state: &str, expires: Instant) {
        lock(&self.logins).insert(
            state.into(),
            PendingLogin {
                nonce: "nonce".into(),
                expires,
            },
        );
    }

    pub(crate) fn has_pending_login(&self, state: &str) -> bool {
        lock(&self.logins).contains_key(state)
    }

    pub(crate) fn insert_session(&self, launch: Launch) -> String {
        let id = random_token().unwrap_or_default();
        lock(&self.sessions).insert(
            id.clone(),
            Session {
                launch,
                created: Instant::now(),
                course: "course".into(),
                class_list_url: None,
            },
        );
        id
    }

    pub(crate) fn set_platform_alias(&self, origin: &str, local: &str) {
        *lock(&self.platform_alias) = Some((origin.into(), local.into()));
    }
}
