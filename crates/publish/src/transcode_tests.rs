#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use coursecraft_codecs::{MaxSide, OutputQuality, PictureCodec, PictureSettings, Preset};
use coursecraft_course::{Course, MediaScope, Object, PublishSettings, visit_course_media};

use super::*;
use crate::tests::{fake_player, minimal_course, noisy_jpeg};

/// A noisy, opaque 64×64 PNG (large as PNG, small as JPEG).
fn noisy_png() -> Vec<u8> {
    let mut seed: u32 = 0x9e37_79b9;
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64u8 {
        for x in 0..64u8 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 24) as u8;
            rgba.extend_from_slice(&[x.wrapping_mul(4) ^ noise, y.wrapping_mul(4), noise, 255]);
        }
    }
    coursecraft_media::encode_png_rgba(64, 64, &rgba).expect("png")
}

/// One second of a 440 Hz stereo tone as 16-bit 44.1 kHz WAV.
fn tone_wav() -> Vec<u8> {
    let rate: u32 = 44_100;
    let frames = rate as usize;
    let mut data = Vec::with_capacity(frames * 4);
    for i in 0..frames {
        let t = i as f32 / rate as f32;
        let s = ((t * 440.0 * std::f32::consts::TAU).sin() * 12_000.0) as i16;
        data.extend_from_slice(&s.to_le_bytes());
        data.extend_from_slice(&s.to_le_bytes());
    }
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    wav
}

fn object(json: serde_json::Value) -> Object {
    serde_json::from_value(json).expect("object")
}

fn image(id: &str, src: &str) -> Object {
    object(serde_json::json!({
        "id": id,
        "kind": { "type": "image", "src": src, "alt": "" },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 100 }
    }))
}

fn audio(id: &str, src: &str) -> Object {
    object(serde_json::json!({
        "id": id,
        "kind": { "type": "audio", "src": src },
        "frame": { "x": 0, "y": 0, "w": 10, "h": 10 }
    }))
}

fn resource(id: &str, src: &str) -> coursecraft_course::Resource {
    serde_json::from_value(serde_json::json!({
        "id": id,
        "title": id,
        "target": { "kind": "file", "src": src }
    }))
    .expect("resource")
}

fn with_output(course: &mut Course, q: Option<OutputQuality>) {
    course.editor.last_publish = Some(PublishSettings {
        output: q,
        ..PublishSettings::default()
    });
}

type Media = HashMap<String, Arc<[u8]>>;

fn media_of(files: &[(&str, Vec<u8>)]) -> Media {
    files
        .iter()
        .map(|(name, bytes)| ((*name).to_owned(), Arc::from(bytes.clone())))
        .collect()
}

fn build_with(
    course: &Course,
    media: &Media,
    transcoder: Option<&dyn MediaTranscoder>,
) -> Result<Vec<PackageFile>, PublishError> {
    let json = course.to_json().expect("json");
    let resolve = |src: &str| media.get(src).cloned();
    let player = fake_player();
    let input = PackageInput {
        course,
        course_json: &json,
        player_files: &player,
        media: &resolve,
        transcoder,
        progress: None,
        cancel: None,
    };
    build_package(&input)
}

fn file<'f>(files: &'f [PackageFile], path: &str) -> Option<&'f PackageFile> {
    files.iter().find(|f| f.path == path)
}

fn packaged_course(files: &[PackageFile]) -> Course {
    let json = file(files, "course.json").expect("course.json");
    Course::from_json(std::str::from_utf8(&json.bytes).expect("utf8")).expect("course parses")
}

fn high() -> Option<OutputQuality> {
    Some(OutputQuality::preset(Preset::High))
}

#[test]
fn renamed_sources_never_collide() {
    let mut course = minimal_course("Names");
    let objects = &mut course.scenes[0].slides[0].objects;
    objects.push(image("i1", "pics/a.png"));
    objects.push(image("i2", "pics/a.jpg"));
    objects.push(image("i3", "pics/A-cc.jpg"));
    with_output(&mut course, high());
    let media = media_of(&[
        ("pics/a.png", noisy_png()),
        ("pics/a.jpg", noisy_jpeg(100)),
        ("pics/A-cc.jpg", noisy_jpeg(100)),
    ]);
    let files = build_with(&course, &media, None).expect("builds");
    let mut lower: Vec<String> = files.iter().map(|f| f.path.to_ascii_lowercase()).collect();
    let count = lower.len();
    lower.sort();
    lower.dedup();
    assert_eq!(
        lower.len(),
        count,
        "no two package paths differ only in case"
    );
    // a.jpg and A-cc.jpg are taken (case-insensitively), so the PNG becomes a-cc2.jpg.
    assert!(file(&files, "media/pics/a-cc2.jpg").is_some(), "{lower:?}");
    assert!(file(&files, "media/pics/a.png").is_none());
    assert!(file(&files, "media/pics/a.jpg").is_some());
    let packaged = packaged_course(&files);
    let srcs: Vec<String> = packaged.scenes[0].slides[0]
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            coursecraft_course::ObjectKind::Image { src, .. } => Some(src.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(srcs, ["pics/a-cc2.jpg", "pics/a.jpg", "pics/A-cc.jpg"]);
}

#[test]
fn resource_shared_with_picture_keeps_bytes() {
    let mut course = minimal_course("Shared");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "pic.png"));
    course.resources.push(resource("r1", "pic.png"));
    with_output(&mut course, high());
    let png = noisy_png();
    let media = media_of(&[("pic.png", png.clone())]);
    let files = build_with(&course, &media, None).expect("builds");
    assert_eq!(
        file(&files, "media/pic.png")
            .expect("resource kept")
            .bytes
            .as_ref(),
        png.as_slice(),
        "the download keeps its original bytes"
    );
    let jpg = file(&files, "media/pic.jpg").expect("player copy");
    assert!(jpg.bytes.len() < png.len());
    let packaged = packaged_course(&files);
    assert!(matches!(
        &packaged.resources[0].target,
        coursecraft_course::ResourceTarget::File { src } if src == "pic.png"
    ));
    assert!(matches!(
        &packaged.scenes[0].slides[0].objects[0].kind,
        coursecraft_course::ObjectKind::Image { src, .. } if src == "pic.jpg"
    ));
}

#[test]
fn shared_jpeg_with_resource_gets_a_suffix() {
    let mut course = minimal_course("Shared jpeg");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "pic.jpg"));
    course.resources.push(resource("r1", "pic.jpg"));
    with_output(&mut course, high());
    let jpg = noisy_jpeg(100);
    let media = media_of(&[("pic.jpg", jpg.clone())]);
    let files = build_with(&course, &media, None).expect("builds");
    assert_eq!(
        file(&files, "media/pic.jpg").expect("kept").bytes.as_ref(),
        jpg.as_slice()
    );
    assert!(file(&files, "media/pic-cc.jpg").is_some());
}

#[test]
fn course_json_srcs_match_package_files() {
    let mut course = minimal_course("Everything");
    let slide = &mut course.scenes[0].slides[0];
    slide.objects.push(image("i1", "a.png"));
    slide.objects.push(object(serde_json::json!({
        "id": "s1",
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#112233",
                  "fill_style": { "type": "picture", "src": "fill.png" } },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 100 },
        "states": [{ "name": "hover", "src": "state.png" }]
    })));
    slide.objects.push(audio("a1", "voice.wav"));
    course.player.logo = Some("logo.png".into());
    course.background_audio = Some(coursecraft_course::BackgroundAudio {
        src: "music.wav".into(),
        volume: 0.5,
        looping: true,
    });
    course.resources.push(resource("r1", "voice.wav"));
    with_output(&mut course, high());
    let media = media_of(&[
        ("a.png", noisy_png()),
        ("fill.png", noisy_png()),
        ("state.png", noisy_png()),
        ("logo.png", noisy_png()),
        ("voice.wav", tone_wav()),
        ("music.wav", tone_wav()),
    ]);
    let files = build_with(&course, &media, None).expect("builds");
    let packaged = packaged_course(&files);
    let mut checked = 0;
    visit_course_media(&packaged, MediaScope::Publishable, &mut |r| {
        if r.src.is_empty() {
            return;
        }
        let path = format!("media/{}", r.src);
        assert!(file(&files, &path).is_some(), "{path} is not packaged");
        checked += 1;
    });
    assert!(checked >= 7, "{checked}");
    assert!(file(&files, "media/a.jpg").is_some());
    assert!(file(&files, "media/voice.m4a").is_some());
    assert!(file(&files, "media/voice.wav").is_some(), "resource copy");
    assert!(file(&files, "media/music.m4a").is_some());
    assert!(file(&files, "media/music.wav").is_none());
}

#[test]
fn original_preset_is_byte_identical() {
    let mut course = minimal_course("Original");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "a.png"));
    course.scenes[0].slides[0]
        .objects
        .push(audio("a1", "voice.wav"));
    let media = media_of(&[("a.png", noisy_png()), ("voice.wav", tone_wav())]);
    let unset = build_with(&course, &media, None).expect("builds");
    // Before output quality, a course without settings shipped every file as it is.
    let json = course.to_json().expect("json");
    assert_eq!(
        file(&unset, "course.json").expect("json").bytes.as_ref(),
        json.as_bytes()
    );
    for (name, bytes) in &media {
        assert_eq!(
            file(&unset, &format!("media/{name}"))
                .expect("packaged")
                .bytes
                .as_ref(),
            bytes.as_ref()
        );
    }
    with_output(&mut course, Some(OutputQuality::preset(Preset::Original)));
    let original = build_with(&course, &media, None).expect("builds");
    let strip = |files: &[PackageFile]| -> Vec<PackageFile> {
        files
            .iter()
            .filter(|f| f.path != "course.json" && f.path != "imsmanifest.xml")
            .cloned()
            .collect()
    };
    assert_eq!(strip(&unset), strip(&original));
    assert_eq!(
        zip_package(&strip(&unset)).expect("zip"),
        zip_package(&strip(&original)).expect("zip")
    );
}

#[test]
fn undecodable_media_ships_as_is() {
    let mut course = minimal_course("Hostile");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "bad.png"));
    course.scenes[0].slides[0]
        .objects
        .push(audio("a1", "bad.wav"));
    with_output(&mut course, high());
    let png = b"\x89PNG\r\n\x1a\n not really".to_vec();
    let wav = b"RIFF\xff\xff\xff\xffWAVEfmt garbage".to_vec();
    let media = media_of(&[("bad.png", png.clone()), ("bad.wav", wav.clone())]);
    let files = build_with(&course, &media, None).expect("builds");
    assert_eq!(
        file(&files, "media/bad.png").expect("kept").bytes.as_ref(),
        png.as_slice()
    );
    assert_eq!(
        file(&files, "media/bad.wav").expect("kept").bytes.as_ref(),
        wav.as_slice()
    );
    let json = course.to_json().expect("json");
    assert_eq!(
        file(&files, "course.json").expect("json").bytes.as_ref(),
        json.as_bytes(),
        "nothing renamed, so course.json is untouched"
    );
}

#[test]
fn larger_result_keeps_original() {
    let mut course = minimal_course("Larger");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "small.jpg"));
    let q = OutputQuality {
        preset: Preset::Custom,
        pictures: PictureSettings {
            codec: PictureCodec::Png,
            quality: 100,
            max_side: MaxSide::Original,
        },
        ..OutputQuality::default()
    };
    with_output(&mut course, Some(q));
    let jpg = noisy_jpeg(20);
    let media = media_of(&[("small.jpg", jpg.clone())]);
    let files = build_with(&course, &media, None).expect("builds");
    assert_eq!(
        file(&files, "media/small.jpg")
            .expect("kept")
            .bytes
            .as_ref(),
        jpg.as_slice()
    );
    assert!(file(&files, "media/small.png").is_none());

    // A transcoder that returns a larger file is overruled too.
    struct Bloat;
    impl MediaTranscoder for Bloat {
        fn transcode(&self, job: &TranscodeJob<'_>) -> Result<Option<Encoded>, PublishError> {
            Ok(Some(Encoded {
                bytes: vec![0; job.bytes.len() + 1],
                ext: "png",
            }))
        }
    }
    let files = build_with(&course, &media, Some(&Bloat)).expect("builds");
    assert_eq!(
        file(&files, "media/small.jpg")
            .expect("kept")
            .bytes
            .as_ref(),
        jpg.as_slice()
    );
}

#[test]
fn high_preset_shrinks_wav_to_m4a() {
    let mut course = minimal_course("Audio");
    course.scenes[0].slides[0]
        .objects
        .push(audio("a1", "sounds/voice.wav"));
    with_output(&mut course, high());
    let wav = tone_wav();
    let media = media_of(&[("sounds/voice.wav", wav.clone())]);
    let files = build_with(&course, &media, None).expect("builds");
    let m4a = file(&files, "media/sounds/voice.m4a").expect("m4a");
    assert!(m4a.bytes.len() < wav.len() / 4, "{}", m4a.bytes.len());
    assert!(file(&files, "media/sounds/voice.wav").is_none());
    let packaged = packaged_course(&files);
    assert!(matches!(
        &packaged.scenes[0].slides[0].objects[0].kind,
        coursecraft_course::ObjectKind::Audio { src, .. } if src == "sounds/voice.m4a"
    ));

    // The estimate sees the same saving.
    let resolve = |src: &str| media.get(src).cloned();
    let (orig, est) = estimate_package(&course, &resolve, &OutputQuality::preset(Preset::High));
    assert_eq!(orig, wav.len() as u64);
    assert!(est < orig / 4, "{est} of {orig}");
}

#[test]
fn rewrite_only_touches_media_fields_outside_resources() {
    let json = r#"{"title":"a.png","resources":[{"id":"r","title":"x","target":{"kind":"file","src":"a.png"}}],"fonts":[{"src":"a.png"}],"player":{"logo":"a.png"},"scenes":[{"slides":[{"objects":[{"kind":{"type":"video","src":"v.mp4","poster":"a.png","captions":"a.png"}}]}]}]}"#;
    let map: HashMap<String, String> = [("a.png".to_owned(), "a.jpg".to_owned())].into();
    let out: serde_json::Value =
        serde_json::from_str(&rewrite_media_srcs(json, &map).expect("rewrite")).expect("json");
    assert_eq!(out["title"], "a.png");
    assert_eq!(out["resources"][0]["target"]["src"], "a.png");
    assert_eq!(out["fonts"][0]["src"], "a.png");
    assert_eq!(out["player"]["logo"], "a.jpg");
    let kind = &out["scenes"][0]["slides"][0]["objects"][0]["kind"];
    assert_eq!(kind["poster"], "a.jpg");
    assert_eq!(kind["captions"], "a.png");
    assert_eq!(kind["src"], "v.mp4");
    assert!(matches!(
        rewrite_media_srcs("not json", &map),
        Err(PublishError::CourseJson(_))
    ));
}

#[test]
fn cancelled_publish_is_an_error() {
    let mut course = minimal_course("Cancel");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "a.png"));
    with_output(&mut course, high());
    let media = media_of(&[("a.png", noisy_png())]);
    let json = course.to_json().expect("json");
    let resolve = |src: &str| media.get(src).cloned();
    let player = fake_player();
    let cancel = || true;
    let input = PackageInput {
        course: &course,
        course_json: &json,
        player_files: &player,
        media: &resolve,
        transcoder: None,
        progress: None,
        cancel: Some(&cancel),
    };
    assert_eq!(build_package(&input), Err(PublishError::Cancelled));
    let dir = std::env::temp_dir().join(format!("coursecraft-cancel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let out = dir.join("course.zip");
    let result = write_package_file(&input, PackageStandard::Web, &|_| None, &out);
    assert!(matches!(result, Err(PublishError::Cancelled)));
    let left: Vec<_> = std::fs::read_dir(&dir).expect("read").collect();
    assert!(left.is_empty(), "no partial file is left: {left:?}");
    let _ = std::fs::remove_dir_all(&dir);

    // Cancelling half way through a zip.
    let calls = std::cell::Cell::new(0u32);
    let late_cancel = || {
        calls.set(calls.get() + 1);
        calls.get() > 2
    };
    let files = build_with(&course, &media, None).expect("builds");
    let result = zip_package_to_with_progress(
        &files,
        std::io::Cursor::new(Vec::new()),
        &|_| {},
        &late_cancel,
    );
    assert_eq!(result, Err(PublishError::Cancelled));
}

#[test]
fn progress_reports_monotonic_fraction_to_done() {
    let mut course = minimal_course("Progress");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "a.png"));
    course.scenes[0].slides[0]
        .objects
        .push(audio("a1", "voice.wav"));
    with_output(&mut course, high());
    let media = media_of(&[("a.png", noisy_png()), ("voice.wav", tone_wav())]);
    let json = course.to_json().expect("json");
    let resolve = |src: &str| media.get(src).cloned();
    let player = fake_player();
    let reports: RefCell<Vec<PublishProgress>> = RefCell::new(Vec::new());
    let progress = |p: &PublishProgress| reports.borrow_mut().push(p.clone());
    let input = PackageInput {
        course: &course,
        course_json: &json,
        player_files: &player,
        media: &resolve,
        transcoder: None,
        progress: Some(&progress),
        cancel: None,
    };
    let mut out = std::io::Cursor::new(Vec::new());
    let files = write_package_to(&input, PackageStandard::Web, &|_| None, &mut out).expect("ok");
    assert!(out.get_ref().starts_with(b"PK"));
    let reports = reports.into_inner();
    let mut last = 0.0f32;
    for r in &reports {
        assert!(r.fraction >= last, "{reports:?}");
        assert!((0.0..=1.0).contains(&r.fraction));
        assert!(r.done_files <= r.total_files || r.total_files == 0, "{r:?}");
        last = r.fraction;
    }
    let done = reports.last().expect("reports");
    assert_eq!(done.phase, PublishPhase::Done);
    assert!((done.fraction - 1.0).abs() < f32::EPSILON);
    assert_eq!(done.total_files, files.len());
    for phase in [
        PublishPhase::Collecting,
        PublishPhase::Transcoding,
        PublishPhase::Writing,
    ] {
        assert!(reports.iter().any(|r| r.phase == phase), "{phase:?}");
    }
    assert!(
        reports
            .iter()
            .any(|r| r.phase == PublishPhase::Transcoding
                && r.current.as_deref() == Some("voice.wav"))
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn cached_transcoder_second_publish_hits_cache() {
    let dir = std::env::temp_dir().join(format!("coursecraft-tcache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut course = minimal_course("Cache");
    course.scenes[0].slides[0]
        .objects
        .push(image("i1", "a.png"));
    course.scenes[0].slides[0]
        .objects
        .push(audio("a1", "voice.wav"));
    course.scenes[0].slides[0]
        .objects
        .push(image("i2", "bad.png"));
    with_output(&mut course, high());
    let media = media_of(&[
        ("a.png", noisy_png()),
        ("voice.wav", tone_wav()),
        ("bad.png", b"garbage".to_vec()),
    ]);
    let cached = CachedTranscoder::new(&dir);
    let first = build_with(&course, &media, Some(&cached)).expect("first");
    assert_eq!((cached.hits(), cached.misses()), (0, 3));
    let second = build_with(&course, &media, Some(&cached)).expect("second");
    assert_eq!(
        (cached.hits(), cached.misses()),
        (3, 3),
        "nothing re-encoded"
    );
    assert_eq!(first, second);
    assert!(file(&second, "media/voice.m4a").is_some());
    // No temporary file is left in the cache.
    for entry in std::fs::read_dir(&dir).expect("cache") {
        let name = entry.expect("entry").file_name();
        assert!(
            !name.to_string_lossy().contains(".tmp-"),
            "{}",
            name.to_string_lossy()
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rename_inside_web_folder_terminates_and_ships_original() {
    // Every candidate refused: a bounded search that gives up.
    assert_eq!(transcode::unique_name("a/b.png", "jpg", |_| false), None);
    let mut tries = 0;
    let _ = transcode::unique_name("b.png", "jpg", |_| {
        tries += 1;
        false
    });
    assert_eq!(tries, transcode::MAX_RENAME_ATTEMPTS);

    // A picture inside a web object's folder is never re-encoded or renamed.
    let mut course = minimal_course("Web");
    let slide = &mut course.scenes[0].slides[0];
    slide.objects.push(object(serde_json::json!({
        "id": "w1",
        "kind": {
            "type": "web",
            "source": { "type": "folder", "path": "web/site", "entry": "index.html" }
        },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 100 }
    })));
    slide.objects.push(image("i1", "web/site/pic.png"));
    with_output(&mut course, high());
    let png = noisy_png();
    let media = media_of(&[("web/site/pic.png", png.clone())]);
    let json = course.to_json().expect("json");
    let resolve = |src: &str| media.get(src).cloned();
    let player = fake_player();
    let input = PackageInput {
        course: &course,
        course_json: &json,
        player_files: &player,
        media: &resolve,
        transcoder: None,
        progress: None,
        cancel: None,
    };
    let folder = |path: &str| {
        (path == "web/site").then(|| {
            vec![(
                "web/site/index.html".to_owned(),
                Arc::from(b"<html></html>".as_slice()),
            )]
        })
    };
    let files =
        build_package_standard_with_folders(&input, PackageStandard::Web, &folder).expect("builds");
    assert_eq!(
        file(&files, "media/web/site/pic.png")
            .expect("original")
            .bytes
            .as_ref(),
        png.as_slice()
    );
    assert!(!files.iter().any(|f| f.path.ends_with(".jpg")));
    assert_eq!(
        file(&files, "course.json").expect("json").bytes.as_ref(),
        json.as_bytes()
    );
}
