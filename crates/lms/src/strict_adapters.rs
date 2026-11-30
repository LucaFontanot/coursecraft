//! Shared adapters bridging [`CmiApi`] and [`LrsApi`] to `coursecraft-strict-lms`.
//!
//! Gated behind the `strict-adapters` feature (and `cfg(test)`) so WASM player
//! builds that depend on `coursecraft-lms` without `strict-adapters` never pull
//! in `coursecraft-strict-lms`.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::rc::Rc;

use coursecraft_strict_lms::{StrictLrs, StrictScorm12, StrictScorm2004};

use crate::api::CmiApi;
use crate::lrs::{LrsApi, LrsMethod, LrsRequest, LrsResponse};

const DEFAULT_NOW_ISO: &str = "2026-11-21T12:00:00Z";

/// [`CmiApi`] adapter backed by a shared [`StrictScorm12`] instance.
#[derive(Clone, Debug)]
pub struct StrictScorm12Adapter(pub Rc<RefCell<StrictScorm12>>);

impl StrictScorm12Adapter {
    /// Creates an adapter with a fresh [`StrictScorm12`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::from_strict(StrictScorm12::new())
    }

    /// Wraps an owned [`StrictScorm12`] instance.
    #[must_use]
    pub fn from_strict(inner: StrictScorm12) -> Self {
        Self(Rc::new(RefCell::new(inner)))
    }

    /// Wraps an already-shared [`StrictScorm12`] handle.
    #[must_use]
    pub fn from_shared(shared: Rc<RefCell<StrictScorm12>>) -> Self {
        Self(shared)
    }

    /// Borrows the underlying [`StrictScorm12`] immutably.
    #[must_use]
    pub fn borrow(&self) -> Ref<'_, StrictScorm12> {
        self.0.borrow()
    }

    /// Borrows the underlying [`StrictScorm12`] mutably.
    #[must_use]
    pub fn borrow_mut(&self) -> RefMut<'_, StrictScorm12> {
        self.0.borrow_mut()
    }
}

impl Default for StrictScorm12Adapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CmiApi for StrictScorm12Adapter {
    fn initialize(&mut self) -> bool {
        self.0.borrow_mut().lms_initialize("") == "true"
    }

    fn get_value(&mut self, key: &str) -> String {
        self.0.borrow_mut().lms_get_value(key)
    }

    fn set_value(&mut self, key: &str, value: &str) -> bool {
        self.0.borrow_mut().lms_set_value(key, value) == "true"
    }

    fn commit(&mut self) -> bool {
        self.0.borrow_mut().lms_commit("") == "true"
    }

    fn finish(&mut self) -> bool {
        self.0.borrow_mut().lms_finish("") == "true"
    }

    fn last_error(&mut self) -> String {
        let lms = self.0.borrow();
        let code = lms.lms_get_last_error();
        let msg = lms.lms_get_error_string(code);
        format!("{code}: {msg}")
    }
}

/// [`CmiApi`] adapter backed by a shared [`StrictScorm2004`] instance.
#[derive(Clone, Debug)]
pub struct StrictScorm2004Adapter(pub Rc<RefCell<StrictScorm2004>>);

impl StrictScorm2004Adapter {
    /// Creates an adapter with a fresh [`StrictScorm2004`] instance.
    #[must_use]
    pub fn new() -> Self {
        Self::from_strict(StrictScorm2004::new())
    }

    /// Wraps an owned [`StrictScorm2004`] instance.
    #[must_use]
    pub fn from_strict(inner: StrictScorm2004) -> Self {
        Self(Rc::new(RefCell::new(inner)))
    }

    /// Wraps an already-shared [`StrictScorm2004`] handle.
    #[must_use]
    pub fn from_shared(shared: Rc<RefCell<StrictScorm2004>>) -> Self {
        Self(shared)
    }

    /// Borrows the underlying [`StrictScorm2004`] immutably.
    #[must_use]
    pub fn borrow(&self) -> Ref<'_, StrictScorm2004> {
        self.0.borrow()
    }

    /// Borrows the underlying [`StrictScorm2004`] mutably.
    #[must_use]
    pub fn borrow_mut(&self) -> RefMut<'_, StrictScorm2004> {
        self.0.borrow_mut()
    }
}

impl Default for StrictScorm2004Adapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CmiApi for StrictScorm2004Adapter {
    fn initialize(&mut self) -> bool {
        self.0.borrow_mut().initialize("") == "true"
    }

    fn get_value(&mut self, key: &str) -> String {
        self.0.borrow_mut().get_value(key)
    }

    fn set_value(&mut self, key: &str, value: &str) -> bool {
        self.0.borrow_mut().set_value(key, value) == "true"
    }

    fn commit(&mut self) -> bool {
        self.0.borrow_mut().commit("") == "true"
    }

    fn finish(&mut self) -> bool {
        self.0.borrow_mut().terminate("") == "true"
    }

    fn last_error(&mut self) -> String {
        let lms = self.0.borrow();
        let code = lms.get_last_error();
        let msg = lms.get_error_string(code);
        format!("{code}: {msg}")
    }
}

/// Converts an [`LrsMethod`] to its HTTP method string.
#[must_use]
pub fn lrs_method_str(method: LrsMethod) -> &'static str {
    match method {
        LrsMethod::Get => "GET",
        LrsMethod::Post => "POST",
        LrsMethod::Put => "PUT",
    }
}

/// Routes an [`LrsRequest`] to a [`StrictLrs`] instance, returning its raw
/// [`coursecraft_strict_lms::LrsResponse`] (with a 404 fallback for unknown paths).
pub fn dispatch_lrs_request(
    lrs: &mut StrictLrs,
    request: &LrsRequest,
) -> coursecraft_strict_lms::LrsResponse {
    let method = lrs_method_str(request.method);
    let body = request.body.as_deref().unwrap_or("").as_bytes();
    let (path, query) = request.url.split_once('?').unwrap_or((&request.url, ""));
    if let Some(fetch_id) = path
        .rsplit("/fetch/")
        .next()
        .filter(|_| path.contains("/fetch/"))
    {
        lrs.handle_fetch(method, fetch_id, &request.headers)
    } else if path.ends_with("/statements") {
        lrs.handle_statements(method, &request.headers, body)
    } else if path.ends_with("/activities/state") {
        lrs.handle_state(method, query, &request.headers, body)
    } else {
        coursecraft_strict_lms::LrsResponse {
            status: 404,
            headers: vec![],
            body: b"not found".to_vec(),
        }
    }
}

/// [`LrsApi`] adapter backed by a shared [`StrictLrs`] instance.
#[derive(Clone, Debug)]
pub struct StrictLrsAdapter {
    lrs: Rc<RefCell<StrictLrs>>,
    responses: Vec<LrsResponse>,
    requests: Vec<LrsRequest>,
    seq: Rc<Cell<u32>>,
    now_iso: String,
}

impl StrictLrsAdapter {
    /// Creates an adapter wrapping an owned [`StrictLrs`].
    #[must_use]
    pub fn new(lrs: StrictLrs) -> Self {
        Self::from_shared(Rc::new(RefCell::new(lrs)), Rc::new(Cell::new(0)))
    }

    /// Creates an adapter wrapping an already-shared [`StrictLrs`] and UUID counter.
    #[must_use]
    pub fn from_shared(lrs: Rc<RefCell<StrictLrs>>, seq: Rc<Cell<u32>>) -> Self {
        Self {
            lrs,
            responses: Vec::new(),
            requests: Vec::new(),
            seq,
            now_iso: DEFAULT_NOW_ISO.to_owned(),
        }
    }

    /// Overrides the timestamp returned by [`LrsApi::now_iso`].
    #[must_use]
    pub fn with_now_iso(mut self, now_iso: impl Into<String>) -> Self {
        self.now_iso = now_iso.into();
        self
    }

    /// Borrows the underlying [`StrictLrs`] immutably.
    #[must_use]
    pub fn borrow(&self) -> Ref<'_, StrictLrs> {
        self.lrs.borrow()
    }

    /// Borrows the underlying [`StrictLrs`] mutably.
    #[must_use]
    pub fn borrow_mut(&self) -> RefMut<'_, StrictLrs> {
        self.lrs.borrow_mut()
    }

    /// Returns all [`LrsRequest`]s sent through this adapter in order.
    #[must_use]
    pub fn requests(&self) -> &[LrsRequest] {
        &self.requests
    }

    /// Returns a reference to the shared [`StrictLrs`] handle.
    #[must_use]
    pub fn lrs(&self) -> &Rc<RefCell<StrictLrs>> {
        &self.lrs
    }
}

impl LrsApi for StrictLrsAdapter {
    fn send(&mut self, request: LrsRequest) {
        self.requests.push(request.clone());
        let resp = dispatch_lrs_request(&mut self.lrs.borrow_mut(), &request);
        self.responses.push(LrsResponse {
            id: request.id,
            status: resp.status,
            body: String::from_utf8_lossy(&resp.body).into_owned(),
        });
    }

    fn poll(&mut self) -> Vec<LrsResponse> {
        std::mem::take(&mut self.responses)
    }

    fn now_iso(&mut self) -> String {
        self.now_iso.clone()
    }

    fn new_uuid(&mut self) -> String {
        let next = self.seq.get().wrapping_add(1);
        self.seq.set(next);
        format!("00000000-0000-4000-8000-{next:012x}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m55a_m01_scorm12_adapter_round_trip() {
        let mut api = StrictScorm12Adapter::new();
        assert!(api.initialize());
        assert!(api.set_value("cmi.core.lesson_location", "slide-2"));
        assert_eq!(api.get_value("cmi.core.lesson_location"), "slide-2");
        assert!(api.commit());
        assert!(api.finish());
        assert!(api.last_error().starts_with("0:"));
    }

    #[test]
    fn m55a_m01_scorm2004_adapter_round_trip() {
        let mut api = StrictScorm2004Adapter::new();
        assert!(api.initialize());
        assert!(api.set_value("cmi.location", "slide-3"));
        assert_eq!(api.get_value("cmi.location"), "slide-3");
        assert!(api.commit());
        assert!(api.finish());
        assert!(api.last_error().starts_with("0:"));
    }

    #[test]
    fn m55a_m01_lrs_adapter_routes_and_404s() {
        use coursecraft_strict_lms::{Flavor, LaunchSpec, build_cmi5_launch_data};

        let mut lrs = StrictLrs::new();
        let actor = serde_json::json!({
            "objectType": "Agent",
            "account": { "homePage": "https://lms.example", "name": "alice" }
        });
        lrs.register_launch(
            LaunchSpec {
                flavor: Flavor::Cmi5,
                activity_id: "https://lms.example/act".to_owned(),
                actor,
                registration: Some("11111111-1111-4111-8111-111111111111".to_owned()),
                launch_mode: "Normal".to_owned(),
                mastery_score: None,
                session_id: "sess-1".to_owned(),
                grouping_ids: vec![],
                fetch_id: Some("f-route".to_owned()),
                auth_token: None,
            },
            Some(build_cmi5_launch_data(
                "https://lms.example/act",
                "sess-1",
                "Normal",
                None,
                None,
            )),
        );

        let mut api = StrictLrsAdapter::new(lrs);
        assert_eq!(api.now_iso(), DEFAULT_NOW_ISO);
        api = api.with_now_iso("2026-11-25T08:00:00Z");
        assert_eq!(api.now_iso(), "2026-11-25T08:00:00Z");

        // 1. /fetch/<id> route
        api.send(LrsRequest {
            id: 1,
            method: LrsMethod::Post,
            url: "https://lrs.example/fetch/f-route".to_owned(),
            headers: vec![],
            body: None,
            keepalive: false,
        });
        let fetch_resps = api.poll();
        assert_eq!(fetch_resps.len(), 1);
        assert_eq!(fetch_resps[0].id, 1);
        assert_eq!(fetch_resps[0].status, 200);
        let auth_val = serde_json::from_str::<serde_json::Value>(&fetch_resps[0].body)
            .expect("fetch body is JSON");
        let token = auth_val["auth-token"].as_str().expect("auth-token present");
        let auth_headers = vec![
            ("Authorization".to_owned(), format!("Basic {token}")),
            ("X-Experience-API-Version".to_owned(), "1.0.3".to_owned()),
        ];

        // 2. /activities/state route with query string
        let state_url = "https://lrs.example/xapi/activities/state\
            ?activityId=https%3A%2F%2Flms.example%2Fact\
            &agent=%7B%22objectType%22%3A%22Agent%22%2C%22account%22%3A%7B%22homePage%22%3A%22https%3A%2F%2Flms.example%22%2C%22name%22%3A%22alice%22%7D%7D\
            &registration=11111111-1111-4111-8111-111111111111\
            &stateId=LMS.LaunchData";
        api.send(LrsRequest {
            id: 2,
            method: LrsMethod::Get,
            url: state_url.to_owned(),
            headers: auth_headers.clone(),
            body: None,
            keepalive: false,
        });

        // 3. /statements route (empty body reaches StrictLrs validator -> 400, not 404)
        api.send(LrsRequest {
            id: 3,
            method: LrsMethod::Post,
            url: "https://lrs.example/xapi/statements".to_owned(),
            headers: auth_headers,
            body: Some(String::new()),
            keepalive: false,
        });

        // 4. Unknown path -> 404 fallback
        api.send(LrsRequest {
            id: 4,
            method: LrsMethod::Get,
            url: "https://lrs.example/xapi/unknown".to_owned(),
            headers: vec![],
            body: None,
            keepalive: false,
        });

        let resps = api.poll();
        assert_eq!(resps.len(), 3);
        assert_eq!(resps[0].id, 2);
        assert_eq!(resps[0].status, 200);
        assert!(resps[0].body.contains("Normal"));
        assert_eq!(resps[1].id, 3);
        assert_eq!(resps[1].status, 400);
        assert_eq!(resps[2].id, 4);
        assert_eq!(resps[2].status, 404);
        assert_eq!(resps[2].body, "not found");
        assert!(api.poll().is_empty());
        assert_eq!(api.requests().len(), 4);
        assert_eq!(api.new_uuid(), "00000000-0000-4000-8000-000000000001");
        assert_eq!(api.new_uuid(), "00000000-0000-4000-8000-000000000002");
    }
}
