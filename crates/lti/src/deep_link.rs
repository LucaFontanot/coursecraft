//! Deep Linking 2.0: the platform asks the tool which course to add, and the
//! tool answers with a signed list holding one link.

use serde_json::{Value, json};

use crate::{
    CONTEXT, DEPLOYMENT_ID, LtiError, MESSAGE_TYPE, ToolConfig, ToolSigningKey, VERSION, invalid,
    jwt, optional_str, read_roles, required_str,
};

const SETTINGS: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/deep_linking_settings";
const CONTENT_ITEMS: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/content_items";
const DATA: &str = "https://purl.imsglobal.org/spec/lti-dl/claim/data";
const LINK_TYPE: &str = "ltiResourceLink";
/// How long the platform may take to read the signed answer.
const RESPONSE_LIFETIME_SECS: i64 = 300;
/// Addresses longer than this are refused.
const MAX_URL_LEN: usize = 4096;

/// The validated request of a platform that wants to add a link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeepLinkRequest {
    pub subject: String,
    pub context_id: Option<String>,
    pub roles: Vec<String>,
    /// Where the browser posts the answer: an `https` address from the signed token.
    pub return_url: String,
    /// Opaque platform text that goes back unchanged.
    pub data: Option<String>,
    /// Whether the platform takes links that launch the tool.
    pub accepts_links: bool,
    /// Whether a gradebook column may be sent with the link.
    pub accepts_line_item: bool,
}

/// The course an instructor picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseLink {
    pub title: String,
    /// The course's address in the tool; the platform sends it back as the target of a launch.
    pub url: String,
    /// The tool's own name for the course in its gradebook column, or `None`
    /// for a link that gives no grade.
    pub graded_as: Option<String>,
}

pub(crate) fn read_request(claims: &Value) -> Result<DeepLinkRequest, LtiError> {
    let settings = claims
        .get(SETTINGS)
        .filter(|settings| settings.is_object())
        .ok_or_else(|| invalid("deep_linking_settings is missing"))?;
    let return_url = settings
        .get("deep_link_return_url")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("deep_link_return_url is missing"))?;
    if !is_https_url(return_url) {
        return Err(invalid("deep_link_return_url must use https"));
    }
    let accepts_links = settings
        .get("accept_types")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid("accept_types is missing"))?
        .iter()
        .any(|kind| kind.as_str() == Some(LINK_TYPE));
    Ok(DeepLinkRequest {
        subject: required_str(claims, "sub")?.to_string(),
        context_id: claims
            .get(CONTEXT)
            .and_then(|context| optional_str(context, "id")),
        roles: read_roles(claims)?,
        return_url: return_url.to_string(),
        data: optional_str(settings, "data"),
        accepts_links,
        accepts_line_item: settings.get("accept_lineitem").and_then(Value::as_bool) != Some(false),
    })
}

/// The signed answer to a [`DeepLinkRequest`], for the `JWT` field of the form
/// the browser posts to its `return_url`.
///
/// # Errors
/// Returns [`LtiError`] when the platform takes no links or signing fails.
pub fn deep_link_response(
    cfg: &ToolConfig,
    key: &ToolSigningKey,
    request: &DeepLinkRequest,
    link: &CourseLink,
    now_unix: i64,
    nonce: &str,
) -> Result<String, LtiError> {
    if !request.accepts_links {
        return Err(LtiError::BadRequest(
            "the platform does not accept course links here".into(),
        ));
    }
    let mut item = json!({
        "type": LINK_TYPE,
        "title": link.title.as_str(),
        "url": link.url.as_str(),
    });
    if request.accepts_line_item
        && let Some(resource_id) = link.graded_as.as_deref()
    {
        item["lineItem"] = json!({
            "scoreMaximum": 100,
            "label": link.title.as_str(),
            "resourceId": resource_id,
        });
    }
    let header = json!({"alg": "RS256", "typ": "JWT", "kid": cfg.key_id.as_str()});
    let mut claims = json!({
        "iss": cfg.client_id.as_str(),
        "aud": cfg.issuer.as_str(),
        "iat": now_unix,
        "exp": now_unix.saturating_add(RESPONSE_LIFETIME_SECS),
        "nonce": nonce,
    });
    claims[MESSAGE_TYPE] = json!("LtiDeepLinkingResponse");
    claims[VERSION] = json!("1.3.0");
    claims[DEPLOYMENT_ID] = json!(cfg.deployment_id.as_str());
    claims[CONTENT_ITEMS] = json!([item]);
    if let Some(data) = request.data.as_deref() {
        claims[DATA] = json!(data);
    }
    jwt::sign_rs256_with_key(&key.0, &header, &claims)
}

/// Whether `url` is an absolute `https` address with a plain host: no user
/// name, white space, control characters or backslashes.
#[must_use]
pub fn is_https_url(url: &str) -> bool {
    if url.len() > MAX_URL_LEN || !url.bytes().all(|byte| byte.is_ascii_graphic()) {
        return false;
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    scheme.eq_ignore_ascii_case("https")
        && !host.is_empty()
        && !host.starts_with(':')
        && !host.contains('@')
        && !url.contains('\\')
}
