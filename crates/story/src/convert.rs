//! The import pipeline: package → project part → media library → scenes and
//! slides → course JSON → validated [`Course`].

use std::collections::{HashMap, HashSet};

use coursecraft_course::SCHEMA_VERSION;
use craft_opc::{Oversized, Package};
use craft_xml::El;
use serde_json::{Map, Value, json};

use crate::color::{Palette, resolve, to_hex};
use crate::hash::{md5_hex, sha256_hex};
use crate::objects::{self, SlideCx};
use crate::text::{self, Fonts};
use crate::triggers::{self, SlideInfo};
use crate::xml::{first_child, guid, iso_duration_ms, ms, parse};
use crate::{ImportReport, Imported, Limits, NoteKind, StoryError, repair};

/// One media library entry (`story.xml › mediaLst`).
struct MediaDef {
    bytes: Option<u64>,
    hash: Option<String>,
}

/// A project variable.
struct Var {
    /// The CourseCraft name: a user variable's sanitised name, or the CourseCraft
    /// built-in a built-in maps to.
    name: Option<String>,
    /// The name as the source project spells it.
    source_name: String,
    kind: String,
    user: bool,
}

/// Import-wide state shared by every slide.
pub(crate) struct Ctx<'p> {
    pkg: &'p Package,
    pub(crate) limits: Limits,
    pub(crate) report: ImportReport,
    vars: HashMap<String, Var>,
    slides: HashMap<String, String>,
    library: HashMap<String, MediaDef>,
    /// Content hash (MD5 or SHA-256 hex) → media part name. Built on first use.
    by_hash: Option<HashMap<String, String>>,
    by_size: HashMap<u64, Vec<String>>,
    /// Media part name → path under `media/` in the project.
    copied: HashMap<String, String>,
    used_names: HashSet<String>,
    pub(crate) media: Vec<(String, Vec<u8>)>,
}

impl<'p> Ctx<'p> {
    /// The CourseCraft name of a variable usable in conditions and events.
    pub(crate) fn variable_name(&self, g: &str) -> Option<String> {
        self.vars.get(g).and_then(|v| v.name.clone())
    }

    /// The name of an author-made variable (built-ins are read-only).
    pub(crate) fn user_variable_name(&self, g: &str) -> Option<String> {
        self.vars
            .get(g)
            .filter(|v| v.user)
            .and_then(|v| v.name.clone())
    }

    /// `bool`, `num` or `text`.
    pub(crate) fn variable_kind(&self, g: &str) -> Option<&str> {
        self.vars.get(g).map(|v| v.kind.as_str())
    }

    /// A variable named in the source by its display name instead of its GUID.
    pub(crate) fn variable_by_name(&self, source_name: &str) -> Option<String> {
        self.vars
            .values()
            .find(|v| v.source_name == source_name)
            .and_then(|v| v.name.clone())
    }

    pub(crate) fn slide_id(&self, g: &str) -> Option<String> {
        self.slides.get(g).cloned()
    }

    fn hash_index(&mut self) -> &HashMap<String, String> {
        let pkg = self.pkg;
        let by_size = &mut self.by_size;
        self.by_hash.get_or_insert_with(|| {
            let mut map = HashMap::new();
            for name in pkg.names() {
                if !name.to_ascii_lowercase().starts_with("story/media/") {
                    continue;
                }
                let Some(bytes) = pkg.get(name) else { continue };
                map.insert(md5_hex(bytes), name.to_string());
                map.insert(sha256_hex(bytes), name.to_string());
                by_size
                    .entry(bytes.len() as u64)
                    .or_default()
                    .push(name.to_string());
            }
            map
        })
    }

    /// The project path of the file an object's `assetG` names, copying it into the
    /// project on first use. `None` (with a note) when it cannot be found or used.
    pub(crate) fn media_for(
        &mut self,
        asset: Option<&str>,
        slide: usize,
        what: &str,
    ) -> Option<String> {
        let Some(def) = asset.and_then(|g| self.library.get(g)) else {
            self.report.note(
                Some(slide),
                NoteKind::Media,
                format!("{what} without a media entry"),
            );
            return None;
        };
        let hash = def.hash.clone();
        let size = def.bytes;
        let found = hash.and_then(|h| self.hash_index().get(&h).cloned());
        let part = found.or_else(|| {
            self.hash_index();
            size.and_then(|s| self.by_size.get(&s))
                .filter(|parts| parts.len() == 1)
                .and_then(|parts| parts.first().cloned())
        });
        let Some(part) = part else {
            self.report.note(
                Some(slide),
                NoteKind::Media,
                format!("{what} file not found"),
            );
            return None;
        };
        if let Some(path) = self.copied.get(&part) {
            return Some(path.clone());
        }
        let bytes = self.pkg.get(&part)?;
        if coursecraft_media::is_metafile(bytes) {
            return self.metafile_media(part, slide, what);
        }
        let bytes = bytes.to_vec();
        let Some(ext) = sniff(&bytes) else {
            self.report.note(
                Some(slide),
                NoteKind::Media,
                format!("{what} in an unsupported format"),
            );
            return None;
        };
        let path = self.unique_name(&part, ext);
        self.copied.insert(part, path.clone());
        self.media.push((path.clone(), bytes));
        Some(path)
    }

    /// EMF or WMF clip art, stored as an SVG that keeps its vectors.
    fn metafile_media(&mut self, part: String, slide: usize, what: &str) -> Option<String> {
        let bytes = self.pkg.get(&part)?;
        let converted =
            match coursecraft_media::metafile_to_svg(bytes, &coursecraft_media::BundledFonts) {
                Ok(c) => c,
                Err(e) => {
                    self.report.note(
                        Some(slide),
                        NoteKind::Media,
                        format!("{what} (EMF/WMF) could not be converted: {e}"),
                    );
                    return None;
                }
            };
        let mut lost = Vec::new();
        if converted.skipped_records > 0 {
            lost.push("records the reader does not play");
        }
        if converted.missing_glyphs > 0 {
            lost.push("characters no font draws");
        }
        if !lost.is_empty() {
            self.report.note(
                Some(slide),
                NoteKind::Media,
                format!("{what} (EMF/WMF) imported without {}", lost.join(" and ")),
            );
        }
        let path = self.unique_name(&part, "svg");
        self.copied.insert(part, path.clone());
        self.media.push((path.clone(), converted.svg));
        Some(path)
    }

    fn unique_name(&mut self, part: &str, ext: &str) -> String {
        let stem: String = part
            .rsplit('/')
            .next()
            .unwrap_or("media")
            .split('.')
            .next()
            .unwrap_or("media")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(60)
            .collect();
        let stem = if stem.is_empty() {
            "media".to_string()
        } else {
            stem
        };
        let mut name = format!("{stem}.{ext}");
        let mut n = 1u32;
        while !self.used_names.insert(name.clone()) {
            n = n.saturating_add(1);
            name = format!("{stem}-{n}.{ext}");
        }
        name
    }
}

/// File type from magic bytes; the stored extension is often wrong.
fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else if b.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("jpg")
    } else if b.starts_with(b"GIF8") {
        Some("gif")
    } else if b.get(8..12) == Some(b"WEBP") && b.starts_with(b"RIFF") {
        Some("webp")
    } else if b.starts_with(b"ID3")
        || b.starts_with(&[0xff, 0xfb])
        || b.starts_with(&[0xff, 0xf3])
        || b.starts_with(&[0xff, 0xf2])
    {
        Some("mp3")
    } else if b.get(4..8) == Some(b"ftyp") {
        Some("mp4")
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WAVE") {
        Some("wav")
    } else if b.starts_with(b"WEBVTT") || b.starts_with(b"\xef\xbb\xbfWEBVTT") {
        Some("vtt")
    } else {
        None
    }
}

fn xml_part(pkg: &Package, part: &str) -> Result<Option<El>, StoryError> {
    match pkg.get(part) {
        None => Ok(None),
        Some(bytes) => parse(bytes).map(Some).map_err(|message| StoryError::Xml {
            part: part.to_string(),
            message,
        }),
    }
}

/// An optional part: unreadable is the same as absent.
fn soft_part(pkg: &Package, part: &str) -> Option<El> {
    pkg.get(part).and_then(|b| parse(b).ok())
}

/// Open the package with the importer's limits.
pub(crate) fn open_package(bytes: &[u8], limits: Limits) -> Result<Package, StoryError> {
    let opc = craft_opc::Limits {
        max_entries: limits.max_entries,
        max_part: limits.max_part_bytes,
        max_total: limits.max_total_bytes,
        max_work: limits.max_total_bytes,
        oversized: Oversized::Skip,
    };
    Package::open(bytes, &opc).map_err(|e| StoryError::Package(e.to_string()))
}

/// The main project part, as the package relationships name it.
pub(crate) fn main_part(pkg: &Package) -> String {
    pkg.rels("")
        .list
        .iter()
        .find(|r| r.kind() == "main" && !r.external)
        .map_or_else(|| "story/story.xml".to_string(), |r| r.target.clone())
}

pub(crate) fn run(
    bytes: &[u8],
    fallback_title: &str,
    limits: Limits,
) -> Result<Imported, StoryError> {
    let pkg = open_package(bytes, limits)?;
    let main = main_part(&pkg);
    let story = xml_part(&pkg, &main)?.ok_or(StoryError::MissingProject)?;

    let mut cx = Ctx {
        pkg: &pkg,
        limits,
        report: ImportReport::default(),
        vars: HashMap::new(),
        slides: HashMap::new(),
        library: HashMap::new(),
        by_hash: None,
        by_size: HashMap::new(),
        copied: HashMap::new(),
        used_names: HashSet::new(),
        media: Vec::new(),
    };
    cx.report.app_version = soft_part(&pkg, "docProps/app.xml")
        .and_then(|a| a.child_text("AppVersion").map(|v| v.trim().to_string()))
        .filter(|v| !v.is_empty());

    let title = project_title(&pkg).unwrap_or_else(|| fallback_title.to_string());
    let size = slide_size(&story);
    let variables = read_variables(&mut cx, &story);
    read_library(&mut cx, &story);
    let masters = Masters::read(&pkg, &main);

    let story_rels = pkg.rels(&main);
    let mut planned: Vec<(usize, String, El)> = Vec::new();
    let mut scenes: Vec<(String, String)> = Vec::new();
    for (si, scene) in story
        .child("sceneLst")
        .map(|l| l.children("scene").collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .enumerate()
    {
        let name = scene.attr("name").unwrap_or_default();
        let scene_title = if name.trim().is_empty() {
            format!("Scene {}", si.saturating_add(1))
        } else {
            name.chars().take(200).collect()
        };
        scenes.push((format!("scene{}", si.saturating_add(1)), scene_title));
        for sld in scene
            .child("sldIdLst")
            .into_iter()
            .flat_map(|l| l.children("sldId"))
        {
            let rid = sld.text();
            let Some(part) = story_rels.target(rid.trim()) else {
                continue;
            };
            let Some(root) = xml_part(&pkg, part)? else {
                continue;
            };
            if planned.len() >= limits.max_slides {
                return Err(StoryError::TooManySlides(planned.len().saturating_add(1)));
            }
            let id = format!("slide{}", planned.len().saturating_add(1));
            if let Some(g) = guid(&root, "g") {
                cx.slides.insert(g.to_string(), id);
            }
            planned.push((si, part.to_string(), root));
        }
    }
    if planned.is_empty() {
        return Err(StoryError::NoSlides);
    }
    note_banks(&mut cx, &story);

    let scale = text::size_scale(planned.iter().map(|(_, _, root)| root)).unwrap_or(1.0);
    let mut scene_slides: Vec<Vec<Value>> = vec![Vec::new(); scenes.len()];
    let mut master_list: Vec<Value> = Vec::new();
    // Layout index → the CourseCraft master made from it (`None` when every object
    // plays) and the objects copied onto each slide.
    let mut master_for: HashMap<usize, (Option<String>, Vec<Value>)> = HashMap::new();
    for (n, (si, _part, root)) in planned.iter().enumerate() {
        let id = format!("slide{}", n.saturating_add(1));
        let layout = guid(root, "layoutG");
        let (palette, fonts, background) = masters.for_layout(layout);
        let fonts = Fonts {
            scale,
            ..fonts.clone()
        };
        let slide = convert_slide(
            &mut cx,
            root,
            masters.parts(layout).map(|(_, m, l)| (m, l)),
            n.saturating_add(1),
            &id,
            palette,
            &fonts,
        );
        let mut slide = with_background(slide, background);
        if let Some((li, master, layout_el)) = masters.parts(layout) {
            let (mid, per_slide) = master_for.entry(li).or_insert_with(|| {
                let mid = format!("master{}", master_list.len().saturating_add(1));
                let parts = convert_master(
                    &mut cx,
                    (master, layout_el),
                    n.saturating_add(1),
                    &mid,
                    palette,
                    &fonts,
                    background,
                );
                let mid = parts.master.map(|m| {
                    master_list.push(m);
                    mid
                });
                (mid, parts.per_slide)
            });
            if let Value::Object(s) = &mut slide {
                if let Some(mid) = mid {
                    s.insert("master".into(), json!(mid));
                }
                if !per_slide.is_empty()
                    && let Some(Value::Array(objs)) = s.get_mut("objects")
                {
                    objs.splice(0..0, per_slide.iter().cloned());
                }
            }
        }
        if let Some(list) = scene_slides.get_mut(*si) {
            list.push(slide);
        }
    }

    let scenes_json: Vec<Value> = scenes
        .into_iter()
        .zip(scene_slides)
        .filter(|(_, slides)| !slides.is_empty())
        .map(|((id, title), slides)| json!({ "id": id, "title": title, "slides": slides }))
        .collect();
    cx.report.scenes = scenes_json.len();
    cx.report.slides = planned.len();
    cx.report.media = cx.media.len();

    let mut course = json!({
        "schema_version": SCHEMA_VERSION,
        "id": "imported-story",
        "title": title,
        "slide_size": { "w": size.0, "h": size.1 },
        "variables": variables,
        "scenes": scenes_json,
    });
    if !master_list.is_empty()
        && let Value::Object(c) = &mut course
    {
        c.insert("masters".into(), Value::Array(master_list));
    }
    let mut report = std::mem::take(&mut cx.report);
    let media = std::mem::take(&mut cx.media);
    let course = repair::validated(course, &mut report).map_err(StoryError::Build)?;
    Ok(Imported {
        course,
        media,
        report,
    })
}

fn project_title(pkg: &Package) -> Option<String> {
    let rel = pkg
        .rels("")
        .list
        .into_iter()
        .find(|r| r.ty.ends_with("core-properties"))?;
    let core = soft_part(pkg, &rel.target)?;
    let t = core.child_text("title")?.trim().to_string();
    (!t.is_empty()).then(|| t.chars().take(200).collect())
}

/// Slide size in pixels from project setting 15, kept within the model's limits.
fn slide_size(story: &El) -> (u32, u32) {
    let sz = story
        .child("propLst")
        .and_then(|l| l.children("prop").find(|p| p.attr("id") == Some("15")))
        .and_then(|p| p.child("sz"));
    let get = |k: &str| sz.and_then(|s| s.attr_u32(k)).filter(|v| *v > 0);
    match (get("w"), get("h")) {
        (Some(w), Some(h)) => (w.clamp(64, 8192), h.clamp(64, 8192)),
        _ => (720, 540),
    }
}

/// Built-ins CourseCraft has an equivalent for.
fn builtin_equivalent(name: &str) -> Option<&'static str> {
    Some(match name {
        "Project.Progress" | "Menu.Progress" => "Course.Progress",
        "Project.SlideNumber" | "Menu.SlideNumber" => "Course.SlideNumber",
        "Project.TotalSlides" | "Menu.TotalSlides" => "Course.TotalSlides",
        "Scene.SlideNumber" => "Scene.SlideNumber",
        "Project.SceneNumber" => "Scene.Number",
        "Slide.ElapsedTime" => "Slide.ElapsedMs",
        n if n.ends_with(".ScorePoints") => "Course.ScorePoints",
        n if n.ends_with(".ScorePercent") => "Course.ScorePercent",
        _ => return None,
    })
}

fn sanitize_name(name: &str, used: &mut HashSet<String>) -> String {
    let mut base: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(120)
        .collect();
    if base.is_empty() || coursecraft_course::builtin_variable_kind(&base).is_some() {
        base = format!("var_{base}");
    }
    let mut name = base.clone();
    let mut n = 1u32;
    while !used.insert(name.clone()) {
        n = n.saturating_add(1);
        name = format!("{base}_{n}");
    }
    name
}

fn read_variables(cx: &mut Ctx<'_>, story: &El) -> Vec<Value> {
    let mut out = Vec::new();
    let mut used = HashSet::new();
    for v in story
        .child("varLst")
        .into_iter()
        .flat_map(|l| l.children("var"))
        .take(5_000)
    {
        let Some(g) = guid(v, "g") else { continue };
        let kind = v.attr("dataType").unwrap_or("text").to_string();
        let raw = v.attr("name").unwrap_or_default();
        let user = v.attr("type") == Some("user");
        let name = if user {
            let name = sanitize_name(raw, &mut used);
            let val = v.attr("val").unwrap_or_default();
            let value = match kind.as_str() {
                "bool" => json!(matches!(val, "true" | "True")),
                "num" => json!(
                    val.trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|f| f.is_finite())
                        .unwrap_or(0.0)
                ),
                _ => json!(val.chars().take(10_000).collect::<String>()),
            };
            out.push(json!({ "name": name, "value": value }));
            Some(name)
        } else {
            builtin_equivalent(raw).map(str::to_string)
        };
        cx.vars.insert(
            g.to_string(),
            Var {
                name,
                source_name: raw.to_string(),
                kind,
                user,
            },
        );
    }
    out
}

fn read_library(cx: &mut Ctx<'_>, story: &El) {
    let lists = story.child("mediaLst").into_iter().flat_map(|l| {
        // Saved as `mediaLst › mediaLst › entries`; accept entries one level up too.
        l.elements().flat_map(|c| {
            if c.name == "mediaLst" {
                c.elements().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
    });
    for m in lists.take(50_000) {
        let (Some(g), Some(_)) = (guid(m, "g"), m.attr("type")) else {
            continue;
        };
        let hash = m
            .child("checksum")
            .or(m.child("md5Checksum"))
            .and_then(|c| c.child_text("stream"))
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty());
        let bytes = m.attr("bytes").and_then(|b| b.parse().ok());
        cx.library.insert(g.to_string(), MediaDef { bytes, hash });
    }
}

fn note_banks(cx: &mut Ctx<'_>, story: &El) {
    let banks = story.child("quizMgr").and_then(|q| q.child("bankLst"));
    for bank in banks.into_iter().flat_map(|b| b.children("scene")) {
        let n = bank
            .child("sldIdLst")
            .map_or(0, |l| l.children("sldId").count());
        if n == 0 {
            continue;
        }
        cx.report.note(
            None,
            NoteKind::Bank,
            format!("question bank with {n} questions"),
        );
    }
}

/// Masters' colours, fonts and backgrounds, found from each layout's GUID.
struct Masters {
    list: Vec<(Palette, Fonts, Option<String>)>,
    /// Layout GUID → (master index, the layout's own background colour, layout index).
    by_layout: HashMap<String, (usize, Option<String>, usize)>,
    fallback: (Palette, Fonts, Option<String>),
    /// The masters' and layouts' parts, for their own objects.
    master_parts: Vec<El>,
    layout_parts: Vec<El>,
}

/// A part's solid background colour (`bg › solidFill`), as `#RRGGBB`.
fn bg_color(root: &El, palette: &Palette) -> Option<String> {
    root.child("bg")
        .and_then(|b| b.child("solidFill"))
        .and_then(|f| resolve(f, palette))
        .map(to_hex)
}

/// Give a slide the background its layout or master paints when it has none of its own.
fn with_background(mut slide: Value, background: Option<&str>) -> Value {
    if let (Some(bg), Some(s)) = (background, slide.as_object_mut())
        && !s.contains_key("background")
    {
        s.insert("background".into(), json!(bg));
    }
    slide
}

impl Masters {
    fn read(pkg: &Package, story_part: &str) -> Self {
        let mut list = Vec::new();
        let mut by_layout = HashMap::new();
        let mut master_parts = Vec::new();
        let mut layout_parts = Vec::new();
        let theme = pkg
            .rels(story_part)
            .list
            .into_iter()
            .find(|r| r.kind() == "theme");
        if let Some(theme) = theme {
            for (i, rel) in pkg
                .rels(&theme.target)
                .list
                .iter()
                .filter(|r| r.kind() == "slideMaster")
                .take(200)
                .enumerate()
            {
                let Some(master) = soft_part(pkg, &rel.target) else {
                    continue;
                };
                let palette = Palette::from_master(&master);
                let bg = bg_color(&master, &palette);
                list.push((palette, Fonts::from_master(&master), bg));
                master_parts.push(master);
                let idx = list.len().saturating_sub(1);
                let _ = i;
                for lrel in pkg
                    .rels(&rel.target)
                    .list
                    .iter()
                    .filter(|r| r.kind() == "slideLayout")
                    .take(500)
                {
                    if let Some(layout) = soft_part(pkg, &lrel.target) {
                        let bg = list.get(idx).and_then(|m| bg_color(&layout, &m.0));
                        let li = layout_parts.len();
                        // Slides name their layout by its `internalG`, or by `g`
                        // where the layout carries no `internalG`.
                        for key in ["internalG", "g"] {
                            if let Some(g) = guid(&layout, key) {
                                by_layout
                                    .entry(g.to_string())
                                    .or_insert((idx, bg.clone(), li));
                            }
                        }
                        layout_parts.push(layout);
                    }
                }
            }
        }
        let fallback = list.first().cloned().unwrap_or_default();
        Self {
            list,
            by_layout,
            fallback,
            master_parts,
            layout_parts,
        }
    }

    /// The palette, fonts and inherited background (the layout's, else the
    /// master's) for a slide on `layout`.
    fn for_layout(&self, layout: Option<&str>) -> (&Palette, &Fonts, Option<&str>) {
        let found = layout.and_then(|g| self.by_layout.get(g));
        let entry = found
            .and_then(|(i, _, _)| self.list.get(*i))
            .unwrap_or(&self.fallback);
        let bg = found
            .and_then(|(_, bg, _)| bg.as_deref())
            .or(entry.2.as_deref());
        (&entry.0, &entry.1, bg)
    }

    /// The layout index and the master and layout parts for a slide on `layout`.
    fn parts(&self, layout: Option<&str>) -> Option<(usize, &El, &El)> {
        let (mi, _, li) = layout.and_then(|g| self.by_layout.get(g))?;
        Some((
            *li,
            self.master_parts.get(*mi)?,
            self.layout_parts.get(*li)?,
        ))
    }
}

fn transition(root: &El) -> Option<Value> {
    let t = root.child("trans")?;
    let kind = first_child(t)?;
    let dur = t
        .attr("dur")
        .or(kind.attr("dur"))
        .and_then(iso_duration_ms)
        .unwrap_or(500)
        .clamp(100, 10_000);
    let from = match kind.attr("dir") {
        Some("l") => "left",
        Some("r") => "right",
        Some("t" | "up") => "top",
        Some("d" | "down" | "b") => "bottom",
        _ => "right",
    };
    let mut v = match kind.name.as_str() {
        "none" => return None,
        "fade" if kind.attr("type") == Some("thruBlack") => json!({ "type": "fade_black" }),
        "push" => json!({ "type": "push", "from": from }),
        "cover" => json!({ "type": "cover", "from": from }),
        "uncover" => json!({ "type": "uncover", "from": from }),
        "wipe" => json!({ "type": "wipe", "from": from }),
        "zoom" => json!({ "type": "zoom" }),
        "dissolve" => json!({ "type": "dissolve" }),
        _ => json!({ "type": "fade" }),
    };
    if let Value::Object(m) = &mut v {
        m.insert("duration_ms".into(), json!(dur));
    }
    Some(v)
}

fn duration(el: &El) -> u32 {
    el.child("tmProps")
        .and_then(|t| ms(t, "min"))
        .unwrap_or(5_000)
        .clamp(100, 3_600_000)
}

fn convert_slide<'a>(
    cx: &mut Ctx<'_>,
    root: &'a El,
    parts: Option<(&'a El, &'a El)>,
    slide_no: usize,
    id: &str,
    palette: &'a Palette,
    fonts: &'a Fonts,
) -> Value {
    let mut scx = SlideCx::new(slide_no, palette, fonts);
    if let Some((_, layout)) = parts {
        for ph in layout
            .child("shapeLst")
            .into_iter()
            .flat_map(|l| l.children("ph"))
        {
            if let Some(g) = guid(ph, "g") {
                scx.placeholders.insert(g, ph);
            }
        }
    }
    if root.name == "bankSld" {
        cx.report.note(
            Some(slide_no),
            NoteKind::Bank,
            "slide that draws from a question bank",
        );
    }
    let mut base = objects::surface(cx, &mut scx, root.child("shapeLst"), None);
    let layer_els: Vec<&El> = root
        .child("sldLayerLst")
        .map(|l| l.elements().take(200).collect())
        .unwrap_or_default();
    let mut layer_ids = Vec::new();
    for l in &layer_els {
        layer_ids.push(scx.new_id("layer", guid(l, "g")));
    }
    let mut layer_objects: Vec<Vec<Value>> = Vec::new();
    for (i, l) in layer_els.iter().enumerate() {
        layer_objects.push(objects::surface(cx, &mut scx, l.child("shapeLst"), Some(i)));
        for trig in l
            .child("trigLst")
            .into_iter()
            .flat_map(|t| t.children("trig"))
        {
            scx.triggers.push(objects::PendingTrigger {
                layer: Some(i),
                owner: None,
                trig,
            });
        }
    }
    // The master's and the layout's own triggers run on every slide made from the
    // layout, before the slide's own.
    let inherited: Vec<objects::PendingTrigger<'a>> = parts
        .into_iter()
        .flat_map(|(m, l)| [m, l])
        .flat_map(|e| e.child("trigLst"))
        .flat_map(|t| t.children("trig"))
        .map(|trig| objects::PendingTrigger {
            layer: None,
            owner: None,
            trig,
        })
        .collect();
    scx.triggers.splice(0..0, inherited);
    for trig in root
        .child("trigLst")
        .into_iter()
        .flat_map(|t| t.children("trig"))
    {
        scx.triggers.push(objects::PendingTrigger {
            layer: None,
            owner: None,
            trig,
        });
    }
    {
        let mut surfaces: Vec<&mut Vec<Value>> = vec![&mut base];
        surfaces.extend(layer_objects.iter_mut());
        objects::attach_paths(cx, &mut scx, &mut surfaces);
    }

    let question = question(cx, &scx, root, &base);
    let info = SlideInfo {
        layer_ids: &layer_ids,
        has_question: question.is_some(),
    };
    let pending = std::mem::take(&mut scx.triggers);
    let mut base_triggers = Vec::new();
    let mut layer_triggers: Vec<Vec<Value>> = vec![Vec::new(); layer_els.len()];
    for p in &pending {
        let Some(t) = triggers::convert(cx, &scx, &info, p) else {
            continue;
        };
        match p.layer.and_then(|i| layer_triggers.get_mut(i)) {
            Some(list) => list.push(t),
            None => base_triggers.push(t),
        }
    }

    let mut s = Map::new();
    s.insert("id".into(), json!(id));
    let name = root.attr("name").unwrap_or_default().trim();
    let title = if name.is_empty() {
        format!("Slide {slide_no}")
    } else {
        name.chars().take(200).collect()
    };
    s.insert("title".into(), json!(title));
    s.insert("duration_ms".into(), json!(duration(root)));
    if let Some(bg) = root
        .child("bg")
        .and_then(|b| b.child("solidFill"))
        .and_then(|f| resolve(f, palette))
    {
        s.insert("background".into(), json!(to_hex(bg)));
    }
    s.insert("objects".into(), Value::Array(base));
    let layers: Vec<Value> = layer_els
        .iter()
        .zip(layer_ids.iter())
        .zip(layer_objects.into_iter().zip(layer_triggers))
        .map(|((l, lid), (objs, trigs))| layer_json(l, lid, objs, trigs))
        .collect();
    if !layers.is_empty() {
        s.insert("layers".into(), Value::Array(layers));
    }
    let used_groups: HashSet<String> = s
        .get("objects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|o| o.get("group").and_then(Value::as_str).map(str::to_string))
        .collect();
    let groups: Vec<Value> = std::mem::take(&mut scx.groups)
        .into_iter()
        .filter(|g| {
            g.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| used_groups.contains(id))
        })
        .collect();
    if !groups.is_empty() {
        s.insert("groups".into(), Value::Array(groups));
    }
    if !base_triggers.is_empty() {
        s.insert("triggers".into(), Value::Array(base_triggers));
    }
    if let Some(q) = question {
        s.insert("question".into(), q);
    }
    if let Some(t) = transition(root) {
        s.insert("transition".into(), t);
    }
    if let Some(note) = root.child("note") {
        let notes = text::plain_notes(note);
        if !notes.is_empty() {
            s.insert("notes".into(), json!(notes));
        }
    }
    Value::Object(s)
}

/// What a Story master and one of its layouts draw on every slide made from that
/// layout: the master's objects under the layout's (the published player shows both,
/// whatever `showMasterSp` says).
#[derive(Default)]
struct MasterParts {
    /// The CourseCraft master holding the objects that never change, when any.
    master: Option<Value>,
    /// Objects that animate, wait on the timeline, change state or play media. A
    /// master has no play-time behaviour, so these are copied onto each slide's base
    /// layer instead, under the slide's own objects.
    per_slide: Vec<Value>,
}

/// Whether a converted object does anything at play time.
fn plays(o: &Value) -> bool {
    let media = o
        .get("kind")
        .and_then(|k| k.get("type"))
        .and_then(Value::as_str)
        .is_some_and(|t| matches!(t, "audio" | "video" | "lottie"));
    let starts_late = o
        .get("timing")
        .is_some_and(|t| t.get("start_ms").is_some() || t.get("end_ms").is_some());
    media
        || starts_late
        || ["entrance", "exit", "emphasis", "motion_paths", "states"]
            .iter()
            .any(|k| o.get(*k).is_some())
}

fn convert_master(
    cx: &mut Ctx<'_>,
    (master, layout): (&El, &El),
    slide_no: usize,
    id: &str,
    palette: &Palette,
    fonts: &Fonts,
    background: Option<&str>,
) -> MasterParts {
    let mut scx = SlideCx::new(slide_no, palette, fonts);
    scx.in_master = true;
    let mut objs = objects::surface(cx, &mut scx, master.child("shapeLst"), None);
    objs.extend(objects::surface(
        cx,
        &mut scx,
        layout.child("shapeLst"),
        None,
    ));
    objects::attach_paths(cx, &mut scx, &mut [&mut objs]);
    let (mut per_slide, objs): (Vec<Value>, Vec<Value>) = objs.into_iter().partition(plays);
    // Groups stay with the master; a copied object draws on its own.
    for o in &mut per_slide {
        if let Value::Object(m) = o {
            m.remove("group");
        }
    }
    if objs.is_empty() {
        return MasterParts {
            master: None,
            per_slide,
        };
    }
    let used_groups: HashSet<&str> = objs
        .iter()
        .filter_map(|o| o.get("group").and_then(Value::as_str))
        .collect();
    let groups: Vec<Value> = std::mem::take(&mut scx.groups)
        .into_iter()
        .filter(|g| {
            g.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| used_groups.contains(id))
        })
        .collect();
    let name = [layout, master]
        .iter()
        .filter_map(|e| e.attr("name"))
        .map(str::trim)
        .find(|n| !n.is_empty())
        .unwrap_or("Master");
    let mut s = Map::new();
    s.insert("id".into(), json!(id));
    s.insert(
        "title".into(),
        json!(name.chars().take(200).collect::<String>()),
    );
    if let Some(bg) = background {
        s.insert("background".into(), json!(bg));
    }
    s.insert("objects".into(), Value::Array(objs));
    if !groups.is_empty() {
        s.insert("groups".into(), Value::Array(groups));
    }
    MasterParts {
        master: Some(Value::Object(s)),
        per_slide,
    }
}

fn layer_json(l: &El, id: &str, objects: Vec<Value>, triggers: Vec<Value>) -> Value {
    let name = l.attr("name").unwrap_or_default().trim();
    let name = if name.is_empty() {
        if l.name == "feedBackLayer" {
            "Feedback".to_string()
        } else {
            format!(
                "Layer {}",
                id.trim_start_matches(|c: char| !c.is_ascii_digit())
            )
        }
    } else {
        name.chars().take(200).collect()
    };
    let mut m = Map::new();
    m.insert("id".into(), json!(id));
    m.insert("name".into(), json!(name));
    m.insert("duration_ms".into(), json!(duration(l)));
    if !objects.is_empty() {
        m.insert("objects".into(), Value::Array(objects));
    }
    if !triggers.is_empty() {
        m.insert("triggers".into(), Value::Array(triggers));
    }
    let on = |k: &str| matches!(l.attr(k), Some("true" | "True"));
    m.insert("pause_base_timeline".into(), json!(on("pause")));
    m.insert("prevent_base_clicks".into(), json!(on("modal")));
    if on("hideEnd") {
        m.insert("hide_when_timeline_ends".into(), json!(true));
    }
    Value::Object(m)
}

/// A form-based multiple choice or multiple response question becomes the slide's
/// question; its prompt box is taken off the slide because the player draws the
/// prompt and choices itself. Other kinds stay as plain objects and are reported.
fn question(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, root: &El, base: &[Value]) -> Option<Value> {
    let shapes = root.child("shapeLst")?;
    let intr = shapes.elements().find(|e| e.name.ends_with("Intr"))?;
    let kind = match intr.name.as_str() {
        "multiChoiceIntr" => "multiple_choice",
        "multiRespIntr" => "multiple_response",
        other => {
            let what = match other {
                "freePickOneIntr" | "freePickManyIntr" => "freeform pick question",
                "dragDropIntr" => "freeform drag-and-drop question",
                "rsltsIntr" => "results slide",
                _ => "question",
            };
            cx.report.note(Some(scx.slide_no), NoteKind::Question, what);
            return None;
        }
    };
    let ig = guid(intr, "g")?;
    let order: Vec<String> = intr
        .child("childLst")
        .map(|l| {
            l.children("g")
                .map(|g| g.text().trim().to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut radios: Vec<&El> = shapes
        .children("radio")
        .filter(|r| r.attr("parentG") == Some(ig))
        .collect();
    radios.sort_by_key(|r| {
        order
            .iter()
            .position(|g| Some(g.as_str()) == r.attr("g"))
            .unwrap_or(usize::MAX)
    });
    let mut choices = Vec::new();
    for (i, r) in radios.iter().take(20).enumerate() {
        let text = choice_text(scx, r);
        let correct = r
            .child("scoreData")
            .is_some_and(|d| d.attr("correct") == Some("true"));
        choices.push(
            json!({ "id": format!("c{}", i.saturating_add(1)), "text": text, "correct": correct }),
        );
    }
    // Scored by choice: a choice worth points is a correct one.
    if !choices.iter().any(|c| c["correct"] == json!(true)) {
        for (c, r) in choices.iter_mut().zip(&radios) {
            let pts = r
                .child("scoreData")
                .and_then(|d| crate::xml::num(d, "pts"))
                .unwrap_or(0.0);
            if pts > 0.0 {
                c["correct"] = json!(true);
            }
        }
    }
    let correct = choices
        .iter()
        .filter(|c| c["correct"] == json!(true))
        .count();
    let kind = if kind == "multiple_choice" && correct > 1 {
        "multiple_response"
    } else {
        kind
    };
    if choices.len() < 2 || correct == 0 {
        cx.report.note(
            Some(scx.slide_no),
            NoteKind::Question,
            "question without a correct answer",
        );
        return None;
    }
    let props = intr.child("intrProps");
    let title_g = props.and_then(|p| guid(p, "titleBoxG"));
    let mut prompt = String::new();
    let mut prompt_object = None;
    if let Some(tg) = title_g
        && let Some(title_el) = shapes.elements().find(|e| e.attr("g") == Some(tg))
    {
        prompt = title_el
            .child_text("plain")
            .map(|p| p.trim().to_string())
            .unwrap_or_default();
        // The prompt box stays on the slide in its own style and place; the player
        // then lays out only the answer rows.
        prompt_object = scx
            .ids
            .get(tg)
            .filter(|id| {
                base.iter()
                    .any(|o| o.get("id").and_then(Value::as_str) == Some(id.as_str()))
            })
            .cloned();
    }
    let mut q = Map::new();
    if let Some(id) = prompt_object {
        q.insert("prompt_object".into(), json!(id));
    }
    // The answer rows sit where the question's choice list does.
    q.insert("frame".into(), objects::frame(intr));
    q.insert("kind".into(), json!(kind));
    q.insert(
        "prompt".into(),
        json!(prompt.chars().take(2_000).collect::<String>()),
    );
    q.insert("choices".into(), Value::Array(choices));
    if let Some(points) = props.and_then(|p| p.attr_u32("corPts")) {
        q.insert("points".into(), json!(points.min(1_000)));
    }
    let attempts = match props.and_then(|p| p.attr("attempts")) {
        Some("two") => 2,
        Some("three") => 3,
        Some(n) => n.parse().unwrap_or(1).clamp(1, 10),
        None => 1,
    };
    q.insert("attempts".into(), json!(attempts));
    if props.and_then(|p| p.attr("shuffle")) == Some("true") {
        q.insert("shuffle".into(), json!(true));
    }
    for (attr, key) in [
        ("corFbG", "correct_layer"),
        ("incFbG", "incorrect_layer"),
        ("tryFbG", "try_again_layer"),
    ] {
        if let Some(layer) = props
            .and_then(|p| guid(p, attr))
            .and_then(|g| scx.ids.get(g))
            .filter(|id| id.starts_with("layer"))
        {
            q.insert(key.into(), json!(layer));
        }
    }
    Some(Value::Object(q))
}

fn choice_text(scx: &SlideCx<'_>, r: &El) -> String {
    let plain = r
        .child_text("plain")
        .map(|p| p.trim().to_string())
        .unwrap_or_default();
    if !plain.is_empty() {
        return plain.chars().take(1_000).collect();
    }
    for field in ["text", "fmtText"] {
        if let Some(t) = r
            .child(field)
            .and_then(|f| text::read(f, scx.palette, scx.fonts))
        {
            let t = t.text.trim().to_string();
            if !t.is_empty() {
                return t.chars().take(1_000).collect();
            }
        }
    }
    // The text may live only in the Normal state's copy, directly or in the radio
    // that state draws (`stateLst/*/shapeLst/radio/text`).
    let state = r.child("stateLst").and_then(first_child);
    let inner = state
        .and_then(|s| s.child("shapeLst"))
        .into_iter()
        .flat_map(|l| l.elements().filter_map(|e| e.child("text")));
    state
        .and_then(|s| s.child("text"))
        .into_iter()
        .chain(inner)
        .filter_map(|f| text::read(f, scx.palette, scx.fonts))
        .map(|t| t.text.trim().chars().take(1_000).collect::<String>())
        .find(|t| !t.is_empty())
        .unwrap_or_else(|| "Choice".to_string())
}
