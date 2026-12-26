//! The learner's text size and contrast while the course plays. See `docs/spec/triggers.md`,
//! "Learner settings".

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use coursecraft_course::{LearnerPrefs, TextSize};

/// Shared-access storage, so the renderer can set it on the player it only reads.
#[derive(Debug, Default)]
pub(crate) struct LearnerLook {
    percent: AtomicU16,
    contrast: AtomicBool,
}

impl LearnerLook {
    pub(crate) fn set(&self, prefs: LearnerPrefs) {
        self.percent.store(prefs.text.percent(), Ordering::Relaxed);
        self.contrast.store(prefs.high_contrast, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> LearnerPrefs {
        LearnerPrefs {
            text: TextSize::from_percent(self.percent.load(Ordering::Relaxed)),
            high_contrast: self.contrast.load(Ordering::Relaxed),
            less_motion: None,
        }
    }
}
