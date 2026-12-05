use super::{parse_srt, tidy_cues, to_webvtt};
use crate::webvtt::{CaptionError, Cue, MAX_INPUT_BYTES, parse_webvtt};

fn cue(start_ms: u64, end_ms: u64, text: &str) -> Cue {
    Cue {
        start_ms,
        end_ms,
        text: text.to_owned(),
    }
}

#[test]
fn srt_with_bom_and_crlf_parses() {
    let input = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\nHello\r\nworld\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\n<i>Bye</i>\r\n";
    let cues = parse_srt(input.as_bytes()).expect("cues");
    assert_eq!(
        cues,
        vec![cue(1000, 2500, "Hello\nworld"), cue(3000, 4000, "Bye")]
    );
}

#[test]
fn srt_cue_settings_are_ignored() {
    let cues = parse_srt(b"1\n00:00:01,000 --> 00:00:02,000 align:start\nHi\n").expect("cues");
    assert_eq!(cues, vec![cue(1000, 2000, "Hi")]);
}

#[test]
fn srt_without_numbers_parses() {
    let cues = parse_srt(b"00:00:01.000 --> 00:00:02.000\nA\n\n00:01:00,250 --> 01:00:00,000\nB\n")
        .expect("cues");
    assert_eq!(
        cues,
        vec![cue(1000, 2000, "A"), cue(60_250, 3_600_000, "B")]
    );
}

#[test]
fn srt_with_no_cue_is_an_error() {
    assert_eq!(parse_srt(b""), Err(CaptionError::NoCues));
    assert_eq!(parse_srt(b"hello\n\nworld\n"), Err(CaptionError::NoCues));
}

#[test]
fn oversized_srt_is_refused() {
    let big = vec![b'a'; MAX_INPUT_BYTES + 1];
    assert!(matches!(
        parse_srt(&big),
        Err(CaptionError::TooLarge { .. })
    ));
}

#[test]
fn overlapping_cues_start_when_the_one_before_ends() {
    let mut cues = vec![cue(2000, 4000, "B"), cue(1000, 3000, "A")];
    tidy_cues(&mut cues, None);
    assert_eq!(cues, vec![cue(1000, 3000, "A"), cue(3000, 4000, "B")]);
}

#[test]
fn cues_are_cut_at_the_media_end() {
    let mut cues = vec![cue(1000, 3000, "A"), cue(2000, 4000, "B")];
    tidy_cues(&mut cues, Some(1500));
    assert_eq!(cues, vec![cue(1000, 1500, "A")]);
}

#[test]
fn tidy_drops_cues_left_empty() {
    let mut cues = vec![cue(1000, 3000, "A"), cue(1500, 2500, "inside")];
    tidy_cues(&mut cues, None);
    assert_eq!(cues, vec![cue(1000, 3000, "A")]);
}

#[test]
fn to_webvtt_round_trips_through_parse_webvtt() {
    let cues = vec![
        cue(1000, 2500, "Hello\nworld"),
        cue(3_723_004, 3_800_000, "B"),
    ];
    let vtt = to_webvtt(&cues);
    assert!(vtt.starts_with("WEBVTT\n\n00:00:01.000 --> 00:00:02.500\nHello\nworld\n\n"));
    assert!(vtt.contains("01:02:03.004 --> 01:03:20.000"));
    assert_eq!(parse_webvtt(vtt.as_bytes()), Ok(cues));
}
