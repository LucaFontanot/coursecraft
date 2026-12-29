//! The `cc2:` suspend format: positional like `cc1:`, plus what it takes to carry
//! progress over to another build of the course.
//!
//! # Binary format (`cc2:`)
//!
//! Unpadded base64url after the prefix. Integers are unsigned LEB128 varints
//! unless a fixed width is given.
//!
//! 1. `build`: 16 bytes, the course's `build_id` (all zero when it has none).
//! 2. `draw_seed`: varint. Always written, unlike `cc1:`, so a course that gains
//!    or loses banks or a quiz between builds still reads.
//! 3. `quiz_attempts`: varint. Always written.
//! 4. `slide_count`: varint, the length `n` of the play order at save time.
//! 5. `slide_keys`: `n` × u16 little-endian, [`slide_key`] of each slide in play order.
//! 6. `current`: varint, play-order index of the current slide (the base slide
//!    under an open lightbox).
//! 7. `visited`: `ceil(n / 8)` bytes, bit `i % 8` of byte `i / 8` set when slide `i`
//!    was visited.
//! 8. `object_states`: varint count of slides, then for each: slide index (varint),
//!    [`layout_key`] (u16 LE), varint count of entries, then per entry the object
//!    index and state index (varints, numbered exactly as in `cc1:`).
//! 9. `variables`: varint count, then per modified variable: [`name_key`] of its
//!    name (u32 LE), a type tag (0 Bool, 1 Number, 2 Text) and the value as in `cc1:`.
//! 10. `answers`: varint count, then per answer: slide index (varint),
//!     [`question_key`] (u16 LE), `correct` (1 byte), `attempts` and `points` (varints).
//!
//! A `cc3:` text goes on with:
//!
//! 11. `tracking`: a byte of flags (bit 0 `mode: all` has reported, bits 1 to 3 the status
//!     of a held quiz result: 0 none, 1 passed, 2 failed, 3 completed, bit 4 the slides
//!     viewed have reported, bit 5 the variable has). With a held result: `raw`, `max` and
//!     `percent` (varints) and [`graded_quiz_key`] (u16 LE).
//! 12. `videos_watched`: varint count of slides, then for each: slide index (varint),
//!     [`video_layout_key`] (u16 LE), varint length and the bytes of a bit mask over the
//!     videos of the slide.
//!
//! It is written when the course has `mode: all` or a completion variable, or when there is
//! something to say in 11 or 12. A `cc4:` text has all of `cc3:` and goes on with:
//!
//! 13. `quiz_clocks`: varint count, then per clock: [`name_key`] of the quiz id (u32 LE,
//!     of the empty name for the course-wide quiz), the milliseconds left (varint) and a
//!     byte of flags (1 running, 2 time is up).
//! 14. `visited_objects`: varint count of slides, then for each: slide index (varint),
//!     [`layout_key`] (u16 LE), varint count, then the object indices (varints, numbered
//!     as in part 8).
//! 15. `language`: varint length and the tag of the language the learner picked; length 0
//!     for the main language. A tag the course does not offer is dropped.
//! 16. `question_clocks`: varint count, then per question with a time limit that is still
//!     open or closed by its time: slide index (varint), [`question_key`] (u16 LE), the
//!     milliseconds left (varint) and a byte (1 when the time is up).
//! 17. `quiz_tries`: varint count, then per quiz with a limit of attempts that was taken:
//!     [`name_key`] of its id (u32 LE, as in 13), the attempts used (varint) and a byte (1
//!     while the result of the last one stands, 0 once it was cleared).
//!
//! 18. `quiz_submissions`, only in a course with `quizzes` once one was submitted, and
//!     left out when empty: varint count, then per quiz (the course-wide one too):
//!     [`name_key`] of its id (u32 LE) and a byte (1 when its current attempt was
//!     submitted).
//!
//! It is written only when there is something to say in 13 to 18. Version 0.22.0 knows
//! `cc3:` and not `cc4:`: it refuses the prefix as it would refuse the length, and the
//! learner starts over there. In front of these sections nothing may change: 0.22.0 reads
//! `cc2:` and `cc3:` and is read.
//!
//! # Reading
//!
//! Saved slides are matched to the current play order by key (in order, so equal
//! keys pair up front to back). Every entry is then checked against what it
//! points at: object states need an identical [`layout_key`], variables the same
//! name and type, answers the same [`question_key`].
//!
//! - Same build: everything must match. Anything that does not is corrupt data and
//!   the decode fails, as for `cc1:`.
//! - Another build: the progress is imported. Entries whose slide, layout,
//!   variable or question no longer match are dropped, so they start fresh, and
//!   the rest is kept. [`SuspendImport`] says what was dropped.
//!
//! A watched video the slide no longer has is left out in both cases.

use std::collections::{BTreeMap, BTreeSet};

use coursecraft_course::{
    CompletionStatus, Course, ObjectKind, Question, Slide, TrackingMode, Value,
};

use super::{
    Cursor, SUSPEND_PREFIX, SUSPEND_PREFIX_V3, SUSPEND_PREFIX_V4, SuspendError, decode_base64url,
    drag_over_override, durable_object_state, encode_base64url, encode_varint, group_state_list,
    group_state_to_index, index_to_group_state, index_to_state, rebuild_initial_states,
    slide_interactive_groups, slide_objects, state_to_index,
};
use crate::{Answer, HeldQuiz, PlayerState};

mod further;
use further::Further;

/// Which of the `cc2:` family a text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    V2,
    V3,
    V4,
}

/// What importing progress saved by another build kept and dropped.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SuspendImport {
    /// Saved slides found in this build.
    pub slides_kept: usize,
    /// Saved slides this build no longer has (or no longer plays).
    pub slides_dropped: usize,
    /// The saved current slide is gone; the learner resumes on the nearest
    /// earlier saved slide that remains, or the first slide.
    pub moved_current: bool,
    /// Slides whose object states were reset because their objects changed.
    pub object_slides_reset: usize,
    /// Saved variable values dropped: the variable is gone or changed type.
    pub variables_dropped: usize,
    /// Saved answers dropped: the question is gone or was changed.
    pub answers_dropped: usize,
}

impl SuspendImport {
    /// True when the import kept everything.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.slides_dropped == 0
            && !self.moved_current
            && self.object_slides_reset == 0
            && self.variables_dropped == 0
            && self.answers_dropped == 0
    }
}

impl std::fmt::Display for SuspendImport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "saved progress came from another build of the course and was imported: \
             {} slides kept, {} dropped; object states reset on {} slides; \
             {} variables and {} answers dropped",
            self.slides_kept,
            self.slides_dropped,
            self.object_slides_reset,
            self.variables_dropped,
            self.answers_dropped
        )?;
        if self.moved_current {
            write!(f, "; the saved slide is gone, resuming on an earlier one")?;
        }
        Ok(())
    }
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(FNV_OFFSET)
    }

    fn bytes(&mut self, bytes: &[u8]) -> &mut Self {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(FNV_PRIME);
        }
        // Separator so consecutive fields cannot run together.
        self.0 ^= 0xff;
        self.0 = self.0.wrapping_mul(FNV_PRIME);
        self
    }

    fn u16(&self) -> u16 {
        let h = self.0;
        ((h ^ (h >> 16) ^ (h >> 32) ^ (h >> 48)) & 0xffff) as u16
    }

    fn u32(&self) -> u32 {
        ((self.0 ^ (self.0 >> 32)) & 0xffff_ffff) as u32
    }
}

/// Key of a slide's identity: its effective uid.
fn slide_key(course: &Course, slide: &Slide) -> u16 {
    Fnv::new()
        .bytes(slide.effective_uid(&course.id).as_bytes())
        .u16()
}

/// Key of everything `cc1:`-style object and state indices depend on: the
/// objects (base then layers) with their custom states, and the interactive
/// groups with their state lists. Equal keys mean the saved indices still name
/// the same objects and states.
fn layout_key(slide: &Slide) -> u16 {
    let mut h = Fnv::new();
    for obj in slide_objects(slide) {
        h.bytes(b"o").bytes(obj.id.as_bytes());
        for st in &obj.states {
            if !coursecraft_course::BUILTIN_STATES.contains(&st.name.as_str()) {
                h.bytes(st.name.as_bytes());
            }
        }
    }
    for group in slide_interactive_groups(slide) {
        h.bytes(b"g").bytes(group.id.as_bytes());
        for st in group_state_list(slide, &group.id) {
            h.bytes(st.as_bytes());
        }
    }
    h.u16()
}

/// Key of a variable name.
fn name_key(name: &str) -> u32 {
    Fnv::new().bytes(name.as_bytes()).u32()
}

/// Key of every `ObjectKind::Video` on `slide` in [`slide_objects`] order:
/// id, source path, trim window, and removed cuts. Used in `cc3:` section 12
/// so cross-build imports keep watched marks only when the videos still match.
fn video_layout_key(slide: &Slide) -> u16 {
    let mut h = Fnv::new();
    for obj in slide_objects(slide) {
        if let ObjectKind::Video {
            src, trim, cuts, ..
        } = &obj.kind
        {
            h.bytes(b"v")
                .bytes(obj.id.as_bytes())
                .bytes(&[0])
                .bytes(src.as_bytes())
                .bytes(&[0]);
            match trim {
                None => {
                    h.bytes(&[0]);
                }
                Some(t) => {
                    h.bytes(&[1]).bytes(&t.start_ms.to_le_bytes());
                    match t.end_ms {
                        None => {
                            h.bytes(&[0]);
                        }
                        Some(end) => {
                            h.bytes(&[1]).bytes(&end.to_le_bytes());
                        }
                    }
                }
            }
            h.bytes(&(cuts.len() as u64).to_le_bytes());
            for cut in cuts {
                h.bytes(&cut.start_ms.to_le_bytes())
                    .bytes(&cut.end_ms.to_le_bytes());
            }
        }
    }
    h.u16()
}

/// Key of how a question is graded: kind, scoring, points, attempts, which choices
/// (by id) are correct and the like. Wording, layout and feedback layers are left
/// out, so rewording a question keeps a learner's saved answer.
fn question_key(slide: &Slide, q: &Question) -> u16 {
    grading_key(q, Some(slide))
}

/// Whether `saved` is the key of how `q` is graded, as this version or an earlier one wrote
/// it. The earlier key left out what [`question_key`] adds for numeric, word bank and hotspot
/// questions; progress saved with it keeps its answers.
fn question_key_matches(slide: &Slide, q: &Question, saved: u16) -> bool {
    question_key(slide, q) == saved || grading_key(q, None) == saved
}

/// The key; without `slide`, the one earlier versions wrote.
fn grading_key(q: &Question, slide: Option<&Slide>) -> u16 {
    let mut h = Fnv::new();
    h.bytes(format!("{:?}|{:?}", q.kind, q.scoring).as_bytes())
        .bytes(&q.points.to_le_bytes())
        .bytes(&q.attempts.to_le_bytes())
        .bytes(&[u8::from(q.practice), u8::from(q.case_sensitive)])
        .bytes(&q.markers.to_le_bytes())
        .bytes(&[u8::from(q.require_all_regions)]);
    for c in &q.choices {
        h.bytes(b"c")
            .bytes(c.id.as_bytes())
            .bytes(&[u8::from(c.correct)])
            .bytes(&c.points.to_le_bytes());
    }
    for a in &q.accepted {
        h.bytes(b"a").bytes(a.as_bytes());
    }
    for p in &q.pairs {
        h.bytes(b"p").bytes(p.id.as_bytes());
    }
    for r in &q.regions {
        h.bytes(b"r")
            .bytes(r.id.as_bytes())
            .bytes(&[u8::from(r.correct)]);
    }
    for d in &q.drag_items {
        h.bytes(b"d")
            .bytes(d.item.as_bytes())
            .bytes(d.target.as_deref().unwrap_or_default().as_bytes());
    }
    for t in &q.drop_targets {
        h.bytes(b"t").bytes(t.as_bytes());
    }
    if let Some(cond) = &q.correct_when {
        h.bytes(format!("{cond:?}").as_bytes());
    }
    let Some(slide) = slide else {
        return h.u16();
    };
    for n in &q.numeric_answers {
        h.bytes(b"n")
            .bytes(format!("{:?}|{:?}|{:?}", n.condition, n.value, n.upper).as_bytes());
        if let Some(tolerance) = n.tolerance.filter(|t| *t > 0.0) {
            h.bytes(b"~").bytes(format!("{tolerance:?}").as_bytes());
        }
    }
    if q.penalty > 0 {
        h.bytes(b"-").bytes(&q.penalty.to_le_bytes());
    }
    // The words that fill the blanks, not the sentence around them.
    for word in q.word_bank_blanks() {
        h.bytes(b"w").bytes(word.as_bytes());
    }
    if q.word_bank_reuse {
        h.bytes(b"u");
    }
    // Where each region sits on the picture: moving or resizing them together changes nothing.
    if let Some((picture, _)) = q.hotspot_image.as_deref().and_then(|id| slide.object(id)) {
        let f = &picture.frame;
        let part = |v: f32, side: f32| (f64::from(v) / f64::from(side) * 1000.0).round() as i64;
        for r in &q.regions {
            h.bytes(b"g").bytes(format!("{:?}", r.shape).as_bytes());
            for v in [
                part(r.x - f.x, f.w),
                part(r.y - f.y, f.h),
                part(r.w, f.w),
                part(r.h, f.h),
            ] {
                h.bytes(&v.to_le_bytes());
            }
        }
    }
    h.u16()
}

/// The play-order slides of the quiz that reports: all of them for the course-wide quiz.
fn reporting_slides<'c>(course: &Course, draw_seed: u32, slides: &[&'c Slide]) -> Vec<&'c Slide> {
    let Some(quiz) = course.reporting_quiz_set() else {
        return slides.to_vec();
    };
    let drawn = crate::draw::drawn_by(course, draw_seed);
    slides
        .iter()
        .copied()
        .filter(|slide| {
            quiz.questions.contains(&slide.id)
                || drawn
                    .get(&slide.id)
                    .is_some_and(|draw| quiz.questions.contains(draw))
        })
        .collect()
}

/// Key of all graded questions in play order: count, then each slide's uid key
/// and question grading key. Stored with a held quiz in `cc3:` section 11 so
/// swapping, reordering, re-weighting, or adding graded questions invalidates
/// the held result while leaving saved answers untouched.
fn graded_quiz_key(course: &Course, slides: &[&Slide]) -> u16 {
    quiz_key(course, slides, question_key)
}

fn quiz_key(course: &Course, slides: &[&Slide], key: fn(&Slide, &Question) -> u16) -> u16 {
    let graded: Vec<(u16, u16)> = slides
        .iter()
        .filter_map(|s| {
            let q = s.question.as_ref().filter(|q| !q.practice)?;
            Some((slide_key(course, s), key(s, q)))
        })
        .collect();
    let mut h = Fnv::new();
    h.bytes(&(graded.len() as u64).to_le_bytes());
    for (s_key, q_key) in graded {
        h.bytes(&s_key.to_le_bytes()).bytes(&q_key.to_le_bytes());
    }
    h.u16()
}

/// The course's build id as 16 bytes; all zero when it has none. A build id that
/// is not UUID text is hashed into 16 bytes.
fn build_bytes(course: &Course) -> [u8; 16] {
    let mut out = [0u8; 16];
    let Some(id) = course.build_id.as_deref().map(str::trim) else {
        return out;
    };
    if id.is_empty() {
        return out;
    }
    let hex: Vec<u8> = id.bytes().filter(|b| *b != b'-').collect();
    let parsed = hex.len() == 32
        && hex
            .as_chunks::<2>()
            .0
            .iter()
            .zip(out.iter_mut())
            .all(|(pair, slot)| {
                let text = std::str::from_utf8(pair).unwrap_or("");
                match u8::from_str_radix(text, 16) {
                    Ok(byte) => {
                        *slot = byte;
                        true
                    }
                    Err(_) => false,
                }
            });
    if !parsed {
        let lo = Fnv::new().bytes(b"lo").bytes(id.as_bytes()).0;
        let hi = Fnv::new().bytes(b"hi").bytes(id.as_bytes()).0;
        out[..8].copy_from_slice(&lo.to_le_bytes());
        out[8..].copy_from_slice(&hi.to_le_bytes());
    }
    out
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_value(buf: &mut Vec<u8>, val: &Value) {
    match val {
        Value::Bool(b) => {
            buf.push(0);
            buf.push(u8::from(*b));
        }
        Value::Number(n) => {
            buf.push(1);
            buf.extend_from_slice(&n.to_le_bytes());
        }
        Value::Text(s) => {
            buf.push(2);
            encode_varint(s.len() as u64, buf);
            buf.extend_from_slice(s.as_bytes());
        }
    }
}

/// Encode durable player state as a `cc2:` string, as `cc3:` when any `cc3:`-only field
/// (`held_quiz`, `all_tracking_reported`, or `videos_watched`) is set, and as `cc4:` when
/// there is something 0.22.0 does not know, the record of submissions among it.
pub(super) fn encode(course: &Course, st: &PlayerState) -> String {
    let slides = crate::draw::play_order(course, st.draw_seed);
    let mut buf = Vec::new();

    buf.extend_from_slice(&build_bytes(course));
    encode_varint(u64::from(st.draw_seed), &mut buf);
    encode_varint(u64::from(st.quiz_attempts), &mut buf);

    encode_varint(slides.len() as u64, &mut buf);
    for slide in &slides {
        push_u16(&mut buf, slide_key(course, slide));
    }

    let current = st.lightbox.as_ref().map_or(st.slide, |lb| lb.base_slide);
    encode_varint(current as u64, &mut buf);

    let mut bitmap = vec![0u8; slides.len().div_ceil(8)];
    for (i, slide) in slides.iter().enumerate() {
        if st.visited.contains(&slide.id)
            && let Some(byte) = bitmap.get_mut(i / 8)
        {
            *byte |= 1 << (i % 8);
        }
    }
    buf.extend_from_slice(&bitmap);

    // Object states, numbered as in cc1.
    let mut modified = Vec::new();
    for (slide_idx, slide) in slides.iter().enumerate() {
        let Some(slide_states) = st.object_states.get(&slide.id) else {
            continue;
        };
        let drag_override = drag_over_override(slide, slide_idx, st);
        let mut diffs = Vec::new();
        let mut obj_len: usize = 0;
        for (obj_idx, obj) in slide_objects(slide).enumerate() {
            obj_len = obj_idx.saturating_add(1);
            if let Some(cur) = durable_object_state(slide_states, &obj.id, drag_override)
                && cur != obj.start_state()
                && !super::is_unsaved_drop_state(slide, &obj.id, cur)
                && let Some(state_idx) = state_to_index(obj, cur)
            {
                diffs.push((obj_idx as u64, state_idx));
            }
        }
        for (g_idx, group) in slide_interactive_groups(slide).into_iter().enumerate() {
            if let Some(cur) = durable_object_state(slide_states, &group.id, drag_override)
                && cur != slide.group_start_state(group)
                && let Some(state_idx) = group_state_to_index(slide, &group.id, cur)
                && let Some(slot) = obj_len.checked_add(g_idx)
            {
                diffs.push((slot as u64, state_idx));
            }
        }
        if !diffs.is_empty() {
            modified.push((slide_idx as u64, layout_key(slide), diffs));
        }
    }
    encode_varint(modified.len() as u64, &mut buf);
    for (slide_idx, layout, diffs) in modified {
        encode_varint(slide_idx, &mut buf);
        push_u16(&mut buf, layout);
        encode_varint(diffs.len() as u64, &mut buf);
        for (o, s) in diffs {
            encode_varint(o, &mut buf);
            encode_varint(s, &mut buf);
        }
    }

    // Variables that differ from their initial value, by name.
    let vars: Vec<(&str, &Value)> = course
        .variables
        .iter()
        .filter_map(|def| {
            st.variables
                .get(&def.name)
                .filter(|cur| **cur != def.value)
                .map(|cur| (def.name.as_str(), cur))
        })
        .collect();
    encode_varint(vars.len() as u64, &mut buf);
    for (name, val) in vars {
        buf.extend_from_slice(&name_key(name).to_le_bytes());
        push_value(&mut buf, val);
    }

    // Answers.
    let answers: Vec<(usize, u16, &Answer)> = slides
        .iter()
        .enumerate()
        .filter_map(|(i, slide)| {
            let answer = st.answers.get(&slide.id)?;
            let key = slide
                .question
                .as_ref()
                .map_or(0, |q| question_key(slide, q));
            Some((i, key, answer))
        })
        .collect();
    encode_varint(answers.len() as u64, &mut buf);
    for (i, key, answer) in answers {
        encode_varint(i as u64, &mut buf);
        push_u16(&mut buf, key);
        buf.push(u8::from(answer.correct));
        encode_varint(u64::from(answer.attempts), &mut buf);
        encode_varint(u64::from(answer.points), &mut buf);
    }

    let mut watched_entries: Vec<(usize, u16, Vec<u8>)> = Vec::new();
    for (i, slide) in slides.iter().enumerate() {
        let Some(set) = st.videos_watched.get(&slide.id) else {
            continue;
        };
        if set.is_empty() {
            continue;
        }
        let videos: Vec<&str> = slide_objects(slide)
            .filter_map(|obj| {
                matches!(obj.kind, ObjectKind::Video { .. }).then_some(obj.id.as_str())
            })
            .collect();
        if videos.is_empty() {
            continue;
        }
        let mut mask = vec![0u8; videos.len().div_ceil(8)];
        let mut any = false;
        for (k, vid) in videos.iter().enumerate() {
            if set.contains(*vid)
                && let Some(byte) = mask.get_mut(k / 8)
            {
                *byte |= 1 << (k % 8);
                any = true;
            }
        }
        if any {
            watched_entries.push((i, video_layout_key(slide), mask));
        }
    }

    let held = st
        .held_quiz
        .filter(|h| !matches!(h.status, CompletionStatus::Incomplete));
    // What 0.22.0 does not know goes after what it does, under a prefix it refuses: it starts
    // the learner over instead of reading half of it.
    let further = Further::of(course, &slides, st);
    let is_v3 = !further.is_empty()
        || course.tracking.mode == TrackingMode::All
        || course.tracking.variable.is_some()
        || held.is_some()
        || st.all_tracking_reported
        || !watched_entries.is_empty();
    if is_v3 {
        // Section 11: tracking flags + optional held quiz (including graded quiz key).
        let held_tag: u8 = match held.map(|h| h.status) {
            None => 0,
            Some(CompletionStatus::Passed) => 1,
            Some(CompletionStatus::Failed) => 2,
            Some(CompletionStatus::Completed) => 3,
            Some(CompletionStatus::Incomplete) => 0,
        };
        let flags = u8::from(st.all_tracking_reported)
            | (held_tag << 1)
            | (u8::from(st.slides_tracking_reported) << 4)
            | (u8::from(st.variable_tracking_reported) << 5);
        buf.push(flags);
        if let Some(held) = held {
            encode_varint(u64::from(held.raw), &mut buf);
            encode_varint(u64::from(held.max), &mut buf);
            encode_varint(u64::from(held.percent.min(100)), &mut buf);
            push_u16(
                &mut buf,
                graded_quiz_key(course, &reporting_slides(course, st.draw_seed, &slides)),
            );
        }
        // Section 12: videos_watched (slide_idx, video_layout_key, byte_len, bitmask).
        encode_varint(watched_entries.len() as u64, &mut buf);
        for (slide_idx, key, mask) in watched_entries {
            encode_varint(slide_idx as u64, &mut buf);
            push_u16(&mut buf, key);
            encode_varint(mask.len() as u64, &mut buf);
            buf.extend_from_slice(&mask);
        }
        if further.is_empty() {
            format!("{SUSPEND_PREFIX_V3}{}", encode_base64url(&buf))
        } else {
            further.push(&mut buf);
            format!("{SUSPEND_PREFIX_V4}{}", encode_base64url(&buf))
        }
    } else {
        format!("{SUSPEND_PREFIX}{}", encode_base64url(&buf))
    }
}

/// One saved slide's object states: slide index, layout key, (object, state) indices.
type SavedObjects = (usize, u16, Vec<(u64, u64)>);

/// One saved slide's watched videos: slide index, video layout key, bitmask bytes.
type SavedVideosWatched = (usize, u16, Vec<u8>);

/// The saved data, read but not yet applied to a course.
struct Saved {
    build: [u8; 16],
    draw_seed: u32,
    quiz_attempts: u32,
    keys: Vec<u16>,
    current: usize,
    visited: Vec<bool>,
    objects: Vec<SavedObjects>,
    variables: Vec<(u32, Value)>,
    answers: Vec<(usize, u16, Answer)>,
    all_tracking_reported: bool,
    held_quiz: Option<(HeldQuiz, Option<u16>)>,
    has_tracking_flags: bool,
    /// Slides and variable rules already reported under `mode: any` (from `cc3:` on).
    any_rules_reported: (bool, bool),
    videos_watched: Vec<SavedVideosWatched>,
    further: Further,
}

impl Cursor<'_> {
    fn read_u16(&mut self) -> Result<u16, SuspendError> {
        let b = self.read_exact(2)?;
        let arr: [u8; 2] = b.try_into().map_err(|_| SuspendError::Truncated)?;
        Ok(u16::from_le_bytes(arr))
    }

    fn read_u32(&mut self) -> Result<u32, SuspendError> {
        let b = self.read_exact(4)?;
        let arr: [u8; 4] = b.try_into().map_err(|_| SuspendError::Truncated)?;
        Ok(u32::from_le_bytes(arr))
    }

    fn read_u32_varint(&mut self) -> Result<u32, SuspendError> {
        u32::try_from(self.read_varint()?).map_err(|_| SuspendError::ValueOutOfRange)
    }

    fn read_index(&mut self, len: usize) -> Result<usize, SuspendError> {
        let idx =
            usize::try_from(self.read_varint()?).map_err(|_| SuspendError::InvalidSlideIndex)?;
        if idx >= len {
            return Err(SuspendError::InvalidSlideIndex);
        }
        Ok(idx)
    }

    fn read_value(&mut self) -> Result<Value, SuspendError> {
        match self.read_byte()? {
            0 => match self.read_byte()? {
                0 => Ok(Value::Bool(false)),
                1 => Ok(Value::Bool(true)),
                _ => Err(SuspendError::CorruptData),
            },
            1 => {
                let bytes = self.read_exact(8)?;
                let arr: [u8; 8] = bytes.try_into().map_err(|_| SuspendError::CorruptData)?;
                let n = f64::from_le_bytes(arr);
                if n.is_finite() {
                    Ok(Value::Number(n))
                } else {
                    Err(SuspendError::CorruptData)
                }
            }
            2 => {
                let len = self.read_bounded_count()?;
                let bytes = self.read_exact(len)?;
                let s = std::str::from_utf8(bytes).map_err(|_| SuspendError::CorruptData)?;
                Ok(Value::Text(s.to_owned()))
            }
            _ => Err(SuspendError::CorruptData),
        }
    }
}

fn read_saved(raw: &[u8], format: Format) -> Result<Saved, SuspendError> {
    let mut c = Cursor::new(raw);
    let build: [u8; 16] = c
        .read_exact(16)?
        .try_into()
        .map_err(|_| SuspendError::Truncated)?;
    let draw_seed = c.read_u32_varint()?;
    let quiz_attempts = c.read_u32_varint()?;

    // Each key takes two bytes, so a count larger than half the rest is truncated data.
    let n = usize::try_from(c.read_varint()?).map_err(|_| SuspendError::ValueOutOfRange)?;
    if n > c.remaining() / 2 {
        return Err(SuspendError::Truncated);
    }
    let mut keys = Vec::with_capacity(n);
    for _ in 0..n {
        keys.push(c.read_u16()?);
    }
    let current = c.read_index(n.max(1))?;
    if n == 0 && current != 0 {
        return Err(SuspendError::InvalidSlideIndex);
    }
    let bitmap = c.read_exact(n.div_ceil(8))?;
    let visited: Vec<bool> = (0..n)
        .map(|i| bitmap.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0))
        .collect();

    let count = c.read_bounded_count()?;
    let mut objects = Vec::with_capacity(count);
    for _ in 0..count {
        let slide = c.read_index(n)?;
        let layout = c.read_u16()?;
        let entries = c.read_bounded_count()?;
        let mut list = Vec::with_capacity(entries);
        for _ in 0..entries {
            let o = c.read_varint()?;
            let s = c.read_varint()?;
            list.push((o, s));
        }
        objects.push((slide, layout, list));
    }

    let count = c.read_bounded_count()?;
    let mut variables = Vec::with_capacity(count);
    for _ in 0..count {
        let key = c.read_u32()?;
        variables.push((key, c.read_value()?));
    }

    let count = c.read_bounded_count()?;
    let mut answers = Vec::with_capacity(count);
    for _ in 0..count {
        let slide = c.read_index(n)?;
        let key = c.read_u16()?;
        let correct = match c.read_byte()? {
            0 => false,
            1 => true,
            _ => return Err(SuspendError::CorruptData),
        };
        let attempts = c.read_u32_varint()?;
        let points = c.read_u32_varint()?;
        answers.push((
            slide,
            key,
            Answer {
                correct,
                attempts,
                points,
            },
        ));
    }

    let mut any_rules_reported = (false, false);
    let has_tracking_flags = format != Format::V2;
    let (all_tracking_reported, held_quiz, videos_watched) = if format != Format::V2 {
        // Section 11: tracking flags + optional held quiz.
        let flags = c.read_byte()?;
        if (flags & 0xc0) != 0 {
            return Err(SuspendError::CorruptData);
        }
        let all_reported = (flags & 0x01) != 0;
        any_rules_reported = ((flags & 0x10) != 0, (flags & 0x20) != 0);
        let held_status = match (flags >> 1) & 0x07 {
            0 => None,
            1 => Some(CompletionStatus::Passed),
            2 => Some(CompletionStatus::Failed),
            3 => Some(CompletionStatus::Completed),
            _ => return Err(SuspendError::CorruptData),
        };
        let held = match held_status {
            Some(status) => {
                let raw = c.read_u32_varint()?;
                let max = c.read_u32_varint()?;
                let percent_u64 = c.read_varint()?;
                let percent = u8::try_from(percent_u64).map_err(|_| SuspendError::CorruptData)?;
                if percent > 100 {
                    return Err(SuspendError::CorruptData);
                }
                let quiz_key = c.read_u16()?;
                Some((
                    HeldQuiz {
                        raw,
                        max,
                        percent,
                        status,
                    },
                    Some(quiz_key),
                ))
            }
            None => None,
        };
        // Section 12: videos_watched (slide_idx, video_layout_key, byte_len, bitmask).
        let videos_count = c.read_bounded_count()?;
        let mut videos = Vec::with_capacity(videos_count);
        let mut seen_slides = std::collections::BTreeSet::new();
        for _ in 0..videos_count {
            let slide = c.read_index(n)?;
            if !seen_slides.insert(slide) {
                return Err(SuspendError::CorruptData);
            }
            let key = c.read_u16()?;
            let byte_len = c.read_bounded_count()?;
            let mask = c.read_exact(byte_len)?.to_vec();
            videos.push((slide, key, mask));
        }
        (all_reported, held, videos)
    } else {
        (false, None, Vec::new())
    };

    let further = if format == Format::V4 {
        Further::read(&mut c, n)?
    } else {
        Further::default()
    };
    if !c.is_empty() {
        return Err(SuspendError::TrailingBytes);
    }
    Ok(Saved {
        build,
        draw_seed,
        quiz_attempts,
        keys,
        current,
        visited,
        objects,
        variables,
        answers,
        all_tracking_reported,
        held_quiz,
        any_rules_reported,
        videos_watched,
        has_tracking_flags,
        further,
    })
}

/// Pair saved slide keys with the current play order: each saved slide takes the
/// first unused current slide with its key after the previous match, else the
/// first unused one anywhere. `None` when the slide is gone.
fn align(saved: &[u16], current: &[u16]) -> Vec<Option<usize>> {
    let mut by_key: BTreeMap<u16, Vec<usize>> = BTreeMap::new();
    for (j, key) in current.iter().enumerate() {
        by_key.entry(*key).or_default().push(j);
    }
    let mut used = vec![false; current.len()];
    let mut last: Option<usize> = None;
    let mut out = Vec::with_capacity(saved.len());
    for key in saved {
        let pick = by_key.get(key).and_then(|cands| {
            let free = |j: &&usize| !used.get(**j).copied().unwrap_or(true);
            cands
                .iter()
                .filter(free)
                .find(|j| last.is_none_or(|l| **j > l))
                .or_else(|| cands.iter().find(free))
                .copied()
        });
        if let Some(j) = pick {
            if let Some(slot) = used.get_mut(j) {
                *slot = true;
            }
            last = Some(j);
        }
        out.push(pick);
    }
    out
}

/// The held result, unless this course no longer holds it or its questions changed; judged
/// by the pass mark the course has now. `slides` are those of the quiz that reports.
fn resolve_held_quiz(
    course: &Course,
    slides: &[&Slide],
    saved: Option<(HeldQuiz, Option<u16>)>,
    answers_dropped: usize,
) -> Option<HeldQuiz> {
    let (mut held, saved_quiz_key) = saved?;
    if answers_dropped != 0
        || (course.tracking.mode != TrackingMode::All && course.tracking.quiz.is_none())
    {
        return None;
    }
    let new_graded_max: u32 = slides
        .iter()
        .filter_map(|s| s.question.as_ref().filter(|q| !q.practice))
        .fold(0u32, |acc, q| acc.saturating_add(q.max_points()));
    let same_quiz = saved_quiz_key.is_none_or(|key| {
        key == graded_quiz_key(course, slides)
            || key == quiz_key(course, slides, |_, q| grading_key(q, None))
    });
    if held.max != new_graded_max || !same_quiz {
        return None;
    }
    let settings = match course.reporting_quiz_set() {
        Some(quiz) => Some(quiz.settings),
        None => course.quiz,
    };
    held.status = match settings {
        Some(qz) if qz.passes(u64::from(held.raw), u64::from(held.percent)) => {
            CompletionStatus::Passed
        }
        Some(_) => CompletionStatus::Failed,
        None => CompletionStatus::Completed,
    };
    Some(held)
}

/// Decode a `cc2:`, `cc3:` or `cc4:` payload (after the prefix) for `course`.
pub(super) fn decode(
    course: &Course,
    payload: &str,
    format: Format,
) -> Result<(PlayerState, Option<SuspendImport>), SuspendError> {
    let raw = decode_base64url(payload)?;
    let saved = read_saved(&raw, format)?;
    let this_build = build_bytes(course);
    let same_build = saved.build == this_build;
    // Same published build: the data must fit exactly. Without a build id (preview,
    // tests) the course may have been edited since, so import leniently there too.
    let strict = same_build && this_build != [0u8; 16];

    let slides_with_origin = crate::draw::play_order_with_origin(course, saved.draw_seed);
    let slides: Vec<&Slide> = slides_with_origin.iter().map(|(s, _)| *s).collect();
    if slides.is_empty() {
        return Err(SuspendError::InvalidSlideIndex);
    }
    let keys: Vec<u16> = slides.iter().map(|s| slide_key(course, s)).collect();
    let map = align(&saved.keys, &keys);
    let mut report = SuspendImport::default();
    report.slides_kept = map.iter().filter(|m| m.is_some()).count();
    report.slides_dropped = map.len().saturating_sub(report.slides_kept);
    if strict && (report.slides_dropped > 0 || saved.keys.len() != keys.len()) {
        return Err(SuspendError::InvalidSlideIndex);
    }
    let mapped = |i: usize| map.get(i).copied().flatten();

    // Current slide: the saved one, else the nearest earlier saved slide that remains.
    let slide = match mapped(saved.current) {
        Some(j) => j,
        None => {
            report.moved_current = true;
            (0..saved.current).rev().find_map(mapped).unwrap_or(0)
        }
    };

    let mut st = PlayerState {
        slide,
        draw_seed: saved.draw_seed,
        quiz_attempts: saved.quiz_attempts,
        variables: course
            .variables
            .iter()
            .map(|v| (v.name.clone(), v.value.clone()))
            .collect(),
        ..PlayerState::default()
    };

    for (i, was) in saved.visited.iter().enumerate() {
        if *was && let Some(slide) = mapped(i).and_then(|j| slides.get(j)) {
            st.visited.insert(slide.id.clone());
        }
    }
    for slide_id in &st.visited {
        if let Some(slide) = course.play_slide(slide_id) {
            st.object_states
                .insert(slide.id.clone(), rebuild_initial_states(slide));
        }
    }

    for (i, layout, entries) in &saved.objects {
        let Some(slide) = mapped(*i).and_then(|j| slides.get(j)) else {
            continue;
        };
        if layout_key(slide) != *layout {
            if strict {
                return Err(SuspendError::InvalidObjectIndex);
            }
            report.object_slides_reset = report.object_slides_reset.saturating_add(1);
            continue;
        }
        match apply_object_states(slide, entries) {
            Ok(states) => {
                let slide_map = st
                    .object_states
                    .entry(slide.id.clone())
                    .or_insert_with(|| rebuild_initial_states(slide));
                slide_map.extend(states);
            }
            Err(e) if strict => return Err(e),
            Err(_) => {
                report.object_slides_reset = report.object_slides_reset.saturating_add(1);
            }
        }
    }

    saved
        .further
        .apply(course, &slides, mapped, strict, &mut st)?;

    super::normalize_button_sets(&slides, &mut st);

    for (key, val) in saved.variables {
        let def = course
            .variables
            .iter()
            .find(|def| name_key(&def.name) == key && def.value.kind() == val.kind());
        match def {
            Some(def) => {
                st.variables.insert(def.name.clone(), val);
            }
            None if strict => return Err(SuspendError::InvalidVariableIndex),
            None => report.variables_dropped = report.variables_dropped.saturating_add(1),
        }
    }

    let mut dropped_answers: Vec<(usize, &Slide)> = Vec::new();
    let mut dropped_missing_slide = false;
    for (i, key, answer) in saved.answers {
        let mapped_slide = mapped(i).and_then(|j| slides.get(j).map(|s| (j, *s)));
        let fits = mapped_slide.is_some_and(|(_, s)| {
            s.question
                .as_ref()
                .map_or(key == 0, |q| question_key_matches(s, q, key))
        });
        match mapped_slide {
            Some((_, slide)) if fits => {
                st.answers.insert(slide.id.clone(), answer);
            }
            _ if strict => return Err(SuspendError::CorruptData),
            Some((j, slide)) => {
                report.answers_dropped = report.answers_dropped.saturating_add(1);
                dropped_answers.push((j, slide));
            }
            None => {
                report.answers_dropped = report.answers_dropped.saturating_add(1);
                dropped_missing_slide = true;
            }
        }
    }

    if !strict && (!dropped_answers.is_empty() || dropped_missing_slide) {
        refund_dropped_quiz_tries(
            course,
            &slides_with_origin,
            &dropped_answers,
            dropped_missing_slide,
            &mut st,
            &mut report,
        );
    }

    let reporting = reporting_slides(course, saved.draw_seed, &slides);
    st.suspend_has_tracking_flags = saved.has_tracking_flags;
    // Only on the same build: a changed course reports what its rules now find met.
    if strict {
        (st.slides_tracking_reported, st.variable_tracking_reported) = saved.any_rules_reported;
    }
    st.all_tracking_reported = saved.all_tracking_reported;
    st.held_quiz = resolve_held_quiz(course, &reporting, saved.held_quiz, report.answers_dropped);

    for (i, key, mask) in saved.videos_watched {
        let Some(slide) = mapped(i).and_then(|j| slides.get(j)) else {
            continue;
        };
        if video_layout_key(slide) != key {
            continue;
        }
        let videos: Vec<&str> = slide_objects(slide)
            .filter_map(|obj| {
                matches!(obj.kind, ObjectKind::Video { .. }).then_some(obj.id.as_str())
            })
            .collect();
        if strict && mask.len() != videos.len().div_ceil(8) {
            return Err(SuspendError::CorruptData);
        }
        let mut set = BTreeSet::new();
        for (byte_idx, &byte) in mask.iter().enumerate() {
            for bit in 0..8usize {
                if (byte & (1 << bit)) == 0 {
                    continue;
                }
                let k = byte_idx.saturating_mul(8).saturating_add(bit);
                match videos.get(k) {
                    Some(&vid) => {
                        set.insert(vid.to_owned());
                    }
                    None if strict => return Err(SuspendError::CorruptData),
                    None => {}
                }
            }
        }
        if !set.is_empty() {
            st.videos_watched.insert(slide.id.clone(), set);
        }
    }

    super::clean_resumed_drop_states(&slides, &mut st);
    super::restore_freeform_feedback(&slides, &mut st);

    let report = (!same_build).then_some(report);
    st.suspend_imported = !strict;
    Ok((st, report))
}

/// Give back the single submitted attempt that a dropped answer belonged to on a cross-build
/// import, leaving quizzes with no dropped answer unchanged. If the saved slide is a results
/// slide of a refunded quiz, move to its first dropped question so resuming does not submit
/// again before the learner answers.
fn refund_dropped_quiz_tries(
    course: &Course,
    slides_with_origin: &[(&Slide, Option<&Slide>)],
    dropped_answers: &[(usize, &Slide)],
    dropped_missing_slide: bool,
    st: &mut PlayerState,
    report: &mut SuspendImport,
) {
    let course_has_graded = course
        .slides()
        .chain(course.banks.iter().flat_map(|b| b.slides.iter()))
        .any(|s| s.question.as_ref().is_some_and(|q| !q.practice));
    let mut refunded: BTreeSet<String> = BTreeSet::new();

    for (quiz_id, tries) in &mut st.quiz_tries {
        if !tries.taken {
            continue;
        }
        let affected = if quiz_id.is_empty() {
            dropped_answers.iter().any(|(_, s)| {
                s.question
                    .as_ref()
                    .is_none_or(|q| !course_has_graded || !q.practice)
            }) || (dropped_missing_slide && course.quizzes.is_empty())
        } else if let Some(quiz) = course.quizzes.iter().find(|q| q.id == *quiz_id) {
            let covers = |j: usize, s: &Slide| {
                quiz.questions.contains(&s.id)
                    || slides_with_origin
                        .get(j)
                        .and_then(|(_, origin)| *origin)
                        .is_some_and(|origin| quiz.questions.contains(&origin.id))
            };
            let quiz_has_graded = slides_with_origin.iter().enumerate().any(|(j, (s, _))| {
                covers(j, s) && s.question.as_ref().is_some_and(|q| !q.practice)
            });
            dropped_answers.iter().any(|&(j, s)| {
                covers(j, s)
                    && s.question
                        .as_ref()
                        .is_none_or(|q| !quiz_has_graded || !q.practice)
            })
        } else {
            false
        };
        if affected {
            tries.used = tries.used.saturating_sub(1);
            tries.taken = false;
            refunded.insert(quiz_id.clone());
        }
    }
    st.quiz_tries
        .retain(|_, tries| tries.used > 0 || tries.taken);

    if !refunded.is_empty()
        && let Some((cur, _)) = slides_with_origin.get(st.slide)
        && course.slide_submits_results(cur)
    {
        let current_quiz_id = course
            .quiz_set_of_results_slide(&cur.id)
            .map_or("", |q| q.id.as_str());
        if refunded.contains(current_quiz_id) {
            let target = dropped_answers.iter().find_map(|&(j, s)| {
                let _ = s.question.as_ref()?;
                let belongs = if current_quiz_id.is_empty() {
                    !course_has_graded || s.question.as_ref().is_some_and(|q| !q.practice)
                } else {
                    course
                        .quizzes
                        .iter()
                        .find(|q| q.id == current_quiz_id)
                        .is_some_and(|quiz| {
                            quiz.questions.contains(&s.id)
                                || slides_with_origin
                                    .get(j)
                                    .and_then(|(_, origin)| *origin)
                                    .is_some_and(|origin| quiz.questions.contains(&origin.id))
                        })
                };
                belongs.then_some(j)
            });
            if let Some(j) = target {
                st.slide = j;
                report.moved_current = true;
            }
        }
    }
}

/// The states a saved entry list sets on `slide`, or an error for an index that
/// does not exist (cc1 numbering).
fn apply_object_states(
    slide: &Slide,
    entries: &[(u64, u64)],
) -> Result<Vec<(String, String)>, SuspendError> {
    let objects: Vec<_> = slide_objects(slide).collect();
    let groups = slide_interactive_groups(slide);
    let mut out = Vec::with_capacity(entries.len());
    for &(o, s) in entries {
        let o = usize::try_from(o).map_err(|_| SuspendError::InvalidObjectIndex)?;
        if let Some(obj) = objects.get(o) {
            out.push((obj.id.clone(), index_to_state(obj, s)?.to_owned()));
        } else {
            let g = o
                .checked_sub(objects.len())
                .and_then(|g| groups.get(g))
                .ok_or(SuspendError::InvalidObjectIndex)?;
            out.push((g.id.clone(), index_to_group_state(slide, &g.id, s)?));
        }
    }
    Ok(out)
}

#[cfg(test)]
#[path = "v2_tests.rs"]
mod tests;
