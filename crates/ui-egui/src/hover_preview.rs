//! Live hover preview state for Themes, Theme fonts, Text styles, and Slide layouts.
//!
//! Hovering an item records a candidate and waits [`SETTLE_DELAY_SECS`] (150 ms)
//! before activating, so sweeping the pointer across tiles never flashes. Moving the
//! pointer away drops the preview immediately on the next frame without touching
//! `Course`, `Session::revision`, dirty state, or undo history.

use std::time::Duration;

use coursecraft_course::Theme;

/// Settle delay before a hovered item previews on the canvas.
pub const SETTLE_DELAY_SECS: f64 = 0.15;

/// What a hovered gallery or picker item previews on the authoring canvas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoverTarget {
    Theme {
        index: usize,
        theme: Theme,
    },
    ThemeFonts {
        heading: String,
        body: String,
    },
    TextStyle {
        style_id: String,
        objects: Vec<String>,
    },
    SlideLayout(Option<String>),
}

/// Compact cache key for [`crate::CanvasComposeCache`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HoverPreviewKey {
    Theme(usize),
    ThemeFonts {
        heading: String,
        body: String,
    },
    TextStyle {
        style_id: String,
        objects: Vec<String>,
    },
    SlideLayout(Option<String>),
}

impl HoverTarget {
    #[must_use]
    pub fn key(&self) -> HoverPreviewKey {
        match self {
            Self::Theme { index, .. } => HoverPreviewKey::Theme(*index),
            Self::ThemeFonts { heading, body } => HoverPreviewKey::ThemeFonts {
                heading: heading.clone(),
                body: body.clone(),
            },
            Self::TextStyle { style_id, objects } => HoverPreviewKey::TextStyle {
                style_id: style_id.clone(),
                objects: objects.clone(),
            },
            Self::SlideLayout(master) => HoverPreviewKey::SlideLayout(master.clone()),
        }
    }
}

/// Editor state for live hover previews on the canvas.
#[derive(Debug, Default)]
pub struct HoverPreviewState {
    candidate: Option<HoverTarget>,
    candidate_key: Option<HoverPreviewKey>,
    candidate_since: f64,
    last_pass: u64,
    /// Pass number when [`Self::active`] was last queried by the canvas.
    last_canvas_pass: Option<u64>,
    /// True when the hovered panel drew after the canvas (e.g. docked Inspector).
    after_canvas: bool,
    /// True if [`Self::active`] returned `Some` on `last_canvas_pass`.
    shown_on_canvas: bool,
    revision: u64,
    slide_id: String,
}

impl HoverPreviewState {
    /// Record that `target` is hovered during the current UI pass.
    pub fn hover(
        &mut self,
        ctx: &egui::Context,
        target: HoverTarget,
        revision: u64,
        slide_id: &str,
    ) {
        let now = ctx.input(|i| i.time);
        let pass = ctx.cumulative_pass_nr();
        let after_canvas = self.last_canvas_pass == Some(pass);
        let key = target.key();
        if self.revision != revision
            || self.slide_id != slide_id
            || self.candidate_key.as_ref() != Some(&key)
        {
            let was_shown = self.shown_on_canvas && after_canvas;
            self.candidate = Some(target);
            self.candidate_key = Some(key);
            self.candidate_since = now;
            self.revision = revision;
            self.slide_id = slide_id.to_owned();
            self.shown_on_canvas = false;
            if was_shown {
                ctx.request_repaint();
            }
            ctx.request_repaint_after(Duration::from_millis(160));
        } else {
            let elapsed = now - self.candidate_since;
            if !elapsed.is_finite() || elapsed < SETTLE_DELAY_SECS {
                let remaining = (SETTLE_DELAY_SECS - elapsed).clamp(0.0, SETTLE_DELAY_SECS);
                let wait_ms = ((remaining * 1000.0) as u64).saturating_add(10);
                ctx.request_repaint_after(Duration::from_millis(wait_ms));
            } else if after_canvas && !self.shown_on_canvas {
                ctx.request_repaint();
            }
        }
        self.after_canvas = after_canvas;
        self.last_pass = pass;
    }

    /// Return the active hover preview if it was refreshed and has settled.
    pub fn active(
        &mut self,
        now: f64,
        pass: u64,
        revision: u64,
        slide_id: &str,
    ) -> Option<&HoverTarget> {
        self.last_canvas_pass = Some(pass);
        self.shown_on_canvas = false;
        self.candidate.as_ref()?;
        let alive = if self.after_canvas {
            self.last_pass.saturating_add(1) >= pass
        } else {
            self.last_pass == pass
        };
        if self.revision != revision || self.slide_id != slide_id || !alive {
            self.clear();
            return None;
        }
        if now - self.candidate_since >= SETTLE_DELAY_SECS {
            self.shown_on_canvas = true;
            self.candidate.as_ref()
        } else {
            None
        }
    }

    /// End-of-pass cleanup after all panels have rendered.
    ///
    /// Clears a hover candidate from a panel drawn after the canvas if that
    /// panel did not refresh it this pass, and requests a repaint when the
    /// canvas just painted it so the slide restores on the next frame.
    pub fn end_pass(&mut self, ctx: &egui::Context) {
        if self.candidate.is_none() {
            return;
        }
        let pass = ctx.cumulative_pass_nr();
        if self.last_pass != pass {
            let needs_restore = self.shown_on_canvas;
            self.clear();
            if needs_restore {
                ctx.request_repaint();
            }
        }
    }

    /// Clear any pending or active hover preview immediately.
    pub fn clear(&mut self) {
        self.candidate = None;
        self.candidate_key = None;
        self.candidate_since = 0.0;
        self.after_canvas = false;
        self.shown_on_canvas = false;
    }
}
