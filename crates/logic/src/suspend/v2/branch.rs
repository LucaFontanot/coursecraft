//! `cc2:` texts with more after the answers. No release wrote them, and 0.22.0 refuses them
//! for their length, so they can not be mistaken: only courses published while quizzes with
//! clocks, watched videos and languages were being made have such progress. It is read, and
//! written back in the formats of [`super`].
//!
//! After the answers, each part only when it or a later one has something:
//! 1. clocks of the quizzes, as section 13 of `cc4:`;
//! 2. watched videos: varint count of slides, then per slide its index (varint), a varint
//!    count and the [`video_key`] of each video (u16 LE);
//! 3. what the completion rules reported: a byte of flags (1 slides viewed, 2 variable, 4 all
//!    rules, 8 a quiz result is held, 16 nothing was reported yet), and with a held result
//!    its points, highest points and percent (varints) and a byte (0 passed, 1 failed, 2
//!    completed);
//! 4. visited objects and the language, as sections 14 and 15;
//! 5. three zero bytes, then the clocks of the questions and the attempts, as sections 16
//!    and 17.

use std::collections::BTreeSet;

use coursecraft_course::{CompletionStatus, ObjectKind, Slide};

use super::further::{self, Further};
use super::{Cursor, Fnv, SuspendError, slide_objects};
use crate::{HeldQuiz, PlayerState};

/// What such a text says beside the sections `cc4:` has too.
#[derive(Debug, Default)]
pub(super) struct Branch {
    /// Slide index and the keys of its watched videos.
    videos: Vec<(usize, Vec<u16>)>,
    pub(super) reports: Reports,
}

#[derive(Debug, Default)]
pub(super) struct Reports {
    /// The rest is known: the course had handled an input.
    pub(super) known: bool,
    pub(super) slides: bool,
    pub(super) variable: bool,
    pub(super) all: bool,
    pub(super) held: Option<HeldQuiz>,
}

fn video_key(id: &str) -> u16 {
    Fnv::new().bytes(b"v").bytes(id.as_bytes()).u16()
}

/// Read what follows the answers, for a play order of `n` slides.
pub(super) fn read(c: &mut Cursor<'_>, n: usize) -> Result<(Branch, Further), SuspendError> {
    let mut branch = Branch::default();
    let mut further = Further {
        quiz_clocks: further::read_quiz_clocks(c)?,
        ..Further::default()
    };
    if !c.is_empty() {
        for _ in 0..c.read_bounded_count()? {
            let slide = c.read_index(n)?;
            let count = c.read_bounded_count()?;
            let mut keys = Vec::with_capacity(count);
            for _ in 0..count {
                keys.push(c.read_u16()?);
            }
            branch.videos.push((slide, keys));
        }
    }
    if !c.is_empty() {
        branch.reports = read_reports(c)?;
    }
    if !c.is_empty() {
        further.visited_objects = further::read_visited_objects(c, n)?;
    }
    if !c.is_empty() {
        further.language = further::read_language(c)?;
    }
    if !c.is_empty() {
        if c.read_exact(3)?.iter().any(|byte| *byte != 0) {
            return Err(SuspendError::CorruptData);
        }
        further.question_clocks = further::read_question_clocks(c, n)?;
        further.quiz_tries = further::read_quiz_tries(c)?;
    }
    if further.is_empty() && branch.videos.is_empty() && !branch.reports.known {
        // Every such text says something: these are stray bytes.
        return Err(SuspendError::TrailingBytes);
    }
    Ok((branch, further))
}

fn read_reports(c: &mut Cursor<'_>) -> Result<Reports, SuspendError> {
    let flags = c.read_byte()?;
    if flags > 0b1_1111 {
        return Err(SuspendError::CorruptData);
    }
    let held = if flags & 8 == 0 {
        None
    } else {
        Some(HeldQuiz {
            raw: c.read_u32_varint()?,
            max: c.read_u32_varint()?,
            percent: u8::try_from(c.read_u32_varint()?)
                .ok()
                .filter(|percent| *percent <= 100)
                .ok_or(SuspendError::CorruptData)?,
            status: match c.read_byte()? {
                0 => CompletionStatus::Passed,
                1 => CompletionStatus::Failed,
                2 => CompletionStatus::Completed,
                _ => return Err(SuspendError::CorruptData),
            },
        })
    };
    Ok(Reports {
        known: flags & 16 == 0,
        slides: flags & 1 != 0,
        variable: flags & 2 != 0,
        all: flags & 4 != 0,
        held,
    })
}

impl Branch {
    /// Put the watched videos into `st`; `mapped` turns a saved slide index into the current
    /// one. A video the slide no longer has is left out.
    pub(super) fn apply_videos(
        &self,
        slides: &[&Slide],
        mapped: impl Fn(usize) -> Option<usize>,
        st: &mut PlayerState,
    ) {
        for (i, keys) in &self.videos {
            let Some(slide) = mapped(*i).and_then(|j| slides.get(j)) else {
                continue;
            };
            let watched: BTreeSet<String> = slide_objects(slide)
                .filter(|obj| {
                    matches!(obj.kind, ObjectKind::Video { .. })
                        && keys.contains(&video_key(&obj.id))
                })
                .map(|obj| obj.id.clone())
                .collect();
            if !watched.is_empty() {
                st.videos_watched.insert(slide.id.clone(), watched);
            }
        }
    }
}
