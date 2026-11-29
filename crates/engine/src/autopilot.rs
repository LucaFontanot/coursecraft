//! Course Autopilot: chunkable, wasm-safe automated learner simulation.
//!
//! Drives [`coursecraft_logic::Player`] with ordinary [`Input`]s and verifies
//! LMS/LRS reporting and resume fidelity via [`PretendLmsSession`]. Never
//! duplicates grading or navigation rules outside `coursecraft-logic`.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use coursecraft_course::{Action, Course, Event, Object, Question, QuestionKind, Slide, Trigger};
use coursecraft_logic::{Effect, Input, PlayPlan, Player, PlayerState};
use serde::Serialize;

use crate::pretend_lms::{LmsTestStandard, LmsViolationView, PretendLmsSession};

/// Default number of question-bank draw seeds tested when a course has draws.
pub const DEFAULT_BANK_SEEDS: u32 = 10;
/// Maximum number of question-bank draw seeds allowed per run.
pub const MAX_BANK_SEEDS: u32 = 20;
/// Maximum player inputs executed for any single simulated learner.
pub const MAX_STEPS_PER_LEARNER: usize = 2_000;
/// Maximum total player inputs executed across all simulated learners.
pub const MAX_TOTAL_STEPS: usize = 20_000;

const MAX_STAGNANT_STEPS: usize = 40;
const MAX_CLICKS_PER_OBJECT: usize = 4;

/// Configuration for a Course Autopilot run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AutopilotOptions {
    pub standard: LmsTestStandard,
    pub seeds: u32,
    pub max_steps_per_learner: usize,
    pub max_total_steps: usize,
}

impl Default for AutopilotOptions {
    fn default() -> Self {
        Self {
            standard: LmsTestStandard::Scorm12,
            seeds: DEFAULT_BANK_SEEDS,
            max_steps_per_learner: MAX_STEPS_PER_LEARNER,
            max_total_steps: MAX_TOTAL_STEPS,
        }
    }
}

impl AutopilotOptions {
    fn clamped(self) -> Self {
        Self {
            standard: self.standard,
            seeds: self.seeds.clamp(1, MAX_BANK_SEEDS),
            max_steps_per_learner: self.max_steps_per_learner.clamp(1, MAX_STEPS_PER_LEARNER),
            max_total_steps: self.max_total_steps.clamp(1, MAX_TOTAL_STEPS),
        }
    }
}

/// Which simulated learner a run or finding belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LearnerKind {
    Pass,
    Fail,
    Resume,
    BankSeed(u32),
}

impl LearnerKind {
    fn label(self) -> String {
        match self {
            Self::Pass => "Pass".to_owned(),
            Self::Fail => "Fail".to_owned(),
            Self::Resume => "Resume".to_owned(),
            Self::BankSeed(seed) => format!("Bank seed {seed}"),
        }
    }

    const fn want_correct(self) -> bool {
        !matches!(self, Self::Fail)
    }

    const fn draw_seed(self) -> u32 {
        match self {
            Self::BankSeed(seed) => seed,
            Self::Pass | Self::Fail | Self::Resume => 1,
        }
    }
}

/// Outcome of a single simulated learner run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", content = "detail", rename_all = "snake_case")]
pub enum LearnerOutcome {
    Passed,
    Failed(String),
    Stuck {
        slide_id: String,
        slide_title: String,
        reason: String,
    },
    NeedsManualTest(String),
}

impl LearnerOutcome {
    const fn is_ok(&self) -> bool {
        matches!(self, Self::Passed | Self::NeedsManualTest(_))
    }
}

/// A slide where a simulated learner could not make further progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StuckSlide {
    pub learner: String,
    pub slide_id: String,
    pub slide_title: String,
    pub reason: String,
}

/// A course feature that requires human testing in a browser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManualTestNote {
    pub slide_id: Option<String>,
    pub slide_title: Option<String>,
    pub reason: String,
}

/// Aggregated result of running Course Autopilot on a course.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AutopilotReport {
    pub passed: bool,
    pub standard: LmsTestStandard,
    pub pass_outcome: LearnerOutcome,
    pub fail_outcome: LearnerOutcome,
    pub resume_outcome: LearnerOutcome,
    pub resume_slide_title: Option<String>,
    pub resume_slide_number: Option<usize>,
    pub fail_retried: bool,
    pub bank_seeds_run: u32,
    pub bank_seeds_passed: u32,
    pub peak_suspend_bytes: usize,
    pub suspend_limit: usize,
    pub suspend_overflow: bool,
    pub lms_violations: Vec<LmsViolationView>,
    pub stuck_slides: Vec<StuckSlide>,
    pub manual_tests: Vec<ManualTestNote>,
    pub total_steps: usize,
}

impl AutopilotReport {
    /// Plain-language summary suitable for CLI, MCP, and Publish UI.
    #[must_use]
    pub fn plain_summary(&self) -> String {
        let mut parts = Vec::new();
        parts.push(format_learner_summary("Pass", &self.pass_outcome, false));
        parts.push(format_learner_summary(
            "Fail",
            &self.fail_outcome,
            self.fail_retried,
        ));
        parts.push(format_resume_summary(
            &self.resume_outcome,
            self.resume_slide_number,
            self.resume_slide_title.as_deref(),
        ));
        if self.bank_seeds_run > 0 {
            parts.push(format!(
                "Question bank: {}/{} seeds passed",
                self.bank_seeds_passed, self.bank_seeds_run
            ));
        }
        let overflow_tag = if self.suspend_overflow {
            " (OVERFLOW)"
        } else {
            ""
        };
        parts.push(format!(
            "Peak suspend: {}/{} chars{}",
            self.peak_suspend_bytes, self.suspend_limit, overflow_tag
        ));
        if !self.lms_violations.is_empty() {
            parts.push(format!("{} LMS issue(s)", self.lms_violations.len()));
        }
        if !self.manual_tests.is_empty() {
            parts.push(format!(
                "{} item(s) need manual test",
                self.manual_tests.len()
            ));
        }
        parts.join(", ")
    }
}

fn format_learner_summary(name: &str, outcome: &LearnerOutcome, retried: bool) -> String {
    let retry_note = if retried { " (with retry)" } else { "" };
    match outcome {
        LearnerOutcome::Passed => format!("{name}{retry_note} works \u{2713}"),
        LearnerOutcome::NeedsManualTest(note) => {
            format!("{name}{retry_note} needs manual test ({note})")
        }
        LearnerOutcome::Failed(reason) => format!("{name}{retry_note} failed: {reason}"),
        LearnerOutcome::Stuck { slide_title, .. } => {
            format!("{name}{retry_note} stuck on '{slide_title}'")
        }
    }
}

fn format_resume_summary(
    outcome: &LearnerOutcome,
    slide_number: Option<usize>,
    slide_title: Option<&str>,
) -> String {
    match outcome {
        LearnerOutcome::Passed => match (slide_number, slide_title) {
            (Some(n), Some(title)) if !title.is_empty() => {
                format!("Resume returns to slide {n} ({title}) \u{2713}")
            }
            (Some(n), _) => format!("Resume returns to slide {n} \u{2713}"),
            _ => "Resume works \u{2713}".to_owned(),
        },
        LearnerOutcome::NeedsManualTest(note) => format!("Resume needs manual test ({note})"),
        LearnerOutcome::Failed(reason) => format!("Resume failed: {reason}"),
        LearnerOutcome::Stuck { slide_title, .. } => {
            format!("Resume stuck on '{slide_title}'")
        }
    }
}

struct ActiveLearner {
    kind: LearnerKind,
    lms: PretendLmsSession,
    state: PlayerState,
    plan: PlayPlan,
    steps: usize,
    elapsed_ms: u64,
    pending_inputs: VecDeque<Input>,
    current_slide_id: String,
    stagnant_steps: usize,
    clicked_objects: BTreeMap<String, usize>,
    submitted_this_attempt: bool,
    attempts_on_slide: u32,
    completed_via_effect: bool,
    retried_quiz: bool,
    resume_checked: bool,
    resume_slide_title: Option<String>,
    resume_slide_number: Option<usize>,
    manual_note_slides: BTreeSet<String>,
}

/// Chunkable Course Autopilot runner that executes bounded slices of work per tick.
pub struct AutopilotRunner {
    course: Course,
    opts: AutopilotOptions,
    schedule: Vec<LearnerKind>,
    next_index: usize,
    active: Option<ActiveLearner>,
    pass_outcome: Option<LearnerOutcome>,
    fail_outcome: Option<LearnerOutcome>,
    resume_outcome: Option<LearnerOutcome>,
    resume_slide_title: Option<String>,
    resume_slide_number: Option<usize>,
    fail_retried: bool,
    bank_seeds_run: u32,
    bank_seeds_passed: u32,
    peak_suspend_bytes: usize,
    suspend_overflow: bool,
    lms_violations: Vec<LmsViolationView>,
    stuck_slides: Vec<StuckSlide>,
    manual_tests: Vec<ManualTestNote>,
    total_steps: usize,
}

impl AutopilotRunner {
    /// Create a new Course Autopilot runner for `course`.
    ///
    /// # Errors
    /// Returns an error message if `course` has validation errors and cannot be played.
    pub fn new(course: Course, opts: AutopilotOptions) -> Result<Self, String> {
        let opts = opts.clamped();
        if let Some(err) = course.first_error() {
            return Err(format!("Course cannot be played: {}", err.message));
        }
        // Verify Player can initialize with seed 1.
        let _ = Player::with_draw_seed(&course, 1)
            .map_err(|issues| format!("Course cannot start ({} issue(s))", issues.len()))?;

        let mut schedule = vec![LearnerKind::Pass, LearnerKind::Fail, LearnerKind::Resume];
        if course_has_draws(&course) {
            for seed in 1..=opts.seeds {
                schedule.push(LearnerKind::BankSeed(seed));
            }
        }

        let manual_tests = scan_course_manual_tests(&course);

        Ok(Self {
            course,
            opts,
            schedule,
            next_index: 0,
            active: None,
            pass_outcome: None,
            fail_outcome: None,
            resume_outcome: None,
            resume_slide_title: None,
            resume_slide_number: None,
            fail_retried: false,
            bank_seeds_run: 0,
            bank_seeds_passed: 0,
            peak_suspend_bytes: 0,
            suspend_overflow: false,
            lms_violations: Vec::new(),
            stuck_slides: Vec::new(),
            manual_tests,
            total_steps: 0,
        })
    }

    /// Execute at most `max_inputs` player inputs and return `true` when all learners finish.
    pub fn step_chunk(&mut self, max_inputs: usize) -> bool {
        let budget = max_inputs.max(1);
        let mut used = 0;

        while used < budget {
            if self.total_steps >= self.opts.max_total_steps {
                self.abort_remaining_for_total_cap();
                return true;
            }

            if self.active.is_none() {
                if !self.start_next_learner() {
                    return true;
                }
                used += 1;
                continue;
            }

            let step_outcome = self.step_active_learner();
            used += 1;
            if let Some(outcome) = step_outcome {
                self.finish_active_learner(outcome);
            }
        }

        self.active.is_none() && self.next_index >= self.schedule.len()
    }

    /// Approximate progress in `0.0..=1.0`.
    #[must_use]
    pub fn progress(&self) -> f32 {
        if self.schedule.is_empty() {
            return 1.0;
        }
        let completed = self
            .next_index
            .saturating_sub(usize::from(self.active.is_some()));
        let base = completed as f32 / self.schedule.len() as f32;
        if let Some(active) = &self.active {
            let frac = (active.steps as f32 / self.opts.max_steps_per_learner as f32).min(0.95);
            (base + frac / self.schedule.len() as f32).min(1.0)
        } else {
            base.min(1.0)
        }
    }

    /// Consume the runner and return the final [`AutopilotReport`].
    #[must_use]
    pub fn into_report(self) -> AutopilotReport {
        let pass_outcome = self
            .pass_outcome
            .unwrap_or_else(|| LearnerOutcome::Failed("Pass learner did not run.".to_owned()));
        let fail_outcome = self
            .fail_outcome
            .unwrap_or_else(|| LearnerOutcome::Failed("Fail learner did not run.".to_owned()));
        let resume_outcome = self
            .resume_outcome
            .unwrap_or_else(|| LearnerOutcome::Failed("Resume learner did not run.".to_owned()));

        let all_ok = pass_outcome.is_ok()
            && fail_outcome.is_ok()
            && resume_outcome.is_ok()
            && self.bank_seeds_passed == self.bank_seeds_run
            && self.lms_violations.is_empty()
            && !self.suspend_overflow;

        AutopilotReport {
            passed: all_ok,
            standard: self.opts.standard,
            pass_outcome,
            fail_outcome,
            resume_outcome,
            resume_slide_title: self.resume_slide_title,
            resume_slide_number: self.resume_slide_number,
            fail_retried: self.fail_retried,
            bank_seeds_run: self.bank_seeds_run,
            bank_seeds_passed: self.bank_seeds_passed,
            peak_suspend_bytes: self.peak_suspend_bytes,
            suspend_limit: self.opts.standard.suspend_limit(),
            suspend_overflow: self.suspend_overflow,
            lms_violations: self.lms_violations,
            stuck_slides: self.stuck_slides,
            manual_tests: self.manual_tests,
            total_steps: self.total_steps,
        }
    }

    fn start_next_learner(&mut self) -> bool {
        let Some(&kind) = self.schedule.get(self.next_index) else {
            return false;
        };
        self.next_index += 1;

        let mut lms = PretendLmsSession::new(self.opts.standard, &self.course);
        let Ok(mut player) = Player::with_draw_seed(&self.course, kind.draw_seed()) else {
            self.record_outcome(
                kind,
                LearnerOutcome::Failed("Could not initialize player.".to_owned()),
            );
            return true;
        };
        let plan = player.play_plan();
        let effects = player.handle(&Input::Start);
        self.total_steps += 1;
        lms.on_effects(&self.course, &player, &effects, 0);
        record_effects_manual_notes(&mut self.manual_tests, &effects);

        let slide_id = player
            .current_slide()
            .map(|s| s.id.clone())
            .unwrap_or_default();

        let mut active = ActiveLearner {
            kind,
            lms,
            state: player.into_state(),
            plan,
            steps: 1,
            elapsed_ms: 0,
            pending_inputs: VecDeque::new(),
            current_slide_id: slide_id,
            stagnant_steps: 0,
            clicked_objects: BTreeMap::new(),
            submitted_this_attempt: false,
            attempts_on_slide: 0,
            completed_via_effect: false,
            retried_quiz: false,
            resume_checked: false,
            resume_slide_title: None,
            resume_slide_number: None,
            manual_note_slides: BTreeSet::new(),
        };
        Self::note_effects_on_active(&mut active, &effects);
        self.active = Some(active);
        true
    }

    fn step_active_learner(&mut self) -> Option<LearnerOutcome> {
        let max_steps = self.opts.max_steps_per_learner;
        let course = &self.course;

        let mut active = self.active.take()?;

        if active.steps >= max_steps {
            let (slide_id, slide_title) = current_slide_id_title(course, &active);
            let outcome = LearnerOutcome::Stuck {
                slide_id,
                slide_title,
                reason: format!("Reached step cap ({max_steps} steps)."),
            };
            self.active = Some(active);
            return Some(outcome);
        }

        let mut player = match Player::resume_trusted(course, active.state.clone(), &active.plan) {
            Ok(p) => p,
            Err(issues) => {
                self.active = Some(active);
                return Some(LearnerOutcome::Failed(format!(
                    "Player state invalid ({} issue(s)).",
                    issues.len()
                )));
            }
        };

        // For Resume learner, test close_and_reopen at the midpoint slide.
        if active.kind == LearnerKind::Resume && !active.resume_checked {
            let play_len = player.play_order().len();
            let midpoint_idx = (play_len / 2).min(play_len.saturating_sub(1));
            let current_pos = player
                .current_slide()
                .and_then(|s| player.slide_position(&s.id))
                .unwrap_or(0);
            if current_pos >= midpoint_idx {
                active.resume_checked = true;
                match active
                    .lms
                    .close_and_reopen(course, &player, active.elapsed_ms)
                {
                    Ok((resumed_state, check)) => {
                        if !check.ok {
                            self.active = Some(active);
                            return Some(LearnerOutcome::Failed(check.detail));
                        }
                        if let Some(slide) = player.current_slide() {
                            active.resume_slide_title = Some(slide.title.clone());
                            active.resume_slide_number =
                                player.slide_position(&slide.id).map(|p| p + 1);
                        }
                        active.state = resumed_state.clone();
                        player = match Player::resume_trusted(course, resumed_state, &active.plan) {
                            Ok(mut p) => {
                                if !p.state().started {
                                    let effects = p.handle(&Input::Start);
                                    active.steps += 1;
                                    self.total_steps += 1;
                                    active
                                        .lms
                                        .on_effects(course, &p, &effects, active.elapsed_ms);
                                    record_effects_manual_notes(&mut self.manual_tests, &effects);
                                    Self::note_effects_on_active(&mut active, &effects);
                                }
                                p
                            }
                            Err(issues) => {
                                self.active = Some(active);
                                return Some(LearnerOutcome::Failed(format!(
                                    "Resumed state invalid ({} issue(s)).",
                                    issues.len()
                                )));
                            }
                        };
                    }
                    Err(err) => {
                        self.active = Some(active);
                        return Some(LearnerOutcome::Failed(err));
                    }
                }
            }
        }

        // If no queued inputs, decide the next action from current Player state.
        if active.pending_inputs.is_empty() {
            match decide_next_inputs(course, &player, &mut active) {
                Decision::Inputs(inputs) => {
                    active.pending_inputs.extend(inputs);
                }
                Decision::Done => {
                    let outcome = evaluate_finished_learner(course, &active);
                    self.active = Some(active);
                    return Some(outcome);
                }
                Decision::Stuck {
                    slide_id,
                    slide_title,
                    reason,
                } => {
                    self.active = Some(active);
                    return Some(LearnerOutcome::Stuck {
                        slide_id,
                        slide_title,
                        reason,
                    });
                }
            }
        }

        let Some(input) = active.pending_inputs.pop_front() else {
            self.active = Some(active);
            return None;
        };

        if let Input::Tick { ms } = input {
            active.elapsed_ms = active.elapsed_ms.saturating_add(u64::from(ms));
        }

        let effects = player.handle(&input);
        active.steps += 1;
        self.total_steps += 1;
        active
            .lms
            .on_effects(course, &player, &effects, active.elapsed_ms);
        record_effects_manual_notes(&mut self.manual_tests, &effects);
        Self::note_effects_on_active(&mut active, &effects);

        let new_slide_id = player
            .current_slide()
            .map(|s| s.id.clone())
            .unwrap_or_default();
        if new_slide_id != active.current_slide_id {
            active.current_slide_id = new_slide_id;
            active.stagnant_steps = 0;
            active.clicked_objects.clear();
            active.submitted_this_attempt = false;
            active.attempts_on_slide = 0;
        } else {
            active.stagnant_steps += 1;
        }

        if active.stagnant_steps > MAX_STAGNANT_STEPS {
            let (slide_id, slide_title) = current_slide_id_title(course, &active);
            active.state = player.into_state();
            self.active = Some(active);
            return Some(LearnerOutcome::Stuck {
                slide_id,
                slide_title,
                reason: "Made no progress on this slide.".to_owned(),
            });
        }

        active.state = player.into_state();
        self.active = Some(active);
        None
    }

    fn note_effects_on_active(active: &mut ActiveLearner, effects: &[Effect]) {
        for effect in effects {
            match effect {
                Effect::Score { .. } | Effect::Completion { .. } | Effect::Exit => {
                    active.completed_via_effect = true;
                }
                Effect::QuestionAnswered { attempts_left, .. } => {
                    active.submitted_this_attempt = true;
                    active.attempts_on_slide = active.attempts_on_slide.saturating_add(1);
                    if attempts_left.is_some_and(|n| n > 0) {
                        // Another attempt is allowed once any feedback layer closes.
                        active.submitted_this_attempt = false;
                    }
                }
                Effect::LayerHidden { .. } => {
                    active.submitted_this_attempt = false;
                }
                _ => {}
            }
        }
    }

    fn finish_active_learner(&mut self, outcome: LearnerOutcome) {
        let Some(active) = self.active.take() else {
            return;
        };
        let snap = active.lms.snapshot(&self.course);
        self.peak_suspend_bytes = self
            .peak_suspend_bytes
            .max(active.lms.peak_suspend_len())
            .max(snap.suspend_len);
        if snap.suspend_overflow {
            self.suspend_overflow = true;
        }
        for v in snap.violations {
            if !self.lms_violations.contains(&v) {
                self.lms_violations.push(v);
            }
        }
        if active.retried_quiz {
            self.fail_retried = true;
        }
        if active.kind == LearnerKind::Resume {
            self.resume_slide_title = active.resume_slide_title;
            self.resume_slide_number = active.resume_slide_number;
        }
        if let LearnerOutcome::Stuck {
            slide_id,
            slide_title,
            reason,
        } = &outcome
        {
            self.stuck_slides.push(StuckSlide {
                learner: active.kind.label(),
                slide_id: slide_id.clone(),
                slide_title: slide_title.clone(),
                reason: reason.clone(),
            });
        }
        self.record_outcome(active.kind, outcome);
    }

    fn record_outcome(&mut self, kind: LearnerKind, outcome: LearnerOutcome) {
        match kind {
            LearnerKind::Pass => self.pass_outcome = Some(outcome),
            LearnerKind::Fail => self.fail_outcome = Some(outcome),
            LearnerKind::Resume => self.resume_outcome = Some(outcome),
            LearnerKind::BankSeed(_) => {
                self.bank_seeds_run = self.bank_seeds_run.saturating_add(1);
                if outcome.is_ok() {
                    self.bank_seeds_passed = self.bank_seeds_passed.saturating_add(1);
                }
            }
        }
    }

    fn abort_remaining_for_total_cap(&mut self) {
        if let Some(active) = self.active.take() {
            let (slide_id, slide_title) = current_slide_id_title(&self.course, &active);
            let outcome = LearnerOutcome::Stuck {
                slide_id,
                slide_title,
                reason: format!("Reached total step cap ({}).", self.opts.max_total_steps),
            };
            self.active = Some(active);
            self.finish_active_learner(outcome);
        }
        while let Some(&kind) = self.schedule.get(self.next_index) {
            self.next_index += 1;
            self.record_outcome(
                kind,
                LearnerOutcome::Failed("Skipped after reaching total step cap.".to_owned()),
            );
        }
    }
}

/// Run Course Autopilot synchronously to completion.
///
/// # Errors
/// Returns an error string if `course` cannot be validated or started.
pub fn prove_course(course: &Course, opts: AutopilotOptions) -> Result<AutopilotReport, String> {
    let mut runner = AutopilotRunner::new(course.clone(), opts)?;
    while !runner.step_chunk(256) {}
    Ok(runner.into_report())
}

enum Decision {
    Inputs(Vec<Input>),
    Done,
    Stuck {
        slide_id: String,
        slide_title: String,
        reason: String,
    },
}

fn decide_next_inputs(
    course: &Course,
    player: &Player<'_>,
    active: &mut ActiveLearner,
) -> Decision {
    let Some(slide) = player.current_slide() else {
        return Decision::Done;
    };

    // 1. Visible layer click triggers (advance, retry, hide_layer, complete, submit_results).
    if let Some(obj_id) = find_layer_action_click(player, slide, active) {
        return click_object_decision(active, obj_id);
    }

    // 2. Question on current slide (if not locked and not yet submitted for this attempt).
    if let Some(question) = &slide.question
        && !player.question_locked()
        && !active.submitted_this_attempt
        && active.attempts_on_slide < 3
    {
        if question.kind == QuestionKind::Freeform || question.correct_when.is_some() {
            let _ = active.manual_note_slides.insert(slide.id.clone());
            // Skip grading inputs for manual-test questions and try to advance.
        } else {
            let mut inputs = build_question_inputs(slide, question, active.kind.want_correct());
            if let Some(submit_btn) = find_submit_button(player, slide) {
                inputs.push(Input::Click { object: submit_btn });
            } else {
                inputs.push(Input::Submit);
            }
            active.submitted_this_attempt = true;
            return Decision::Inputs(inputs);
        }
    }

    // 3. Base slide advancing click trigger (JumpToSlide, CompleteCourse, SubmitResults, ExitCourse, RetryQuiz).
    if !player.base_objects_hidden()
        && let Some(obj_id) = find_base_advancing_click(player, slide, active)
    {
        return click_object_decision(active, obj_id);
    }

    // 4. Interactive base/layer objects with Click triggers (e.g. tabs that unlock Next).
    if let Some(obj_id) = find_unclicked_trigger_object(player, slide, active) {
        return click_object_decision(active, obj_id);
    }

    // 5. If we are on the last slide in play order (and no timed trigger is still pending), finish cleanly.
    let elapsed = player.slide_elapsed_ms();
    let duration = player.slide_duration_ms();
    let is_last_slide = player
        .play_order()
        .last()
        .is_some_and(|last| last.id == slide.id);
    if is_last_slide && !(has_timed_trigger(slide) && elapsed < duration) {
        return Decision::Done;
    }

    // 6. Built-in Next button when available (and not on the last slide).
    if !is_last_slide && player.can_next() && player.effective_player().nav_available() {
        return Decision::Inputs(vec![Input::Next]);
    }

    // 7. Wait for timeline / object start_ms / Next restriction if time remains on this slide.
    if elapsed < duration {
        if let Some(next_start) = next_object_start_ms(slide, elapsed) {
            return Decision::Inputs(vec![Input::Tick {
                ms: next_start - elapsed,
            }]);
        }
        if has_timed_trigger(slide)
            || (!player.can_next() && player.effective_player().nav_available())
        {
            return Decision::Inputs(vec![Input::Tick {
                ms: duration - elapsed,
            }]);
        }
    }

    let _ = course;
    Decision::Stuck {
        slide_id: slide.id.clone(),
        slide_title: slide.title.clone(),
        reason: "No enabled navigation, trigger, or Next button can advance from this slide."
            .to_owned(),
    }
}

fn click_object_decision(active: &mut ActiveLearner, obj_id: String) -> Decision {
    let count = active.clicked_objects.entry(obj_id.clone()).or_insert(0);
    *count += 1;
    Decision::Inputs(vec![Input::Click { object: obj_id }])
}

fn find_layer_action_click(
    player: &Player<'_>,
    slide: &Slide,
    active: &mut ActiveLearner,
) -> Option<String> {
    for layer_id in player.state().visible_layers.iter().rev() {
        let Some(layer) = slide.layer(layer_id) else {
            continue;
        };
        for trigger in &layer.triggers {
            if trigger.disabled {
                continue;
            }
            let Event::Click { object } = &trigger.when else {
                continue;
            };
            if !can_click_object(player, &layer.objects, object, active) {
                continue;
            }
            match &trigger.action {
                Action::JumpToSlide { .. }
                | Action::HideLayer { .. }
                | Action::CompleteCourse { .. }
                | Action::SubmitResults
                | Action::ExitCourse => return Some(object.clone()),
                Action::RetryQuiz if active.kind == LearnerKind::Fail && !active.retried_quiz => {
                    active.retried_quiz = true;
                    return Some(object.clone());
                }
                _ => {}
            }
        }
    }
    None
}

fn find_base_advancing_click(
    player: &Player<'_>,
    slide: &Slide,
    active: &mut ActiveLearner,
) -> Option<String> {
    for trigger in &slide.triggers {
        if trigger.disabled {
            continue;
        }
        let Event::Click { object } = &trigger.when else {
            continue;
        };
        if !can_click_object(player, &slide.objects, object, active) {
            continue;
        }
        match &trigger.action {
            Action::JumpToSlide { .. }
            | Action::CompleteCourse { .. }
            | Action::SubmitResults
            | Action::ExitCourse => return Some(object.clone()),
            Action::RetryQuiz if active.kind == LearnerKind::Fail && !active.retried_quiz => {
                active.retried_quiz = true;
                return Some(object.clone());
            }
            _ => {}
        }
    }
    None
}

fn find_unclicked_trigger_object(
    player: &Player<'_>,
    slide: &Slide,
    active: &ActiveLearner,
) -> Option<String> {
    let consider = |triggers: &[Trigger], objects: &[Object]| -> Option<String> {
        for trigger in triggers {
            if trigger.disabled {
                continue;
            }
            let Event::Click { object } = &trigger.when else {
                continue;
            };
            if active.clicked_objects.get(object).copied().unwrap_or(0) > 0 {
                continue;
            }
            if can_click_object(player, objects, object, active) {
                return Some(object.clone());
            }
        }
        None
    };

    for layer_id in player.state().visible_layers.iter().rev() {
        if let Some(layer) = slide.layer(layer_id)
            && let Some(id) = consider(&layer.triggers, &layer.objects)
        {
            return Some(id);
        }
    }
    if !player.base_objects_hidden() {
        return consider(&slide.triggers, &slide.objects);
    }
    None
}

fn find_submit_button(player: &Player<'_>, slide: &Slide) -> Option<String> {
    for trigger in &slide.triggers {
        if trigger.disabled {
            continue;
        }
        if matches!(trigger.action, Action::SubmitQuestion)
            && let Event::Click { object } = &trigger.when
            && is_object_clickable(player, &slide.objects, object)
        {
            return Some(object.clone());
        }
    }
    None
}

fn can_click_object(
    player: &Player<'_>,
    objects: &[Object],
    id: &str,
    active: &ActiveLearner,
) -> bool {
    if active.clicked_objects.get(id).copied().unwrap_or(0) >= MAX_CLICKS_PER_OBJECT {
        return false;
    }
    is_object_clickable(player, objects, id)
}

fn is_object_clickable(player: &Player<'_>, objects: &[Object], id: &str) -> bool {
    let state = player.object_state(id);
    if matches!(state, Some("disabled" | "hidden")) {
        return false;
    }
    let elapsed = player.slide_elapsed_ms();
    if let Some(obj) = objects.iter().find(|o| o.id == id) {
        return elapsed >= obj.timing.start_ms;
    }
    true
}

fn next_object_start_ms(slide: &Slide, elapsed: u32) -> Option<u32> {
    slide
        .objects
        .iter()
        .map(|o| o.timing.start_ms)
        .filter(|&start| start > elapsed && start <= slide.duration_ms)
        .min()
}

fn has_timed_trigger(slide: &Slide) -> bool {
    slide.triggers.iter().any(|t| {
        !t.disabled
            && matches!(
                t.when,
                Event::TimelineEnds { .. }
                    | Event::TimelineReaches { .. }
                    | Event::TimerEnds { .. }
                    | Event::CueReached { .. }
            )
    })
}

fn build_question_inputs(slide: &Slide, question: &Question, want_correct: bool) -> Vec<Input> {
    match question.kind {
        QuestionKind::MultipleChoice | QuestionKind::TrueFalse | QuestionKind::Likert => {
            let picked = if want_correct {
                question
                    .choices
                    .iter()
                    .find(|c| c.correct)
                    .or_else(|| question.choices.first())
            } else {
                question
                    .choices
                    .iter()
                    .find(|c| !c.correct)
                    .or_else(|| question.choices.first())
            };
            picked
                .map(|c| {
                    vec![Input::SelectChoice {
                        choice: c.id.clone(),
                    }]
                })
                .unwrap_or_default()
        }
        QuestionKind::MultipleResponse => {
            if want_correct {
                question
                    .choices
                    .iter()
                    .filter(|c| c.correct)
                    .map(|c| Input::SelectChoice {
                        choice: c.id.clone(),
                    })
                    .collect()
            } else {
                question
                    .choices
                    .iter()
                    .find(|c| !c.correct)
                    .map(|c| {
                        vec![Input::SelectChoice {
                            choice: c.id.clone(),
                        }]
                    })
                    .unwrap_or_default()
            }
        }
        QuestionKind::FillIn => {
            let text = if want_correct {
                question
                    .accepted
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "answer".to_owned())
            } else {
                "__wrong_answer__".to_owned()
            };
            vec![Input::TextEntered { text }]
        }
        QuestionKind::ShortAnswer | QuestionKind::Essay => vec![Input::TextEntered {
            text: "Sample response".to_owned(),
        }],
        QuestionKind::Sequence => {
            if want_correct {
                question
                    .choices
                    .iter()
                    .enumerate()
                    .map(|(to, c)| Input::SequenceMoved {
                        choice: c.id.clone(),
                        to,
                    })
                    .collect()
            } else if let Some(first) = question.choices.first()
                && question.choices.len() >= 2
            {
                vec![Input::SequenceMoved {
                    choice: first.id.clone(),
                    to: 1,
                }]
            } else {
                Vec::new()
            }
        }
        QuestionKind::Matching => {
            if want_correct {
                question
                    .pairs
                    .iter()
                    .map(|p| Input::MatchSelected {
                        left: p.id.clone(),
                        right: Some(p.id.clone()),
                    })
                    .collect()
            } else if let (Some(first), Some(second)) =
                (question.pairs.first(), question.pairs.get(1))
            {
                vec![Input::MatchSelected {
                    left: first.id.clone(),
                    right: Some(second.id.clone()),
                }]
            } else {
                Vec::new()
            }
        }
        QuestionKind::Hotspot => {
            if want_correct {
                let limit = usize::try_from(question.markers.max(1)).unwrap_or(1);
                question
                    .regions
                    .iter()
                    .filter(|r| r.correct)
                    .take(limit)
                    .map(|r| Input::HotspotClicked {
                        x: r.x + r.w * 0.5,
                        y: r.y + r.h * 0.5,
                    })
                    .collect()
            } else if let Some(wrong) = question.regions.iter().find(|r| !r.correct) {
                vec![Input::HotspotClicked {
                    x: wrong.x + wrong.w * 0.5,
                    y: wrong.y + wrong.h * 0.5,
                }]
            } else {
                vec![Input::HotspotClicked { x: 0.0, y: 0.0 }]
            }
        }
        QuestionKind::DragDrop => question
            .drag_items
            .iter()
            .map(|d| {
                if want_correct {
                    let (x, y) = slide
                        .objects
                        .iter()
                        .find(|o| o.id == d.target)
                        .map_or((0.0, 0.0), |o| {
                            (o.frame.x + o.frame.w * 0.5, o.frame.y + o.frame.h * 0.5)
                        });
                    Input::DragDropped {
                        item: d.item.clone(),
                        target: Some(d.target.clone()),
                        x,
                        y,
                    }
                } else {
                    Input::DragDropped {
                        item: d.item.clone(),
                        target: None,
                        x: 0.0,
                        y: 0.0,
                    }
                }
            })
            .collect(),
        QuestionKind::Freeform => Vec::new(),
    }
}

fn evaluate_finished_learner(course: &Course, active: &ActiveLearner) -> LearnerOutcome {
    let snap = active.lms.snapshot(course);
    if active.kind != LearnerKind::Fail && course.quiz.is_some() && snap.outcome == "failed" {
        return LearnerOutcome::Failed("Pass learner did not pass the quiz.".to_owned());
    }
    LearnerOutcome::Passed
}

fn course_has_draws(course: &Course) -> bool {
    course.slides().any(|s| s.draw.is_some())
}

fn scan_course_manual_tests(course: &Course) -> Vec<ManualTestNote> {
    let mut notes = Vec::new();
    for slide in course.slides() {
        if let Some(q) = &slide.question
            && (q.kind == QuestionKind::Freeform || q.correct_when.is_some())
        {
            push_unique_manual_note(
                &mut notes,
                ManualTestNote {
                    slide_id: Some(slide.id.clone()),
                    slide_title: Some(slide.title.clone()),
                    reason: "Freeform or variable/state-graded question needs a manual test."
                        .to_owned(),
                },
            );
        }
        let has_js = slide
            .triggers
            .iter()
            .chain(slide.layers.iter().flat_map(|l| l.triggers.iter()))
            .any(|t| !t.disabled && matches!(t.action, Action::RunJavaScript { .. }));
        if has_js {
            push_unique_manual_note(
                &mut notes,
                ManualTestNote {
                    slide_id: Some(slide.id.clone()),
                    slide_title: Some(slide.title.clone()),
                    reason: "Run JavaScript needs a manual test in a browser.".to_owned(),
                },
            );
        }
    }
    notes
}

fn record_effects_manual_notes(notes: &mut Vec<ManualTestNote>, effects: &[Effect]) {
    for effect in effects {
        if matches!(effect, Effect::RunJavaScript { .. }) {
            push_unique_manual_note(
                notes,
                ManualTestNote {
                    slide_id: None,
                    slide_title: None,
                    reason: "Run JavaScript needs a manual test in a browser.".to_owned(),
                },
            );
        }
    }
}

fn push_unique_manual_note(notes: &mut Vec<ManualTestNote>, note: ManualTestNote) {
    if !notes.contains(&note) {
        notes.push(note);
    }
}

fn current_slide_id_title(course: &Course, active: &ActiveLearner) -> (String, String) {
    let title = course
        .slides()
        .find(|s| s.id == active.current_slide_id)
        .map(|s| s.title.clone())
        .unwrap_or_default();
    (active.current_slide_id.clone(), title)
}
