//! Every place a course names a variable, walked once.
//!
//! Two kinds of reference exist:
//!
//! - **Fields**: a variable name stored in the model (trigger events and
//!   actions, conditions, input objects, the Next rule, freeform grading).
//!   [`visit_variable_fields`] and [`visit_variable_fields_mut`] walk them;
//!   both are generated from one body, so the read and write walks can never
//!   disagree about where names live.
//! - **Text**: `%Name%` references inside author text, found through the
//!   string walk in [`crate::strings`].
//!
//! [`variable_use_counts`] and [`rename_variable`] build on both.

use std::collections::BTreeMap;

use crate::strings::{
    StringTarget, chart_text_limit, course_string_locations, is_chart_affix_location, string_mut,
    variable_reference_name, variable_reference_spans,
};
use crate::{
    Action, Condition, Course, Event, NextRequirement, Object, ObjectKind, Slide, Trigger,
    ValueSource,
};

macro_rules! define_walk {
    ($course_fn:ident, $slide_fn:ident, $object_fn:ident, $trigger_fn:ident, $step_fn:ident, $condition_fn:ident, $value_fn:ident; $($m:tt)?) => {
        fn $value_fn(value: & $($m)? ValueSource, f: &mut dyn FnMut(& $($m)? String)) {
            match value {
                ValueSource::Constant(_) => {}
                ValueSource::Variable { variable } => f(variable),
                ValueSource::Random { random } => {
                    for bound in [& $($m)? random.min, & $($m)? random.max] {
                        if let crate::RandomBound::Variable { variable } = bound {
                            f(variable);
                        }
                    }
                }
            }
        }

        fn $slide_fn(slide: & $($m)? Slide, f: &mut dyn FnMut(& $($m)? String)) {
            if let Some(player) = & $($m)? slide.player
                && let Some(NextRequirement::Variable { name }) = & $($m)? player.next_requires
            {
                f(name);
            }
            if let Some(player) = & $($m)? slide.player {
                for condition in [& $($m)? player.next_when, & $($m)? player.previous_when]
                    .into_iter()
                    .flatten()
                {
                    $condition_fn(condition, f);
                }
            }
            for object in & $($m)? slide.objects {
                $object_fn(object, f);
            }
            for trigger in & $($m)? slide.triggers {
                $trigger_fn(trigger, f);
            }
            for layer in & $($m)? slide.layers {
                for object in & $($m)? layer.objects {
                    $object_fn(object, f);
                }
                for trigger in & $($m)? layer.triggers {
                    $trigger_fn(trigger, f);
                }
            }
            if let Some(question) = & $($m)? slide.question
                && let Some(condition) = & $($m)? question.correct_when
            {
                $condition_fn(condition, f);
            }
        }

        fn $object_fn(object: & $($m)? Object, f: &mut dyn FnMut(& $($m)? String)) {
            match & $($m)? object.kind {
                ObjectKind::TextEntry { variable, .. }
                | ObjectKind::RadioGroup { variable, .. }
                | ObjectKind::Slider { variable, .. }
                | ObjectKind::Dial { variable, .. }
                | ObjectKind::ProgressMeter { variable, .. }
                | ObjectKind::Checkbox { variable, .. } => f(variable),
                _ => {}
            }
        }

        fn $trigger_fn(trigger: & $($m)? Trigger, f: &mut dyn FnMut(& $($m)? String)) {
            if let Event::VariableChanges { variable } = & $($m)? trigger.when {
                f(variable);
            }
            if let Action::SetVariable { variable, value, .. } = & $($m)? trigger.action {
                f(variable);
                if let Some(value) = value {
                    $value_fn(value, f);
                }
            }
            if let Some(condition) = & $($m)? trigger.condition {
                $condition_fn(condition, f);
            }
        }

        fn $step_fn(step: & $($m)? crate::CustomButtonStep, f: &mut dyn FnMut(& $($m)? String)) {
            if let Action::SetVariable { variable, value, .. } = & $($m)? step.action {
                f(variable);
                if let Some(value) = value {
                    $value_fn(value, f);
                }
            }
            if let Some(condition) = & $($m)? step.condition {
                $condition_fn(condition, f);
            }
        }

        fn $condition_fn(condition: & $($m)? Condition, f: &mut dyn FnMut(& $($m)? String)) {
            match condition {
                Condition::All(list) | Condition::Any(list) => {
                    for c in list {
                        $condition_fn(c, f);
                    }
                }
                Condition::Not(inner) => $condition_fn(inner, f),
                Condition::Compare { variable, value, .. } => {
                    f(variable);
                    $value_fn(value, f);
                }
                Condition::ObjectState { .. } | Condition::ObjectVisited { .. } => {}
            }
        }

        /// Visit every variable name stored in a field of `course`: the Next
        /// rule, the completion condition, the author's own player buttons, then scene slides,
        /// masters, templates, components and bank slides.
        pub fn $course_fn(course: & $($m)? Course, f: &mut dyn FnMut(& $($m)? String)) {
            if let NextRequirement::Variable { name } = & $($m)? course.player.next_requires {
                f(name);
            }
            if let Some(condition) = & $($m)? course.tracking.variable {
                $condition_fn(condition, f);
            }
            for button in & $($m)? course.player.buttons {
                for step in & $($m)? button.steps {
                    $step_fn(step, f);
                }
            }
            for scene in & $($m)? course.scenes {
                for slide in & $($m)? scene.slides {
                    $slide_fn(slide, f);
                }
            }
            for slide in & $($m)? course.masters {
                $slide_fn(slide, f);
            }
            for slide in & $($m)? course.templates {
                $slide_fn(slide, f);
            }
            for slide in & $($m)? course.feedback_layouts {
                $slide_fn(slide, f);
            }
            for slide in & $($m)? course.components {
                $slide_fn(slide, f);
            }
            for bank in & $($m)? course.banks {
                for slide in & $($m)? bank.slides {
                    $slide_fn(slide, f);
                }
            }
        }
    };
}

define_walk!(visit_variable_fields, slide_fields, object_fields, trigger_fields, step_fields, condition_fields, value_fields;);
define_walk!(visit_variable_fields_mut, slide_fields_mut, object_fields_mut, trigger_fields_mut, step_fields_mut, condition_fields_mut, value_fields_mut; mut);

/// How many times each variable name is used in `course`: stored fields plus
/// `%Name%` references in text. Names that are not variables (built-ins,
/// timers, unknown references) are counted too; callers look up what they need.
#[must_use]
pub fn variable_use_counts(course: &Course) -> BTreeMap<String, usize> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut bump = |name: &str| {
        let n = counts.entry(name.to_owned()).or_default();
        *n = n.saturating_add(1);
    };
    visit_variable_fields(course, &mut |name| bump(name));
    for item in crate::strings::course_strings(course) {
        if is_chart_affix_location(course, &item.location) {
            continue;
        }
        for span in variable_reference_spans(&item.text) {
            if let Some(reference) = item.text.get(span) {
                bump(variable_reference_name(reference));
            }
        }
    }
    counts
}

/// Rename every use of variable `old` to `new`, in fields and in `%old%` text
/// references. Returns how many uses changed. Does not touch the variable's
/// definition; callers rename that themselves.
pub fn rename_variable(course: &mut Course, old: &str, new: &str) -> usize {
    rename_variable_reporting_skipped(course, old, new).0
}

/// Like [`rename_variable`], also returning how many chart text fields were
/// skipped because the rename would exceed their length limit.
pub fn rename_variable_reporting_skipped(
    course: &mut Course,
    old: &str,
    new: &str,
) -> (usize, usize) {
    let mut changed = 0usize;
    let mut skipped_too_long = 0usize;
    visit_variable_fields_mut(course, &mut |name| {
        if name == old {
            new.clone_into(name);
            changed = changed.saturating_add(1);
        }
    });
    for location in course_string_locations(course) {
        if is_chart_affix_location(course, &location) {
            continue;
        }
        let max_bytes = chart_text_limit(course, &location).map(|(b, _)| b);
        let Some(target) = string_mut(course, &location) else {
            continue;
        };
        let (n, skipped) = match target {
            StringTarget::Plain(text) => rename_in_text_limited(text, old, new, max_bytes),
            StringTarget::Optional(slot) => slot.as_mut().map_or((0, false), |text| {
                rename_in_text_limited(text, old, new, max_bytes)
            }),
            StringTarget::Runs { text, runs } => {
                if runs.is_empty() {
                    rename_in_text_limited(text, old, new, max_bytes)
                } else {
                    // References never span runs: rename each run, then rejoin.
                    let n = runs
                        .iter_mut()
                        .map(|run| rename_in_text_limited(&mut run.text, old, new, None).0)
                        .fold(0usize, usize::saturating_add);
                    *text = runs.iter().map(|run| run.text.as_str()).collect();
                    (n, false)
                }
            }
        };
        changed = changed.saturating_add(n);
        if skipped {
            skipped_too_long = skipped_too_long.saturating_add(1);
        }
    }
    rename_in_translations(course, old, new);
    (changed, skipped_too_long)
}

/// The further languages hold copies of the texts, in marker form. Without
/// this a rename would put every translation that shows the variable out of
/// date.
fn rename_in_translations(course: &mut Course, old: &str, new: &str) {
    let marked = |name: &str| {
        name.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    let (old, new) = (marked(old), marked(new));
    let mut languages = std::mem::take(&mut course.languages);
    for (id, translation) in languages
        .iter_mut()
        .flat_map(|language| language.texts.iter_mut())
    {
        if !translation.source.contains(old.as_str()) && !translation.text.contains(old.as_str()) {
            continue;
        }
        // A chart writes `%` in the words around its values as it stands.
        let affix = id.ends_with("/prefix") || id.ends_with("/suffix");
        let limit = crate::strings::chart_unit_limit(course, id);
        if affix && limit.is_some() {
            continue;
        }
        // The course's own text kept the old name when the new one made it too long.
        let limit = limit.map(|(bytes, _)| bytes);
        if rename_in_text_limited(&mut translation.source, &old, &new, limit).1 {
            continue;
        }
        rename_in_text_limited(&mut translation.text, &old, &new, limit);
    }
    course.languages = languages;
}

/// Replace each `%old%` reference in `text` with `%new%`, keeping its number format;
/// returns `(replaced, skipped_too_long)`.
fn rename_in_text_limited(
    text: &mut String,
    old: &str,
    new: &str,
    max_bytes: Option<usize>,
) -> (usize, bool) {
    let spans: Vec<_> = variable_reference_spans(text)
        .into_iter()
        .filter(|s| text.get(s.clone()).map(variable_reference_name) == Some(old))
        .collect();
    if spans.is_empty() {
        return (0, false);
    }
    let mut out = String::with_capacity(text.len());
    let mut last = 0usize;
    for span in &spans {
        out.push_str(text.get(last..span.start).unwrap_or_default());
        out.push('%');
        out.push_str(new);
        // The rest of the reference: `:format%`, or the closing `%`.
        let rest = span.start.saturating_add(1).saturating_add(old.len());
        out.push_str(text.get(rest..span.end).unwrap_or("%"));
        last = span.end;
    }
    out.push_str(text.get(last..).unwrap_or_default());
    if let Some(limit) = max_bytes
        && out.len() > limit
        && out.len() > text.len()
    {
        return (0, true);
    }
    *text = out;
    (spans.len(), false)
}

#[cfg(test)]
fn rename_in_text(text: &mut String, old: &str, new: &str) -> usize {
    rename_in_text_limited(text, old, new, None).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_in_text_keeps_escapes_and_other_names() {
        let mut t = "%a% and %ab% cost 100%% %a%".to_owned();
        assert_eq!(rename_in_text(&mut t, "a", "score"), 2);
        assert_eq!(t, "%score% and %ab% cost 100%% %score%");
        assert_eq!(rename_in_text(&mut t, "zz", "y"), 0);
        let mut t = "%a:0.00% %a:mm:ss%".to_owned();
        assert_eq!(rename_in_text(&mut t, "a", "time"), 2);
        assert_eq!(t, "%time:0.00% %time:mm:ss%");
    }
}
