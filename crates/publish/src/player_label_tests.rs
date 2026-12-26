//! The player's built-in labels are drawn from the fonts a package carries.

use super::*;
use std::collections::BTreeSet;

/// Lato with its character map replaced: every character in `chars` draws
/// one of its letters. Stands in for an installed font of another script.
fn font_covering(chars: &BTreeSet<char>) -> Vec<u8> {
    let lato = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../open-fonts/fonts/lato/regular.ttf"),
    )
    .unwrap();
    // Table `cmap`: one Windows Unicode subtable in format 12, one group per
    // character, each on glyph 5.
    let count = u32::try_from(chars.len()).unwrap();
    let mut cmap: Vec<u8> = Vec::new();
    for value in [0u16, 1, 3, 10] {
        cmap.extend(value.to_be_bytes());
    }
    cmap.extend(12u32.to_be_bytes());
    for value in [12u16, 0] {
        cmap.extend(value.to_be_bytes());
    }
    for value in [16 + count * 12, 0, count] {
        cmap.extend(value.to_be_bytes());
    }
    for &ch in chars {
        for value in [u32::from(ch), u32::from(ch), 5] {
            cmap.extend(value.to_be_bytes());
        }
    }

    let word = |at: usize| u32::from_be_bytes(lato[at..at + 4].try_into().unwrap()) as usize;
    let tables = usize::from(u16::from_be_bytes([lato[4], lato[5]]));
    let mut header = lato[..12].to_vec();
    let mut body: Vec<u8> = Vec::new();
    let body_at = 12 + tables * 16;
    for record in 0..tables {
        let at = 12 + record * 16;
        let tag = &lato[at..at + 4];
        let table = if tag == b"cmap" {
            cmap.as_slice()
        } else {
            &lato[word(at + 8)..word(at + 8) + word(at + 12)]
        };
        header.extend(tag);
        header.extend([0; 4]);
        header.extend(u32::try_from(body_at + body.len()).unwrap().to_be_bytes());
        header.extend(u32::try_from(table.len()).unwrap().to_be_bytes());
        body.extend(table);
        while !body.len().is_multiple_of(4) {
            body.push(0);
        }
    }
    header.extend(body);
    header
}

struct OneFont(Arc<[u8]>);

impl PublishFontProvider for OneFont {
    fn lookup_font(&self, _family: &str, _style: FontStyle) -> PublishFontLookup {
        PublishFontLookup::Missing
    }

    fn lookup_covering(&self, ch: char, _prefer: Option<&str>) -> PublishCoveringLookup {
        if coursecraft_media::font_covers_chars(&self.0, 0, &[ch]) != [true] {
            return PublishCoveringLookup::Missing;
        }
        PublishCoveringLookup::Found(PublishCoveringFont {
            family: "Fake Gothic".into(),
            style: FontStyle::Regular,
            weight: None,
            bytes: Arc::clone(&self.0),
            extension: "ttf",
            face_index: 0,
        })
    }
}

/// The characters of the labels `course` shows that no bundled font draws.
fn label_chars(course: &Course) -> BTreeSet<char> {
    coursecraft_course::CHROME_STRINGS
        .iter()
        .flat_map(|(key, _)| course.chrome_string(key).chars())
        .filter(|&ch| !coursecraft_media::text_metrics::bundled_fonts_can_draw(ch))
        .collect()
}

fn japanese_course() -> Course {
    let mut course = crate::tests::minimal_course("Course");
    course.language = Some("ja".into());
    course
}

#[test]
fn a_japanese_course_ships_the_glyphs_of_its_player_labels() {
    let course = japanese_course();
    let chars = label_chars(&course);
    assert!(chars.contains(&'再') && chars.contains(&'出'), "{chars:?}");
    let provider = OneFont(Arc::from(font_covering(&chars)));
    let result = auto_embed_fonts(&course, Some(&provider));
    assert_eq!(result.fallback_files.len(), 1, "{:?}", result.warnings);
    let (face, bytes) = &result.fallback_files[0];
    assert!(face.fallback, "every label can use it");
    let wanted: Vec<char> = chars.into_iter().collect();
    let covered = coursecraft_media::font_covers_chars(bytes, 0, &wanted);
    let missed: Vec<char> = wanted
        .iter()
        .zip(covered)
        .filter_map(|(&ch, ok)| (!ok).then_some(ch))
        .collect();
    assert!(missed.is_empty(), "{missed:?}");
    assert!(
        !result
            .warning_details
            .iter()
            .any(|w| matches!(w, FontWarning::UncoveredLabels(_))),
        "{:?}",
        result.warnings
    );
}

#[test]
fn a_label_the_author_typed_is_counted_instead_of_the_built_in_one() {
    let mut course = japanese_course();
    for &(key, english) in coursecraft_course::CHROME_STRINGS {
        course.strings.insert(key.into(), english.into());
    }
    assert!(!course_needs_fallback_fonts(&course, &[]));
    course.strings.remove("submit");
    let chars = fallback_chars_needed(&course, &[], &[]);
    assert_eq!(chars, ['送', '信']);
}

#[test]
fn labels_no_font_draws_give_one_warning() {
    let course = japanese_course();
    let result = auto_embed_fonts(&course, None);
    assert!(
        !result
            .warning_details
            .iter()
            .any(|w| matches!(w, FontWarning::Uncovered { .. })),
        "{:?}",
        result.warnings
    );
    let labels = result
        .warning_details
        .iter()
        .filter(|w| **w == FontWarning::UncoveredLabels("ja".into()))
        .count();
    assert_eq!(labels, 1);
    // No empty boxes: every label is readable, and the author's are untouched.
    for (key, english) in coursecraft_course::CHROME_STRINGS {
        assert_eq!(result.course.chrome_string(key), *english);
    }
    assert!(result.course.strings.is_empty());
    assert!(!course.player.english_labels);
}

fn lato() -> Vec<u8> {
    include_bytes!("../../open-fonts/fonts/lato/regular.ttf").to_vec()
}

/// `course` with a font of its own for its text, and the media that holds it.
fn with_own_font(course: &mut Course, bytes: Vec<u8>) -> Vec<(String, Arc<[u8]>)> {
    course.fonts.push(FontFace {
        family: "Lato".into(),
        style: FontStyle::Regular,
        weight: None,
        src: "fonts/lato.ttf".into(),
        fallback: false,
    });
    vec![("fonts/lato.ttf".into(), Arc::from(bytes))]
}

fn warns_about_labels(result: &AutoEmbedResult) -> bool {
    result
        .warning_details
        .iter()
        .any(|w| matches!(w, FontWarning::UncoveredLabels(_)))
}

#[test]
fn one_uncovered_label_gives_them_all_in_english() {
    // The bundled fonts draw some Vietnamese labels, not all.
    let mut course = crate::tests::minimal_course("Course");
    course.language = Some("vi".into());
    let drawn = |text: &str| {
        text.chars()
            .all(coursecraft_media::text_metrics::bundled_fonts_can_draw)
    };
    let covered = coursecraft_course::CHROME_STRINGS
        .iter()
        .filter(|(key, _)| drawn(course.chrome_string(key)))
        .count();
    assert!(covered > 0 && covered < coursecraft_course::CHROME_STRINGS.len());
    course.strings.insert("submit".into(), "Xong".into());

    // An installed font that lacks one character changes nothing, and no
    // face is shipped for labels that are not shown.
    let mut chars = label_chars(&course);
    chars.pop_last().unwrap();
    let partial = OneFont(Arc::from(font_covering(&chars)));
    for provider in [None, Some(&partial as &dyn PublishFontProvider)] {
        let result = auto_embed_fonts(&course, provider);
        assert_eq!(
            result.warning_details,
            [
                FontWarning::UncoveredLabels("vi".into()),
                FontWarning::Licences
            ]
        );
        assert!(result.course.player.english_labels);
        assert!(result.fallback_files.is_empty());
        assert!(result.course.fonts.is_empty());
        for &(key, english) in coursecraft_course::CHROME_STRINGS {
            let expected = if key == "submit" { "Xong" } else { english };
            assert_eq!(result.course.chrome_string(key), expected, "{key}");
        }
    }
}

#[test]
fn a_typed_label_no_font_draws_does_not_turn_the_others_to_english() {
    let mut course = crate::tests::minimal_course("Course");
    course.language = Some("it".into());
    course.strings.insert("submit".into(), "送信".into());
    let result = auto_embed_fonts(&course, None);
    assert!(!result.course.player.english_labels);
    assert!(!warns_about_labels(&result));
    assert_eq!(result.course.chrome_string("submit"), "送信");
    assert_eq!(result.course.chrome_string("pause"), "Pausa");
}

#[test]
fn a_font_the_course_embeds_draws_its_labels() {
    for (language, bytes) in [
        ("vi", lato()),
        ("ja", font_covering(&label_chars(&japanese_course()))),
    ] {
        let mut course = crate::tests::minimal_course("Course");
        course.language = Some(language.into());
        let media = with_own_font(&mut course, bytes);
        let result = auto_embed_fonts_with_media(&course, &media, None);
        assert!(!warns_about_labels(&result), "{:?}", result.warnings);
        assert!(!result.course.player.english_labels);
        // The author's face stays as it was, with a fallback beside it that
        // the labels can use.
        assert_eq!(result.course.fonts[0], course.fonts[0]);
        assert_eq!(result.course.fonts.len(), 2);
        let face = &result.course.fonts[1];
        assert!(face.fallback);
        let file = result
            .fallback_files
            .iter()
            .find(|(f, _)| f.src == face.src)
            .map_or(media[0].1.to_vec(), |(_, bytes)| bytes.clone());
        let wanted: Vec<char> = label_chars(&course).into_iter().collect();
        assert!(
            coursecraft_media::font_covers_chars(&file, 0, &wanted)
                .into_iter()
                .all(|ok| ok),
            "{language}"
        );
        assert_ne!(result.course.chrome_string("submit"), "Submit");
    }
}

#[test]
fn publishing_again_with_a_font_drops_the_english_labels() {
    let published = auto_embed_fonts(&japanese_course(), None).course;
    assert!(published.player.english_labels);
    assert!(course_needs_fallback_fonts(&published, &[]));
    let provider = OneFont(Arc::from(font_covering(&label_chars(&japanese_course()))));
    let again = auto_embed_fonts(&published, Some(&provider)).course;
    assert!(!again.player.english_labels);
}
