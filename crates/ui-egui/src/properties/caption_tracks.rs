//! Audio and Video › More…: captions in further languages.

use coursecraft_course::{
    CaptionTrack, MAX_CAPTION_TRACK_NAME_CHARS, MAX_CAPTION_TRACKS, Object, is_language_tag_valid,
    language_own_name, same_language_tag,
};
use egui::{TextEdit, Ui};
use serde_json::Value as Json;

use super::{PropertiesState, inspector_row, inspector_row_literal, is_committed};
use crate::Editor;
use crate::translate_ai::COMMON_LANGUAGES;

/// Buffers of the caption language rows, and what they asked the editor to open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CaptionTrackRows {
    /// The tag typed for the next language.
    new_language: String,
    /// The name being typed, with the object and the language it belongs to.
    name: Option<(String, String, String)>,
    /// Open the caption editor or the file picker for this language after the panel is drawn.
    ask: Option<(String, Ask)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Edit,
    Pick,
}

/// The further caption languages of `obj`, and a row to add one.
pub(super) fn show_caption_track_rows(
    ui: &mut Ui,
    props: &mut PropertiesState,
    (slide_id, obj): (&str, &Object),
    main_language: &str,
    actions: &mut Vec<(&'static str, Json)>,
) {
    let tracks = obj.kind.caption_tracks();
    for track in tracks {
        let language = language_own_name(&track.language).unwrap_or(&track.language);
        inspector_row_literal(ui, language, |ui| {
            show_track(ui, &mut props.caption_tracks, slide_id, obj, track, actions);
        });
    }
    if obj.kind.captions().is_none() || tracks.len() >= MAX_CAPTION_TRACKS {
        return;
    }
    let rows = &mut props.caption_tracks;
    inspector_row(ui, "Captions in another language", |ui| {
        ui.horizontal_wrapped(|ui| {
            crate::widgets::text_field(
                ui,
                TextEdit::singleline(&mut rows.new_language)
                    .id_salt("caption_track_language")
                    .desired_width(60.0)
                    .hint_text("fr"),
            );
            crate::widgets::styled_combo(ui, "caption_track_common_language", 120.0)
                .selected_text(crate::tl!("Common languages"))
                .show_ui(ui, |ui| {
                    for (_, tag) in COMMON_LANGUAGES {
                        let name = format!("{} ({tag})", language_own_name(tag).unwrap_or(tag));
                        if ui
                            .selectable_label(rows.new_language == *tag, name)
                            .clicked()
                        {
                            rows.new_language = (*tag).to_owned();
                        }
                    }
                });
            let language = rows.new_language.trim().to_owned();
            let taken = tracks
                .iter()
                .any(|track| track.language.eq_ignore_ascii_case(&language));
            let main = same_language_tag(&language, main_language);
            let why = if main {
                crate::tl!("The clip's first captions are in this language, the course's own.")
            } else if taken {
                crate::tl!("This clip already has captions in that language.")
            } else {
                crate::tl!("Use a tag such as fr, en-GB or pt-BR.")
            };
            let ready = !main && !taken && is_language_tag_valid(&language);
            for (label, ask) in [
                (crate::tl!("Choose…"), Ask::Pick),
                (crate::tl!("Edit…"), Ask::Edit),
            ] {
                let button = ui
                    .add_enabled(ready, egui::Button::new(label))
                    .on_disabled_hover_text(why);
                if button.clicked() {
                    rows.ask = Some((language.clone(), ask));
                    rows.new_language.clear();
                }
            }
        });
    });
}

fn show_track(
    ui: &mut Ui,
    rows: &mut CaptionTrackRows,
    slide_id: &str,
    obj: &Object,
    track: &CaptionTrack,
    actions: &mut Vec<(&'static str, Json)>,
) {
    ui.horizontal_wrapped(|ui| {
        let mut name = match &rows.name {
            Some((object, language, name)) if *object == obj.id && *language == track.language => {
                name.clone()
            }
            _ => track.name.clone(),
        };
        let field = crate::widgets::text_field(
            ui,
            TextEdit::singleline(&mut name)
                .id_salt(("caption_track_name", track.language.as_str()))
                .char_limit(MAX_CAPTION_TRACK_NAME_CHARS)
                .desired_width(110.0)
                .hint_text(language_own_name(&track.language).unwrap_or(&track.language)),
        )
        .on_hover_text(crate::tl!("The name the learner sees in the player"));
        let set = |src: Json, name: &str| {
            serde_json::json!({
                "slide": slide_id,
                "object": obj.id,
                "captions": src,
                "language": track.language,
                "name": name,
            })
        };
        if is_committed(&field, ui) {
            rows.name = None;
            if name.trim() != track.name {
                actions.push(("object.set_captions", set(track.src.clone().into(), &name)));
            }
        } else if field.has_focus() {
            rows.name = Some((obj.id.clone(), track.language.clone(), name));
        }
        ui.label(&track.src);
        if ui.button(crate::tl!("Edit…")).clicked() {
            rows.ask = Some((track.language.clone(), Ask::Edit));
        }
        if ui.button(crate::tl!("Choose…")).clicked() {
            rows.ask = Some((track.language.clone(), Ask::Pick));
        }
        if ui.button(crate::tl!("Clear")).clicked() {
            actions.push(("object.set_captions", set(Json::Null, "")));
        }
    });
}

/// Open what a caption language row asked for.
pub(super) fn handle_caption_track_ask(editor: &mut Editor) {
    let Some((language, ask)) = editor.ui.properties.caption_tracks.ask.take() else {
        return;
    };
    let Some(object) = editor.selection.object.clone() else {
        return;
    };
    match ask {
        Ask::Edit => {
            let slide = editor.selection.slide.clone();
            editor.open_captions_editor_in(&slide, &object, Some(&language));
        }
        Ask::Pick => {
            editor.pending_image_pick =
                Some(crate::PendingImagePick::CaptionTrack { object, language });
            editor.request(crate::EditorRequest::PickCaptions);
        }
    }
}
