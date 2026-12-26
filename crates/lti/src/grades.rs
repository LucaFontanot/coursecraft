//! What a learner reached, how two results combine, and when to send a grade again.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::LtiError;

/// The first pause before a grade is sent again.
const FIRST_PAUSE_SECS: i64 = 30;
/// The longest pause between two tries.
pub const MAX_PAUSE_SECS: i64 = 6 * 60 * 60;
/// Tries before a waiting grade is given up, a little over a week in all.
pub const MAX_TRIES: u32 = 40;

/// How far a learner got, from the least to the most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GradeStatus {
    /// The course was opened; nothing was reported yet.
    Started,
    Incomplete,
    Failed,
    Completed,
    Passed,
}

impl GradeStatus {
    /// Read a status the player reports. `started` is not one of them.
    #[must_use]
    pub fn from_report(text: &str) -> Option<Self> {
        match text {
            "incomplete" => Some(Self::Incomplete),
            "failed" => Some(Self::Failed),
            "completed" => Some(Self::Completed),
            "passed" => Some(Self::Passed),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Started => "started",
            Self::Incomplete => "incomplete",
            Self::Failed => "failed",
            Self::Completed => "completed",
            Self::Passed => "passed",
        }
    }
}

/// One result: a status, and a score from 0 to 100 if there is one.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GradeReport {
    pub percent: Option<u8>,
    pub status: GradeStatus,
}

impl GradeReport {
    /// The better of two results: the higher status and the higher score.
    #[must_use]
    pub fn best(self, other: Self) -> Self {
        Self {
            percent: self.percent.max(other.percent),
            status: self.status.max(other.status),
        }
    }
}

/// The Assignment and Grade Services score for one learner.
///
/// Without a score only the progress fields are sent.
///
/// # Errors
/// Returns [`LtiError::BadRequest`] for a score over 100 or a course that was only opened.
pub fn grade_payload(
    user_id: &str,
    report: GradeReport,
    timestamp_iso: &str,
) -> Result<String, LtiError> {
    let (activity, grading) = match report.status {
        GradeStatus::Started => {
            return Err(LtiError::BadRequest(
                "a course that was only opened has no grade".into(),
            ));
        }
        GradeStatus::Incomplete => ("InProgress", "Pending"),
        GradeStatus::Failed | GradeStatus::Completed | GradeStatus::Passed => {
            ("Completed", "FullyGraded")
        }
    };
    let mut payload = json!({
        "userId": user_id,
        "activityProgress": activity,
        "gradingProgress": grading,
        "timestamp": timestamp_iso,
        "comment": report.status.as_str(),
    });
    if let Some(percent) = report.percent {
        if percent > 100 {
            return Err(LtiError::BadRequest("percent must be 0..=100".into()));
        }
        payload["scoreGiven"] = json!(percent);
        payload["scoreMaximum"] = json!(100);
    }
    serde_json::to_string(&payload).map_err(|e| LtiError::Json(e.to_string()))
}

/// Seconds to wait after `tries` failed tries, or `None` when the grade is given up.
///
/// The pause doubles from half a minute up to six hours.
#[must_use]
pub fn retry_pause_secs(tries: u32) -> Option<i64> {
    if tries >= MAX_TRIES {
        return None;
    }
    let doublings = tries.saturating_sub(1).min(16);
    Some((FIRST_PAUSE_SECS << doublings).min(MAX_PAUSE_SECS))
}
