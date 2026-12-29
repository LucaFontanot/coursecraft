//! The sections of the `cc4:` format after those of `cc3:`: what 0.22.0 does not know.
//! See the format in [`super`].

use coursecraft_course::{Course, Slide};

use super::{
    Cursor, SuspendError, encode_varint, layout_key, name_key, push_u16, question_key,
    slide_interactive_groups, slide_objects,
};
use crate::{PlayerState, QuestionClock, QuizClock, QuizTries};

/// One question's clock: slide index, question key, clock.
type SavedClock = (usize, u16, QuestionClock);

/// One slide's visited objects: slide index, layout key, object indices.
type SavedVisited = (usize, u16, Vec<u64>);

/// Sections 13 to 18, read but not yet applied to a course, or about to be written.
#[derive(Debug, Default)]
pub(super) struct Further {
    /// By [`name_key`] of the quiz id, the empty name for the course-wide quiz.
    pub(super) quiz_clocks: Vec<(u32, QuizClock)>,
    pub(super) visited_objects: Vec<SavedVisited>,
    pub(super) language: Option<String>,
    pub(super) question_clocks: Vec<SavedClock>,
    pub(super) quiz_tries: Vec<(u32, QuizTries)>,
    /// By [`name_key`] of the quiz id: whether its current attempt was submitted.
    pub(super) quiz_submissions: Vec<(u32, bool)>,
}

impl Further {
    /// What `st` has for these sections, for the play order `slides`.
    pub(super) fn of(course: &Course, slides: &[&Slide], st: &PlayerState) -> Self {
        Self {
            quiz_clocks: st
                .quiz_clocks
                .iter()
                .map(|(quiz, clock)| (name_key(quiz), *clock))
                .collect(),
            visited_objects: visited_objects(slides, st),
            language: saved_language(course, st).map(str::to_owned),
            question_clocks: question_clocks(slides, st),
            quiz_tries: st
                .quiz_tries
                .iter()
                .map(|(quiz, tries)| (name_key(quiz), *tries))
                .collect(),
            quiz_submissions: st
                .quiz_submissions
                .iter()
                .map(|(quiz, submitted)| (name_key(quiz), *submitted))
                .collect(),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.quiz_clocks.is_empty()
            && self.visited_objects.is_empty()
            && self.language.is_none()
            && self.question_clocks.is_empty()
            && self.quiz_tries.is_empty()
            && self.quiz_submissions.is_empty()
    }

    pub(super) fn push(&self, buf: &mut Vec<u8>) {
        encode_varint(self.quiz_clocks.len() as u64, buf);
        for (quiz, clock) in &self.quiz_clocks {
            buf.extend_from_slice(&quiz.to_le_bytes());
            encode_varint(clock.remaining_ms, buf);
            buf.push(u8::from(clock.running) | (u8::from(clock.expired) << 1));
        }
        encode_varint(self.visited_objects.len() as u64, buf);
        for (slide, layout, indices) in &self.visited_objects {
            encode_varint(*slide as u64, buf);
            push_u16(buf, *layout);
            encode_varint(indices.len() as u64, buf);
            for index in indices {
                encode_varint(*index, buf);
            }
        }
        let language = self.language.as_deref().unwrap_or_default();
        encode_varint(language.len() as u64, buf);
        buf.extend_from_slice(language.as_bytes());
        encode_varint(self.question_clocks.len() as u64, buf);
        for (slide, key, clock) in &self.question_clocks {
            encode_varint(*slide as u64, buf);
            push_u16(buf, *key);
            encode_varint(clock.remaining_ms, buf);
            buf.push(u8::from(clock.expired));
        }
        encode_varint(self.quiz_tries.len() as u64, buf);
        for (quiz, tries) in &self.quiz_tries {
            buf.extend_from_slice(&quiz.to_le_bytes());
            encode_varint(u64::from(tries.used), buf);
            buf.push(u8::from(tries.taken));
        }
        // Section 18 is left out when empty, so a text without it stays as it was.
        if !self.quiz_submissions.is_empty() {
            encode_varint(self.quiz_submissions.len() as u64, buf);
            for (quiz, submitted) in &self.quiz_submissions {
                buf.extend_from_slice(&quiz.to_le_bytes());
                buf.push(u8::from(*submitted));
            }
        }
    }

    /// Reads what [`Self::push`] wrote, for a play order of `n` slides.
    pub(super) fn read(c: &mut Cursor<'_>, n: usize) -> Result<Self, SuspendError> {
        Ok(Self {
            quiz_clocks: read_quiz_clocks(c)?,
            visited_objects: read_visited_objects(c, n)?,
            language: read_language(c)?,
            question_clocks: read_question_clocks(c, n)?,
            quiz_tries: read_quiz_tries(c)?,
            quiz_submissions: read_quiz_submissions(c)?,
        })
    }

    /// Puts what was saved into `st`. `mapped` turns a saved slide index into the current
    /// one. What does not fit this course is dropped, or is corrupt data with `strict` (the
    /// same build).
    pub(super) fn apply(
        &self,
        course: &Course,
        slides: &[&Slide],
        mapped: impl Fn(usize) -> Option<usize> + Copy,
        strict: bool,
        st: &mut PlayerState,
    ) -> Result<(), SuspendError> {
        st.language = self
            .language
            .as_deref()
            .and_then(|tag| course.course_language(tag))
            .filter(|language| language.is_offered())
            .map(|language| language.tag.clone());
        apply_visited_objects(slides, mapped, &self.visited_objects, strict, st)?;
        apply_question_clocks(slides, mapped, &self.question_clocks, strict, st)?;
        apply_quiz_tries(course, &self.quiz_tries, strict, st)?;
        apply_quiz_submissions(course, &self.quiz_submissions, strict, st)?;
        apply_quiz_clocks(course, &self.quiz_clocks, strict, st)
    }
}

/// The language to save: one the course offers besides its main one.
fn saved_language<'a>(course: &'a Course, st: &PlayerState) -> Option<&'a str> {
    let tag = st.language.as_deref()?;
    course
        .course_language(tag)
        .filter(|language| language.is_offered())
        .map(|language| language.tag.as_str())
        .filter(|tag| tag.len() <= coursecraft_course::MAX_LANGUAGE_TAG_BYTES)
}

/// The language tag, or nothing for the main language.
fn read_language(c: &mut Cursor<'_>) -> Result<Option<String>, SuspendError> {
    let len = c.read_bounded_count()?;
    if len == 0 {
        return Ok(None);
    }
    if len > coursecraft_course::MAX_LANGUAGE_TAG_BYTES {
        return Err(SuspendError::CorruptData);
    }
    std::str::from_utf8(c.read_exact(len)?)
        .ok()
        .filter(|tag| coursecraft_course::is_language_tag_valid(tag))
        .map(|tag| Some(tag.to_owned()))
        .ok_or(SuspendError::CorruptData)
}

/// The clocks worth saving, in play order. One whose question is closed by its answer is
/// not.
fn question_clocks(slides: &[&Slide], st: &PlayerState) -> Vec<SavedClock> {
    slides
        .iter()
        .enumerate()
        .filter_map(|(i, slide)| {
            let clock = st.question_clocks.get(&slide.id)?;
            let question = slide.question.as_ref()?;
            question.time_limit_s?;
            let answered = st.answers.get(&slide.id).is_some_and(|a| {
                a.correct || (question.attempts != 0 && a.attempts >= question.attempts)
            });
            (!answered).then_some((i, question_key(slide, question), *clock))
        })
        .collect()
}

fn read_question_clocks(c: &mut Cursor<'_>, n: usize) -> Result<Vec<SavedClock>, SuspendError> {
    let count = c.read_bounded_count()?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let slide = c.read_index(n)?;
        let key = c.read_u16()?;
        let remaining_ms = c.read_varint()?;
        let expired = match c.read_byte()? {
            0 => false,
            1 => true,
            _ => return Err(SuspendError::CorruptData),
        };
        out.push((
            slide,
            key,
            QuestionClock {
                remaining_ms,
                expired,
            },
        ));
    }
    Ok(out)
}

fn read_quiz_clocks(c: &mut Cursor<'_>) -> Result<Vec<(u32, QuizClock)>, SuspendError> {
    let count = c.read_bounded_count()?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let key = c.read_u32()?;
        let remaining_ms = c.read_varint()?;
        let flags = c.read_byte()?;
        if flags > 3 {
            return Err(SuspendError::CorruptData);
        }
        out.push((
            key,
            QuizClock {
                remaining_ms,
                running: flags & 1 != 0,
                expired: flags & 2 != 0,
                pending_submit: false,
            },
        ));
    }
    Ok(out)
}

fn read_quiz_tries(c: &mut Cursor<'_>) -> Result<Vec<(u32, QuizTries)>, SuspendError> {
    let count = c.read_bounded_count()?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let key = c.read_u32()?;
        let used = c.read_u32_varint()?;
        let taken = match c.read_byte()? {
            0 => false,
            1 => true,
            _ => return Err(SuspendError::CorruptData),
        };
        out.push((key, QuizTries { used, taken }));
    }
    Ok(out)
}

/// Section 18, or nothing where the text ends before it.
fn read_quiz_submissions(c: &mut Cursor<'_>) -> Result<Vec<(u32, bool)>, SuspendError> {
    if c.is_empty() {
        return Ok(Vec::new());
    }
    let count = c.read_bounded_count()?;
    if count == 0 {
        return Err(SuspendError::TrailingBytes);
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let key = c.read_u32()?;
        let submitted = match c.read_byte()? {
            0 => false,
            1 => true,
            _ => return Err(SuspendError::CorruptData),
        };
        out.push((key, submitted));
    }
    Ok(out)
}

/// Puts the record of submissions into `st`. That of a quiz that is gone is dropped, or is
/// corrupt data with `strict` (the same build). From another build only "not submitted" is
/// taken: a submitted result is judged again from the answers that were kept.
fn apply_quiz_submissions(
    course: &Course,
    saved: &[(u32, bool)],
    strict: bool,
    st: &mut PlayerState,
) -> Result<(), SuspendError> {
    for (key, submitted) in saved {
        let quiz = std::iter::once("")
            .chain(course.quizzes.iter().map(|quiz| quiz.id.as_str()))
            .find(|id| !course.quizzes.is_empty() && name_key(id) == *key);
        match quiz {
            Some(id) if strict || !*submitted => {
                st.quiz_submissions.insert(id.to_owned(), *submitted);
            }
            None if strict => return Err(SuspendError::CorruptData),
            Some(_) | None => {}
        }
    }
    Ok(())
}

/// Puts the saved attempts into `st`. Those of a quiz that is gone or has no limit any more
/// are dropped, or are corrupt data with `strict` (the same build).
fn apply_quiz_tries(
    course: &Course,
    saved: &[(u32, QuizTries)],
    strict: bool,
    st: &mut PlayerState,
) -> Result<(), SuspendError> {
    for (key, tries) in saved {
        let quiz = std::iter::once(("", course.quiz))
            .chain(
                course
                    .quizzes
                    .iter()
                    .map(|quiz| (quiz.id.as_str(), Some(quiz.settings))),
            )
            .find(|(id, settings)| {
                name_key(id) == *key && settings.is_some_and(|settings| settings.attempts != 0)
            });
        match quiz {
            Some((id, _)) => {
                st.quiz_tries.insert(id.to_owned(), *tries);
            }
            None if strict => return Err(SuspendError::CorruptData),
            None => {}
        }
    }
    Ok(())
}

/// Puts the saved clocks of the quizzes into `st`. One whose quiz or limit is gone is
/// dropped, or is corrupt data with `strict`; a limit made shorter caps the rest.
fn apply_quiz_clocks(
    course: &Course,
    saved: &[(u32, QuizClock)],
    strict: bool,
    st: &mut PlayerState,
) -> Result<(), SuspendError> {
    for (key, clock) in saved {
        let timed = std::iter::once(("", course.quiz))
            .chain(
                course
                    .quizzes
                    .iter()
                    .map(|quiz| (quiz.id.as_str(), Some(quiz.settings))),
            )
            .find_map(|(id, settings)| {
                let limit_s = settings?.time_limit_s?;
                (name_key(id) == *key).then_some((id, limit_s))
            });
        match timed {
            Some((id, limit_s)) => {
                let mut clock = *clock;
                let limit_ms = u64::from(limit_s).saturating_mul(1000);
                clock.remaining_ms = clock.remaining_ms.min(limit_ms);
                st.quiz_clocks.insert(id.to_owned(), clock);
            }
            None if strict => return Err(SuspendError::CorruptData),
            None => {}
        }
    }
    Ok(())
}

/// Puts the saved question clocks into `st`. One whose question changed or lost its limit
/// is dropped, or is corrupt data with `strict` (the same build); a limit made shorter caps
/// the rest.
fn apply_question_clocks(
    slides: &[&Slide],
    mapped: impl Fn(usize) -> Option<usize>,
    saved: &[SavedClock],
    strict: bool,
    st: &mut PlayerState,
) -> Result<(), SuspendError> {
    for (i, key, clock) in saved {
        let limit = mapped(*i).and_then(|j| slides.get(j)).and_then(|slide| {
            let question = slide.question.as_ref()?;
            let limit_s = question.time_limit_s?;
            (question_key(slide, question) == *key).then_some((slide, limit_s))
        });
        match limit {
            Some((slide, limit_s)) => {
                let mut clock = *clock;
                let limit_ms = u64::from(limit_s).saturating_mul(1000);
                clock.remaining_ms = clock.remaining_ms.min(limit_ms);
                st.question_clocks.insert(slide.id.clone(), clock);
            }
            None if strict => return Err(SuspendError::CorruptData),
            None => {}
        }
    }
    Ok(())
}

/// The objects `object_visited` conditions ask about that were visited, by slide.
fn visited_objects(slides: &[&Slide], st: &PlayerState) -> Vec<SavedVisited> {
    let mut saved = Vec::new();
    for (slide_idx, slide) in slides.iter().enumerate() {
        let Some(visited) = st.visited_objects.get(&slide.id) else {
            continue;
        };
        let indices: Vec<u64> = unit_ids(slide)
            .enumerate()
            .filter(|(_, id)| visited.contains(*id))
            .map(|(i, _)| i as u64)
            .collect();
        if !indices.is_empty() {
            saved.push((slide_idx, layout_key(slide), indices));
        }
    }
    saved
}

fn read_visited_objects(c: &mut Cursor<'_>, n: usize) -> Result<Vec<SavedVisited>, SuspendError> {
    let count = c.read_bounded_count()?;
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let slide = c.read_index(n)?;
        let layout = c.read_u16()?;
        let entries = c.read_bounded_count()?;
        let mut list = Vec::with_capacity(entries);
        for _ in 0..entries {
            list.push(c.read_varint()?);
        }
        out.push((slide, layout, list));
    }
    Ok(out)
}

/// Puts the saved visited objects into `st`. `mapped` turns a saved slide index into the
/// current one. A changed slide starts with nothing visited, as its object states start
/// afresh; with `strict` (the same build) it is corrupt data.
fn apply_visited_objects(
    slides: &[&Slide],
    mapped: impl Fn(usize) -> Option<usize>,
    saved: &[SavedVisited],
    strict: bool,
    st: &mut PlayerState,
) -> Result<(), SuspendError> {
    for (i, layout, indices) in saved {
        let Some(slide) = mapped(*i).and_then(|j| slides.get(j)) else {
            continue;
        };
        if layout_key(slide) != *layout {
            if strict {
                return Err(SuspendError::InvalidObjectIndex);
            }
            continue;
        }
        let ids: Vec<&str> = unit_ids(slide).collect();
        for index in indices {
            match usize::try_from(*index).ok().and_then(|i| ids.get(i)) {
                Some(id) => {
                    st.visited_objects
                        .entry(slide.id.clone())
                        .or_default()
                        .insert((*id).to_owned());
                }
                None if strict => return Err(SuspendError::InvalidObjectIndex),
                None => {}
            }
        }
    }
    Ok(())
}

/// The ids of the slide's objects, then of its interactive groups: the object numbering.
fn unit_ids(slide: &Slide) -> impl Iterator<Item = &str> {
    slide_objects(slide).map(|o| o.id.as_str()).chain(
        slide_interactive_groups(slide)
            .into_iter()
            .map(|g| g.id.as_str()),
    )
}
