//! Review documents show the text of every question kind.

mod review_export_text {
    use coursecraft_course::Course;
    use coursecraft_export::{ReviewOptions, review_pages};
    use coursecraft_render::{MediaFetch, MediaSource};

    struct NoMedia;

    impl MediaSource for NoMedia {
        fn get(&self, _src: &str) -> MediaFetch {
            MediaFetch::Missing
        }
    }

    fn page_text(json: &str) -> String {
        let course = Course::from_json(json).expect("valid course");
        let pages =
            review_pages(&course, &NoMedia, &ReviewOptions::default()).expect("review pages");
        pages[0].text.join(" | ")
    }

    #[test]
    fn review_export_includes_word_bank_and_matching_text() {
        let word_bank = page_text(
            r#"{
          "schema_version": 1, "id": "export-wb", "title": "Export WB",
          "slide_size": { "w": 800, "h": 600 },
          "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
            "id": "s1", "title": "Question", "duration_ms": 5000,
            "question": {
              "kind": "word_bank", "prompt": "", "choices": [],
              "word_bank_text": "The cat {sat} on the mat.",
              "word_bank_distractors": ["ran", "slept"],
              "points": 10, "attempts": 1
            }
          }]}]
        }"#,
        );
        let matching = page_text(
            r#"{
          "schema_version": 1, "id": "export-match", "title": "Export Match",
          "slide_size": { "w": 800, "h": 600 },
          "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
            "id": "s1", "title": "Question", "duration_ms": 5000,
            "question": {
              "kind": "matching", "prompt": "Match them", "choices": [],
              "pairs": [
                { "id": "p1", "left": "AlphaLeft", "right": "AlphaRight" },
                { "id": "p2", "left": "BetaLeft", "right": "BetaRight" }
              ],
              "points": 10, "attempts": 1
            }
          }]}]
        }"#,
        );
        assert!(
            word_bank.contains("cat") && word_bank.contains("sat") && word_bank.contains("ran"),
            "Word/PDF review text omits the word bank sentence and bank words: {word_bank:?}"
        );
        assert!(
            matching.contains("AlphaLeft") && matching.contains("AlphaRight"),
            "Word/PDF review text omits matching pair text: {matching:?}"
        );
    }
}
