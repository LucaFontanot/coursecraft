//! What autosave writes while the author is still typing.
//!
//! Text in a field reaches the course when the field loses focus, and text typed
//! on the slide when the edit ends. Autosave writes both as a Save would, without
//! ending either: it runs the same commands on a scratch session.

use std::hash::{Hash, Hasher};

use serde_json::Value as Json;

use crate::{Editor, canvas, languages};

impl Editor {
    /// A stamp of what is being typed and is not in the course yet, or `None` when
    /// there is nothing. It changes with every edit, so autosave can tell new typing
    /// from what it already saved.
    ///
    /// The shells ask every frame, so the panel fields are read only while a field
    /// has the keyboard, or after they were last seen to hold something.
    #[must_use]
    pub fn pending_draft_stamp(&self) -> Option<u64> {
        let commands = if self.panel_field_focused || self.panel_draft_seen.get() {
            self.pending_panel_commands()
        } else {
            Vec::new()
        };
        self.panel_draft_seen.set(!commands.is_empty());
        let inline = self.changed_inline_edit();
        let translating = languages::has_canvas_drafts(self);
        if commands.is_empty() && inline.is_none() && !translating {
            return None;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for (command, params) in &commands {
            (command, params.to_string()).hash(&mut hasher);
        }
        if let Some(edit) = inline {
            (
                &edit.slide,
                &edit.object,
                edit.cell,
                &edit.state_name,
                &edit.extra_id,
                &edit.buffer,
            )
                .hash(&mut hasher);
        }
        if translating {
            languages::hash_canvas_drafts(self, &mut hasher);
        }
        Some(hasher.finish())
    }

    /// The course as autosave should write it: the session's course plus what the
    /// author is typing right now, in a panel field or on the slide.
    ///
    /// The live editor is left exactly as it was: fields and the slide edit stay
    /// open, and no undo step, revision, selection or error message is added. All
    /// of it is applied to a scratch session that is thrown away. What the course
    /// refuses is left out.
    pub fn course_for_autosave(&mut self) -> coursecraft_course::Course {
        let course = self.session.course.clone();
        let commands = self.pending_panel_commands();
        let inline = self.changed_inline_edit().is_some();
        if commands.is_empty() && !inline && !languages::has_canvas_drafts(self) {
            return course;
        }
        let mut scratch = coursecraft_engine::Session::new(course);
        // One at a time, so a refused draft does not take the others with it.
        run_on(&mut scratch, commands);
        let drafts = languages::canvas_draft_commands(self, &scratch.course);
        run_on(&mut scratch, drafts);
        if inline {
            self.commit_inline_edit_on(&mut scratch);
        }
        scratch.course
    }

    fn changed_inline_edit(&self) -> Option<&canvas::InlineEdit> {
        self.ui
            .inline_edit
            .as_ref()
            .filter(|edit| edit.buffer != edit.original)
    }

    /// Apply the slide edit to `scratch` with the normal commit code, and put back
    /// everything the commit changed in the editor.
    fn commit_inline_edit_on(&mut self, scratch: &mut coursecraft_engine::Session) {
        let edit = self.ui.inline_edit.clone();
        let measured = self.ui.inline_edit_measured_size.clone();
        let live_rect = self.ui.inline_edit_live_rect;
        let selection = self.selection.clone();
        // The scratch commit pins the slide as a document tab, like a real edit would.
        let doc_tabs = self.ui.doc_tabs.clone();
        let pending_undo_redo = self.ui.pending_undo_redo;
        let last_error = self.ui.last_error.clone();
        let errors = self.ui.error_history.len();

        std::mem::swap(&mut self.session, scratch);
        canvas::commit_inline_edit(self);
        std::mem::swap(&mut self.session, scratch);

        self.ui.inline_edit = edit;
        self.ui.inline_edit_measured_size = measured;
        self.ui.inline_edit_live_rect = live_rect;
        self.selection = selection;
        self.ui.doc_tabs = doc_tabs;
        self.ui.pending_undo_redo = pending_undo_redo;
        self.ui.last_error = last_error;
        self.ui.error_history.truncate(errors);
    }
}

fn run_on(session: &mut coursecraft_engine::Session, commands: Vec<(&'static str, Json)>) {
    for (command, params) in commands {
        if let Err(error) = session.execute(command, &params) {
            log::debug!("autosave leaves out a draft ({command}): {error}");
        }
    }
}
