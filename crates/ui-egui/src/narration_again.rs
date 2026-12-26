//! Narration made from text, made again after its words changed.
//!
//! A narration keeps its words, voice and engine (`coursecraft_course::Narration`). One can be
//! made again in the Narration from text window, or all the out-of-date ones of the course here,
//! one request after the other. The course changes once, when the last answer is in.

use std::collections::VecDeque;
use std::sync::Arc;

use coursecraft_ai::{AiReply, check_audio_config};
use coursecraft_course::{ClipMap, Narration, Object, ObjectKind, SpeechEngine};
use coursecraft_playback::MediaKind;
use coursecraft_render::palette;
use egui::{Id, RichText, ScrollArea, Ui};
use serde_json::{Value as Json, json};

use crate::dialog::{Action, Actions, Dialog};
use crate::elevenlabs::SpeechSource;
use crate::{AiPurpose, Editor, EditorRequest};

/// The most narrations made in one go.
const MAX_JOBS: usize = 1_000;

/// One narration to make again.
#[derive(Debug, Clone, PartialEq)]
struct Job {
    slide: String,
    object: String,
    narration: Narration,
}

/// A narration that was made again and is not in the course yet.
struct Made {
    job: Job,
    audio: Vec<u8>,
    transcript: Option<Vec<u8>>,
}

/// The "Make narration again" window.
#[derive(Default)]
pub struct NarrationAgainState {
    pub open: bool,
    waiting: VecDeque<Job>,
    running: Option<Job>,
    made: Vec<Made>,
    total: usize,
    error: Option<String>,
    course_epoch: u64,
    /// The ElevenLabs voice the author had chosen, put back at the end.
    own_voice: Option<(String, String)>,
}

#[cfg(test)]
impl NarrationAgainState {
    /// The slide and the words of the request in flight.
    pub(crate) fn running_job(&self) -> Option<(String, String)> {
        let job = self.running.as_ref()?;
        Some((job.slide.clone(), job.narration.text.clone()))
    }
}

/// What a Narration row in Properties asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NarrationAsk {
    /// Open this narration in the Narration from text window.
    This,
    /// Open the window for all the out-of-date ones.
    All,
}

pub(crate) fn engine_of(source: SpeechSource) -> SpeechEngine {
    match source {
        SpeechSource::AiProvider => SpeechEngine::AiProvider,
        SpeechSource::ElevenLabs => SpeechEngine::ElevenLabs,
        SpeechSource::ThisComputer => SpeechEngine::ThisComputer,
        SpeechSource::Kokoro => SpeechEngine::Kokoro,
    }
}

fn source_of(engine: SpeechEngine) -> SpeechSource {
    match engine {
        SpeechEngine::AiProvider => SpeechSource::AiProvider,
        SpeechEngine::ElevenLabs => SpeechSource::ElevenLabs,
        SpeechEngine::ThisComputer => SpeechSource::ThisComputer,
        SpeechEngine::Kokoro => SpeechSource::Kokoro,
    }
}

/// "Kokoro (offline) · Bella": what a narration was made with.
fn made_with(narration: &Narration) -> String {
    let engine = tl!(source_of(narration.engine).label());
    match narration.voice_label().trim() {
        "" => engine.to_owned(),
        voice => format!("{engine} · {voice}"),
    }
}

/// What the Narration from text window is about to make, with its present choices.
pub(crate) fn chosen_narration(editor: &Editor) -> Narration {
    let source = editor.ui.speech_source;
    let (voice, voice_name) = match source {
        SpeechSource::AiProvider => {
            let voice = editor.ui.speech.ai_voice.as_ref();
            let voice = voice.unwrap_or(&editor.ui.ai.config.voice);
            (voice.clone(), String::new())
        }
        SpeechSource::ElevenLabs => {
            let config = &editor.ui.elevenlabs.config;
            (config.voice_id.clone(), config.voice_name.clone())
        }
        SpeechSource::ThisComputer => {
            let voices = &editor.ui.system_voices;
            let name = voices.selected_voice().map(|voice| voice.label.clone());
            (voices.selected.clone(), name.unwrap_or_default())
        }
        SpeechSource::Kokoro => {
            let state = &editor.ui.kokoro;
            let voice = state.voices.iter().find(|voice| voice.id == state.voice);
            let name = voice.map(|voice| voice.label.clone());
            (state.voice.clone(), name.unwrap_or_default())
        }
    };
    let speed = if source == SpeechSource::Kokoro {
        editor.ui.kokoro.speed
    } else {
        1.0
    };
    let short = |text: String| -> String {
        text.chars()
            .take(coursecraft_course::MAX_NARRATION_VOICE_CHARS)
            .collect()
    };
    Narration {
        text: editor.ui.speech.text.clone(),
        engine: engine_of(source),
        voice: short(voice),
        voice_name: short(voice_name),
        speed,
        from_notes: false,
    }
}

/// `narration` with a note of whether its words are the notes of `slide`. One that has the note
/// keeps it: when the notes changed while it was made, it is out of date.
pub(crate) fn follows_notes(editor: &Editor, slide: &str, mut narration: Narration) -> Narration {
    let text = narration.text.trim();
    narration.from_notes = narration.from_notes
        || !text.is_empty()
            && editor
                .session
                .course
                .slide(slide)
                .is_some_and(|slide| slide.notes.trim() == text);
    narration
}

/// Set the choices of the Narration from text window to those `narration` was made with.
fn choose(editor: &mut Editor, narration: &Narration) {
    editor.ui.speech_source = source_of(narration.engine);
    if narration.voice.is_empty() {
        if narration.engine == SpeechEngine::ElevenLabs {
            // Not the voice of another narration that was opened before.
            let state = &mut editor.ui.elevenlabs;
            state.config.voice_id.clone_from(&state.saved.voice_id);
            state.config.voice_name.clone_from(&state.saved.voice_name);
        }
        return;
    }
    match narration.engine {
        // The voice of the AI provider is a setting of AI Settings: the window keeps this one.
        SpeechEngine::AiProvider => {}
        SpeechEngine::ElevenLabs => {
            let config = &mut editor.ui.elevenlabs.config;
            config.voice_id.clone_from(&narration.voice);
            config.voice_name.clone_from(&narration.voice_name);
        }
        SpeechEngine::ThisComputer => {
            editor
                .ui
                .system_voices
                .selected
                .clone_from(&narration.voice);
        }
        SpeechEngine::Kokoro => {
            let speed = narration.speed;
            editor.set_kokoro_settings(&narration.voice, speed);
        }
    }
}

fn narration_of(editor: &Editor, slide: &str, object: &str) -> Option<(Narration, String)> {
    let slide = editor.session.course.slide(slide)?;
    let (object, _) = slide.object(object)?;
    let narration = object.kind.narration()?;
    let words = narration.words(&slide.notes).to_owned();
    Some((narration.clone(), words))
}

/// What puts a new file in the place of the old one of a narration.
struct Replacement {
    step: (String, Json),
    /// Lengthens the slide or layer to fit the file, with the new length.
    fit: Option<((String, Json), u32)>,
    /// The new file, already in the media.
    src: String,
}

fn replace_steps(
    editor: &mut Editor,
    slide_id: &str,
    object_id: &str,
    audio: &[u8],
    narration: &Narration,
) -> Option<Replacement> {
    let slide = editor.session.course.slide(slide_id)?;
    let (object, layer) = slide.object(object_id)?;
    let (object, layer) = (object.clone(), layer.map(str::to_owned));
    let extension = crate::audio_ai::audio_extension(audio);
    let src = crate::audio_ai::narration_file_name(extension, &editor.media);
    editor.media.push(src.clone(), Arc::from(audio));
    let file_ms = crate::timeline::cuts::probed_file_ms(editor, false, &src);
    let kind = crate::properties::patch_object_kind(&object.kind, |map| {
        map.insert("src".into(), json!(src));
        map.insert("narration".into(), json!(narration));
        map.remove("trim");
    });
    let mut params = json!({ "slide": slide_id, "object": object_id, "kind": kind });
    if let Some(map) = params.as_object_mut() {
        if let Some(ms) = file_ms.filter(|ms| *ms <= coursecraft_course::MAX_TRIM_MS) {
            map.insert("file_duration_ms".into(), json!(ms));
        }
        if let Some(timing) = followed_timing(editor, &object, file_ms) {
            map.insert("timing".into(), json!(timing));
        }
    }
    Some(Replacement {
        step: ("object.update".to_owned(), params),
        fit: editor.media_fit_step(slide_id, layer.as_deref(), MediaKind::Audio, &src),
        src,
    })
}

/// The timing whose bar ends with the new file, when the bar ended with the old one.
fn followed_timing(
    editor: &Editor,
    object: &Object,
    new_ms: Option<u64>,
) -> Option<coursecraft_course::Timing> {
    let ObjectKind::Audio {
        src,
        trim,
        cuts,
        rate,
        ..
    } = &object.kind
    else {
        return None;
    };
    let mut timing = object.timing;
    let end = u64::from(timing.end_ms?);
    let start = u64::from(timing.start_ms);
    let old_ms = crate::timeline::cuts::probed_file_ms(editor, false, src)?;
    let old = ClipMap::new(*trim, cuts, Some(old_ms))
        .at_rate(*rate)
        .clip_length_ms()?;
    if end.abs_diff(start.saturating_add(old)) > 100 {
        return None;
    }
    let new = ClipMap::new(None, &[], Some(new_ms?))
        .at_rate(*rate)
        .clip_length_ms()?;
    timing.end_ms = u32::try_from(start.saturating_add(new)).ok();
    Some(timing)
}

/// What the sound `object` loses, and what may no longer fit, when its narration is made again.
fn losses(object: &Object) -> Vec<&'static str> {
    let ObjectKind::Audio {
        src,
        trim,
        cuts,
        splits,
        captions,
        caption_tracks,
        ..
    } = &object.kind
    else {
        return Vec::new();
    };
    let mut lines = Vec::new();
    if trim.is_some() || !cuts.is_empty() || !splits.is_empty() {
        lines.push(tl!(
            "Its trim, removed parts and split points go: the new sound plays whole."
        ));
    }
    if coursecraft_engine::media_edit::is_edited_asset(src) {
        lines.push(tl!(
            "What was changed in the Audio Editor, such as the volume of a part, goes."
        ));
    }
    if captions.is_some() || !caption_tracks.is_empty() {
        lines.push(tl!(
            "Its captions stay as they are and may no longer match the new sound."
        ));
    }
    lines
}

fn show_losses(ui: &mut Ui, editor: &Editor, slide: &str, object: &str) {
    let slide = editor.session.course.slide(slide);
    let Some((object, _)) = slide.and_then(|slide| slide.object(object)) else {
        return;
    };
    let warning = palette(ui.ctx()).warning;
    for line in losses(object) {
        ui.label(RichText::new(line).color(warning));
    }
}

/// In the Narration from text window: what the narration it replaces loses.
pub(crate) fn show_what_is_lost(ui: &mut Ui, editor: &Editor) {
    if let Some(object) = &editor.ui.speech.object {
        show_losses(ui, editor, &editor.ui.speech.slide, object);
    }
}

/// Put one narration that was made again in its place, in one undo step.
pub(crate) fn replace_narration(
    editor: &mut Editor,
    slide: &str,
    object: &str,
    audio: &[u8],
    transcript: Option<Vec<u8>>,
    narration: Narration,
) -> bool {
    let job = Job {
        slide: slide.to_owned(),
        object: object.to_owned(),
        narration,
    };
    let made = Made {
        job,
        audio: audio.to_vec(),
        transcript,
    };
    apply(editor, vec![made]) == Some(1)
}

/// Put all of `made` in the course in one undo step. Returns how many clips changed; a clip
/// that is gone by now is left out.
fn apply(editor: &mut Editor, made: Vec<Made>) -> Option<usize> {
    let mut steps = Vec::new();
    let mut fits: Vec<((String, Json), u32)> = Vec::new();
    let mut added: Vec<(String, Option<Vec<u8>>)> = Vec::new();
    for Made {
        job,
        audio,
        transcript,
    } in made
    {
        let narration = follows_notes(editor, &job.slide, job.narration);
        let Some(new) = replace_steps(editor, &job.slide, &job.object, &audio, &narration) else {
            continue;
        };
        steps.push(new.step);
        fits.extend(new.fit);
        added.push((new.src, transcript));
    }
    // Two clips may lengthen one slide: the longer one counts, so it comes last.
    fits.sort_by_key(|(_, duration_ms)| *duration_ms);
    steps.extend(fits.into_iter().map(|(step, _)| step));
    if steps.is_empty() {
        return Some(0);
    }
    if editor.run_batch(&steps).is_none() {
        editor
            .media
            .retain(|(name, _)| !added.iter().any(|(src, _)| src == name));
        return None;
    }
    let count = added.len();
    for (src, transcript) in added {
        if let Some(bytes) = transcript {
            crate::audio_ai::save_speech_words(editor, &src, bytes);
        }
    }
    Some(count)
}

impl Editor {
    /// Open the Narration from text window on a narration of the course, with its words (the
    /// slide's present notes, when it was made from them) and the voice it was made with.
    pub fn open_narration_again(&mut self, slide_id: &str, object_id: &str) {
        if self.ui.speech.is_running() || self.ui.narration_again.running.is_some() {
            return;
        }
        let Some((narration, words)) = narration_of(self, slide_id, object_id) else {
            return;
        };
        choose(self, &narration);
        self.ui.speech = crate::SpeechState {
            open: true,
            slide: slide_id.to_owned(),
            object: Some(object_id.to_owned()),
            ai_voice: (narration.engine == SpeechEngine::AiProvider && !narration.voice.is_empty())
                .then_some(narration.voice),
            text: words,
            ..crate::SpeechState::default()
        };
    }

    /// Open the window that makes every out-of-date narration again.
    pub fn open_all_narration_again(&mut self) {
        if self.ui.narration_again.running.is_none() && !self.ui.speech.is_running() {
            self.ui.narration_again = NarrationAgainState {
                open: true,
                course_epoch: self.course_epoch(),
                ..NarrationAgainState::default()
            };
        }
    }
}

/// Every out-of-date narration, with the words it should say now.
fn jobs(editor: &Editor) -> Vec<Job> {
    coursecraft_course::outdated_narrations(&editor.session.course)
        .into_iter()
        .take(MAX_JOBS)
        .filter_map(|(slide, object)| {
            let (mut narration, words) = narration_of(editor, &slide, &object)?;
            narration.text = words;
            Some(Job {
                slide,
                object,
                narration,
            })
        })
        .collect()
}

/// The request that speaks `job`, or why it cannot be sent.
fn request_for(editor: &mut Editor, job: &Job) -> Result<EditorRequest, String> {
    let purpose = AiPurpose::Speech {
        slide: job.slide.clone(),
    };
    let text = job.narration.text.clone();
    let voice = job.narration.voice.clone();
    let limit = match job.narration.engine {
        SpeechEngine::ElevenLabs => editor.ui.elevenlabs.max_chars(),
        _ => coursecraft_ai::MAX_SPEECH_CHARS,
    };
    if text.chars().count() > limit {
        return Err(tl!("Shorten the text to fit the character limit").to_owned());
    }
    match job.narration.engine {
        SpeechEngine::AiProvider => {
            if editor.ui.ai.source.is_agent() {
                return Err(tl!("Narration needs an API endpoint or ElevenLabs").to_owned());
            }
            let config = &editor.ui.ai.config;
            let model = config.text_to_speech_model.trim().to_owned();
            check_audio_config(config, &model)
                .map_err(|error| tl!(&error.to_string()).to_owned())?;
            Ok(EditorRequest::AiSpeech {
                purpose,
                model,
                voice: if voice.is_empty() {
                    config.voice.clone()
                } else {
                    voice
                },
                text,
            })
        }
        SpeechEngine::ElevenLabs => {
            if editor.ui.elevenlabs.config.api_key.trim().is_empty() {
                return Err(tl!("Enter your ElevenLabs API key.").to_owned());
            }
            // The app reads the voice from the settings when it sends the request.
            choose_elevenlabs_voice(editor, job);
            Ok(EditorRequest::ElevenLabsSpeech { purpose, text })
        }
        SpeechEngine::ThisComputer => Ok(EditorRequest::SpeakWithSystemVoice {
            purpose,
            text,
            voice,
        }),
        SpeechEngine::Kokoro => Ok(EditorRequest::SpeakWithKokoro {
            purpose,
            text,
            voice,
            speed: job.narration.speed.clamp(
                *crate::kokoro_voice::SPEED_RANGE.start(),
                *crate::kokoro_voice::SPEED_RANGE.end(),
            ),
        }),
    }
}

fn choose_elevenlabs_voice(editor: &mut Editor, job: &Job) {
    let saved = &editor.ui.elevenlabs.saved;
    let (saved_id, saved_name) = (saved.voice_id.clone(), saved.voice_name.clone());
    let config = &editor.ui.elevenlabs.config;
    let before = (config.voice_id.clone(), config.voice_name.clone());
    // What the window shows comes back at the end.
    editor.ui.narration_again.own_voice.get_or_insert(before);
    let config = &mut editor.ui.elevenlabs.config;
    let (id, name) = if job.narration.voice.is_empty() {
        // Not the voice of a narration that was opened before.
        (&saved_id, &saved_name)
    } else {
        (&job.narration.voice, &job.narration.voice_name)
    };
    config.voice_id.clone_from(id);
    config.voice_name.clone_from(name);
}

/// Send the next request, or finish when there is none left.
fn next(editor: &mut Editor) {
    let Some(job) = editor.ui.narration_again.waiting.pop_front() else {
        finish(editor);
        return;
    };
    match request_for(editor, &job) {
        Ok(request) => {
            editor.ui.narration_again.running = Some(job);
            editor.request(request);
        }
        Err(message) => stop(editor, message),
    }
}

/// Stop at a problem: what was made so far is kept.
fn stop(editor: &mut Editor, message: String) {
    editor.ui.narration_again.waiting.clear();
    finish(editor);
    let state = &mut editor.ui.narration_again;
    state.open = true;
    state.error = Some(message);
}

fn finish(editor: &mut Editor) {
    let state = &mut editor.ui.narration_again;
    let made = std::mem::take(&mut state.made);
    let own_voice = state.own_voice.take();
    *state = NarrationAgainState {
        course_epoch: state.course_epoch,
        ..NarrationAgainState::default()
    };
    if let Some((id, name)) = own_voice {
        editor.ui.elevenlabs.config.voice_id = id;
        editor.ui.elevenlabs.config.voice_name = name;
    }
    if made.is_empty() {
        return;
    }
    match apply(editor, made) {
        Some(count) => editor.set_status(crate::i18n::translate_with(
            "{n} narrations were made again.",
            &[("n", &crate::i18n::format_integer(count))],
        )),
        None => editor.set_status(tl!("Couldn't add the audio. Nothing was changed.")),
    }
}

/// Whether the request in flight for `slide` was sent by this window.
pub(crate) fn is_running(editor: &Editor, slide: &str) -> bool {
    let running = editor.ui.narration_again.running.as_ref();
    running.is_some_and(|job| job.slide == slide)
}

/// Take the answer to the request in flight.
pub(crate) fn take_result(editor: &mut Editor, result: Result<AiReply, String>) {
    let Some(job) = editor.ui.narration_again.running.take() else {
        return;
    };
    if editor.ui.narration_again.course_epoch != editor.course_epoch() {
        // Another course was opened: its clips are not these.
        editor.ui.narration_again.made.clear();
        finish(editor);
        return;
    }
    let (audio, transcript) = match result {
        Ok(AiReply::TimedSpeech {
            audio,
            transcript_json,
        }) => {
            let timed = coursecraft_course::parse_transcript(&transcript_json).is_ok();
            (audio, timed.then_some(transcript_json))
        }
        Ok(AiReply::Speech(audio)) => (audio, None),
        Ok(_) => (Vec::new(), None),
        Err(message) => {
            stop(editor, message);
            return;
        }
    };
    if audio.is_empty() {
        stop(editor, tl!("The server didn't return audio.").to_owned());
        return;
    }
    editor.ui.narration_again.made.push(Made {
        job,
        audio,
        transcript,
    });
    next(editor);
}

/// Forget the request in flight after a Cancel; what is finished is kept.
pub(crate) fn cancel(editor: &mut Editor) {
    editor.ui.narration_again.running = None;
    editor.ui.narration_again.waiting.clear();
    finish(editor);
}

/// Draw the "Make narration again" window when it is open.
pub fn show_narration_again_window(
    editor: &mut Editor,
    ctx: &egui::Context,
    requests: &mut Vec<EditorRequest>,
) {
    if !editor.ui.narration_again.open {
        return;
    }
    if editor.ui.narration_again.course_epoch != editor.course_epoch() {
        // Another course was opened: its clips are not these.
        editor.ui.narration_again.made.clear();
        finish(editor);
        return;
    }
    let running = editor.ui.narration_again.running.clone();
    let found = if running.is_none() {
        jobs(editor)
    } else {
        Vec::new()
    };
    let mut open = true;
    let mut action = None;
    Dialog::new(
        tl!("Make narration again"),
        Id::unique(("narration_again_dialog", 0_u64)),
    )
    .width(crate::dialog::DIALOG_MEDIUM)
    .open(&mut open)
    .close_on_escape(running.is_none())
    .show_with_footer(ctx, |dialog| {
        dialog.body(|ui| show_body(ui, editor, running.as_ref(), &found));
        let actions = if running.is_some() || found.is_empty() {
            Actions::close()
        } else {
            Actions::new()
                .cancel(tl!("Close"))
                .primary(tl!("Make all again"))
        };
        action = dialog.actions(actions);
    });
    if let Some(job) = running {
        if !open || action.is_some() {
            requests.push(EditorRequest::CancelAi(AiPurpose::Speech {
                slide: job.slide,
            }));
            cancel(editor);
        }
        return;
    }
    if matches!(action, Some(Action::Primary)) {
        let state = &mut editor.ui.narration_again;
        state.error = None;
        state.total = found.len();
        state.waiting = found.into();
        next(editor);
    } else if !open || action.is_some() {
        editor.ui.narration_again = NarrationAgainState::default();
    }
}

fn show_body(ui: &mut Ui, editor: &Editor, running: Option<&Job>, found: &[Job]) {
    let p = palette(ui.ctx());
    let state = &editor.ui.narration_again;
    if let Some(job) = running {
        ui.horizontal(|ui| {
            crate::widgets::spinner(ui);
            ui.label(crate::i18n::translate_with(
                "Narration {n} of {total}",
                &[
                    (
                        "n",
                        &crate::i18n::format_integer(state.made.len().saturating_add(1)),
                    ),
                    ("total", &crate::i18n::format_integer(state.total)),
                ],
            ));
        });
        ui.label(RichText::new(made_with(&job.narration)).color(p.text_secondary));
        ui.label(tl!(
            "Closing this window stops it. Narration that is finished is kept."
        ));
        return;
    }
    if let Some(error) = &state.error {
        ui.label(RichText::new(tl!(error.as_str())).color(p.danger));
        ui.add_space(6.0);
    }
    if found.is_empty() {
        ui.label(tl!(
            "Every narration made from the slide notes says what the notes say."
        ));
        return;
    }
    ui.label(tl!(
        "The notes of these slides changed after their narration was made. It is made again with the same voice, in one undo step."
    ));
    ui.add_space(6.0);
    ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        for job in found {
            let title = editor
                .session
                .course
                .slide(&job.slide)
                .map_or("", |slide| slide.title.as_str());
            ui.label(RichText::new(title).strong());
            ui.label(RichText::new(made_with(&job.narration)).color(p.text_secondary));
            show_losses(ui, editor, &job.slide, &job.object);
        }
    });
}

/// Open what a Narration row asked for.
pub(crate) fn handle_ask(editor: &mut Editor) {
    let Some(ask) = editor.ui.properties.narration_ask.take() else {
        return;
    };
    match ask {
        NarrationAsk::This => {
            let slide = editor.selection.slide.clone();
            if let Some(object) = editor.selection.object.clone() {
                editor.open_narration_again(&slide, &object);
            }
        }
        NarrationAsk::All => editor.open_all_narration_again(),
    }
}

/// Audio: what the sound was made with, whether its words changed since, and Make again….
pub(crate) fn show_narration_row(
    ui: &mut Ui,
    (course, slide): (&coursecraft_course::Course, &coursecraft_course::Slide),
    object: &Object,
    ask: &mut Option<NarrationAsk>,
) {
    let Some(narration) = object.kind.narration() else {
        return;
    };
    let outdated = narration.is_outdated(&slide.notes)
        && !coursecraft_course::narration_follows_component(course, slide, &object.id);
    crate::properties::inspector_row(ui, "Narration", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(made_with(narration));
            if ui
                .button(tl!("Make again…"))
                .on_hover_text(tl!("Speak its words again, with the same voice or another"))
                .clicked()
            {
                *ask = Some(NarrationAsk::This);
            }
            if outdated && ui.button(tl!("Make all again…")).clicked() {
                *ask = Some(NarrationAsk::All);
            }
        });
        if outdated {
            let warning = palette(ui.ctx()).warning;
            ui.label(
                RichText::new(tl!("Out of date: the notes of the slide changed.")).color(warning),
            );
        }
    });
}
