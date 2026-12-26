//! What can be done with the objects of a slide, which decides whether one that covers it is
//! only its background.

use std::collections::HashSet;

use super::{Area, is_background, is_picture, is_plain_rectangle};
use crate::{Event, Layer, LayerPresentation, Object, ObjectKind, QuestionKind, Slide, Trigger};

/// The object `event` waits for the learner to point at, press or focus.
pub(super) fn pointed_at(event: &Event) -> Option<&str> {
    match event {
        Event::Click { object }
        | Event::DoubleClick { object }
        | Event::RightClick { object }
        | Event::ClickOutside { object }
        | Event::HoverStart { object, .. }
        | Event::HoverEnd { object }
        | Event::FocusGained { object }
        | Event::FocusLost { object } => Some(object),
        Event::KeyPressed { object, .. } => object.as_deref(),
        _ => None,
    }
}

/// The triggers of `slide` and its layers that are not turned off.
pub(super) fn triggers(slide: &Slide) -> impl Iterator<Item = &Trigger> {
    slide
        .triggers
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| &layer.triggers))
        .filter(|trigger| !trigger.disabled)
}

/// What the learner can do with the objects of a slide.
pub(super) struct Uses<'a> {
    /// Objects a trigger waits for, and objects that show an answer.
    pointed: HashSet<&'a str>,
    /// Objects whose place on the slide counts: what is dragged, what takes it, what a trigger
    /// compares, and the picture of a hotspot question.
    placed: HashSet<&'a str>,
}

impl<'a> Uses<'a> {
    pub(super) fn of(slide: &'a Slide) -> Self {
        let mut pointed: HashSet<&str> = HashSet::new();
        let mut placed: HashSet<&str> = HashSet::new();
        for trigger in triggers(slide) {
            pointed.extend(pointed_at(&trigger.when));
            match &trigger.when {
                Event::DroppedOn { object, target } => {
                    placed.extend([object.as_str(), target.as_str()]);
                }
                Event::ObjectsIntersect { a, b } | Event::ObjectsStopIntersecting { a, b } => {
                    placed.extend([a.as_str(), b.as_str()]);
                }
                _ => {}
            }
        }
        for object in slide
            .objects
            .iter()
            .chain(slide.layers.iter().flat_map(|layer| &layer.objects))
        {
            if let Some(drag) = &object.drag {
                placed.insert(&object.id);
                placed.extend(drag.targets.iter().map(String::as_str));
            }
        }
        if let Some(question) = &slide.question {
            pointed.extend(question.choices.iter().filter_map(|c| c.object.as_deref()));
            match question.kind {
                QuestionKind::DragDrop => {
                    placed.extend(question.drag_items.iter().map(|drag| drag.item.as_str()));
                    placed.extend(question.drop_targets.iter().map(String::as_str));
                }
                QuestionKind::Hotspot => placed.extend(question.hotspot_image.as_deref()),
                _ => {}
            }
        }
        Self { pointed, placed }
    }

    /// Whether the learner can do something with `object` without moving it.
    pub(super) fn can_use(&self, object: &Object) -> bool {
        self.pointed.contains(object.id.as_str())
            || matches!(object.kind, ObjectKind::Image { zoomable: true, .. })
            || object
                .states
                .iter()
                .any(|state| matches!(state.name.as_str(), "hover" | "down"))
    }

    /// Whether the place of `object` on the slide counts.
    pub(super) fn needs_place(&self, object: &Object) -> bool {
        self.placed.contains(object.id.as_str())
    }

    /// Whether `object` is something to press or fill in that has no look of its own there:
    /// it means what lies under it.
    fn is_thing(&self, object: &Object) -> bool {
        match &object.kind {
            ObjectKind::Hotspot { .. }
            | ObjectKind::Marker { .. }
            | ObjectKind::TextEntry { .. }
            | ObjectKind::Checkbox { .. }
            | ObjectKind::RadioGroup { .. }
            | ObjectKind::Slider { .. }
            | ObjectKind::Dial { .. } => true,
            ObjectKind::Shape { text, .. } => {
                is_clear(object)
                    && text.as_ref().is_none_or(|text| text.text.trim().is_empty())
                    && self.pointed.contains(object.id.as_str())
            }
            _ => false,
        }
    }

    /// The things that stand directly on `picture`, which is one of `all`. With `layers`, also
    /// those of layers that have nothing of their own under them.
    pub(super) fn things_on<'o>(
        &self,
        picture: &Object,
        all: &'o [Object],
        layers: &'o [Layer],
        slide: (f32, f32),
    ) -> Vec<&'o Object> {
        let on = |objects: &'o [Object], ground: Option<&str>| {
            objects
                .iter()
                .enumerate()
                .filter(|(at, object)| {
                    !object.is_placeholder()
                        && !object.phone.is_some_and(|phone| phone.hide)
                        && !is_background(object, slide)
                        && ((self.is_thing(object) && ground_of(objects, *at) == ground)
                            || is_glued_to(object, &picture.id))
                })
                .map(|(_, object)| object)
                .collect::<Vec<_>>()
        };
        let mut things = on(all, Some(&picture.id));
        for layer in layers {
            if layer.presentation != LayerPresentation::Dialog {
                things.extend(on(&layer.objects, None));
            }
        }
        things
    }
}

impl Uses<'_> {
    /// Whether something stands directly on `picture`, as [`Uses::things_on`] has it.
    pub(super) fn has_things_on(
        &self,
        picture: &Object,
        all: &[Object],
        layers: &[Layer],
        slide: (f32, f32),
    ) -> bool {
        !self.things_on(picture, all, layers, slide).is_empty()
    }
}

/// Whether the fill lets everything through.
fn is_clear(object: &Object) -> bool {
    let ObjectKind::Shape {
        fill, fill_style, ..
    } = &object.kind
    else {
        return false;
    };
    fill_style.is_none() && fill.0.len() == 9 && fill.0.ends_with("00")
}

/// The picture or plain rectangle that lies nearest under the middle of the object at `at`.
fn ground_of(objects: &[Object], at: usize) -> Option<&str> {
    let area = Area::of(objects.get(at)?.frame, 0.0)?;
    objects
        .iter()
        .take(at)
        .rev()
        .filter(|o| is_picture(o) || (is_plain_rectangle(o) && !is_clear(o)))
        .find(|o| Area::of(o.frame, 0.0).is_some_and(|ground| ground.holds_middle_of(area)))
        .map(|o| o.id.as_str())
}

fn is_glued_to(object: &Object, id: &str) -> bool {
    let ObjectKind::Path { path } = &object.kind else {
        return false;
    };
    [&path.start_glue, &path.end_glue]
        .into_iter()
        .flatten()
        .any(|glue| glue.object == id)
}
