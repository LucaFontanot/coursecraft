//! Scores from the player to the platform's gradebook, now or later.

use std::sync::Weak;
use std::time::{Duration, Instant};

use coursecraft_lti::{GradeReport, GradeStatus, grade_payload, lineitem_score_url};
use serde::Deserialize;

use crate::http::{Request, Response};
use crate::server::{
    SCORE_SCOPE, SendError, Session, Shared, body_text, check_origin, forget_token, http_post,
    is_json_content_type, iso_from_unix_ms, platform_token, unix_now, unix_now_ms,
    validate_lineitem_url,
};
use crate::state::{HandIn, Postponed, WaitingGrade};

const SCORE_CONTENT_TYPE: &str = "application/vnd.ims.lis.v1.score+json";
/// How often the server looks for waiting grades.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// Most waiting grades sent in one look, so one look cannot run for ever.
const MAX_PER_LOOK: usize = 100;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScoreRequest {
    #[serde(default)]
    percent: Option<u8>,
    status: String,
}

pub(crate) fn score(shared: &Shared, request: &Request) -> Response {
    if !is_json_content_type(request) {
        return Response::text(403, "forbidden: content-type must be application/json");
    }
    // `/lti/score` is a cookie-authenticated (`SameSite=None`) JSON POST made by the
    // browser player, not the platform-to-tool launch. A matching `Origin` is the CSRF
    // defense, so a missing or `null` `Origin` is refused.
    if let Err(response) = check_origin(shared, request) {
        return response;
    }
    let Some(session) = shared.score_session(request) else {
        return Response::text(401, "no launch session");
    };
    let report = match read_report(request) {
        Ok(report) => report,
        Err(response) => return response,
    };
    shared.record_result(&session, report);
    let lineitem = match score_lineitem(shared, &session) {
        Ok(lineitem) => lineitem,
        Err(response) => return response,
    };
    deliver(
        shared,
        WaitingGrade::new(
            lineitem,
            &session.launch.subject,
            report,
            shared.state.stamp(unix_now_ms()),
        )
        .of_class(shared.class_of(&session.launch), &session.course),
    )
}

fn read_report(request: &Request) -> Result<GradeReport, Response> {
    let Some(text) = request.body_text() else {
        return Err(Response::text(400, "score must be JSON"));
    };
    let score: ScoreRequest = serde_json::from_str(text)
        .map_err(|error| Response::text(400, format!("score: {error}")))?;
    let status = GradeStatus::from_report(&score.status)
        .ok_or_else(|| Response::text(400, format!("unsupported status {:?}", score.status)))?;
    if score.percent.is_some_and(|percent| percent > 100) {
        return Err(Response::text(400, "percent must be 0..=100"));
    }
    Ok(GradeReport {
        percent: score.percent,
        status,
    })
}

/// The line item of a launch, when it may receive scores at a trusted address.
fn score_lineitem<'a>(shared: &Shared, session: &'a Session) -> Result<&'a str, Response> {
    let ags = session.launch.ags.as_ref();
    let Some((ags, lineitem)) = ags.and_then(|ags| Some((ags, ags.lineitem.as_deref()?))) else {
        return Err(Response::text(403, "this launch has no line item"));
    };
    if !ags.scope.iter().any(|scope| scope == SCORE_SCOPE) {
        return Err(Response::text(
            403,
            "this launch does not have AGS score scope",
        ));
    }
    validate_lineitem_url(lineitem, &shared.cfg)?;
    Ok(lineitem)
}

/// Send a grade, or keep it when the LMS cannot be reached. `204` means the
/// grade was taken by the LMS or is safe on disk.
fn deliver(shared: &Shared, grade: WaitingGrade) -> Response {
    let grade = match shared.state.hand_in(grade) {
        HandIn::Send(grade) => grade,
        HandIn::Waits { stored: true } => return Response::status(204),
        HandIn::Waits { stored: false } => {
            return Response::text(502, "an earlier score is still being sent");
        }
    };
    match send(shared, &grade) {
        Ok(()) => {
            shared.state.sent(&grade, unix_now());
            Response::status(204)
        }
        Err(SendError::Refused(message)) => {
            shared.state.release(&grade);
            Response::text(502, message)
        }
        Err(SendError::Later(message)) => {
            if shared.state.keep(grade, unix_now()) {
                Response::status(204)
            } else {
                Response::text(502, message)
            }
        }
    }
}

fn send(shared: &Shared, grade: &WaitingGrade) -> Result<(), SendError> {
    let body = grade_payload(
        &grade.user_id,
        grade.report,
        &iso_from_unix_ms(grade.earned_ms),
    )
    .map_err(|error| SendError::Refused(error.to_string()))?;
    let scopes = [SCORE_SCOPE.to_string()];
    let token = platform_token(shared, &scopes, Instant::now())?;
    let (status, answer) = http_post(
        &lineitem_score_url(&grade.lineitem),
        SCORE_CONTENT_TYPE,
        body.as_bytes(),
        Some(&token),
    )
    .map_err(SendError::Later)?;
    if (200..300).contains(&status) {
        return Ok(());
    }
    if status == 409 && grade.was_tried() {
        // The LMS already has a result that is not older: it took this one
        // before and only its answer was lost, or someone graded since.
        return Ok(());
    }
    if status == 401 {
        // The platform dropped the token early: the next try asks for a new one.
        forget_token(shared, &scopes);
    }
    let message = format!("platform returned {status}: {}", body_text(&answer));
    if status == 401 {
        Err(SendError::Later(message))
    } else {
        Err(SendError::from_status(status, message))
    }
}

/// Send the waiting grades whose pause is over.
///
/// The round ends when the LMS cannot be reached; the other grades stay due.
/// A grade the LMS refuses waits longer and does not hold up the next one.
pub(crate) fn send_due(shared: &Shared, now: i64) {
    let mut skipped = 0_usize;
    for _ in 0..MAX_PER_LOOK {
        let Some(grade) = shared.state.take_due(now) else {
            break;
        };
        // The file may be older than the configuration, so the address is checked
        // again. A grade for another address waits until the configuration is right.
        if validate_lineitem_url(&grade.lineitem, &shared.cfg).is_err() {
            shared.state.skip(&grade, now);
            skipped = skipped.saturating_add(1);
            continue;
        }
        let failure = match send(shared, &grade) {
            Ok(()) => {
                shared.state.sent(&grade, now);
                continue;
            }
            Err(failure) => failure,
        };
        if shared.state.postpone(&grade, now) == Postponed::GivenUp {
            // The ids come from the platform: quoted, so they stay on one line.
            eprintln!(
                "coursecraft-lti: a grade was given up after its last try: line item {:?}, user {:?}",
                grade.lineitem, grade.user_id
            );
        }
        if matches!(failure, SendError::Later(_)) {
            break;
        }
    }
    if skipped > 0 {
        eprintln!(
            "coursecraft-lti: {skipped} waiting grades belong to an address that is not in the configuration; they are kept"
        );
    }
}

/// Send waiting grades in the background for as long as the server exists.
pub(crate) fn start_sender(shared: Weak<Shared>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("coursecraft-lti-grades".into())
        .spawn(move || {
            loop {
                std::thread::sleep(LOOK_EVERY);
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                send_due(&shared, unix_now());
            }
        })
        .map(|_| ())
}
