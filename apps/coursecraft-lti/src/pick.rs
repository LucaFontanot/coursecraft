//! Deep Linking: an instructor picks one of the served courses, and the
//! browser carries the signed answer back to the platform.

use std::time::Instant;

use coursecraft_lti::{CourseLink, DeepLinkRequest, deep_link_response, is_instructor};

use crate::courses::by_segment;
use crate::http::{Request, Response, parse_form};
use crate::pages::{escape, page, page_with_script};
use crate::server::{LOGIN_TTL, Shared, check_origin, lock, random_token, unix_now};

/// Course choices that may be open at once; the oldest goes first.
const MAX_PICKS: usize = 1_000;

/// What stands before the course in the choice of a class list link.
const CLASS_LIST_CHOICE: &str = "class-list:";

/// A validated request that waits for the instructor's choice.
pub(crate) struct PendingPick {
    request: DeepLinkRequest,
    expires: Instant,
}

/// Show the courses to an instructor who wants to add one.
pub(crate) fn offer(shared: &Shared, request: DeepLinkRequest) -> Response {
    if !is_instructor(&request.roles) {
        return page(
            403,
            "Not allowed",
            "<p>Only an instructor can pick a course.</p>",
        );
    }
    if !request.accepts_links {
        return page(
            400,
            "No course links here",
            "<p>The LMS does not accept course links in this place.</p>",
        );
    }
    let token = match random_token() {
        Ok(token) => token,
        Err(error) => return Response::text(500, error.to_string()),
    };
    let now = Instant::now();
    {
        let mut picks = lock(&shared.picks);
        picks.retain(|_, pick| pick.expires > now);
        while picks.len() >= MAX_PICKS {
            let Some(oldest) = picks
                .iter()
                .min_by_key(|(_, pick)| pick.expires)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            picks.remove(&oldest);
        }
        picks.insert(
            token.clone(),
            PendingPick {
                request,
                expires: now + LOGIN_TTL,
            },
        );
    }
    let mut choices = String::new();
    let mut lists = String::new();
    for (index, course) in shared.courses.iter().enumerate() {
        let checked = if index == 0 { " checked" } else { "" };
        let (segment, title) = (escape(course.segment()), escape(course.title()));
        choices.push_str(&format!(
            "<label><input type=\"radio\" name=\"course\" value=\"{segment}\" required{checked}> {title}</label>"
        ));
        lists.push_str(&format!(
            "<label><input type=\"radio\" name=\"course\" value=\"{CLASS_LIST_CHOICE}{segment}\"> Class list: {title}</label>"
        ));
    }
    page(
        200,
        "Pick a course",
        &format!(
            "<form method=\"post\" action=\"{}\"><input type=\"hidden\" name=\"pick\" value=\"{}\">\
<fieldset><legend>Courses</legend>{choices}</fieldset>\
<fieldset><legend>For instructors only</legend>{lists}</fieldset><button>Add</button></form>",
            escape(&shared.tool_path("lti/pick")),
            escape(&token),
        ),
    )
}

/// Answer the platform with the picked course.
pub(crate) fn picked(shared: &Shared, request: &Request) -> Response {
    if let Err(response) = check_origin(shared, request) {
        return response;
    }
    let form = request.body_text().map(parse_form).unwrap_or_default();
    let (Some(token), Some(segment)) = (form.get("pick"), form.get("course")) else {
        return Response::text(400, "pick and course are required");
    };
    let (class_list, segment) = match segment.strip_prefix(CLASS_LIST_CHOICE) {
        Some(segment) => (true, segment),
        None => (false, segment.as_str()),
    };
    let Some(course) = by_segment(&shared.courses, segment) else {
        return Response::text(400, "this course is not offered here");
    };
    let pending = lock(&shared.picks).remove(token);
    let Some(pending) = pending.filter(|pick| pick.expires > Instant::now()) else {
        return page(
            400,
            "This choice has ended",
            "<p>Open the course picker again from the LMS.</p>",
        );
    };
    let tool_url = shared.cfg.tool_url.trim_end_matches('/');
    let link = if class_list {
        CourseLink {
            title: format!("Class list: {}", course.title()),
            url: format!("{tool_url}/{}", course.class_list_path()),
            graded_as: None,
        }
    } else {
        CourseLink {
            title: course.title().to_string(),
            url: course.url(tool_url),
            graded_as: Some(course.segment().to_string()),
        }
    };
    let answer = random_token().and_then(|nonce| {
        deep_link_response(
            &shared.cfg,
            &shared.signing_key,
            &pending.request,
            &link,
            unix_now(),
            &nonce,
        )
    });
    match (answer, random_token()) {
        (Ok(answer), Ok(nonce)) => page_with_script(
            "Adding the course",
            &format!(
                "<form id=\"answer\" method=\"post\" action=\"{}\">\
<input type=\"hidden\" name=\"JWT\" value=\"{}\"><button>Return to the LMS</button></form>",
                escape(&pending.request.return_url),
                escape(&answer),
            ),
            "document.getElementById(\"answer\").submit();",
            &nonce,
        ),
        (Err(error), _) | (_, Err(error)) => Response::text(500, error.to_string()),
    }
}
