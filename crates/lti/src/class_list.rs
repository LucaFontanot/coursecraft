//! Names and Role Provisioning Services 2.0: who is in the class of a launch.

use serde_json::Value;

use crate::{LtiError, invalid, is_https_url};

const SERVICE: &str = "https://purl.imsglobal.org/spec/lti-nrps/claim/namesroleservice";
const INSTRUCTOR: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Instructor";
const LEARNER: &str = "http://purl.imsglobal.org/vocab/lis/v2/membership#Learner";

/// The OAuth scope that reads a class list.
pub const CLASS_LIST_SCOPE: &str =
    "https://purl.imsglobal.org/spec/lti-nrps/scope/contextmembership.readonly";
/// The media type of a class list.
pub const CLASS_LIST_CONTENT_TYPE: &str =
    "application/vnd.ims.lti-nrps.v2.membershipcontainer+json";

/// One person in a class list. E-mail addresses and pictures are not read.
#[derive(Clone, PartialEq, Eq)]
pub struct Member {
    pub user_id: String,
    pub name: Option<String>,
    /// Enrolled as a learner, and active.
    pub active_learner: bool,
}

/// Whether the roles make this person an instructor of the launch's own
/// context. An instructor elsewhere in the institution does not count.
#[must_use]
pub fn is_instructor(roles: &[String]) -> bool {
    has_role(roles.iter().map(String::as_str), INSTRUCTOR, "Instructor")
}

fn has_role<'a>(mut roles: impl Iterator<Item = &'a str>, full: &str, short: &str) -> bool {
    roles.any(|role| role == full || role == short)
}

/// The class list address of a signed launch, if it has one and it uses `https`.
pub(crate) fn read_service(claims: &Value) -> Option<String> {
    claims
        .get(SERVICE)?
        .get("context_memberships_url")?
        .as_str()
        .filter(|url| is_https_url(url))
        .map(str::to_string)
}

/// Read one page of a class list, refusing one that belongs to another context.
///
/// # Errors
/// Returns [`LtiError`] when the text is not a class list of `context_id`.
pub fn parse_class_page(body: &[u8], context_id: &str) -> Result<Vec<Member>, LtiError> {
    let page: Value =
        serde_json::from_slice(body).map_err(|_| LtiError::Json("class list".into()))?;
    let context = page
        .get("context")
        .and_then(|context| context.get("id"))
        .and_then(Value::as_str);
    if context != Some(context_id) {
        return Err(LtiError::BadRequest(
            "the class list belongs to another context".into(),
        ));
    }
    let members = page
        .get("members")
        .and_then(Value::as_array)
        .ok_or_else(|| LtiError::BadRequest("the class list has no members".into()))?;
    Ok(members.iter().filter_map(read_member).collect())
}

fn read_member(member: &Value) -> Option<Member> {
    let text = |name: &str| {
        member
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    let name = text("name").map(str::to_string).or_else(|| {
        let parts: Vec<&str> = [text("given_name"), text("family_name")]
            .into_iter()
            .flatten()
            .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    });
    let active = text("status").is_none_or(|status| status == "Active");
    let learner = member
        .get("roles")
        .and_then(Value::as_array)
        .is_some_and(|roles| has_role(roles.iter().filter_map(Value::as_str), LEARNER, "Learner"));
    Some(Member {
        user_id: member.get("user_id")?.as_str()?.to_string(),
        name,
        active_learner: active && learner,
    })
}

/// The next page named by a `Link` header, if there is one.
///
/// The header is not signed, so only the query may differ from `signed_url`,
/// the address in the launch token.
///
/// # Errors
/// Returns [`LtiError`] when the next page is at any other address.
pub fn next_class_page(link_header: &str, signed_url: &str) -> Result<Option<String>, LtiError> {
    let mut rest = link_header;
    while let Some((_, after)) = rest.split_once('<') {
        let Some((url, after)) = after.split_once('>') else {
            break;
        };
        let params = after.split('<').next().unwrap_or_default();
        if params.split([';', ',']).any(is_next) {
            if !is_https_url(url) || url.contains('#') || address(url) != address(signed_url) {
                return Err(invalid("the next class list page is at another address"));
            }
            return Ok(Some(url.to_string()));
        }
        rest = after;
    }
    Ok(None)
}

fn is_next(param: &str) -> bool {
    param.split_once('=').is_some_and(|(name, value)| {
        name.trim().eq_ignore_ascii_case("rel")
            && value
                .trim()
                .trim_matches('"')
                .split_whitespace()
                .any(|rel| rel.eq_ignore_ascii_case("next"))
    })
}

fn address(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or_default()
}
