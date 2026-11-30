//! Standard-neutral question interaction records.
//!
//! A [`InteractionRecord`] is what one graded question answer looks like to an
//! LMS, without any SCORM or xAPI vocabulary. The SCORM bridge formats it per
//! standard; later standards reuse the same record.

use std::collections::{HashMap, HashSet};

use coursecraft_course::{Course, Question, QuestionKind};
use coursecraft_logic::{LearnerResponse, PlayerState};

/// The interaction type vocabulary shared by the supported standards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InteractionKind {
    TrueFalse,
    Choice,
    FillIn,
    Matching,
    Sequencing,
    Likert,
    Other,
}

impl InteractionKind {
    /// The SCORM interaction type token (`true-false`, `choice`, …).
    #[must_use]
    pub fn as_cmi_type(self) -> &'static str {
        match self {
            Self::TrueFalse => "true-false",
            Self::Choice => "choice",
            Self::FillIn => "fill-in",
            Self::Matching => "matching",
            Self::Sequencing => "sequencing",
            Self::Likert => "likert",
            Self::Other => "other",
        }
    }
}

/// A learner's answer or one fully correct answer, independent of dialect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Response {
    Bool(bool),
    Ids(Vec<String>),
    Text(String),
    Pairs(Vec<(String, String)>),
}

/// One graded question answer, ready for an LMS-specific formatter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InteractionRecord {
    /// Sanitized slide id plus `_a` and the attempt number.
    pub id: String,
    /// The sanitized slide id, stable across attempts.
    pub question_id: String,
    /// How many graded attempts this answer is, starting at 1.
    pub attempt: u32,
    pub kind: InteractionKind,
    /// The question prompt.
    pub description: String,
    pub learner: Response,
    /// Each entry is one fully correct answer.
    pub correct: Vec<Response>,
    pub case_sensitive: bool,
    pub is_correct: bool,
    /// The question's point value.
    pub weighting: u32,
    /// The points the learner earned.
    pub awarded: u32,
    /// Whether this is an ungraded survey answer (Likert, short answer or essay).
    pub survey: bool,
}

/// Build the interaction record for a graded answer, or `None` when there is
/// no such question or no submitted response in `state`.
#[must_use]
pub fn interaction_record(
    course: &Course,
    slide: &str,
    state: &PlayerState,
) -> Option<InteractionRecord> {
    let slide = course.play_slide(slide)?;
    let question = slide.question.as_ref()?;
    let learner = state.last_response.as_ref()?;
    let answer = state.answers.get(&slide.id)?;

    let mut id_map = QuestionIds::from_question(question);
    let correct = correct_responses(question, &mut id_map);
    let learner = response_of(question, learner, &mut id_map);

    Some(InteractionRecord {
        id: format!("{}_a{}", sanitize_identifier(&slide.id), answer.attempts),
        question_id: sanitize_identifier(&slide.id),
        attempt: answer.attempts,
        kind: kind_of(question.kind),
        description: question.prompt.clone(),
        learner,
        correct,
        case_sensitive: question.case_sensitive,
        is_correct: answer.correct,
        weighting: question.max_points(),
        awarded: answer.points,
        survey: question.is_survey(),
    })
}

/// SCORM 2004 `short_identifier_type` smallest permitted maximum (UTF-16 code units).
const SHORT_ID_LIMIT: usize = 250;

/// Upper bound on linear collision probes in [`unique_sanitized_id`].
const MAX_ID_PROBES: u32 = 10_000;

/// Keep only `[A-Za-z0-9_:-]`, replacing anything else with `_`.
#[must_use]
pub fn sanitize_identifier(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | ':' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Truncate `value` so its UTF-16 code-unit length is at most `max`, without
/// splitting a Unicode scalar value.
#[must_use]
pub(crate) fn truncate_utf16(value: &str, max: usize) -> String {
    let mut units = 0usize;
    let mut end = 0usize;
    for (idx, ch) in value.char_indices() {
        let ch_units = ch.len_utf16();
        if units.saturating_add(ch_units) > max {
            break;
        }
        units = units.saturating_add(ch_units);
        end = idx + ch.len_utf8();
    }
    value.get(..end).unwrap_or(value).to_owned()
}

fn fnv1a_32(value: &str) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in value.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    hash
}

fn append_within_limit(prefix: &str, suffix: &str, max_len: usize) -> String {
    let prefix_max = max_len.saturating_sub(suffix.len());
    let mut out = truncate_utf16(prefix, prefix_max);
    out.push_str(suffix);
    truncate_utf16(&out, max_len)
}

/// Sanitize `raw` and ensure uniqueness against `seen` within `max_len` UTF-16
/// code units, appending a deterministic FNV-1a hex suffix on collision.
pub(crate) fn unique_sanitized_id(raw: &str, seen: &mut HashSet<String>, max_len: usize) -> String {
    if max_len == 0 {
        return String::new();
    }
    let sanitized = sanitize_identifier(raw);
    let base = truncate_utf16(&sanitized, max_len);
    if !seen.contains(&base) {
        seen.insert(base.clone());
        return base;
    }

    let hash = fnv1a_32(raw);
    let suffix = format!("_{hash:08x}");
    let candidate = append_within_limit(&sanitized, &suffix, max_len);
    if !seen.contains(&candidate) {
        seen.insert(candidate.clone());
        return candidate;
    }

    for n in 1u32..=MAX_ID_PROBES {
        let probe_suffix = format!("_{hash:08x}_{n}");
        let probe = if probe_suffix.len() <= max_len {
            append_within_limit(&sanitized, &probe_suffix, max_len)
        } else {
            let counter = format!("_{n:x}");
            if counter.len() <= max_len {
                append_within_limit(&sanitized, &counter, max_len)
            } else {
                let start = counter.len().saturating_sub(max_len);
                counter.get(start..).unwrap_or("").to_owned()
            }
        };
        if !seen.contains(&probe) {
            seen.insert(probe.clone());
            return probe;
        }
    }

    candidate
}

pub(crate) fn deduplicate_id_list(ids: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut emitted = HashSet::new();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        if !emitted.insert(id.as_str()) {
            continue;
        }
        out.push(unique_sanitized_id(id, &mut seen, SHORT_ID_LIMIT));
    }
    out
}

pub(crate) fn deduplicate_pair_list(pairs: &[(String, String)]) -> Vec<(String, String)> {
    let mut seen = HashSet::new();
    let mut local_map: HashMap<&str, String> = HashMap::new();
    let mut out = Vec::with_capacity(pairs.len());
    for (left, right) in pairs {
        let mapped_left = if let Some(mapped) = local_map.get(left.as_str()) {
            mapped.clone()
        } else {
            let unique = unique_sanitized_id(left, &mut seen, SHORT_ID_LIMIT);
            local_map.insert(left.as_str(), unique.clone());
            unique
        };
        let mapped_right = if let Some(mapped) = local_map.get(right.as_str()) {
            mapped.clone()
        } else {
            let unique = unique_sanitized_id(right, &mut seen, SHORT_ID_LIMIT);
            local_map.insert(right.as_str(), unique.clone());
            unique
        };
        out.push((mapped_left, mapped_right));
    }
    out
}

/// Format a response with the SCORM 2004 xAPI interaction vocabulary:
/// `true`/`false`, `[,]` and `[.]` separators, and a `{case_matters=true}`
/// prefix on a case-sensitive correct text pattern.
///
/// This is the same vocabulary xAPI `answered` statements use; the SCORM
/// bridge's own formatter is kept byte-for-byte unchanged.
#[must_use]
pub(crate) fn format_response_2004(
    response: &Response,
    correct: bool,
    case_sensitive: bool,
) -> String {
    match response {
        Response::Bool(value) => {
            if *value {
                "true".to_owned()
            } else {
                "false".to_owned()
            }
        }
        Response::Ids(ids) => deduplicate_id_list(ids).join("[,]"),
        Response::Pairs(pairs) => deduplicate_pair_list(pairs)
            .into_iter()
            .map(|(left, right)| format!("{left}[.]{right}"))
            .collect::<Vec<_>>()
            .join("[,]"),
        Response::Text(text) => {
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            let mut value = text.replace("[,]", ",").replace("[.]", ".");
            if correct && case_sensitive {
                value = format!("{{case_matters=true}}{value}");
            }
            truncate_utf16(&value, 250)
        }
    }
}

fn kind_of(kind: QuestionKind) -> InteractionKind {
    match kind {
        QuestionKind::TrueFalse => InteractionKind::TrueFalse,
        QuestionKind::MultipleChoice | QuestionKind::MultipleResponse | QuestionKind::Hotspot => {
            InteractionKind::Choice
        }
        QuestionKind::Likert => InteractionKind::Likert,
        QuestionKind::FillIn | QuestionKind::ShortAnswer | QuestionKind::Essay => {
            InteractionKind::FillIn
        }
        QuestionKind::Sequence => InteractionKind::Sequencing,
        QuestionKind::Matching | QuestionKind::DragDrop => InteractionKind::Matching,
        QuestionKind::Freeform => InteractionKind::Other,
    }
}

/// The boolean a true/false choice stands for: the choice with id `true` is
/// true when there is one, otherwise the first choice is.
fn true_false_value(question: &Question, id: &str) -> bool {
    if question.choices.iter().any(|c| c.id == "true") {
        id == "true"
    } else {
        question.choices.first().is_some_and(|c| c.id == id)
    }
}

struct QuestionIds {
    map: HashMap<String, String>,
    seen: HashSet<String>,
}

impl QuestionIds {
    fn from_question(question: &Question) -> Self {
        let mut ids = Self {
            map: HashMap::new(),
            seen: HashSet::new(),
        };
        for c in &question.choices {
            ids.register(&c.id);
        }
        for r in &question.regions {
            ids.register(&r.id);
        }
        for p in &question.pairs {
            ids.register(&p.id);
        }
        for d in &question.drag_items {
            ids.register(&d.item);
            ids.register(&d.target);
        }
        ids
    }

    fn register(&mut self, raw: &str) -> String {
        if let Some(mapped) = self.map.get(raw) {
            return mapped.clone();
        }
        let unique = unique_sanitized_id(raw, &mut self.seen, SHORT_ID_LIMIT);
        self.map.insert(raw.to_owned(), unique.clone());
        unique
    }
}

fn response_of(
    question: &Question,
    response: &LearnerResponse,
    id_map: &mut QuestionIds,
) -> Response {
    match response {
        LearnerResponse::Choices(ids) if question.kind == QuestionKind::TrueFalse => {
            Response::Bool(ids.first().is_some_and(|id| true_false_value(question, id)))
        }
        LearnerResponse::Choices(ids)
        | LearnerResponse::Sequence(ids)
        | LearnerResponse::Regions(ids) => {
            Response::Ids(ids.iter().map(|id| id_map.register(id)).collect())
        }
        LearnerResponse::Text(text) => Response::Text(text.clone()),
        LearnerResponse::Pairs(pairs) => Response::Pairs(
            pairs
                .iter()
                .map(|(left, right)| (id_map.register(left), id_map.register(right)))
                .collect(),
        ),
    }
}

fn correct_responses(question: &Question, id_map: &mut QuestionIds) -> Vec<Response> {
    match question.kind {
        QuestionKind::TrueFalse => {
            let value = question
                .choices
                .iter()
                .find(|c| c.correct)
                .is_some_and(|c| true_false_value(question, &c.id));
            vec![Response::Bool(value)]
        }
        QuestionKind::MultipleChoice => question
            .choices
            .iter()
            .filter(|c| c.correct)
            .map(|c| Response::Ids(vec![id_map.register(&c.id)]))
            .collect(),
        QuestionKind::MultipleResponse => vec![Response::Ids(
            question
                .choices
                .iter()
                .filter(|c| c.correct)
                .map(|c| id_map.register(&c.id))
                .collect(),
        )],
        QuestionKind::FillIn => question
            .accepted
            .iter()
            .map(|answer| Response::Text(answer.trim().to_owned()))
            .collect(),
        QuestionKind::Sequence => vec![Response::Ids(
            question
                .choices
                .iter()
                .map(|c| id_map.register(&c.id))
                .collect(),
        )],
        QuestionKind::Matching => vec![Response::Pairs(
            question
                .pairs
                .iter()
                .map(|p| {
                    let id = id_map.register(&p.id);
                    (id.clone(), id)
                })
                .collect(),
        )],
        QuestionKind::Hotspot => {
            let correct: Vec<String> = question
                .regions
                .iter()
                .filter(|r| r.correct)
                .map(|r| id_map.register(&r.id))
                .collect();
            if question.markers == 1 {
                correct
                    .into_iter()
                    .map(|id| Response::Ids(vec![id]))
                    .collect()
            } else {
                vec![Response::Ids(correct)]
            }
        }
        QuestionKind::DragDrop => vec![Response::Pairs(
            question
                .drag_items
                .iter()
                .map(|d| (id_map.register(&d.item), id_map.register(&d.target)))
                .collect(),
        )],
        QuestionKind::Likert | QuestionKind::ShortAnswer | QuestionKind::Essay => vec![],
        QuestionKind::Freeform => vec![Response::Text("correct".to_owned())],
    }
}
