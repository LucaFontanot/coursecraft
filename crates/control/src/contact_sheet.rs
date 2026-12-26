//! A course on one picture: every slide drawn small, in course order, in rows,
//! each with its number and title, so an agent can look over a whole course at
//! once.

use coursecraft_course::Course;
use coursecraft_render::offscreen::render_ui;
use coursecraft_render::{
    MediaSource, RenderError, RenderMode, RenderOptions, RgbaImage, render_slide_rgba,
};
use egui::{Align2, Color32, FontId, pos2, vec2};

const CELL_W: u32 = 240;
/// Tallest thumbnail; a taller slide shape is drawn narrower to fit.
const MAX_THUMB_H: u32 = 240;
const LABEL_H: u32 = 22;
const GAP: u32 = 8;
const COLUMNS: u32 = 5;
const NOTE_H: u32 = 24;
/// Largest sheet height, in pixels.
pub const MAX_SHEET_HEIGHT: u32 = 4096;

/// A drawn sheet and what is on it.
pub struct ContactSheet {
    pub image: RgbaImage,
    /// `(number, slide id, title)` of every slide drawn.
    pub slides: Vec<(usize, String, String)>,
    /// Slides past the size limit, not drawn.
    pub left_out: usize,
}

/// Draw `course` as a contact sheet.
///
/// # Errors
/// Returns [`RenderError`] when the course has no slide or the sheet itself
/// cannot be drawn. A slide that cannot be drawn gets an empty card saying so.
pub fn contact_sheet(
    course: &Course,
    media: &dyn MediaSource,
) -> Result<ContactSheet, RenderError> {
    let all: Vec<_> = course.scenes.iter().flat_map(|s| &s.slides).collect();
    if all.is_empty() {
        return Err(RenderError::Other("the course has no slides".to_owned()));
    }
    let slide_w = u64::from(course.slide_size.w.max(1));
    let slide_h = u64::from(course.slide_size.h.max(1));
    let thumb_h = (u64::from(CELL_W) * slide_h / slide_w).clamp(16, u64::from(MAX_THUMB_H)) as u32;
    let thumb_w = (u64::from(thumb_h) * slide_w / slide_h).clamp(16, u64::from(CELL_W)) as u32;
    let row_h = thumb_h + LABEL_H + GAP;
    let max_rows = ((MAX_SHEET_HEIGHT - GAP - NOTE_H) / row_h).max(1);
    let shown = all.len().min((max_rows * COLUMNS) as usize);
    let left_out = all.len() - shown;
    let columns = (shown as u32).min(COLUMNS);
    let rows = (shown as u32).div_ceil(COLUMNS);
    let width = GAP + columns * (CELL_W + GAP);
    let height = GAP + rows * row_h + if left_out > 0 { NOTE_H } else { 0 };

    let slides: Vec<(usize, String, String)> = all
        .iter()
        .take(shown)
        .enumerate()
        .map(|(i, s)| (i + 1, s.id.clone(), s.title.clone()))
        .collect();
    let options = RenderOptions {
        width: thumb_w,
        mode: RenderMode::Authoring,
        layers: Vec::new(),
        at_ms: None,
    };
    let thumbs: Vec<Option<RgbaImage>> = slides
        .iter()
        .map(|(_, id, _)| render_slide_rgba(course, id, &options, media).ok())
        .collect();

    let mut textures: Vec<Option<egui::TextureHandle>> = Vec::new();
    let image = render_ui(
        width,
        height,
        1.0,
        |_| {},
        |ctx| {
            if textures.is_empty() {
                textures = thumbs
                    .iter()
                    .enumerate()
                    .map(|(i, thumb)| {
                        thumb.as_ref().map(|t| {
                            let size = [t.width as usize, t.height as usize];
                            let image = egui::ColorImage::from_rgba_premultiplied(size, &t.pixels);
                            ctx.load_texture(
                                format!("sheet-{i}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            )
                        })
                    })
                    .collect();
            }
            ctx.root_ui(|ui| {
                let painter = ui.ctx().layer_painter(egui::LayerId::background());
                painter.rect_filled(
                    egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(width as f32, height as f32)),
                    0.0,
                    Color32::from_gray(40),
                );
                let cells = slides.iter().zip(&textures).enumerate();
                for (i, ((number, _, title), texture)) in cells {
                    let i = i as u32;
                    let at = pos2(
                        (GAP + (i % COLUMNS) * (CELL_W + GAP)) as f32,
                        (GAP + (i / COLUMNS) * row_h) as f32,
                    );
                    let label = format!("{number}. {title}");
                    draw_cell(&painter, at, thumb_h as f32, texture.as_ref(), &label);
                }
                if left_out > 0 {
                    painter.text(
                        pos2(GAP as f32, (height - NOTE_H / 2) as f32),
                        Align2::LEFT_CENTER,
                        format!("{left_out} more slides not shown"),
                        FontId::proportional(14.0),
                        Color32::WHITE,
                    );
                }
            });
        },
    )?;
    Ok(ContactSheet {
        image,
        slides,
        left_out,
    })
}

/// One slide of the sheet: its picture at `at`, its label under it.
fn draw_cell(
    painter: &egui::Painter,
    at: egui::Pos2,
    thumb_h: f32,
    texture: Option<&egui::TextureHandle>,
    text: &str,
) {
    let cell = egui::Rect::from_min_size(at, vec2(CELL_W as f32, thumb_h));
    painter.rect_filled(cell, 0.0, Color32::from_gray(70));
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            egui::Rect::from_center_size(cell.center(), texture.size_vec2()),
            egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    } else {
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            "cannot be drawn",
            FontId::proportional(12.0),
            Color32::WHITE,
        );
    }
    let label = egui::Rect::from_min_size(
        pos2(at.x, at.y + thumb_h),
        vec2(CELL_W as f32, LABEL_H as f32),
    );
    let text: String = text.chars().take(64).collect();
    painter.with_clip_rect(label).text(
        label.left_center(),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        Color32::WHITE,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use coursecraft_render::MediaFetch;

    struct NoMedia;
    impl MediaSource for NoMedia {
        fn get(&self, _src: &str) -> MediaFetch {
            MediaFetch::Missing
        }
    }

    fn course(slides: usize) -> Course {
        let slides: Vec<_> = (0..slides)
            .map(|i| {
                serde_json::json!({
                    "id": format!("s{i}"), "title": format!("Slide {i}"),
                    "objects": [{
                        "id": format!("o{i}"),
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FF0000" },
                        "frame": { "x": 0.0, "y": 0.0, "w": 400.0, "h": 200.0 }
                    }]
                })
            })
            .collect();
        let json = serde_json::json!({
            "schema_version": 1, "id": "sheet", "title": "Sheet",
            "slide_size": { "w": 400, "h": 200 },
            "scenes": [{ "id": "sc", "title": "S", "slides": slides }]
        });
        Course::from_json(&json.to_string()).expect("valid course")
    }

    fn pixel(img: &RgbaImage, x: u32, y: u32) -> &[u8] {
        let at = (y * img.width + x) as usize * 4;
        &img.pixels[at..at + 3]
    }

    #[test]
    fn every_slide_is_drawn_in_rows() {
        let sheet = contact_sheet(&course(7), &NoMedia).expect("sheet");
        assert_eq!(sheet.slides.len(), 7);
        assert_eq!(sheet.slides[6], (7, "s6".to_owned(), "Slide 6".to_owned()));
        assert_eq!(sheet.left_out, 0);
        // Five columns, two rows of 240x120 thumbnails.
        assert_eq!((sheet.image.width, sheet.image.height), (1248, 308));
        let red = [255, 0, 0];
        assert_eq!(pixel(&sheet.image, 8 + 120, 8 + 60), red);
        assert_eq!(pixel(&sheet.image, 8 + 248 + 120, 8 + 150 + 60), red);
        assert_ne!(pixel(&sheet.image, 8 + 496 + 120, 8 + 150 + 60), red);
    }

    #[test]
    fn a_long_course_is_cut_off_and_counted() {
        let sheet = contact_sheet(&course(150), &NoMedia).expect("sheet");
        assert!(sheet.image.height <= MAX_SHEET_HEIGHT);
        assert!(sheet.left_out > 0);
        assert_eq!(sheet.slides.len() + sheet.left_out, 150);
    }
}
