//! The captions an export showed, collected frame by frame into SubRip cues.
//!
//! The times are the video's own, so trims, removed parts, pauses and a
//! slide's place in the video are already in them.

use coursecraft_media::Cue;

/// Cues being collected. A cue stays open while the same clip shows the same
/// words.
#[derive(Debug, Default)]
pub(crate) struct CaptionTrack {
    cues: Vec<Cue>,
    open: Option<(String, String, u64)>,
}

impl CaptionTrack {
    /// Record what the frame starting at `at_ms` shows: the clip's object id
    /// and the words, or `None`.
    pub(crate) fn push(&mut self, at_ms: u64, shown: Option<(&str, &str)>) {
        let same = match (&self.open, shown) {
            (Some((object, text, _)), Some((next_object, next_text))) => {
                object == next_object && text == next_text
            }
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.close(at_ms);
        self.open = shown.map(|(object, text)| (object.to_owned(), text.to_owned(), at_ms));
    }

    fn close(&mut self, at_ms: u64) {
        if let Some((_, text, start_ms)) = self.open.take()
            && at_ms > start_ms
        {
            self.cues.push(Cue {
                start_ms,
                end_ms: at_ms,
                text,
            });
        }
    }

    /// The cues, the last one ending with the video at `end_ms`.
    pub(crate) fn finish(mut self, end_ms: u64) -> Vec<Cue> {
        self.close(end_ms);
        self.cues
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u64, end_ms: u64, text: &str) -> Cue {
        Cue {
            start_ms,
            end_ms,
            text: text.to_owned(),
        }
    }

    #[test]
    fn frames_with_the_same_words_make_one_cue() {
        let mut track = CaptionTrack::default();
        track.push(0, None);
        track.push(100, Some(("a", "One")));
        track.push(200, Some(("a", "One")));
        track.push(300, Some(("a", "Two")));
        track.push(400, None);
        track.push(500, Some(("b", "Two")));
        assert_eq!(
            track.finish(700),
            [
                cue(100, 300, "One"),
                cue(300, 400, "Two"),
                cue(500, 700, "Two")
            ]
        );
    }
}
