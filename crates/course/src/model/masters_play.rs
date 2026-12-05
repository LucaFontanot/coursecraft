//! Interactive slide masters (M76): resolve master triggers and playing objects into
//! the slides that use them, so the runtime sees one flat slide. Pure model transform.

use std::borrow::Cow;
use std::collections::BTreeSet;

use crate::{Action, Condition, Course, Event, Object, ObjectKind, Slide, Trigger};

/// Whether an object's own definition makes it play (before group closure and
/// trigger references).
fn plays_by_itself(o: &Object) -> bool {
    !o.states.is_empty()
        || !o.motion_paths.is_empty()
        || (o.initial_state != "normal" && o.initial_state != "hidden")
        || matches!(
            o.kind,
            ObjectKind::Audio { .. }
                | ObjectKind::Video { .. }
                | ObjectKind::Lottie { .. }
                | ObjectKind::Button { .. }
                | ObjectKind::Marker { .. }
        )
        || o.kind.input_kind().is_some()
}

fn collect_condition<'a>(c: &'a Condition, out: &mut BTreeSet<&'a str>) {
    match c {
        Condition::All(v) | Condition::Any(v) => v.iter().for_each(|c| collect_condition(c, out)),
        Condition::Not(c) => collect_condition(c, out),
        Condition::Compare { .. } => {}
        Condition::ObjectState { object, .. } => {
            out.insert(object);
        }
    }
}

/// Object (or group) ids a trigger names, as event object, action target or condition.
fn collect_trigger_refs<'a>(t: &'a Trigger, out: &mut BTreeSet<&'a str>) {
    match &t.when {
        Event::Click { object }
        | Event::HoverStart { object }
        | Event::HoverEnd { object }
        | Event::StateChanges { object, .. }
        | Event::MediaEnds { object }
        | Event::CueReached { object, .. }
        | Event::AnimationCompletes { object, .. }
        | Event::MarkerOpened { object }
        | Event::MarkerClosed { object }
        | Event::TimerEnds { timer: object } => {
            out.insert(object);
        }
        Event::KeyPressed { object, .. } => {
            out.extend(object.as_deref());
        }
        Event::DroppedOn { object, target } => {
            out.insert(object);
            out.insert(target);
        }
        Event::ObjectsIntersect { a, b } | Event::ObjectsStopIntersecting { a, b } => {
            out.insert(a);
            out.insert(b);
        }
        _ => {}
    }
    match &t.action {
        Action::ChangeState { object, .. }
        | Action::PlayMedia { object }
        | Action::PauseMedia { object }
        | Action::StopMedia { object }
        | Action::MoveOnPath { object, .. }
        | Action::StartTimer { timer: object }
        | Action::PauseTimer { timer: object }
        | Action::ResetTimer { timer: object } => {
            out.insert(object);
        }
        _ => {}
    }
    if let Some(c) = &t.condition {
        collect_condition(c, out);
    }
}

impl Slide {
    /// On a master: ids of the base-layer objects that move into each slide using it
    /// (see `docs/spec/triggers.md`, interactive masters). Empty on a slide with none.
    #[must_use]
    pub fn master_playing_objects(&self) -> BTreeSet<&str> {
        let mut named = BTreeSet::new();
        for t in &self.triggers {
            collect_trigger_refs(t, &mut named);
        }
        let mut moving: BTreeSet<&str> = self
            .objects
            .iter()
            .filter(|o| plays_by_itself(o) || named.contains(o.id.as_str()))
            .map(|o| o.id.as_str())
            .collect();
        // Group closure: an interactive or named group, or one with a moving member, moves whole.
        for g in &self.groups {
            let member = |o: &&Object| o.group.as_deref() == Some(g.id.as_str());
            let any_moving = self
                .objects
                .iter()
                .filter(member)
                .any(|o| moving.contains(o.id.as_str()));
            if any_moving || g.interactive || named.contains(g.id.as_str()) {
                moving.extend(self.objects.iter().filter(member).map(|o| o.id.as_str()));
            }
        }
        moving
    }
}

impl Course {
    /// Whether any master has triggers or playing objects, so [`Course::for_play`] must resolve.
    #[must_use]
    pub fn masters_need_play(&self) -> bool {
        self.masters
            .iter()
            .any(|m| !m.triggers.is_empty() || !m.master_playing_objects().is_empty())
    }

    /// The course as the runtime plays it: master triggers and playing objects copied into
    /// each slide (scenes and bank slides) that names the master. Borrowed when no master
    /// needs it, so such courses play byte-identically.
    #[must_use]
    pub fn for_play(&self) -> Cow<'_, Course> {
        if !self.masters_need_play() {
            return Cow::Borrowed(self);
        }
        let mut out = self.clone();
        let masters = &self.masters;
        let resolve = |slide: &mut Slide| {
            let Some(m) = slide
                .master
                .as_deref()
                .and_then(|id| masters.iter().find(|m| m.id == id))
            else {
                return;
            };
            let moving = m.master_playing_objects();
            if m.triggers.is_empty() && moving.is_empty() {
                return;
            }
            slide.triggers.splice(0..0, m.triggers.iter().cloned());
            let at = usize::from(
                slide
                    .objects
                    .first()
                    .is_some_and(|o| o.id.starts_with("background")),
            )
            .min(slide.objects.len());
            let objects = m
                .objects
                .iter()
                .filter(|o| moving.contains(o.id.as_str()))
                .cloned();
            slide.objects.splice(at..at, objects);
            let in_group = |g: &str| {
                m.objects
                    .iter()
                    .any(|o| o.group.as_deref() == Some(g) && moving.contains(o.id.as_str()))
            };
            slide
                .groups
                .extend(m.groups.iter().filter(|g| in_group(&g.id)).cloned());
        };
        for slide in out
            .scenes
            .iter_mut()
            .flat_map(|s| s.slides.iter_mut())
            .chain(out.banks.iter_mut().flat_map(|b| b.slides.iter_mut()))
        {
            resolve(slide);
        }
        for (m, orig) in out.masters.iter_mut().zip(&self.masters) {
            let moving: BTreeSet<&str> = orig.master_playing_objects();
            m.triggers.clear();
            m.objects.retain(|o| !moving.contains(o.id.as_str()));
            m.groups.retain(|g| {
                !orig.objects.iter().any(|o| {
                    o.group.as_deref() == Some(g.id.as_str()) && moving.contains(o.id.as_str())
                })
            });
        }
        Cow::Owned(out)
    }
}
