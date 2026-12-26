//! How the learner moves on from one slide: the conditions that lock Next and
//! Previous, and whether the slide goes on by itself.

use crate::{Condition, Slide, SlidePlayerOverrides};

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

impl Condition {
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
