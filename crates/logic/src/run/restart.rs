//! `restart_course`: start the course again as a new launch with the same draw.
//! See "Restart course" in `docs/spec/triggers.md`.

use coursecraft_course::BACKGROUND_AUDIO_ID;

use super::Queue;
use crate::{Effect, Input, MediaOp, Player, PlayerState};

impl Player<'_> {
    /// Ask the learner first. The triggers after this one still run.
    pub(super) fn ask_restart(&mut self, out: &mut Vec<Effect>) {
        if !self.st.restart_asked {
            self.st.restart_asked = true;
            // What is being dragged does not land behind the question.
            self.clear_drag_over_silently();
            out.push(Effect::RestartAsked);
        }
    }

    pub(super) fn answer_restart(&mut self, restart: bool, q: &mut Queue, out: &mut Vec<Effect>) {
        let asked = std::mem::take(&mut self.st.restart_asked);
        if asked && restart {
            self.restart_course(q, out);
        }
    }

    /// Whether the open question takes `input`: everything the learner does but answer. What
    /// the host reports (time, media) goes on, and so does letting go of a slider that was
    /// being moved when the question came.
    pub(super) fn held_by_restart_question(&mut self, input: &Input) -> bool {
        if !self.restart_asked() {
            return false;
        }
        match input {
            Input::Key { key } | Input::KeyPressed { key } => {
                if key.eq_ignore_ascii_case("escape") || key.eq_ignore_ascii_case("esc") {
                    self.st.restart_asked = false;
                }
                true
            }
            Input::AnswerRestart { .. }
            | Input::Start
            | Input::Tick { .. }
            | Input::TimeAway { .. }
            | Input::MediaEnded { .. }
            | Input::MediaFailed { .. }
            | Input::MediaTime { .. }
            | Input::HoverEnd { .. }
            | Input::InputReleased { .. }
            | Input::FocusChanged { .. }
            | Input::SetVariable { .. }
            | Input::Jump { .. }
            | Input::PlayerPause
            | Input::PlayerResume => false,
            _ => true,
        }
    }

    /// Run the four steps of "Restart course": close the lightbox and leave review, stop
    /// every sound and emit `Restarted`, rebuild a fresh state (keeping speed, host,
    /// time spent, what the completion rules reported, the draw seed, the attempts used of each quiz and
    /// the quizzes with none left), then enter the start slide.
    pub(crate) fn restart_course(&mut self, q: &mut Queue, out: &mut Vec<Effect>) {
        // 1. Lightbox and answer review.
        self.clear_drag_over_silently();
        if self.st.lightbox.is_some() {
            self.close_lightbox(false, out);
        }
        self.drop_video_window(false, out);
        if self.st.reviewing_from.take().is_some() {
            out.push(Effect::ReviewChanged { reviewing: false });
        }
        // 2. Stop every playing media object and the background track.
        for object in self.st.media_playback.keys().cloned().collect::<Vec<_>>() {
            out.push(Effect::Media {
                object,
                op: MediaOp::Stop,
            });
        }
        if !self.st.background.is_idle() || self.st.video_window_paused_bg {
            out.push(Effect::Media {
                object: BACKGROUND_AUDIO_ID.to_owned(),
                op: MediaOp::Stop,
            });
        }
        out.push(Effect::Restarted);
        // 3. A new launch's state. The epoch keeps counting so events queued before the
        // restart (and the rest of this event's triggers) never match the new visit.
        let kept = self.kept_quizzes();
        let old = std::mem::take(&mut self.st);
        // A quiz with no attempts left can not report again, so its result stands.
        let failed_before = self.course.tracking.quiz.is_some()
            && !kept.has(self.course.reporting_quiz_set())
            && old.last_reported_quiz_status == Some(coursecraft_course::CompletionStatus::Failed);
        let start = if self.preview_subset.is_some() {
            match &self.preview_start_slide {
                Some(id) => {
                    crate::draw::position_in_expanded(self.course, &self.slides, old.draw_seed, id)
                        .unwrap_or(0)
                }
                None => 0,
            }
        } else {
            crate::draw::expanded_start(self.course, &self.slides, old.draw_seed)
        };
        self.st = PlayerState {
            started: true,
            slide: start,
            draw_seed: old.draw_seed,
            epoch: old.epoch,
            slide_entry_seq: old.slide_entry_seq,
            variables: crate::start_values::start_values(self.course, old.draw_seed),
            speed_quarters: old.speed_quarters,
            speed_carry: old.speed_carry,
            host: old.host.clone(),
            language: old.language.clone(),
            time_spent: old.time_spent.clone(),
            slides_tracking_reported: old.slides_tracking_reported,
            variable_tracking_reported: old.variable_tracking_reported,
            // A failed result does not end the course: the new try reports its own.
            all_tracking_reported: old.all_tracking_reported && !failed_before,
            ..PlayerState::default()
        };
        // The attempts of a quiz are a real limit: one with none left stays taken.
        self.take_over_quizzes(old, &kept);
        self.entered = false;
        self.hover_restores.clear();
        self.suppress_next_double_click = None;
        q.clear();
        // 4. Enter the start slide as at launch.
        self.enter_slide_inner(start, false, q, out);
        self.start_background(out);
    }
}
