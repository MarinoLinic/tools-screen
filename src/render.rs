use crate::annotations::MaskStyle;
use crate::annotations::{Annotation, SelectionRect, wrap_text_lines};
use anyhow::{Context, Result};
use image::{DynamicImage, ImageEncoder, ImageFormat, RgbaImage, codecs::jpeg::JpegEncoder};
use resvg::{tiny_skia, usvg};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
    sync::{Arc, OnceLock},
};

#[derive(Clone)]
pub struct FontCache {
    db: Arc<OnceLock<Arc<usvg::fontdb::Database>>>,
    pub primary_family: String,
    pub proportional_bytes: Option<Arc<[u8]>>,
    pub monospace_bytes: Option<Arc<[u8]>>,
}

impl FontCache {
    pub fn load() -> Self {
        let mut proportional_bytes = None;
        let mut monospace_bytes = None;
        let mut primary_family = "sans-serif".to_string();

        #[cfg(windows)]
        {
            let segoe = Path::new(r"C:\Windows\Fonts\segoeui.ttf");
            if segoe.is_file() {
                proportional_bytes = fs::read(segoe).ok().map(Arc::from);
                primary_family = "Segoe UI".to_string();
            } else if Path::new(r"C:\Windows\Fonts\arial.ttf").is_file() {
                primary_family = "Arial".to_string();
            }
            let consola = Path::new(r"C:\Windows\Fonts\consola.ttf");
            if consola.is_file() {
                monospace_bytes = fs::read(consola).ok().map(Arc::from);
            }
        }

        Self {
            db: Arc::new(OnceLock::new()),
            primary_family,
            proportional_bytes,
            monospace_bytes,
        }
    }

    pub fn db(&self) -> Arc<usvg::fontdb::Database> {
        Arc::clone(self.db.get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            #[cfg(windows)]
            {
                for path in [
                    r"C:\Windows\Fonts\segoeui.ttf",
                    r"C:\Windows\Fonts\segoeuib.ttf",
                    r"C:\Windows\Fonts\arial.ttf",
                    r"C:\Windows\Fonts\consola.ttf",
                ] {
                    let p = Path::new(path);
                    if p.is_file() {
                        let _ = db.load_font_file(p);
                    }
                }
            }
            if db.is_empty() {
                db.load_system_fonts();
            }
            Arc::new(db)
        }))
    }

    pub fn apply_to_egui(&self, ctx: &egui::Context) {
        let mut defs = egui::FontDefinitions::default();
        if let Some(bytes) = &self.proportional_bytes {
            defs.font_data.insert(
                "shutterpane_ui".to_string(),
                egui::FontData::from_owned(bytes.to_vec()).into(),
            );
            if let Some(list) = defs.families.get_mut(&egui::FontFamily::Proportional) {
                list.insert(0, "shutterpane_ui".to_string());
            }
        }
        if let Some(bytes) = &self.monospace_bytes {
            defs.font_data.insert(
                "shutterpane_mono".to_string(),
                egui::FontData::from_owned(bytes.to_vec()).into(),
            );
            if let Some(list) = defs.families.get_mut(&egui::FontFamily::Monospace) {
                list.insert(0, "shutterpane_mono".to_string());
            }
        }
        ctx.set_fonts(defs);
    }
}

pub fn composite_selection(
    desktop: &RgbaImage,
    desktop_origin: (i32, i32),
    selection: SelectionRect,
    annotations: &[Annotation],
    fonts: &FontCache,
) -> Result<RgbaImage> {
    let crop_x = (selection.x - desktop_origin.0).max(0) as u32;
    let crop_y = (selection.y - desktop_origin.1).max(0) as u32;
    let max_w = desktop.width().saturating_sub(crop_x).max(1);
    let max_h = desktop.height().saturating_sub(crop_y).max(1);
    let w = selection.width.min(max_w);
    let h = selection.height.min(max_h);

    let mut cropped = image::imageops::crop_imm(desktop, crop_x, crop_y, w, h).to_image();
    let ox = (desktop_origin.0 + crop_x as i32) as f32;
    let oy = (desktop_origin.1 + crop_y as i32) as f32;

    let mask = |image: &mut RgbaImage, item: &Annotation| {
        if let Annotation::Blur { min, max, block_size, style, seed } = item {
            apply_mask(
                image, [min[0] - ox, min[1] - oy], [max[0] - ox, max[1] - oy],
                *block_size, *style, *seed,
            );
        }
    };
    // Mosaics sample only the screenshot. Remove protected pixels before any
    // averaging can spread their values outside a redaction.
    if annotations.iter().any(|a| matches!(a, Annotation::Blur { style: MaskStyle::Mosaic, .. })) {
        for mosaic in [false, true] {
            for item in annotations {
                if let Annotation::Blur { style, .. } = item
                    && (*style == MaskStyle::Mosaic) == mosaic
                {
                    mask(&mut cropped, item);
                }
            }
        }
    }

    // Respect annotation order so redacting a label also covers it on export.
    for item in annotations {
        match item {
            Annotation::Blur { style: MaskStyle::Mosaic, .. } => {}
            Annotation::Blur { .. } => mask(&mut cropped, item),
            _ => {
                let mut pixmap = tiny_skia::PixmapMut::from_bytes(cropped.as_mut(), w, h)
                    .context("Failed to initialize annotation pixmap.")?;
                render_annotation(&mut pixmap, item, ox, oy, fonts);
            }
        }
    }
    let mut raw = cropped.into_raw();
    unpremultiply_in_place(&mut raw);
    RgbaImage::from_raw(w, h, raw).context("Failed to reconstruct cropped RGBA image.")
}

fn apply_mask(
    img: &mut RgbaImage, min: [f32; 2], max: [f32; 2], block_size: u32, style: MaskStyle, seed: u32,
) {
    let x0 = (min[0].min(max[0]).floor() as i32).clamp(0, img.width() as i32) as u32;
    let y0 = (min[1].min(max[1]).floor() as i32).clamp(0, img.height() as i32) as u32;
    let x1 = (min[0].max(max[0]).ceil() as i32).clamp(0, img.width() as i32) as u32;
    let y1 = (min[1].max(max[1]).ceil() as i32).clamp(0, img.height() as i32) as u32;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let step = block_size.max(4);
    if style != MaskStyle::Mosaic {
        let left = min[0].min(max[0]).floor() as i32;
        let top = min[1].min(max[1]).floor() as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                let col = (x as i32 - left) as u32 / step;
                let row = (y as i32 - top) as u32 / step;
                img.put_pixel(x, y, image::Rgba(style.tile(seed, col, row)));
            }
        }
        return;
    }
    let mut by = y0;
    while by < y1 {
        let bh = step.min(y1 - by);
        let mut bx = x0;
        while bx < x1 {
            let bw = step.min(x1 - bx);
            let mut sum = [0u64; 3];
            let count = (bw * bh) as u64;
            for py in by..(by + bh) {
                for px in bx..(bx + bw) {
                    let p = img.get_pixel(px, py);
                    sum[0] += p[0] as u64;
                    sum[1] += p[1] as u64;
                    sum[2] += p[2] as u64;
                }
            }
            let avg = image::Rgba([
                (sum[0] / count) as u8,
                (sum[1] / count) as u8,
                (sum[2] / count) as u8,
                255,
            ]);
            for py in by..(by + bh) {
                for px in bx..(bx + bw) {
                    img.put_pixel(px, py, avg);
                }
            }
            bx += step;
        }
        by += step;
    }
}

fn render_annotation(
    pixmap: &mut tiny_skia::PixmapMut,
    item: &Annotation,
    ox: f32,
    oy: f32,
    fonts: &FontCache,
) {
    match item {
        Annotation::Blur { .. } => {}
        Annotation::Pen {
            points,
            color,
            stroke,
        } => {
            stroke_polyline(pixmap, points, ox, oy, *color, *stroke, false);
        }
        Annotation::Highlighter { points, color, stroke, style } => {
            if let Some((a, b)) = style.rect(points, *stroke) {
                if let Some(rect) = tiny_skia::Rect::from_ltrb(a[0]-ox, a[1]-oy, b[0]-ox, b[1]-oy) {
                    fill_path(pixmap, &tiny_skia::PathBuilder::from_rect(rect), *color);
                }
                return;
            }
            let width = (*stroke * 2.4).clamp(16.0, 56.0);
            stroke_polyline(pixmap, points, ox, oy, *color, width, true);
        }
        Annotation::Line {
            start,
            end,
            color,
            stroke,
        } => {
            stroke_polyline(pixmap, &[*start, *end], ox, oy, *color, *stroke, false);
        }
        Annotation::Arrow {
            start,
            end,
            color,
            stroke,
        } => {
            draw_arrow(
                pixmap,
                [start[0] - ox, start[1] - oy],
                [end[0] - ox, end[1] - oy],
                *color,
                *stroke,
            );
        }
        Annotation::Rect {
            min,
            max,
            color,
            stroke,
            fill,
        } => {
            let left = min[0].min(max[0]) - ox;
            let top = min[1].min(max[1]) - oy;
            let rw = (min[0] - max[0]).abs().max(1.0);
            let rh = (min[1] - max[1]).abs().max(1.0);
            if let Some(rect) = tiny_skia::Rect::from_xywh(left, top, rw, rh) {
                let path = tiny_skia::PathBuilder::from_rect(rect);
                if let Some(fc) = fill {
                    fill_path(pixmap, &path, *fc);
                }
                stroke_path(pixmap, &path, *color, *stroke);
            }
        }
        Annotation::Ellipse {
            min,
            max,
            color,
            stroke,
            fill,
        } => {
            let left = min[0].min(max[0]) - ox;
            let top = min[1].min(max[1]) - oy;
            let rw = (min[0] - max[0]).abs().max(1.0);
            let rh = (min[1] - max[1]).abs().max(1.0);
            if let Some(rect) = tiny_skia::Rect::from_xywh(left, top, rw, rh)
                && let Some(path) = tiny_skia::PathBuilder::from_oval(rect)
            {
                if let Some(fc) = fill {
                    fill_path(pixmap, &path, *fc);
                }
                stroke_path(pixmap, &path, *color, *stroke);
            }
        }
        Annotation::Step {
            center,
            number,
            color,
            radius,
        } => {
            let cx = center[0] - ox;
            let cy = center[1] - oy;
            if let Some(halo) = tiny_skia::PathBuilder::from_circle(cx, cy, *radius + 2.0) {
                fill_path(pixmap, &halo, [255, 255, 255, 235]);
            }
            if let Some(circle) = tiny_skia::PathBuilder::from_circle(cx, cy, *radius) {
                fill_path(pixmap, &circle, *color);
            }
            let luminance =
                0.299 * (color[0] as f32) + 0.587 * (color[1] as f32) + 0.114 * (color[2] as f32);
            let label_color = if luminance > 175.0 {
                [20, 24, 31, 255]
            } else {
                [255, 255, 255, 255]
            };
            render_centered_svg_label(
                pixmap,
                cx,
                cy,
                &number.to_string(),
                *radius * 1.15,
                label_color,
                fonts,
            );
        }
        Annotation::Text {
            pos,
            max_width,
            content,
            color,
            font_size,
            bg_color,
        } => {
            render_text_annotation(
                pixmap,
                [pos[0] - ox, pos[1] - oy],
                *max_width,
                content,
                *color,
                *font_size,
                *bg_color,
                fonts,
            );
        }
    }
}

fn stroke_polyline(
    pixmap: &mut tiny_skia::PixmapMut,
    points: &[[f32; 2]],
    ox: f32,
    oy: f32,
    color: [u8; 4],
    width: f32,
    is_dot_on_single: bool,
) {
    if points.is_empty() {
        return;
    }
    if points.len() == 1 {
        let cx = points[0][0] - ox;
        let cy = points[0][1] - oy;
        let radius = if is_dot_on_single {
            width * 0.5
        } else {
            (width * 0.5).max(1.5)
        };
        if let Some(dot) = tiny_skia::PathBuilder::from_circle(cx, cy, radius) {
            fill_path(pixmap, &dot, color);
        }
        return;
    }
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(points[0][0] - ox, points[0][1] - oy);
    for p in &points[1..] {
        pb.line_to(p[0] - ox, p[1] - oy);
    }
    if let Some(path) = pb.finish() {
        stroke_path(pixmap, &path, color, width);
    }
}

fn draw_arrow(
    pixmap: &mut tiny_skia::PixmapMut,
    start: [f32; 2],
    end: [f32; 2],
    color: [u8; 4],
    stroke: f32,
) {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.5 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;

    let head_len = (stroke * 3.6 + 6.0).clamp(12.0, 44.0).min(len * 0.65);
    let head_half_w = head_len * 0.44;
    let shaft_end = [end[0] - ux * (head_len * 0.68), end[1] - uy * (head_len * 0.68)];

    let mut shaft = tiny_skia::PathBuilder::new();
    shaft.move_to(start[0], start[1]);
    shaft.line_to(shaft_end[0], shaft_end[1]);
    if let Some(path) = shaft.finish() {
        stroke_path(pixmap, &path, color, stroke);
    }

    let base_x = end[0] - ux * head_len;
    let base_y = end[1] - uy * head_len;
    let mut head = tiny_skia::PathBuilder::new();
    head.move_to(end[0], end[1]);
    head.line_to(base_x + px * head_half_w, base_y + py * head_half_w);
    head.line_to(base_x - px * head_half_w, base_y - py * head_half_w);
    head.close();
    if let Some(path) = head.finish() {
        fill_path(pixmap, &path, color);
    }
}

fn stroke_path(
    pixmap: &mut tiny_skia::PixmapMut,
    path: &tiny_skia::Path,
    color: [u8; 4],
    width: f32,
) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    let stroke = tiny_skia::Stroke {
        width: width.max(1.0),
        line_cap: tiny_skia::LineCap::Round,
        line_join: tiny_skia::LineJoin::Round,
        ..Default::default()
    };
    pixmap.stroke_path(
        path,
        &paint,
        &stroke,
        tiny_skia::Transform::identity(),
        None,
    );
}

fn fill_path(pixmap: &mut tiny_skia::PixmapMut, path: &tiny_skia::Path, color: [u8; 4]) {
    let mut paint = tiny_skia::Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], color[3]);
    paint.anti_alias = true;
    pixmap.fill_path(
        path,
        &paint,
        tiny_skia::FillRule::Winding,
        tiny_skia::Transform::identity(),
        None,
    );
}

fn render_text_annotation(
    pixmap: &mut tiny_skia::PixmapMut,
    pos: [f32; 2],
    max_width: f32,
    content: &str,
    color: [u8; 4],
    font_size: f32,
    bg_color: Option<[u8; 4]>,
    fonts: &FontCache,
) {
    if content.trim().is_empty() {
        return;
    }
    let width = pixmap.width().max(1);
    let height = pixmap.height().max(1);
    let hex_color = format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
    let opacity = (color[3] as f32) / 255.0;
    let line_height = font_size * 1.28;
    let start_y = pos[1] + font_size * 0.92;
    let wrapped = wrap_text_lines(content, font_size, max_width);
    let mut tspans = String::new();
    for (idx, line) in wrapped.iter().enumerate() {
        let y = start_y + (idx as f32) * line_height;
        let escaped = escape_xml(if line.is_empty() { " " } else { line });
        tspans.push_str(&format!(
            r#"<tspan x="{:.2}" y="{:.2}" xml:space="preserve">{}</tspan>"#,
            pos[0], y, escaped
        ));
    }
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">
<text font-family="{family}, sans-serif" font-size="{font_size:.2}" font-weight="400" fill="{hex_color}" fill-opacity="{opacity:.3}">{tspans}</text>
</svg>"##,
        family = escape_xml(&fonts.primary_family),
    );
    let mut opt = usvg::Options {
        font_family: fonts.primary_family.clone(),
        fontdb: fonts.db(),
        ..Default::default()
    };
    opt.font_size = font_size;
    let Ok(tree) = usvg::Tree::from_str(&svg, &opt) else {
        return;
    };
    if let Some(bg) = bg_color
        && bg[3] > 0
        && let Some(bbox) = tree.root().abs_bounding_box()
        && bbox.width() > 0.0
        && bbox.height() > 0.0
    {
        let pad_x = (font_size * 0.34).clamp(5.0, 14.0);
        let pad_y = (font_size * 0.22).clamp(3.0, 10.0);
        if let Some(bg_rect) = tiny_skia::Rect::from_xywh(
            bbox.left() - pad_x,
            bbox.top() - pad_y,
            bbox.width() + pad_x * 2.0,
            bbox.height() + pad_y * 2.0,
        ) {
            let path = rounded_rect_path(bg_rect, 6.0);
            fill_path(pixmap, &path, bg);
        }
    }
    resvg::render(&tree, tiny_skia::Transform::identity(), pixmap);
}

fn render_centered_svg_label(
    pixmap: &mut tiny_skia::PixmapMut,
    cx: f32,
    cy: f32,
    label: &str,
    font_size: f32,
    color: [u8; 4],
    fonts: &FontCache,
) {
    let width = pixmap.width().max(1);
    let height = pixmap.height().max(1);
    let hex_color = format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2]);
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}">
<text x="{cx:.2}" y="{baseline:.2}" text-anchor="middle" font-family="{family}, sans-serif" font-size="{font_size:.2}" font-weight="700" fill="{hex_color}">{text}</text>
</svg>"##,
        baseline = cy + font_size * 0.36,
        family = escape_xml(&fonts.primary_family),
        text = escape_xml(label),
    );
    let opt = usvg::Options {
        font_family: fonts.primary_family.clone(),
        fontdb: fonts.db(),
        ..Default::default()
    };
    if let Ok(tree) = usvg::Tree::from_str(&svg, &opt) {
        resvg::render(&tree, tiny_skia::Transform::identity(), pixmap);
    }
}

fn rounded_rect_path(rect: tiny_skia::Rect, radius: f32) -> tiny_skia::Path {
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).max(0.0);
    if r <= 0.5 {
        return tiny_skia::PathBuilder::from_rect(rect);
    }
    let k = 0.552_284_8 * r;
    let x0 = rect.left();
    let y0 = rect.top();
    let x1 = rect.right();
    let y1 = rect.bottom();
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.cubic_to(x1 - r + k, y0, x1, y0 + r - k, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + k, x1 - r + k, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.cubic_to(x0 + r - k, y1, x0, y1 - r + k, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.cubic_to(x0, y0 + r - k, x0 + r - k, y0, x0 + r, y0);
    pb.close();
    pb.finish()
        .unwrap_or_else(|| tiny_skia::PathBuilder::from_rect(rect))
}

fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn unpremultiply_in_place(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = a as f32 / 255.0;
            px[0] = ((px[0] as f32 / af).round()).clamp(0.0, 255.0) as u8;
            px[1] = ((px[1] as f32 / af).round()).clamp(0.0, 255.0) as u8;
            px[2] = ((px[2] as f32 / af).round()).clamp(0.0, 255.0) as u8;
        }
    }
}

pub fn save_image(image: &RgbaImage, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("create folder {}", parent.display()))?;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let file = File::create_new(path).with_context(|| format!("create {}", path.display()))?;
    let mut writer = BufWriter::new(file);
    match ext.as_str() {
        "jpg" | "jpeg" => {
            let rgb = DynamicImage::ImageRgba8(image.clone()).to_rgb8();
            let encoder = JpegEncoder::new_with_quality(&mut writer, 95);
            encoder
                .write_image(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    image::ExtendedColorType::Rgb8,
                )
                .with_context(|| format!("write JPEG {}", path.display()))?;
        }
        "webp" => {
            DynamicImage::ImageRgba8(image.clone())
                .write_to(&mut writer, ImageFormat::WebP)
                .with_context(|| format!("write WebP {}", path.display()))?;
        }
        _ => {
            DynamicImage::ImageRgba8(image.clone())
                .write_to(&mut writer, ImageFormat::Png)
                .with_context(|| format!("write PNG {}", path.display()))?;
        }
    }
    writer.flush().with_context(|| format!("finish {}", path.display()))
}

pub fn copy_image_to_clipboard(image: &RgbaImage) -> Result<()> {
    let mut clipboard = arboard::Clipboard::new().context("Open system clipboard")?;
    let data = arboard::ImageData {
        width: image.width() as usize,
        height: image.height() as usize,
        bytes: std::borrow::Cow::Borrowed(image.as_raw()),
    };
    clipboard
        .set_image(data)
        .context("Write image to system clipboard")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::CapturedDesktop;

    #[test]
    fn protected_pixels_cannot_affect_export_even_under_an_overlapping_mosaic() {
        let fonts = FontCache::load();
        let crop = SelectionRect { x: 2, y: 1, width: 18, height: 15 };
        let blank = RgbaImage::from_pixel(20, 16, image::Rgba([255; 4]));
        let mut secret = blank.clone();
        for y in 4..12 {
            for x in 3..16 {
                secret.put_pixel(x, y, image::Rgba([1, 2, 3, 255]));
            }
        }
        for style in [MaskStyle::Noise, MaskStyle::Solid] {
            let marks = [
                Annotation::Blur { min: [8.0, 3.0], max: [20.0, 16.0], block_size: 10,
                    style: MaskStyle::Mosaic, seed: 0 },
                Annotation::Blur { min: [16.0, 12.0], max: [3.0, 4.0], block_size: 5, style, seed: 17 },
            ];
            let export = |image| composite_selection(image, (0, 0), crop, &marks, &fonts).unwrap();
            assert_eq!(export(&blank), export(&secret));
            let ink = Annotation::Line {
                start: [6.0, 7.0], end: [12.0, 7.0], stroke: 2.0, color: [255, 0, 0, 255],
            };
            let covered = [marks[0].clone(), ink, marks[1].clone()];
            assert_eq!(export(&blank), composite_selection(&blank, (0, 0), crop, &covered, &fonts).unwrap());
        }
    }

    #[test]
    fn crop_preserves_exact_1to1_pixels_and_all_mark_types() {
        let desktop = CapturedDesktop::synthetic(320, 220);
        let fonts = FontCache::load();
        let selection = SelectionRect {
            x: 40,
            y: 30,
            width: 200,
            height: 140,
        };
        let mut annotations = vec![
            Annotation::Blur {
                style: MaskStyle::Mosaic, seed: 1,
                min: [60.0, 50.0],
                max: [100.0, 90.0],
                block_size: 10,
            },
            Annotation::Highlighter {
                style: crate::annotations::HighlightStyle::Line,
                points: vec![[50.0, 120.0], [180.0, 120.0]],
                color: [255, 214, 10, 96],
                stroke: 6.0,
            },
            Annotation::Pen {
                points: vec![[50.0, 45.0], [90.0, 60.0], [130.0, 48.0]],
                color: [255, 59, 48, 255],
                stroke: 3.0,
            },
            Annotation::Arrow {
                start: [120.0, 140.0],
                end: [195.0, 90.0],
                color: [240, 138, 116, 255],
                stroke: 4.0,
            },
            Annotation::Rect {
                min: [150.0, 40.0],
                max: [220.0, 80.0],
                color: [48, 209, 88, 255],
                stroke: 3.0,
                fill: Some([48, 209, 88, 110]),
            },
            Annotation::Ellipse {
                min: [105.0, 40.0],
                max: [145.0, 75.0],
                color: [10, 132, 255, 255],
                stroke: 3.0,
                fill: None,
            },
            Annotation::Step {
                center: [215.0, 145.0],
                number: 1,
                color: [255, 59, 48, 255],
                radius: 14.0,
            },
            Annotation::Text {
                pos: [52.0, 106.0],
                max_width: 140.0,
                content: "Čaj – Šuma wrapped line".to_string(),
                color: [255, 255, 255, 255],
                font_size: 18.0,
                bg_color: Some([20, 40, 120, 180]),
            },
        ];
        let out = composite_selection(
            &desktop.pixels,
            (desktop.origin_x, desktop.origin_y),
            selection,
            &annotations,
            &fonts,
        )
        .unwrap();
        assert_eq!(out.width(), 200);
        assert_eq!(out.height(), 140);
        // Untouched corner matches source 1:1.
        assert_eq!(out.get_pixel(0, 0), desktop.pixels.get_pixel(40, 30));

        // Translucent filled rectangle tinted the interior without erasing it to opaque green.
        let rect_fill = out.get_pixel(140, 28);
        let rect_bg = desktop.pixels.get_pixel(180, 58);
        assert_ne!(rect_fill, rect_bg);
        assert!(rect_fill[1] > rect_bg[1]);

        // Ensure text actually changed pixels in the text region.
        let mut changed = 0usize;
        for y in 74..132 {
            for x in 10..155 {
                if out.get_pixel(x, y) != desktop.pixels.get_pixel(x + 40, y + 30) {
                    changed += 1;
                }
            }
        }
        assert!(changed > 40, "Expected text and highlight to draw pixels");

        // Ensure highlighter preserves underlying blue/dark background rather than erasing to pure solid opaque.
        annotations.clear();
        annotations.push(Annotation::Highlighter {
                style: crate::annotations::HighlightStyle::Line,
            points: vec![[50.0, 100.0], [190.0, 100.0]],
            color: [255, 214, 10, 96],
            stroke: 8.0,
        });
        let hl = composite_selection(
            &desktop.pixels,
            (desktop.origin_x, desktop.origin_y),
            selection,
            &annotations,
            &fonts,
        )
        .unwrap();
        let blended = hl.get_pixel(60, 70);
        let original = desktop.pixels.get_pixel(100, 100);
        assert_ne!(blended, original);
        assert!(blended[0] < 240, "Highlight should stay translucent over dark background");
    }
}
