//! Triggers, events, actions, and conditions.

use serde::{Deserialize, Serialize};

use super::types::{Layer, Slide, SlideCue, Value, is_false, yes};

// ---------------------------------------------------------------- triggers

/// "Do `action` when `when` happens, if `condition` holds."
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trigger {
    pub action: Action,
    pub when: Event,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
    /// Never fires and never evaluates its condition. Omitted when false.
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
}

impl Trigger {
    /// Return a copy of this trigger with references to `from` rewritten to `to`.
    /// References to any other object id are left untouched.
    #[must_use]
    pub fn rebind_object(&self, from: &str, to: &str) -> Self {
        let mut copy = self.clone();
        if from == to {
            return copy;
        }
        let mut map = std::collections::BTreeMap::new();
        map.insert(from.to_owned(), to.to_owned());
        crate::model::masters_play::rename_trigger_refs(&mut copy, &map);
        copy
    }

    /// Whether the trigger waits for `cue` of the timeline of `layer` (`None` = the base
    /// slide's) or goes to it. `owner` is the layer that holds the trigger.
    #[must_use]
    pub fn uses_cue(&self, owner: Option<&str>, layer: Option<&str>, cue: &str) -> bool {
        let waits = matches!(
            &self.when,
            Event::TimelineReaches { layer: l, cue: Some(c), .. }
                if c == cue && l.as_deref() == layer
        );
        waits || self.action.seek_cue(owner) == Some((layer, cue))
    }

    /// Write the time `cue` has now where the trigger names it, chosen as for
    /// [`Trigger::uses_cue`].
    pub fn set_cue_time(
        &mut self,
        owner: Option<&str>,
        layer: Option<&str>,
        cue: &str,
        at_ms: u32,
    ) {
        if let Event::TimelineReaches {
            ms,
            layer: l,
            cue: Some(c),
        } = &mut self.when
            && c.as_str() == cue
            && l.as_deref() == layer
        {
            *ms = at_ms;
        }
        if self.action.seek_cue(owner) == Some((layer, cue))
            && let Action::SeekTimeline { ms, .. } = &mut self.action
        {
            *ms = at_ms;
        }
    }
}

impl Action {
    /// The cue a `seek_timeline` goes to: the layer whose timeline has it (`None` = the base
    /// slide's) and the cue's id. `owner` is the layer that holds the trigger.
    #[must_use]
    pub fn seek_cue<'a>(&'a self, owner: Option<&'a str>) -> Option<(Option<&'a str>, &'a str)> {
        match self {
            Self::SeekTimeline {
                timeline,
                cue: Some(cue),
                ..
            } => Some((
                TimelineTarget::layer_of(timeline.as_ref(), owner),
                cue.as_str(),
            )),
            _ => None,
        }
    }
}

/// Where triggers that are pasted came from. Cue points are numbered on each timeline, so the
/// id of a cue says nothing on another one.
#[derive(Debug, Clone, Copy, Default)]
pub struct TriggerOrigin<'a> {
    /// The slide they were copied from; `None` = the one they are pasted on.
    pub slide: Option<&'a str>,
    /// That slide's stored `uid`, when it has one.
    pub uid: Option<&'a str>,
    /// The layer that held them; `None` = the base slide.
    pub layer: Option<&'a str>,
}

impl TriggerOrigin<'_> {
    /// Whether `slide` can be the slide the triggers came from.
    #[must_use]
    pub fn is_slide(&self, slide: &Slide) -> bool {
        self.slide.is_none_or(|id| id == slide.id) && self.uid.is_none_or(|uid| uid == slide.uid)
    }
}

impl Action {
    /// Write out which timeline a seek to a cue is for, when it was left to `owner`, the layer
    /// that holds the trigger. The action then goes to the same cue from any other list.
    pub fn name_cue_timeline(&mut self, owner: Option<&str>) {
        if let Self::SeekTimeline {
            timeline: timeline @ None,
            cue: Some(_),
            ..
        } = self
        {
            *timeline = Some(owner.map_or(TimelineTarget::Slide, |id| {
                TimelineTarget::Layer(id.to_owned())
            }));
        }
    }
}

impl Slide {
    /// Make a seek that is about to be pasted on this slide, on layer `to`, keep its cue only
    /// when the cue it meant is here; otherwise it goes to the time the cue had. A slide
    /// without a stored `uid` can have a namesake in another course, so there the cue must
    /// also still be at the time the action carries.
    pub fn settle_pasted_seek(
        &self,
        action: &mut Action,
        from: TriggerOrigin<'_>,
        to: Option<&str>,
    ) {
        let Some((on, id)) = action.seek_cue(from.layer) else {
            return;
        };
        let certain = from.uid.is_some_and(|uid| !uid.is_empty());
        let at = match &*action {
            Action::SeekTimeline { ms, .. } => *ms,
            _ => return,
        };
        let same = from.is_slide(self)
            && self
                .timeline_cues(on)
                .iter()
                .any(|cue| cue.id == id && (certain || cue.at_ms == at));
        if !same {
            if let Action::SeekTimeline { cue, .. } = action {
                *cue = None;
            }
        } else if from.layer != to {
            action.name_cue_timeline(from.layer);
        }
    }

    /// The cue points of the base timeline, or of the timeline of `layer`; none when the
    /// slide has no such layer.
    #[must_use]
    pub fn timeline_cues(&self, layer: Option<&str>) -> &[SlideCue] {
        match layer {
            Some(id) => self.layer(id).map_or(&[], |l| l.cue_points.as_slice()),
            None => &self.cue_points,
        }
    }

    /// The cue a `seek_timeline` names, for a sentence about a trigger whose owner is not
    /// known. With no `timeline` every timeline of the slide is looked at, and `ms`, the time
    /// saved with the action, tells two cues with one id apart.
    #[must_use]
    pub fn seek_cue_named(
        &self,
        timeline: Option<&TimelineTarget>,
        cue: &str,
        ms: u32,
    ) -> Option<&SlideCue> {
        let on = |layer: Option<&str>| self.timeline_cues(layer).iter().find(|c| c.id == cue);
        if let Some(target) = timeline {
            return on(TimelineTarget::layer_of(Some(target), None));
        }
        let all = || {
            on(None)
                .into_iter()
                .chain(self.layers.iter().filter_map(|l| on(Some(l.id.as_str()))))
        };
        all().find(|c| c.at_ms == ms).or_else(|| all().next())
    }

    /// Triggers that came from elsewhere, from position `from` in the list of `layer`: one
    /// that goes to a cue its timeline does not have goes to the time the cue had.
    pub fn settle_seek_cues(&mut self, layer: Option<&str>, from: usize) {
        let list = |slide: &Self| match layer {
            Some(id) => slide.layer(id).map(|l| l.triggers.len()),
            None => Some(slide.triggers.len()),
        };
        let lost: Vec<usize> = (from..list(self).unwrap_or(0))
            .filter(|&at| {
                let triggers = match layer {
                    Some(id) => self.layer(id).map(|l| &l.triggers),
                    None => Some(&self.triggers),
                };
                triggers
                    .and_then(|list| list.get(at))
                    .and_then(|t| t.action.seek_cue(layer))
                    .is_some_and(|(on, cue)| !self.timeline_cues(on).iter().any(|c| c.id == cue))
            })
            .collect();
        let triggers = match layer {
            Some(id) => self.layer_mut(id).map(|l| &mut l.triggers),
            None => Some(&mut self.triggers),
        };
        let Some(triggers) = triggers else { return };
        for at in lost {
            if let Some(Action::SeekTimeline { cue, .. }) =
                triggers.get_mut(at).map(|t| &mut t.action)
            {
                *cue = None;
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// A timeline starts. `layer: None` = the slide's base timeline.
    TimelineStarts {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
    },
    TimelineEnds {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
    },
    TimelineReaches {
        #[serde(default)]
        ms: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cue: Option<String>,
    },
    Click {
        object: String,
    },
    /// Two clicks on the same object within 500 ms and 8 px.
    DoubleClick {
        object: String,
    },
    /// A click anywhere on the slide outside this object (or its group children) while visible.
    ClickOutside {
        object: String,
    },
    HoverStart {
        object: String,
        /// Restore any object state changed by this trigger when hover ends,
        /// unless something else changed that object's state in the meantime.
        #[serde(default, skip_serializing_if = "is_false")]
        restore_on_end: bool,
    },
    HoverEnd {
        object: String,
    },
    VariableChanges {
        variable: String,
    },
    /// An object's state changes; `to: None` = any change.
    StateChanges {
        object: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<String>,
    },
    MediaEnds {
        object: String,
    },
    /// Playback crossed a video object's cue point going forward.
    CueReached {
        object: String,
        cue: String,
    },
    KeyPressed {
        key: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        object: Option<String>,
    },
    /// The learner dropped a draggable object on a target.
    DroppedOn {
        object: String,
        target: String,
    },
    /// Two objects' frames overlap.
    ObjectsIntersect {
        a: String,
        b: String,
    },
    /// Two objects' frames stop overlapping.
    ObjectsStopIntersecting {
        a: String,
        b: String,
    },
    /// The learner presses Submit on a question slide.
    Submit,
    /// The learner selects one of the slide question's choices (multiple choice,
    /// multiple response, true/false, Likert). `choice: None` = any choice.
    /// Clearing a choice does not fire it.
    ChoiceSelected {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        choice: Option<String>,
    },
    /// An object's entrance animation or motion path finishes.
    AnimationCompletes {
        object: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
    },
    /// A marker's label opened.
    MarkerOpened {
        object: String,
    },
    /// A marker's label closed.
    MarkerClosed {
        object: String,
    },
    /// A timer's countdown reached zero.
    TimerEnds {
        timer: String,
    },
    /// The keyboard focus arrives on an object.
    FocusGained {
        object: String,
    },
    /// The keyboard focus leaves an object.
    FocusLost {
        object: String,
    },
    /// The learner leaves the slide for another one. The triggers run on the
    /// slide being left, before the next slide starts.
    SlideLeft,
    /// A layer of the slide is shown.
    LayerShown {
        layer: String,
    },
    /// A layer of the slide is hidden.
    LayerHidden {
        layer: String,
    },
    /// An audio, video or animation object starts to play, or goes on after a pause.
    MediaStarts {
        object: String,
    },
    /// An audio, video or animation object pauses, by the learner or by a trigger.
    MediaPauses {
        object: String,
    },
    /// Playback of an audio or video object goes past a time in the file.
    MediaReaches {
        object: String,
        ms: u32,
    },
    /// The right mouse button, a long press on a touch screen, or Shift+F10 on
    /// the focused object.
    RightClick {
        object: String,
    },
    /// The learner lets go of a slider or a dial.
    SliderReleased {
        object: String,
    },
    /// The learner presses a button of the player's own bar, by pointer, key,
    /// swipe or screen reader. The triggers run before what the button does,
    /// or in its place.
    PlayerButtonPressed {
        button: PlayerButton,
        /// The button does nothing else when this trigger runs. When its
        /// condition is false, the button does what it always does.
        #[serde(default, skip_serializing_if = "is_false")]
        replace: bool,
    },
}

/// A button of the player's own bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerButton {
    #[default]
    Next,
    Previous,
    Submit,
    Menu,
}

impl PlayerButton {
    /// Every button, in bar order for the pick lists.
    pub const ALL: [Self; 4] = [Self::Next, Self::Previous, Self::Submit, Self::Menu];

    /// The button's name in English.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::Submit => "Submit",
            Self::Menu => "Menu",
        }
    }
}

impl Event {
    /// The primary object (or timer) id this event is bound to, if any.
    #[must_use]
    pub fn subject_object(&self) -> Option<&str> {
        match self {
            Self::Click { object }
            | Self::DoubleClick { object }
            | Self::ClickOutside { object }
            | Self::HoverStart { object, .. }
            | Self::HoverEnd { object }
            | Self::StateChanges { object, .. }
            | Self::MediaEnds { object }
            | Self::CueReached { object, .. }
            | Self::DroppedOn { object, .. }
            | Self::ObjectsIntersect { a: object, .. }
            | Self::ObjectsStopIntersecting { a: object, .. }
            | Self::AnimationCompletes { object, .. }
            | Self::MarkerOpened { object }
            | Self::MarkerClosed { object }
            | Self::FocusGained { object }
            | Self::FocusLost { object }
            | Self::MediaStarts { object }
            | Self::MediaPauses { object }
            | Self::MediaReaches { object, .. }
            | Self::RightClick { object }
            | Self::SliderReleased { object }
            | Self::TimerEnds { timer: object } => Some(object.as_str()),
            Self::KeyPressed { object, .. } => object.as_deref(),
            Self::TimelineStarts { .. }
            | Self::TimelineEnds { .. }
            | Self::TimelineReaches { .. }
            | Self::VariableChanges { .. }
            | Self::Submit
            | Self::SlideLeft
            | Self::PlayerButtonPressed { .. }
            | Self::LayerShown { .. }
            | Self::LayerHidden { .. }
            | Self::ChoiceSelected { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    JumpToSlide {
        target: SlideTarget,
    },
    ShowLayer {
        layer: String,
        /// What happens to the other layers; `None` is as the layer's own setting says.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        others: Option<OtherLayers>,
    },
    /// `layer: None` = the layer that owns this trigger.
    HideLayer {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        layer: Option<String>,
    },
    ChangeState {
        object: String,
        state: String,
    },
    SetVariable {
        variable: String,
        #[serde(default)]
        op: VarOp,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<ValueSource>,
    },
    PlayMedia {
        object: String,
    },
    PauseMedia {
        object: String,
    },
    ToggleMedia {
        object: String,
    },
    StopMedia {
        object: String,
    },
    MoveOnPath {
        object: String,
        path: String,
    },
    /// Glide `object` back to its resting place before any motion path on this slide
    /// visit moved it (`duration_ms == 0` jumps immediately), stopping any running path
    /// and clearing finished marks so `stay` paths on it can run again.
    MoveToStart {
        object: String,
        #[serde(default = "super::objects::d500")]
        duration_ms: u32,
        #[serde(default)]
        easing: super::objects::Easing,
    },
    /// Play an emphasis effect on an object now, from rest, on the object's
    /// timeline clock. `emphasis.start_ms` is ignored.
    Emphasize {
        object: String,
        emphasis: super::objects::Emphasis,
    },
    /// Pause a timeline: the trigger owner's (its layer, or the base slide) unless
    /// `timeline` names another one on the same slide.
    PauseTimeline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<TimelineTarget>,
    },
    /// Resume a timeline, chosen as for [`Action::PauseTimeline { timeline: None }`].
    ResumeTimeline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<TimelineTarget>,
    },
    /// Move a timeline to `ms`, at most its end. The timeline is chosen as for
    /// [`Action::PauseTimeline { timeline: None }`] and keeps running or paused.
    SeekTimeline {
        /// With `cue`, the time the cue had when the action was last saved.
        ms: u32,
        /// A cue point of that timeline: go to where it is, instead of to `ms`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cue: Option<String>,
        /// Go to the end of the timeline, wherever that is; `ms` is ignored.
        #[serde(default, skip_serializing_if = "is_false")]
        end: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        timeline: Option<TimelineTarget>,
    },
    /// Stop every sound, video and animation that plays or is paused on the slide,
    /// but not the background audio.
    StopAllMedia,
    /// Give `object` the keyboard focus.
    SetFocus {
        object: String,
    },
    /// Set every object on the slide and its layers back to its start state.
    ResetObjectStates,
    /// Grade the current slide's question.
    SubmitQuestion,
    /// Compute the quiz score and report pass/fail.
    SubmitResults,
    /// Clear all graded answers and start the quiz again.
    RetryQuiz,
    /// Walk the answered questions with the learner's answers restored.
    ReviewQuiz,
    /// Leave answer review and return to where review started.
    ExitReview,
    /// Ask the host to print the current slide.
    PrintSlide,
    /// Ask the host to print the result of the quiz of this results slide, question by
    /// question.
    PrintResults,
    CompleteCourse {
        status: CompletionStatus,
    },
    ExitCourse,
    /// Start the course again from its start slide with fresh progress, as a new launch
    /// with the same draw would.
    RestartCourse {
        /// Ask the learner first.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        confirm: bool,
    },
    OpenUrl {
        url: String,
        /// Where the page opens; `None` is a new tab.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window: Option<UrlWindow>,
    },
    /// Open a file of the course's `resources`, or save it on the learner's device.
    OpenFile {
        /// The id of a resource that is a file.
        resource: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        download: bool,
    },
    /// Run code in the published web player. Other hosts ignore it.
    #[serde(rename = "run_javascript")]
    RunJavaScript {
        code: String,
    },
    /// Show `slide` over the current slide in a lightbox.
    LightboxSlide {
        slide: String,
    },
    /// Close the open lightbox, if there is one.
    CloseLightbox,
    /// Start a timer's countdown (no effect on an ended timer).
    StartTimer {
        timer: String,
    },
    /// Pause a timer's countdown, keeping its remaining time.
    PauseTimer {
        timer: String,
    },
    /// Return a timer to its full duration, stopped.
    ResetTimer {
        timer: String,
    },
}

/// Most bytes a `run_javascript` action may carry (64 KiB).
pub const MAX_JAVASCRIPT_BYTES: usize = 64 * 1024;

/// Where an `open_url` action opens its page, when not in a new tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum UrlWindow {
    /// In place of the course.
    Same,
    /// In a window of its own, in CSS pixels.
    Popup { width: u32, height: u32 },
}

/// The width and the height a [`UrlWindow::Popup`] may have.
pub const URL_WINDOW_RANGE: std::ops::RangeInclusive<u32> = 100..=4000;

/// What a `show_layer` action does with the layers that are already open, whatever
/// `hide_other_layers` says on the layer it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtherLayers {
    Hide,
    Keep,
}

impl OtherLayers {
    /// Whether showing `layer` with this option closes the others.
    #[must_use]
    pub fn hidden_by(option: Option<Self>, layer: &Layer) -> bool {
        option.map_or(layer.hide_other_layers, |others| others == Self::Hide)
    }
}

/// The timeline a `pause_timeline` or `resume_timeline` action names: `"slide"` for the
/// base slide's, or `{"layer": id}` for a layer's on the same slide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimelineTarget {
    /// The base slide's timeline, also from a trigger on a layer.
    Slide,
    /// A layer's timeline, by id.
    Layer(String),
}

impl TimelineTarget {
    /// The layer whose timeline `target` is for a trigger that `owner` holds; `None` is the
    /// base slide's timeline.
    #[must_use]
    pub fn layer_of<'a>(target: Option<&'a Self>, owner: Option<&'a str>) -> Option<&'a str> {
        match target {
            None => owner,
            Some(Self::Slide) => None,
            Some(Self::Layer(id)) => Some(id.as_str()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideTarget {
    Next,
    Previous,
    LastVisited,
    Id(String),
    Scene(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VarOp {
    #[default]
    Assign,
    Add,
    Subtract,
    Multiply,
    Divide,
    /// Flip a boolean; `value` is ignored.
    Toggle,
    /// Put the value's text after a text variable's.
    Append,
    /// The remainder of dividing by the value, never negative.
    Modulo,
    /// The smaller of the variable and the value.
    Min,
    /// The larger of the variable and the value.
    Max,
    /// Round to `value` decimals, 0 when there is no value.
    Round,
    /// Drop the sign; `value` is ignored.
    Absolute,
}

impl VarOp {
    /// Whether the operation reads no value at all.
    #[must_use]
    pub const fn ignores_value(self) -> bool {
        matches!(self, Self::Toggle | Self::Absolute)
    }

    /// Whether a value of 0 is refused.
    #[must_use]
    pub const fn divides(self) -> bool {
        matches!(self, Self::Divide | Self::Modulo)
    }
}

/// Most decimals a `round` operation keeps.
pub const MAX_ROUND_DECIMALS: u8 = 10;

/// Most bytes `append` may grow a text variable to (64 KiB).
pub const MAX_APPENDED_TEXT_BYTES: usize = 64 * 1024;

/// `n` rounded to `decimals` places, halves away from zero. A number too large to scale
/// has no decimals left and comes back unchanged.
#[must_use]
pub fn round_decimals(n: f64, decimals: u8) -> f64 {
    let scale = 10f64.powi(i32::from(decimals.min(MAX_ROUND_DECIMALS)));
    let scaled = n * scale;
    if scaled.is_finite() {
        scaled.round() / scale
    } else {
        n
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionStatus {
    Passed,
    Failed,
    Completed,
    Incomplete,
}

/// Right-hand side of a `set_variable` action or `compare` condition: either a
/// literal [`Value`] or a reference to another variable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ValueSource {
    Constant(Value),
    Variable {
        variable: String,
    },
    /// A whole number picked at random between `min` and `max` (both included)
    /// each time the action runs. Only for `set_variable` on a number variable.
    Random {
        random: RandomRange,
    },
}

/// Bounds of a [`ValueSource::Random`] value. Both ends are rounded to whole
/// numbers and included; a reversed range is read the other way round.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RandomRange {
    pub min: RandomBound,
    pub max: RandomBound,
}

/// One end of a [`RandomRange`]: a number, or a number variable read each time the
/// action runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RandomBound {
    Number(f64),
    Variable { variable: String },
}

impl From<f64> for RandomBound {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

impl RandomBound {
    /// The variable this end reads, if it is one.
    #[must_use]
    pub fn as_variable(&self) -> Option<&str> {
        match self {
            Self::Number(_) => None,
            Self::Variable { variable } => Some(variable.as_str()),
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Number(n) => format!("{}", n.round()),
            Self::Variable { variable } => variable.clone(),
        }
    }
}

/// Largest absolute bound a random range may have (2^53, the last whole number an
/// `f64` holds exactly).
pub const RANDOM_BOUND_LIMIT: f64 = 9_007_199_254_740_992.0;

impl RandomRange {
    /// The whole-number bounds `(low, high)` with `low <= high`, or `None` when a
    /// bound is a variable, not finite or beyond [`RANDOM_BOUND_LIMIT`].
    #[must_use]
    pub fn whole_bounds(&self) -> Option<(i64, i64)> {
        self.whole_bounds_with(|_| None)
    }

    /// As [`Self::whole_bounds`], reading a variable end through `number`.
    #[must_use]
    pub fn whole_bounds_with(&self, number: impl Fn(&str) -> Option<f64>) -> Option<(i64, i64)> {
        let read = |bound: &RandomBound| {
            let n = match bound {
                RandomBound::Number(n) => *n,
                RandomBound::Variable { variable } => number(variable)?,
            };
            (n.is_finite() && n.abs() <= RANDOM_BOUND_LIMIT).then_some(n)
        };
        let (min, max) = (read(&self.min)?, read(&self.max)?);
        #[allow(clippy::cast_possible_truncation)]
        let (a, b) = (min.round() as i64, max.round() as i64);
        Some((a.min(b), a.max(b)))
    }

    /// Whether an end is read from a variable.
    #[must_use]
    pub fn uses_variable(&self) -> bool {
        self.min.as_variable().is_some() || self.max.as_variable().is_some()
    }

    /// `random 1–20`, for maps and reports.
    #[must_use]
    pub fn describe(&self) -> String {
        if self.uses_variable() {
            return format!("random {}–{}", self.min.describe(), self.max.describe());
        }
        self.whole_bounds().map_or_else(
            || "random (invalid range)".to_owned(),
            |(lo, hi)| format!("random {lo}–{hi}"),
        )
    }
}

impl ValueSource {
    #[must_use]
    pub fn as_constant(&self) -> Option<&Value> {
        match self {
            Self::Constant(v) => Some(v),
            Self::Variable { .. } | Self::Random { .. } => None,
        }
    }

    #[must_use]
    pub fn as_variable(&self) -> Option<&str> {
        match self {
            Self::Constant(_) | Self::Random { .. } => None,
            Self::Variable { variable } => Some(variable.as_str()),
        }
    }

    /// Every variable this value reads: the named one, or the ends of a random range.
    #[must_use]
    pub fn variables(&self) -> Vec<&str> {
        match self {
            Self::Constant(_) => Vec::new(),
            Self::Variable { variable } => vec![variable.as_str()],
            Self::Random { random } => [&random.min, &random.max]
                .into_iter()
                .filter_map(RandomBound::as_variable)
                .collect(),
        }
    }

    /// The names [`Self::variables`] lists, to rewrite in place.
    pub fn variables_mut(&mut self) -> Vec<&mut String> {
        match self {
            Self::Constant(_) => Vec::new(),
            Self::Variable { variable } => vec![variable],
            Self::Random { random } => [&mut random.min, &mut random.max]
                .into_iter()
                .filter_map(|bound| match bound {
                    RandomBound::Number(_) => None,
                    RandomBound::Variable { variable } => Some(variable),
                })
                .collect(),
        }
    }
}

impl From<Value> for ValueSource {
    fn from(v: Value) -> Self {
        Self::Constant(v)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    All(Vec<Condition>),
    Any(Vec<Condition>),
    Not(Box<Condition>),
    Compare {
        variable: String,
        op: CmpOp,
        /// Ignored by [`CmpOp::IsEmpty`], which may leave it out.
        #[serde(default = "no_value")]
        value: ValueSource,
    },
    ObjectState {
        object: String,
        state: String,
        /// `false` = "is not in state".
        #[serde(default = "yes")]
        is: bool,
    },
    /// The learner has used the object: clicked it, changed its value, opened its
    /// marker, or it went to its `visited` state.
    ObjectVisited {
        object: String,
        /// `false` = "has not been visited".
        #[serde(default = "yes")]
        is: bool,
    },
}

/// The objects and groups the `object_visited` conditions of `slide` name, so the runtime
/// remembers only those.
#[must_use]
pub fn objects_asked_visited(slide: &super::Slide) -> std::collections::BTreeSet<&str> {
    fn collect<'a>(
        condition: &'a Condition,
        depth: usize,
        out: &mut std::collections::BTreeSet<&'a str>,
    ) {
        if depth > crate::MAX_CONDITION_DEPTH {
            return;
        }
        match condition {
            Condition::All(list) | Condition::Any(list) => {
                for inner in list {
                    collect(inner, depth.saturating_add(1), out);
                }
            }
            Condition::Not(inner) => collect(inner, depth.saturating_add(1), out),
            Condition::ObjectVisited { object, .. } => {
                out.insert(object);
            }
            Condition::Compare { .. } | Condition::ObjectState { .. } => {}
        }
    }
    let mut out = std::collections::BTreeSet::new();
    let conditions = slide
        .triggers
        .iter()
        .chain(slide.layers.iter().flat_map(|l| l.triggers.iter()))
        .filter(|t| !t.disabled)
        .filter_map(|t| t.condition.as_ref())
        .chain(
            slide
                .question
                .iter()
                .filter_map(|q| q.correct_when.as_ref()),
        )
        .chain(slide.lock_conditions());
    for condition in conditions {
        collect(condition, 0, &mut out);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    /// Text contains (case-sensitive).
    Contains,
    /// Text equals (case-insensitive).
    EqIgnoreCase,
    /// Text contains (case-insensitive).
    ContainsIgnoreCase,
    /// Text starts with (case-sensitive).
    StartsWith,
    /// Text starts with (case-insensitive).
    StartsWithIgnoreCase,
    /// Text ends with (case-sensitive).
    EndsWith,
    /// Text ends with (case-insensitive).
    EndsWithIgnoreCase,
    /// Text has no characters. The compared value is ignored.
    IsEmpty,
}

impl CmpOp {
    /// Whether the operator only compares text.
    #[must_use]
    pub const fn text_only(self) -> bool {
        matches!(
            self,
            Self::Contains
                | Self::EqIgnoreCase
                | Self::ContainsIgnoreCase
                | Self::StartsWith
                | Self::StartsWithIgnoreCase
                | Self::EndsWith
                | Self::EndsWithIgnoreCase
                | Self::IsEmpty
        )
    }
}

fn no_value() -> ValueSource {
    ValueSource::Constant(Value::Text(String::new()))
}
