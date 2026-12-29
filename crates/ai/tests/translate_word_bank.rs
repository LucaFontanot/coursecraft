//! AI translation prompt and validation for word-bank sentences and formatted
//! variable references.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_ai::MessageContent;
use coursecraft_ai::translate_prompt::{
    TranslationOutcome, UnitIn, parse_translations, translate_request,
};

#[test]
fn ai_translate_rejects_word_bank_sentence_with_dropped_or_broken_blanks() {
    let batch = vec![UnitIn {
        id: "slide/s1/question/word_bank_text".to_owned(),
        text: "The cat {sat} on the {mat}.".to_owned(),
    }];

    for bad in [
        "Le chat {s'est assis} sur le tapis.",
        "Le chat s'est assis sur le tapis.",
        "Le chat {s'est assis} sur le {tapis.",
        "Le chat {s'est assis} sur le tapis}.",
        "Le chat {} sur le {tapis}.",
        "Le chat {{s'est assis}} sur le {tapis}.",
        "Le chat {a} {b} {c}.",
    ] {
        let answer = serde_json::json!([{
            "id": "slide/s1/question/word_bank_text",
            "text": bad
        }])
        .to_string();
        let parsed = parse_translations(&answer, &batch);
        assert!(
            matches!(parsed.units[0].outcome, TranslationOutcome::Rejected(_)),
            "expected rejected outcome for {bad:?}, got {:?}",
            parsed.units[0].outcome
        );
    }

    // Valid translation with the same number of well-formed blanks is accepted.
    let good = serde_json::json!([{
        "id": "slide/s1/question/word_bank_text",
        "text": "Le chat {s'est assis} sur le {tapis}."
    }])
    .to_string();
    let parsed_ok = parse_translations(&good, &batch);
    assert_eq!(parsed_ok.translated(), 1);

    // System prompt instructs the model to preserve brace placeholders and blanks.
    let req = translate_request(&batch, Some("en"), "fr");
    let system = match &req.messages[0].content {
        MessageContent::Text(t) => t.as_str(),
        _ => panic!("expected text system prompt"),
    };
    assert!(
        system.contains('{') && system.to_ascii_lowercase().contains("blank"),
        "system prompt should mention preserving {{...}} blanks: {system}"
    );
}

#[test]
fn ai_translate_preserves_formatted_variable_references() {
    let batch = vec![UnitIn {
        id: "slide/s1/object/t1/text".to_owned(),
        text: "Total: %score:0.0% and %count:,%".to_owned(),
    }];
    let good = serde_json::json!([{
        "id": "slide/s1/object/t1/text",
        "text": "Total : %score:0.0% et %count:,%"
    }])
    .to_string();
    let parsed_ok = parse_translations(&good, &batch);
    assert_eq!(parsed_ok.translated(), 1);

    let broken = serde_json::json!([{
        "id": "slide/s1/object/t1/text",
        "text": "Total : %score% et %count:,%"
    }])
    .to_string();
    let parsed_bad = parse_translations(&broken, &batch);
    assert!(matches!(
        parsed_bad.units[0].outcome,
        TranslationOutcome::Rejected(_)
    ));
}
