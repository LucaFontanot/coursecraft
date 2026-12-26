//! How the learner moves on from one slide: the conditions that lock Next and
//! Previous, and whether the slide goes on by itself.

use crate::{AUTO_BUILTIN_STATES, Action, Condition, Course, Slide, SlidePlayerOverrides};

impl SlidePlayerOverrides {
    /// The conditions that lock Next and Previous on this slide.
    pub fn lock_conditions(&self) -> impl Iterator<Item = &Condition> {
        self.next_when.iter().chain(self.previous_when.iter())
    }

    /// [`Self::lock_conditions`], to change them.
    pub fn lock_conditions_mut(&mut self) -> impl Iterator<Item = &mut Condition> {
        self.next_when
            .iter_mut()
            .chain(self.previous_when.iter_mut())
    }
}

impl Slide {
    /// The conditions that lock Next and Previous on this slide.
    pub fn lock_conditions(&self) -> impl Iterator<Item = &Condition> {
        self.player
            .iter()
            .flat_map(SlidePlayerOverrides::lock_conditions)
    }

    /// [`Self::lock_conditions`], to change them.
    pub fn lock_conditions_mut(&mut self) -> impl Iterator<Item = &mut Condition> {
        self.player
            .iter_mut()
            .flat_map(SlidePlayerOverrides::lock_conditions_mut)
    }

    /// Take away the lock conditions that `gone` picks, and the overrides when
    /// nothing is left of them. `gone` sees the slide without its player settings.
    /// Returns whether any went.
    pub fn drop_lock_conditions(&mut self, gone: impl Fn(&Self, &Condition) -> bool) -> bool {
        let Some(mut player) = self.player.take() else {
            return false;
        };
        let mut dropped = false;
        for slot in [&mut player.next_when, &mut player.previous_when] {
            if slot.as_ref().is_some_and(|condition| gone(self, condition)) {
                *slot = None;
                dropped = true;
            }
        }
        if !dropped || !player.is_empty() {
            self.player = Some(player);
        }
        dropped
    }

    /// Whether the player goes on to the next slide when this slide's timeline
    /// ends. A slide without a timeline has no such moment.
    #[must_use]
    pub fn goes_on_by_itself(&self) -> bool {
        self.duration_ms > 0 && self.player.as_ref().is_some_and(|p| p.auto_advance)
    }
}

impl Course {
    /// Whether the object or button group `object` of `slide` can never be in `state`:
    /// it does not start in it, the player does not set it by itself, and no trigger
    /// that plays on the slide does. An object that is not there is not judged.
    pub(crate) fn state_is_never_set(&self, slide: &Slide, object: &str, state: &str) -> bool {
        if state == "normal" || AUTO_BUILTIN_STATES.contains(&state) {
            return false;
        }
        let group_of = |id: &str| slide.interactive_group_of_object(id).map(|(g, _)| g);
        let group = slide
            .interactive_group(object)
            .map(|(g, _)| g)
            .or_else(|| group_of(object));
        let start = match (group, slide.object(object)) {
            (Some(group), _) => slide.group_start_state(group),
            (None, Some((o, _))) => o.start_state(),
            (None, None) => return false,
        };
        let same = |named: &str| {
            named == object
                || group.is_some_and(|g| {
                    named == g.id || group_of(named).is_some_and(|other| other.id == g.id)
                })
        };
        start != state
            && !slide
                .triggers
                .iter()
                .chain(slide.layers.iter().flat_map(|layer| layer.triggers.iter()))
                .chain(self.kept_master_triggers(slide))
                .any(|t| {
                    matches!(&t.action, Action::ChangeState { object, state: set }
                        if !t.disabled && set == state && same(object))
                })
    }
}

impl Condition {
    /// The object states the condition needs: `(object, state)`. Those under a `not`
    /// and those it needs to be over are left out.
    #[must_use]
    pub fn awaited_states(&self) -> Vec<(&str, &str)> {
        fn collect<'a>(c: &'a Condition, depth: usize, out: &mut Vec<(&'a str, &'a str)>) {
            if depth > crate::MAX_CONDITION_DEPTH {
                return; // refused by validation
            }
            match c {
                Condition::All(list) | Condition::Any(list) => {
                    for inner in list {
                        collect(inner, depth.saturating_add(1), out);
                    }
                }
                Condition::ObjectState {
                    object,
                    state,
                    is: true,
                } => out.push((object, state)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        collect(self, 0, &mut out);
        out
    }

    /// Every variable the condition reads, built-ins and timers included.
    #[must_use]
    pub fn variables(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.collect_variables(0, &mut out);
        out
    }

    /// Every object or button group the condition names.
    #[must_use]
    pub fn objects(&self) -> Vec<&str> {
        let mut out = Vec::new();
        self.collect_objects(0, &mut out);
        out
    }

    fn collect_objects<'a>(&'a self, depth: usize, out: &mut Vec<&'a str>) {
        if depth > crate::MAX_CONDITION_DEPTH {
            return; // refused by validation
        }
        match self {
            Self::All(list) | Self::Any(list) => {
                for inner in list {
                    inner.collect_objects(depth.saturating_add(1), out);
                }
            }
            Self::Not(inner) => inner.collect_objects(depth.saturating_add(1), out),
            Self::ObjectState { object, .. } | Self::ObjectVisited { object, .. } => {
                out.push(object);
            }
            Self::Compare { .. } => {}
        }
    }

    /// Whether the condition reads a variable of the course itself: neither a
    /// built-in nor a timer on `slide`.
    #[must_use]
    pub fn reads_course_variable(&self, slide: &Slide) -> bool {
        self.variables().into_iter().any(|name| {
            crate::builtin_variable_kind(name).is_none()
                && !crate::is_timer_remaining_variable_on(slide, name)
        })
    }

    fn collect_variables<'a>(&'a self, depth: usize, out: &mut Vec<&'a str>) {
        if depth > crate::MAX_CONDITION_DEPTH {
            return; // refused by validation
        }
        match self {
            Self::All(list) | Self::Any(list) => {
                for inner in list {
                    inner.collect_variables(depth.saturating_add(1), out);
                }
            }
            Self::Not(inner) => inner.collect_variables(depth.saturating_add(1), out),
            Self::Compare {
                variable, value, ..
            } => {
                out.push(variable);
                out.extend(value.variables());
            }
            Self::ObjectState { .. } | Self::ObjectVisited { .. } => {}
        }
    }
}
