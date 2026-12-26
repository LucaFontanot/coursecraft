//! Captions from one end of a video export to the other.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use coursecraft_course::Course;
use coursecraft_media::{Cue, parse_srt};

use crate::caption_track::MAX_SHOWN_CHARS;
use crate::mp4::{CaptionMode, ExportMedia, ExportReport, Exporter, Mp4Options, export_mp4};

struct Files(HashMap<&'static str, Arc<[u8]>>);

impl ExportMedia for Files {
    fn bytes(&self, src: &str) -> Option<Arc<[u8]>> {
        self.0.get(src).cloned()
    }
}

/// One second of quiet 16-bit mono sound at 8 kHz.
fn wav() -> Vec<u8> {
    const RATE: u32 = 8_000;
    let data = RATE * 2;
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    out.resize(out.len() + data as usize, 0);
    out
}

fn vtt(text: &str) -> Arc<[u8]> {
    Arc::from(format!("WEBVTT\n\n00:00.000 --> 00:00.800\n{text}\n").into_bytes())
}

fn files() -> Files {
    let video =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/showcase/media/intro.mp4");
    Files(HashMap::from([
        ("a.wav", Arc::from(wav())),
        ("a.vtt", vtt("Spoken Q&A")),
        (
            "v.mp4",
            Arc::from(std::fs::read(video).expect("read the video")),
        ),
        ("v.vtt", vtt("Video words")),
    ]))
}

/// A silent first slide, a second whose sound starts late, and a third with a
/// video.
fn course(captions: bool) -> Course {
    let (audio, video) = if captions {
        (r#","captions":"a.vtt""#, r#","captions":"v.vtt""#)
    } else {
        ("", "")
    };
    let json = format!(
        r#"{{"schema_version":1,"id":"c","title":"C","scenes":[{{"id":"sc","title":"S","slides":[
        {{"id":"s1","title":"One","duration_ms":1000,"objects":[]}},
        {{"id":"s2","title":"Two","duration_ms":2000,"objects":[
          {{"id":"voice","kind":{{"type":"audio","src":"a.wav","autoplay":false{audio}}},"frame":{{"x":0,"y":0,"w":10,"h":10}}}}
        ],"triggers":[{{"when":{{"event":"timeline_reaches","ms":500}},"action":{{"action":"play_media","object":"voice"}}}}]}},
        {{"id":"s3","title":"Three","duration_ms":1000,"objects":[
          {{"id":"film","kind":{{"type":"video","src":"v.mp4","autoplay":true{video}}},"frame":{{"x":0,"y":0,"w":100,"h":60}}}}
        ]}}
        ]}}]}}"#
    );
    Course::from_json(&json).expect("course")
}

fn export(course: &Course, out: &Path, captions: CaptionMode, replace: bool) -> ExportReport {
    let options = Mp4Options {
        width: 160,
        fps: 10,
        slide_tail_ms: 0,
        max_total_ms: 60_000,
        captions,
        replace_captions: replace,
    };
    export_mp4(course, &files(), out, &options, &mut |_| true).expect("export")
}

fn read_cues(path: &Path) -> Vec<Cue> {
    parse_srt(&std::fs::read(path).expect("read the captions")).expect("cues")
}

/// A frame or two of slack around a time.
fn near(ms: u64, expected: u64) -> bool {
    ms.abs_diff(expected) <= 250
}

#[test]
fn the_caption_file_is_named_after_the_video_and_times_are_the_video_s() {
    let dir = tempfile::tempdir().expect("temp dir");
    let out = dir.path().join("talk.mp4");
    let report = export(&course(true), &out, CaptionMode::File, false);

    let srt: PathBuf = dir.path().join("talk.srt");
    assert_eq!(report.caption_file.as_deref(), Some(srt.as_path()));
    assert!(
        std::fs::read_to_string(&srt)
            .expect("read")
            .contains("Spoken Q&A"),
        "written as SubRip players show it"
    );
    let cues = read_cues(&srt);
    let texts: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, ["Spoken Q&A", "Video words"], "{cues:?}");
    // Slide two starts at 1000 ms and its sound 500 ms later; slide three
    // starts at 3000 ms.
    assert!(near(cues[0].start_ms, 1500), "{cues:?}");
    assert!(near(cues[0].end_ms, 2300), "{cues:?}");
    assert!(near(cues[1].start_ms, 3000), "{cues:?}");
    assert!(near(cues[1].end_ms, 3800), "{cues:?}");
}

#[test]
fn no_caption_file_without_captions_or_without_asking() {
    let dir = tempfile::tempdir().expect("temp dir");
    let out = dir.path().join("quiet.mp4");
    let srt = dir.path().join("quiet.srt");

    let report = export(&course(true), &out, CaptionMode::None, false);
    assert_eq!(report.caption_file, None);
    assert!(!srt.exists());

    let report = export(&course(false), &out, CaptionMode::File, false);
    assert_eq!(report.caption_file, None);
    assert!(!srt.exists());
    assert!(
        report
            .warnings
            .iter()
            .any(|w| w == "no caption was shown, so no caption file was written"),
        "{:?}",
        report.warnings
    );
}

#[test]
fn a_caption_file_already_there_is_kept_unless_replacing_was_agreed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let out = dir.path().join("talk.mp4");
    let srt = dir.path().join("talk.srt");
    std::fs::write(&srt, "mine").expect("write");

    let report = export(&course(true), &out, CaptionMode::File, false);
    assert_eq!(report.caption_file, None);
    assert_eq!(std::fs::read_to_string(&srt).expect("read"), "mine");
    assert!(
        report.warnings.iter().any(|w| w.contains("left as it is")),
        "{:?}",
        report.warnings
    );

    let report = export(&course(true), &out, CaptionMode::File, true);
    assert_eq!(report.caption_file.as_deref(), Some(srt.as_path()));
    assert_eq!(read_cues(&srt).len(), 2);
}

#[test]
fn cues_that_overlap_make_a_caption_of_limited_length() {
    let long = "x".repeat(2_000);
    let cue = format!("00:00.000 --> 00:01.000\n{long}\n\n");
    let media = Files(HashMap::from([(
        "a.vtt",
        Arc::from(format!("WEBVTT\n\n{}", cue.repeat(5)).into_bytes()),
    )]));
    let course = Course::from_json(
        r#"{"schema_version":1,"id":"c","title":"C","scenes":[{"id":"sc","title":"S","slides":[
        {"id":"s1","title":"One","duration_ms":1000,"objects":[
          {"id":"voice","kind":{"type":"audio","src":"a.wav","autoplay":true,"captions":"a.vtt"},
           "frame":{"x":0,"y":0,"w":10,"h":10}}
        ]}]}]}"#,
    )
    .expect("course");
    let mut exporter = Exporter::new(&course, 320).expect("exporter");
    exporter.insert_test_audio("a.wav", vec![0; 48_000 * 2]);
    exporter.start_for_test(&media);

    let (_, shown) = exporter.caption_at(0, &media).expect("a caption");
    assert_eq!(shown.chars().count(), MAX_SHOWN_CHARS);
    assert!(exporter.caption_cut);
}
