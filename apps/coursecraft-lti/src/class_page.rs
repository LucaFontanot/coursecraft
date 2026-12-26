//! The class list: who has not started, who finished, and the score.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use coursecraft_lti::{
    CLASS_LIST_CONTENT_TYPE, CLASS_LIST_SCOPE, GradeReport, GradeStatus, Member, is_instructor,
    next_class_page, parse_class_page,
};

use crate::courses::{ServedCourse, by_segment};
use crate::http::{Request, Response};
use crate::pages::{escape, page};
use crate::server::{
    Session, Shared, forget_token, http_get_with_token, platform_token, validate_lineitem_url,
};

const MAX_PAGES: usize = 50;
const MAX_MEMBERS: usize = 10_000;
/// No further page is asked for after this long.
const MAX_WAIT: Duration = Duration::from_secs(20);

/// Everyone in a class, or as many as the limits allow.
struct ClassList {
    members: Vec<Member>,
    complete: bool,
}

/// Whether the class list of a launch can be asked for: the platform shares it
/// with this context, at one of its configured addresses.
pub(crate) fn can_read_class(shared: &Shared, session: &Session) -> bool {
    let Some(url) = session.class_list_url.as_deref() else {
        return false;
    };
    // The token goes to the platform's own addresses only, as for a line item.
    if validate_lineitem_url(url, &shared.cfg).is_err() {
        eprintln!(
            "coursecraft-lti: the class list address of the LMS is not on an address in the configuration"
        );
        return false;
    }
    session.launch.context_id.is_some()
}

/// The class list for an instructor, or the course when the list cannot be read.
pub(crate) fn class_page(shared: &Shared, request: &Request) -> Response {
    let course = match request.query.get("course") {
        Some(segment) => by_segment(&shared.courses, segment),
        None => shared.courses.first(),
    };
    let Some(course) = course else {
        return Response::text(404, "not found");
    };
    let Some(session) = shared.session_of(course, request) else {
        return Response::text(401, "no launch session");
    };
    if !is_instructor(&session.launch.roles) {
        return Response::text(403, "only an instructor can see the class list");
    }
    let open = shared.course_location(course, session.launch.name.as_deref());
    match read_class(shared, &session, course) {
        Ok((class, results)) => page(
            200,
            course.title(),
            &format!(
                "<p><a href=\"{}\">Open the course</a></p>{}",
                escape(&open),
                class_table(class, &results)
            ),
        ),
        Err(message) => {
            eprintln!("coursecraft-lti: the class list could not be read: {message:?}");
            Response::redirect(&open)
        }
    }
}

/// What the server knows about the learners of one course in one class.
struct Results {
    reports: BTreeMap<String, GradeReport>,
    /// Learners whose grade the LMS never took.
    not_in_gradebook: BTreeSet<String>,
}

/// The class list and the results, both of the context in the session's launch.
fn read_class(
    shared: &Shared,
    session: &Session,
    course: &ServedCourse,
) -> Result<(ClassList, Results), String> {
    if !can_read_class(shared, session) {
        return Err("the LMS shares none with this link".into());
    }
    let (Some(url), Some(context_id), Some(class)) = (
        session.class_list_url.as_deref(),
        session.launch.context_id.as_deref(),
        shared.class_of(&session.launch),
    ) else {
        return Err("the LMS shares none with this link".into());
    };
    let class_list = fetch_class(shared, url, context_id)?;
    let reports = shared
        .state
        .results(&class, course.segment())
        .map_err(|error| format!("stored results: {error}"))?;
    let not_in_gradebook = shared.state.not_in_gradebook(&class, course.segment());
    Ok((
        class_list,
        Results {
            reports,
            not_in_gradebook,
        },
    ))
}

fn fetch_class(shared: &Shared, signed_url: &str, context_id: &str) -> Result<ClassList, String> {
    let scopes = [CLASS_LIST_SCOPE.to_string()];
    let started = Instant::now();
    let token = platform_token(shared, &scopes, started)
        .map_err(|_| "the LMS gave no access token".to_string())?;
    let mut members = Vec::new();
    let mut next = Some(signed_url.to_string());
    let mut asked = BTreeSet::new();
    while let Some(url) = next.take() {
        // A page that was asked for before means that the pages run in a circle.
        let new = asked.insert(url.clone());
        if !new
            || asked.len() > MAX_PAGES
            || members.len() >= MAX_MEMBERS
            || started.elapsed() > MAX_WAIT
        {
            members.truncate(MAX_MEMBERS);
            return Ok(ClassList {
                members,
                complete: false,
            });
        }
        let answer = http_get_with_token(
            &shared.platform_address(&url),
            CLASS_LIST_CONTENT_TYPE,
            &token,
        )?;
        if answer.status == 401 {
            forget_token(shared, &scopes);
        }
        if !(200..300).contains(&answer.status) {
            return Err(format!("the LMS answered {}", answer.status));
        }
        members
            .extend(parse_class_page(&answer.body, context_id).map_err(|error| error.to_string())?);
        for link in &answer.links {
            if let Some(url) =
                next_class_page(link, signed_url).map_err(|error| error.to_string())?
            {
                next = Some(url);
            }
        }
    }
    Ok(ClassList {
        members,
        complete: true,
    })
}

fn class_table(class: ClassList, results: &Results) -> String {
    let mut learners: Vec<Member> = class
        .members
        .into_iter()
        .filter(|member| member.active_learner)
        .collect();
    learners.sort_by_cached_key(|member| {
        let name = member.name.as_deref().map(str::to_lowercase);
        (name.is_none(), name, member.user_id.clone())
    });
    let mut seen = BTreeSet::new();
    learners.retain(|member| seen.insert(member.user_id.clone()));
    let (mut not_started, mut finished) = (0_usize, 0_usize);
    let mut rows = String::new();
    for member in &learners {
        let report = results.reports.get(&member.user_id);
        match report.map(|report| report.status) {
            None => not_started += 1,
            Some(GradeStatus::Failed | GradeStatus::Completed | GradeStatus::Passed) => {
                finished += 1;
            }
            Some(GradeStatus::Started | GradeStatus::Incomplete) => {}
        }
        let score = report.and_then(|report| report.percent).map_or_else(
            || "-".to_string(),
            |percent| format!("{}%", percent.min(100)),
        );
        let missing = if results.not_in_gradebook.contains(&member.user_id) {
            " (not in the gradebook)"
        } else {
            ""
        };
        rows.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{score}{missing}</td></tr>",
            escape(member.name.as_deref().unwrap_or("Name not shared")),
            status_text(report),
        ));
    }
    let partial = if class.complete {
        ""
    } else {
        "<p role=\"alert\">This list is not complete: the LMS did not give the whole class in time.</p>"
    };
    format!(
        "{partial}<p>Learners: {}. Finished: {finished}. Not started: {not_started}.</p>\
<table><thead><tr><th scope=\"col\">Learner</th><th scope=\"col\">Progress</th>\
<th scope=\"col\">Score</th></tr></thead><tbody>{rows}</tbody></table>",
        learners.len()
    )
}

fn status_text(report: Option<&GradeReport>) -> &'static str {
    match report.map(|report| report.status) {
        None => "Not started",
        Some(GradeStatus::Started | GradeStatus::Incomplete) => "In progress",
        Some(GradeStatus::Failed) => "Finished, not passed",
        Some(GradeStatus::Completed) => "Finished",
        Some(GradeStatus::Passed) => "Finished, passed",
    }
}
