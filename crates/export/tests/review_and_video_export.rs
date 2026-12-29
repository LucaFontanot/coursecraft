//! Regression tests for PDF/DOCX review exports and MP4 video export.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use coursecraft_course::Course;
use coursecraft_export::{
    CaptionMode, ExportMedia, Mp4Options, ReviewOptions, export_docx, export_mp4, export_pdf,
    review_pages,
};
use coursecraft_media::parse_srt;
use coursecraft_render::{MediaFetch, MediaSource};
use serde_json::json;

struct MapMedia(HashMap<String, Arc<[u8]>>);

impl MediaSource for MapMedia {
    fn get(&self, src: &str) -> MediaFetch {
        match self.0.get(src) {
            Some(bytes) => MediaFetch::Ready(Arc::clone(bytes)),
            None => MediaFetch::Missing,
        }
    }
}

impl ExportMedia for MapMedia {
    fn bytes(&self, src: &str) -> Option<Arc<[u8]>> {
        self.0.get(src).cloned()
    }
}

fn constant_wav(ms: u32, amp: i16) -> Vec<u8> {
    const RATE: u32 = 8_000;
    let samples = (RATE * ms / 1000) as usize;
    let data = (samples * 2) as u32;
    let mut out = Vec::with_capacity(44 + data as usize);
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
    for _ in 0..samples {
        out.extend_from_slice(&amp.to_le_bytes());
    }
    out
}

#[test]
fn review_docs_answers_show_placed_prompt_and_choice_objects() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "placed-q",
        "title": "Placed Answers",
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Quiz",
                "objects": [
                    {
                        "id": "prompt_box",
                        "name": "Prompt",
                        "kind": { "type": "text", "text": "Which planet is red?", "style": { "font": "Inter", "size": 24, "color": "#111111" } },
                        "frame": { "x": 40, "y": 40, "w": 600, "h": 50 }
                    },
                    {
                        "id": "opt_mars",
                        "name": "Option A",
                        "kind": { "type": "text", "text": "Mars", "style": { "font": "Inter", "size": 18, "color": "#111111" } },
                        "frame": { "x": 40, "y": 140, "w": 200, "h": 40 }
                    },
                    {
                        "id": "opt_venus",
                        "name": "Option B",
                        "kind": { "type": "text", "text": "Venus", "style": { "font": "Inter", "size": 18, "color": "#111111" } },
                        "frame": { "x": 40, "y": 200, "w": 200, "h": 40 }
                    }
                ],
                "layers": [{
                    "id": "fb_mars",
                    "name": "Mars feedback",
                    "objects": [{
                        "id": "fb_t",
                        "kind": { "type": "text", "text": "Iron oxide makes Mars red.", "style": { "font": "Inter", "size": 16, "color": "#111111" } },
                        "frame": { "x": 40, "y": 280, "w": 400, "h": 40 }
                    }]
                }],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "",
                    "prompt_object": "prompt_box",
                    "points": 10,
                    "choices": [
                        { "id": "c_internal_1", "text": "", "object": "opt_mars", "correct": true, "feedback_layer": "fb_mars" },
                        { "id": "c_internal_2", "text": "", "object": "opt_venus", "correct": false }
                    ]
                }
            }]
        }]
    }))
    .expect("course");

    let media = MapMedia(HashMap::new());
    let opts = ReviewOptions {
        include_answers: true,
        include_triggers: true,
        include_alt_text: true,
        include_narration: true,
        ..ReviewOptions::default()
    };
    let pages = review_pages(&course, &media, &opts).expect("review pages");
    let answers = pages[0]
        .sections
        .iter()
        .find(|s| s.title == "Answers")
        .expect("Answers section present");
    let joined = answers.lines.join("\n");

    assert!(joined.contains("Which planet is red?"), "{joined}");
    assert!(
        joined.contains("Mars") && joined.contains("Venus"),
        "{joined}"
    );
    assert!(joined.contains("Feedback for \"Mars\""), "{joined}");
    assert!(!joined.contains("c_internal_1"), "{joined}");
    assert!(!joined.contains("c_internal_2"), "{joined}");
}

#[test]
fn review_docs_escape_hostile_xml_and_render_non_latin() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "doc-escape",
        "title": "Doc <Title> & \"日本語\" \u{0000}\u{000b}",
        "language": "ja",
        "variables": [{ "name": "flag", "value": false }],
        "menu": {
            "numbered": true,
            "entries": [{ "id": "m1", "title": "メニュー <1> & مرحبا", "slide": "s1", "level": 0 }]
        },
        "player": {
            "buttons": [{
                "id": "pb1",
                "label": "ヘルプ & <Help>",
                "steps": [{ "action": { "action": "set_variable", "variable": "flag", "value": true } }]
            }]
        },
        "scenes": [{
            "id": "sc1",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide 1 & <tag> \u{000b}",
                "notes": "Notes <tag> & ]]> 日本語",
                "objects": [{
                    "id": "b1",
                    "name": "Button & <日本語>",
                    "description": "Alt <desc> & مرحبا \u{0000}",
                    "kind": { "type": "button", "label": "Click <me>" },
                    "frame": { "x": 10, "y": 10, "w": 120, "h": 40 }
                }],
                "triggers": [
                    { "when": { "event": "click", "object": "b1" }, "action": { "action": "set_variable", "variable": "flag", "value": true } },
                    { "when": { "event": "submit" }, "action": { "action": "submit_question" } }
                ],
                "layers": [{
                    "id": "correct_l",
                    "name": "Correct",
                    "objects": [{
                        "id": "fb1",
                        "kind": { "type": "text", "text": "正解! <ok> & \u{000b}", "style": { "font": "Inter", "size": 18, "color": "#111111" } },
                        "frame": { "x": 10, "y": 10, "w": 200, "h": 40 }
                    }]
                }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "質問 <1> & مرحبا?",
                    "points": 10,
                    "correct_layer": "correct_l",
                    "choices": [
                        { "id": "c1", "text": "答え A & <b>", "correct": true },
                        { "id": "c2", "text": "答え B \"q\"", "correct": false }
                    ]
                }
            }]
        }]
    }))
    .expect("course");

    let media = MapMedia(HashMap::new());
    let opts = ReviewOptions {
        include_triggers: true,
        include_answers: true,
        include_alt_text: true,
        include_narration: true,
        include_layers: true,
        image_width: 320,
        ..ReviewOptions::default()
    };

    let docx_bytes = export_docx(&course, &media, &opts).expect("export_docx");
    let mut zip = zip::ZipArchive::new(Cursor::new(&docx_bytes)).expect("docx zip");
    let mut doc_xml = String::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).expect("entry");
        let name = entry.name().expect("entry name").into_owned();
        if name.ends_with(".xml") || name.ends_with(".rels") {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut entry, &mut text).expect("utf8 xml");
            let mut reader = quick_xml::Reader::from_str(&text);
            let mut buf = Vec::new();
            loop {
                match reader.read_event_into(&mut buf) {
                    Ok(quick_xml::events::Event::Eof) => break,
                    Ok(_) => {}
                    Err(e) => panic!("invalid XML in docx {name}: {e}\n{text}"),
                }
                buf.clear();
            }
            if name == "word/document.xml" {
                doc_xml = text;
            }
        }
    }
    assert!(doc_xml.contains("Triggers"));
    assert!(doc_xml.contains("Answers"));
    assert!(doc_xml.contains("Alternative text"));
    assert!(doc_xml.contains("Player menu"));
    assert!(doc_xml.contains("Player buttons"));

    let pdf_bytes = export_pdf(&course, &media, &opts).expect("export_pdf");
    assert!(pdf_bytes.starts_with(b"%PDF-"));
}

#[test]
fn mp4_export_scales_captions_with_rate_and_uses_caption_tracks() {
    let vtt = b"WEBVTT\n\n00:01.000 --> 00:02.000\nFast line\n".to_vec();
    let wav = constant_wav(2500, 4000);
    let media = MapMedia(HashMap::from([
        ("voice.wav".to_owned(), Arc::from(wav)),
        ("voice.vtt".to_owned(), Arc::from(vtt)),
    ]));

    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "speed-cap",
        "title": "Speed Captions",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "One",
                "duration_ms": 1500,
                "objects": [{
                    "id": "a1",
                    "kind": {
                        "type": "audio",
                        "src": "voice.wav",
                        "autoplay": true,
                        "rate": 2.0,
                        "fade_in_ms": 200,
                        "fade_out_ms": 200,
                        "captions": "voice.vtt"
                    },
                    "frame": { "x": 0, "y": 0, "w": 10, "h": 10 }
                }]
            }]
        }]
    }))
    .expect("course");

    let dir = tempfile::tempdir().expect("tempdir");
    let out = dir.path().join("speed.mp4");
    let opts = Mp4Options {
        width: 160,
        fps: 10,
        slide_tail_ms: 0,
        max_total_ms: 30_000,
        captions: CaptionMode::File,
        replace_captions: false,
    };
    let report = export_mp4(&course, &media, &out, &opts, &mut |_| true).expect("export speed mp4");
    let srt_path = report.caption_file.expect("srt written");
    let cues = parse_srt(&std::fs::read(&srt_path).expect("read srt")).expect("parse srt");
    assert_eq!(cues.len(), 1, "{cues:?}");
    assert_eq!(cues[0].text, "Fast line");
    assert!(
        cues[0].start_ms.abs_diff(500) <= 200 && cues[0].end_ms.abs_diff(1000) <= 200,
        "{:?}",
        cues[0]
    );

    let course_tracks: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "track-cap",
        "title": "Track Captions",
        "language": "en",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "One",
                "duration_ms": 1500,
                "objects": [{
                    "id": "a1",
                    "kind": {
                        "type": "audio",
                        "src": "voice.wav",
                        "autoplay": true,
                        "caption_tracks": [
                            { "language": "en", "name": "English", "src": "voice.vtt" }
                        ]
                    },
                    "frame": { "x": 0, "y": 0, "w": 10, "h": 10 }
                }]
            }]
        }]
    }))
    .expect("course_tracks");

    let out2 = dir.path().join("track.mp4");
    let report2 =
        export_mp4(&course_tracks, &media, &out2, &opts, &mut |_| true).expect("export track mp4");
    assert!(report2.caption_file.is_some(), "{:?}", report2.warnings);
}

#[test]
fn mp4_export_ducks_and_recovers_background_audio() {
    let sine_wav = |ms: u32, amp: f32| -> Vec<u8> {
        const RATE: u32 = 48_000;
        let samples = (RATE * ms / 1000) as usize;
        let data = (samples * 2) as u32;
        let mut buf = Vec::with_capacity(44 + data as usize);
        buf.extend_from_slice(b"RIFF");
        buf.extend_from_slice(&(36 + data).to_le_bytes());
        buf.extend_from_slice(b"WAVEfmt ");
        buf.extend_from_slice(&16u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&RATE.to_le_bytes());
        buf.extend_from_slice(&(RATE * 2).to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());
        buf.extend_from_slice(&16u16.to_le_bytes());
        buf.extend_from_slice(b"data");
        buf.extend_from_slice(&data.to_le_bytes());
        for i in 0..samples {
            let s = ((2.0 * std::f32::consts::PI * 440.0 * i as f32 / RATE as f32).sin() * amp)
                .round() as i16;
            buf.extend_from_slice(&s.to_le_bytes());
        }
        buf
    };
    let vtt = b"WEBVTT\n\n00:00.000 --> 00:00.700\nBurned hello\n".to_vec();
    let duck_media = MapMedia(HashMap::from([
        ("bg.wav".to_owned(), Arc::from(sine_wav(3500, 16000.0))),
        ("voice.wav".to_owned(), Arc::from(constant_wav(800, 0))),
        ("voice.vtt".to_owned(), Arc::from(vtt)),
    ]));

    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "duck-fade",
        "title": "Ducking & Fades",
        "background_audio": {
            "src": "bg.wav",
            "volume": 1.0,
            "loop": true,
            "duck_to": 0.25
        },
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "One",
                "duration_ms": 2800,
                "objects": [{
                    "id": "a1",
                    "kind": {
                        "type": "audio",
                        "src": "voice.wav",
                        "autoplay": false,
                        "fade_in_ms": 200,
                        "fade_out_ms": 200,
                        "captions": "voice.vtt"
                    },
                    "frame": { "x": 0, "y": 0, "w": 10, "h": 10 }
                }],
                "triggers": [
                    { "when": { "event": "timeline_reaches", "ms": 500 }, "action": { "action": "play_media", "object": "a1" } }
                ]
            }]
        }]
    }))
    .expect("course");

    let dir = tempfile::tempdir().expect("tempdir");
    let out_duck = dir.path().join("duck_measure.mp4");
    let opts = Mp4Options {
        width: 160,
        fps: 10,
        slide_tail_ms: 0,
        max_total_ms: 30_000,
        captions: CaptionMode::Burned,
        replace_captions: false,
    };
    let report =
        export_mp4(&course, &duck_media, &out_duck, &opts, &mut |_| true).expect("export duck");
    assert!(report.frames >= 28);
    let pcm = coursecraft_video::VideoFile::decode_audio(&out_duck)
        .expect("decode audio")
        .expect("has audio");
    let rms = |start_ms: usize, end_ms: usize| -> f64 {
        let ch = usize::from(pcm.channels);
        let rate = pcm.sample_rate as usize;
        let a = (start_ms * rate / 1000) * ch;
        let b = ((end_ms * rate / 1000) * ch).min(pcm.samples.len());
        let slice = &pcm.samples[a..b];
        let sum: f64 = slice.iter().map(|&s| (s as f64) * (s as f64)).sum();
        (sum / slice.len().max(1) as f64).sqrt()
    };
    let rms_before = rms(100, 400);
    let rms_during = rms(900, 1200);
    let rms_after = rms(2300, 2700);
    assert!(
        rms_during < rms_before * 0.35 && rms_after > rms_before * 0.85,
        "before={rms_before:.1} during={rms_during:.1} after={rms_after:.1}"
    );
}
