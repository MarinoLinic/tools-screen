use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    North,
    South,
    East,
    West,
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
}

impl SelectionRect {
    pub fn from_points(a: [i32; 2], b: [i32; 2]) -> Self {
        let x0 = a[0].min(b[0]);
        let y0 = a[1].min(b[1]);
        let x1 = a[0].max(b[0]);
        let y1 = a[1].max(b[1]);
        Self {
            x: x0,
            y: y0,
            width: (x1 - x0).max(1) as u32,
            height: (y1 - y0).max(1) as u32,
        }
    }

    pub fn right(self) -> i32 {
        self.x + self.width as i32
    }

    pub fn bottom(self) -> i32 {
        self.y + self.height as i32
    }

    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    pub fn clamped(self, bounds: (i32, i32, u32, u32)) -> Self {
        let (bx, by, bw, bh) = bounds;
        let max_w = bw.max(1);
        let max_h = bh.max(1);
        let width = self.width.clamp(1, max_w);
        let height = self.height.clamp(1, max_h);
        let x = self.x.clamp(bx, bx + (max_w - width) as i32);
        let y = self.y.clamp(by, by + (max_h - height) as i32);
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn move_by(self, dx: i32, dy: i32, bounds: (i32, i32, u32, u32)) -> Self {
        let moved = Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        };
        moved.clamped(bounds)
    }

    pub fn resized(
        anchor_rect: Self,
        handle: ResizeHandle,
        dx: i32,
        dy: i32,
        bounds: (i32, i32, u32, u32),
    ) -> Self {
        let mut left = anchor_rect.x;
        let mut top = anchor_rect.y;
        let mut right = anchor_rect.right();
        let mut bottom = anchor_rect.bottom();

        match handle {
            ResizeHandle::North => top += dy,
            ResizeHandle::South => bottom += dy,
            ResizeHandle::West => left += dx,
            ResizeHandle::East => right += dx,
            ResizeHandle::NorthWest => {
                left += dx;
                top += dy;
            }
            ResizeHandle::NorthEast => {
                right += dx;
                top += dy;
            }
            ResizeHandle::SouthWest => {
                left += dx;
                bottom += dy;
            }
            ResizeHandle::SouthEast => {
                right += dx;
                bottom += dy;
            }
        }

        let (bx, by, bw, bh) = bounds;
        let max_x = bx + bw.max(1) as i32;
        let max_y = by + bh.max(1) as i32;
        left = left.clamp(bx, max_x);
        right = right.clamp(bx, max_x);
        top = top.clamp(by, max_y);
        bottom = bottom.clamp(by, max_y);

        let x = left.min(right);
        let y = top.min(bottom);
        let width = (left.max(right) - x).max(1) as u32;
        let height = (top.max(bottom) - y).max(1) as u32;
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn handle_center(self, handle: ResizeHandle) -> [i32; 2] {
        let cx = self.x + (self.width as i32) / 2;
        let cy = self.y + (self.height as i32) / 2;
        let r = self.right();
        let b = self.bottom();
        match handle {
            ResizeHandle::North => [cx, self.y],
            ResizeHandle::South => [cx, b],
            ResizeHandle::West => [self.x, cy],
            ResizeHandle::East => [r, cy],
            ResizeHandle::NorthWest => [self.x, self.y],
            ResizeHandle::NorthEast => [r, self.y],
            ResizeHandle::SouthWest => [self.x, b],
            ResizeHandle::SouthEast => [r, b],
        }
    }
}

pub const ALL_HANDLES: &[ResizeHandle] = &[
    ResizeHandle::NorthWest,
    ResizeHandle::North,
    ResizeHandle::NorthEast,
    ResizeHandle::East,
    ResizeHandle::SouthEast,
    ResizeHandle::South,
    ResizeHandle::SouthWest,
    ResizeHandle::West,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tool {
    Select,
    Pen,
    Line,
    Arrow,
    Rect,
    Ellipse,
    Highlighter,
    Text,
    Blur,
    Step,
}

impl Tool {
    pub const RAIL: &[Tool] = &[
        Tool::Select,
        Tool::Pen,
        Tool::Line,
        Tool::Arrow,
        Tool::Rect,
        Tool::Ellipse,
        Tool::Highlighter,
        Tool::Text,
        Tool::Blur,
        Tool::Step,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Pen => "Pen",
            Tool::Line => "Line",
            Tool::Arrow => "Arrow",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::Highlighter => "Highlight",
            Tool::Text => "Text",
            Tool::Blur => "Redact",
            Tool::Step => "Step",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Select => "V",
            Tool::Pen => "P",
            Tool::Line => "L",
            Tool::Arrow => "A",
            Tool::Rect => "R",
            Tool::Ellipse => "O",
            Tool::Highlighter => "H",
            Tool::Text => "T",
            Tool::Blur => "B",
            Tool::Step => "N",
        }
    }

    pub fn uses_font_size(self) -> bool {
        matches!(self, Tool::Text)
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaskStyle {
    #[default]
    Noise,
    Solid,
    Mosaic,
}

impl MaskStyle {
    // The texture depends only on the mark seed and tile position, never on the screenshot.
    pub fn tile(self, seed: u32, x: u32, y: u32) -> [u8; 4] {
        if self == Self::Solid {
            return [18, 22, 30, 255];
        }
        let mut v = seed ^ x.wrapping_mul(0x9e3779b9) ^ y.wrapping_mul(0x85ebca6b);
        v = (v ^ (v >> 16)).wrapping_mul(0x7feb352d);
        let shade = ((v ^ (v >> 15)) % 46) as u8;
        [26 + shade, 32 + shade, 43 + shade, 255]
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HighlightStyle {
    #[default]
    Line,
    Box,
    Freehand,
}

impl HighlightStyle {
    pub fn rect(self, points: &[[f32; 2]], stroke: f32) -> Option<([f32; 2], [f32; 2])> {
        let a = *points.first()?;
        let b = *points.last()?;
        let half = (stroke * 1.2).clamp(8.0, 28.0);
        match self {
            Self::Line => Some(([a[0].min(b[0]), a[1] - half], [a[0].max(b[0]), a[1] + half])),
            Self::Box => Some(([a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])])),
            Self::Freehand => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Annotation {
    Pen {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        stroke: f32,
    },
    Highlighter {
        #[serde(default)]
        style: HighlightStyle,
        points: Vec<[f32; 2]>,
        color: [u8; 4],
        stroke: f32,
    },
    Line {
        start: [f32; 2],
        end: [f32; 2],
        color: [u8; 4],
        stroke: f32,
    },
    Arrow {
        start: [f32; 2],
        end: [f32; 2],
        color: [u8; 4],
        stroke: f32,
    },
    Rect {
        min: [f32; 2],
        max: [f32; 2],
        color: [u8; 4],
        stroke: f32,
        fill: Option<[u8; 4]>,
    },
    Ellipse {
        min: [f32; 2],
        max: [f32; 2],
        color: [u8; 4],
        stroke: f32,
        fill: Option<[u8; 4]>,
    },
    Text {
        #[serde(default)]
        font: TextFont,
        pos: [f32; 2],
        max_width: f32,
        #[serde(default)]
        fixed_width: bool,
        content: String,
        color: [u8; 4],
        font_size: f32,
        bg_color: Option<[u8; 4]>,
    },
    Blur {
        min: [f32; 2],
        max: [f32; 2],
        block_size: u32,
        #[serde(default)]
        style: MaskStyle,
        #[serde(default)]
        seed: u32,
    },
    Step {
        center: [f32; 2],
        number: u32,
        color: [u8; 4],
        radius: f32,
    },
}

impl Annotation {
    pub fn bounding_box(&self) -> ([f32; 2], [f32; 2]) {
        if let Annotation::Highlighter { style, points, stroke, .. } = self
            && let Some(bounds) = style.rect(points, *stroke)
        {
            return bounds;
        }
        match self {
            Annotation::Pen { points, stroke, .. }
            | Annotation::Highlighter { points, stroke, .. } => {
                let pad = (*stroke).max(4.0);
                let mut min = [f32::MAX, f32::MAX];
                let mut max = [f32::MIN, f32::MIN];
                for p in points {
                    min[0] = min[0].min(p[0]);
                    min[1] = min[1].min(p[1]);
                    max[0] = max[0].max(p[0]);
                    max[1] = max[1].max(p[1]);
                }
                ([min[0] - pad, min[1] - pad], [max[0] + pad, max[1] + pad])
            }
            Annotation::Line {
                start, end, stroke, ..
            }
            | Annotation::Arrow {
                start, end, stroke, ..
            } => {
                let pad = (*stroke * 2.5).max(8.0);
                (
                    [start[0].min(end[0]) - pad, start[1].min(end[1]) - pad],
                    [start[0].max(end[0]) + pad, start[1].max(end[1]) + pad],
                )
            }
            Annotation::Rect {
                min, max, stroke, ..
            }
            | Annotation::Ellipse {
                min, max, stroke, ..
            } => {
                let pad = (*stroke).max(4.0);
                (
                    [min[0].min(max[0]) - pad, min[1].min(max[1]) - pad],
                    [min[0].max(max[0]) + pad, min[1].max(max[1]) + pad],
                )
            }
            Annotation::Blur { min, max, .. } => (
                [min[0].min(max[0]), min[1].min(max[1])],
                [min[0].max(max[0]), min[1].max(max[1])],
            ),
            Annotation::Text {
                font,
                pos,
                max_width,
                content,
                font_size,
                fixed_width,
                ..
            } => {
                let layout = font.label_layout(content, *font_size, *max_width, *fixed_width);
                layout.bounds(*pos)
            }
            Annotation::Step { center, radius, .. } => (
                [center[0] - radius - 3.0, center[1] - radius - 3.0],
                [center[0] + radius + 3.0, center[1] + radius + 3.0],
            ),
        }
    }

    pub fn hit_test(&self, pt: [f32; 2], tolerance: f32) -> bool {
        match self {
            Annotation::Pen { points, stroke, .. } => {
                let r = (*stroke * 0.6).max(tolerance);
                hit_polyline(points, pt, r)
            }
            Annotation::Highlighter { points, stroke, style, .. } => {
                if let Some((a, b)) = style.rect(points, *stroke) {
                    return pt[0] >= a[0] && pt[0] <= b[0] && pt[1] >= a[1] && pt[1] <= b[1];
                }
                let r = ((*stroke * 2.4).clamp(16.0, 56.0) * 0.5).max(tolerance);
                hit_polyline(points, pt, r)
            }
            Annotation::Line {
                start, end, stroke, ..
            }
            | Annotation::Arrow {
                start, end, stroke, ..
            } => dist_to_segment(pt, *start, *end) <= (*stroke * 0.7).max(tolerance),
            Annotation::Rect {
                min,
                max,
                stroke,
                fill,
                ..
            } => {
                let left = min[0].min(max[0]);
                let right = min[0].max(max[0]);
                let top = min[1].min(max[1]);
                let bottom = min[1].max(max[1]);
                let r = (*stroke * 0.7).max(tolerance);
                let in_outer = pt[0] >= left - r
                    && pt[0] <= right + r
                    && pt[1] >= top - r
                    && pt[1] <= bottom + r;
                if fill.is_some() {
                    return in_outer;
                }
                let in_inner = pt[0] >= left + r
                    && pt[0] <= right - r
                    && pt[1] >= top + r
                    && pt[1] <= bottom - r;
                in_outer && !in_inner
            }
            Annotation::Ellipse {
                min,
                max,
                stroke,
                fill,
                ..
            } => {
                let left = min[0].min(max[0]);
                let right = min[0].max(max[0]);
                let top = min[1].min(max[1]);
                let bottom = min[1].max(max[1]);
                let rx = ((right - left) * 0.5).max(1.0);
                let ry = ((bottom - top) * 0.5).max(1.0);
                let cx = left + rx;
                let cy = top + ry;
                let nx = (pt[0] - cx) / rx;
                let ny = (pt[1] - cy) / ry;
                let radial = (nx * nx + ny * ny).sqrt();
                let ring_tol = ((*stroke * 0.7).max(tolerance)) / rx.min(ry);
                if fill.is_some() {
                    radial <= 1.0 + ring_tol.max(0.12)
                } else {
                    (radial - 1.0).abs() <= ring_tol.max(0.12)
                }
            }
            Annotation::Blur { min, max, .. } => {
                let left = min[0].min(max[0]);
                let right = min[0].max(max[0]);
                let top = min[1].min(max[1]);
                let bottom = min[1].max(max[1]);
                pt[0] >= left && pt[0] <= right && pt[1] >= top && pt[1] <= bottom
            }
            Annotation::Text { .. } => {
                let (bmin, bmax) = self.bounding_box();
                pt[0] >= bmin[0] - 4.0
                    && pt[0] <= bmax[0] + 4.0
                    && pt[1] >= bmin[1] - 4.0
                    && pt[1] <= bmax[1] + 4.0
            }
            Annotation::Step { center, radius, .. } => {
                let dx = pt[0] - center[0];
                let dy = pt[1] - center[1];
                (dx * dx + dy * dy).sqrt() <= *radius + tolerance.max(4.0)
            }
        }
    }

    pub fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Annotation::Pen { points, .. } | Annotation::Highlighter { points, .. } => {
                for p in points {
                    p[0] += dx;
                    p[1] += dy;
                }
            }
            Annotation::Line { start, end, .. } | Annotation::Arrow { start, end, .. } => {
                start[0] += dx;
                start[1] += dy;
                end[0] += dx;
                end[1] += dy;
            }
            Annotation::Rect { min, max, .. }
            | Annotation::Ellipse { min, max, .. }
            | Annotation::Blur { min, max, .. } => {
                min[0] += dx;
                min[1] += dy;
                max[0] += dx;
                max[1] += dy;
            }
            Annotation::Text { pos, .. } => {
                pos[0] += dx;
                pos[1] += dy;
            }
            Annotation::Step { center, .. } => {
                center[0] += dx;
                center[1] += dy;
            }
        }
    }

    pub fn adjust_size(&mut self, delta: f32) -> bool {
        match self {
            Annotation::Text { font_size, .. } => {
                let next = (*font_size + delta * 2.0).clamp(12.0, 96.0);
                let changed = (next - *font_size).abs() > 0.01;
                *font_size = next;
                changed
            }
            Annotation::Pen { stroke, .. }
            | Annotation::Highlighter { stroke, .. }
            | Annotation::Line { stroke, .. }
            | Annotation::Arrow { stroke, .. }
            | Annotation::Rect { stroke, .. }
            | Annotation::Ellipse { stroke, .. } => {
                let next = (*stroke + delta).clamp(1.0, 24.0);
                let changed = (next - *stroke).abs() > 0.01;
                *stroke = next;
                changed
            }
            Annotation::Step { radius, .. } => {
                let next = (*radius + delta * 1.5).clamp(10.0, 34.0);
                let changed = (next - *radius).abs() > 0.01;
                *radius = next;
                changed
            }
            Annotation::Blur { block_size, .. } => {
                let step = if delta > 0.0 { 2i32 } else { -2i32 };
                let next = (*block_size as i32 + step).clamp(6, 36) as u32;
                let changed = next != *block_size;
                *block_size = next;
                changed
            }
        }
    }

    pub fn ink(&self) -> Option<[u8; 4]> {
        match self {
            Annotation::Pen { color, .. } | Annotation::Highlighter { color, .. }
            | Annotation::Line { color, .. } | Annotation::Arrow { color, .. }
            | Annotation::Rect { color, .. } | Annotation::Ellipse { color, .. }
            | Annotation::Text { color, .. } | Annotation::Step { color, .. } => Some(*color),
            Annotation::Blur { .. } => None,
        }
    }

    pub fn set_color(&mut self, new_color: [u8; 4]) -> bool {
        match self {
            Annotation::Pen { color, .. }
            | Annotation::Highlighter { color, .. }
            | Annotation::Line { color, .. }
            | Annotation::Arrow { color, .. }
            | Annotation::Rect { color, .. }
            | Annotation::Ellipse { color, .. }
            | Annotation::Text { color, .. }
            | Annotation::Step { color, .. } => {
                *color = new_color;
                true
            }
            Annotation::Blur { .. } => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextFont {
    #[default]
    Segoe,
    Bold,
    Georgia,
    Consolas,
}

/// The label origin is the top left of the content area, inside the padding.
/// Only a manually resized label reserves the entire wrap width.
pub(crate) struct LabelLayout {
    pub lines: Vec<String>,
    pub width: f32,
    pub height: f32,
    pub line_height: f32,
    pub pad_x: f32,
    pub pad_y: f32,
}

impl LabelLayout {
    pub fn bounds(&self, [x, y]: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        ([x - self.pad_x, y - self.pad_y],
         [x + self.width + self.pad_x, y + self.height + self.pad_y])
    }
}

impl TextFont {
    pub const ALL: [Self; 4] = [Self::Segoe, Self::Bold, Self::Georgia, Self::Consolas];

    pub fn label(self) -> &'static str {
        match self {
            Self::Segoe => "Segoe UI",
            Self::Bold => "Segoe Bold",
            Self::Georgia => "Georgia",
            Self::Consolas => "Consolas",
        }
    }

    pub fn bytes(self) -> Option<&'static [u8]> {
        use std::sync::OnceLock;
        static FONTS: [OnceLock<Option<Vec<u8>>>; 4] = [const { OnceLock::new() }; 4];
        FONTS[self as usize].get_or_init(|| {
            let file = match self {
                Self::Segoe => "segoeui.ttf",
                Self::Bold => "segoeuib.ttf",
                Self::Georgia => "georgia.ttf",
                Self::Consolas => "consola.ttf",
            };
            let root = std::path::PathBuf::from(std::env::var_os("WINDIR")?);
            std::fs::read(root.join("Fonts").join(file)).ok()
        }).as_deref()
    }

    pub fn available(self) -> Self {
        if self.bytes().is_some() { self } else { Self::Segoe }
    }

    pub fn id(self, size: f32) -> egui::FontId {
        let family = match self.available() {
            Self::Segoe => egui::FontFamily::Proportional,
            Self::Consolas => egui::FontFamily::Monospace,
            other => egui::FontFamily::Name(other.label().into()),
        };
        egui::FontId::new(size, family)
    }

    // Share measured line breaks between the canvas, selection handles and SVG export.
    pub fn layout(self, content: &str, size: f32, max_width: f32) -> (Vec<String>, f32) {
        use skrifa::{FontRef, MetadataProvider, instance::{LocationRef, Size}};
        let face = self.available().bytes().and_then(|b| FontRef::new(b).ok());
        let metrics = face.as_ref().map(|f| (
            f.charmap(), f.glyph_metrics(Size::new(size), LocationRef::default()),
        ));
        let advance = |c: char| metrics.as_ref()
            .and_then(|(map, widths)| widths.advance_width(map.map(c)?))
            .unwrap_or(size * 0.6);
        let limit = (max_width - (size * 0.34).clamp(5.0, 14.0)).max(1.0);
        let mut lines = Vec::new();
        let mut widest = 0.0_f32;
        for paragraph in content.split('\n') {
            let mut line = String::new();
            let mut width = 0.0;
            for word in paragraph.split_inclusive(char::is_whitespace) {
                let word_width: f32 = word.trim_end().chars().map(advance).sum();
                if !line.is_empty() && width + word_width > limit && word_width > 0.0 {
                    lines.push(std::mem::take(&mut line));
                    width = 0.0;
                }
                for ch in word.chars() {
                    let step = advance(ch);
                    if !ch.is_whitespace() && !line.is_empty() && width + step > limit {
                        lines.push(std::mem::take(&mut line));
                        width = 0.0;
                    }
                    line.push(ch);
                    width += step;
                    if !ch.is_whitespace() { widest = widest.max(width); }
                }
            }
            lines.push(line);
        }
        (lines, widest)
    }

    pub(crate) fn label_layout(
        self, content: &str, size: f32, max_width: f32, fixed_width: bool,
    ) -> LabelLayout {
        let (lines, measured) = self.layout(content, size, max_width);
        let line_height = size * 1.28;
        LabelLayout {
            width: if fixed_width { max_width } else { measured.ceil().max(32.0).min(max_width) },
            height: lines.len() as f32 * line_height,
            line_height,
            pad_x: (size * 0.34).clamp(5.0, 14.0),
            pad_y: (size * 0.22).clamp(3.0, 10.0),
            lines,
        }
    }
}

pub fn snap_endpoint(start: [f32; 2], end: [f32; 2], aspect_square: bool) -> [f32; 2] {
    let dx = end[0] - start[0];
    let dy = end[1] - start[1];
    if aspect_square {
        let side = dx.abs().max(dy.abs());
        return [
            start[0] + if dx >= 0.0 { side } else { -side },
            start[1] + if dy >= 0.0 { side } else { -side },
        ];
    }
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return end;
    }
    let angle = dy.atan2(dx);
    let step = std::f32::consts::FRAC_PI_4;
    let snapped = (angle / step).round() * step;
    [start[0] + len * snapped.cos(), start[1] + len * snapped.sin()]
}

fn hit_polyline(points: &[[f32; 2]], pt: [f32; 2], radius: f32) -> bool {
    if points.is_empty() {
        return false;
    }
    if points.len() == 1 {
        let dx = pt[0] - points[0][0];
        let dy = pt[1] - points[0][1];
        return (dx * dx + dy * dy).sqrt() <= radius;
    }
    points
        .windows(2)
        .any(|seg| dist_to_segment(pt, seg[0], seg[1]) <= radius)
}

fn dist_to_segment(pt: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-6 {
        let dx = pt[0] - a[0];
        let dy = pt[1] - a[1];
        return (dx * dx + dy * dy).sqrt();
    }
    let t = (((pt[0] - a[0]) * abx + (pt[1] - a[1]) * aby) / len_sq).clamp(0.0, 1.0);
    let px = a[0] + t * abx;
    let py = a[1] + t * aby;
    ((pt[0] - px).powi(2) + (pt[1] - py).powi(2)).sqrt()
}

#[derive(Debug, Default, Clone)]
pub struct AnnotationDocument {
    pub items: Vec<Annotation>,
    pub selected: Option<usize>,
    undo_stack: Vec<Vec<Annotation>>,
    redo_stack: Vec<Vec<Annotation>>,
}

impl AnnotationDocument {
    pub fn snapshot(&mut self) {
        self.undo_stack.push(self.items.clone());
        if self.undo_stack.len() > 80 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    pub fn push(&mut self, item: Annotation) -> usize {
        self.snapshot();
        self.items.push(item);
        let idx = self.items.len() - 1;
        self.selected = Some(idx);
        idx
    }

    pub fn next_step_number(&self) -> u32 {
        self.items
            .iter()
            .filter_map(|item| match item {
                Annotation::Step { number, .. } => Some(*number),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.items.clone());
        self.items = prev;
        self.selected = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.items.clone());
        self.items = next;
        self.selected = None;
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(idx) = self.selected else {
            return false;
        };
        if idx >= self.items.len() {
            self.selected = None;
            return false;
        }
        self.snapshot();
        self.items.remove(idx);
        self.selected = None;
        true
    }

    pub fn hit_test(&self, pt: [f32; 2], tolerance: f32) -> Option<usize> {
        (0..self.items.len())
            .rev()
            .find(|&idx| self.items[idx].hit_test(pt, tolerance))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_wrapping_keeps_spaces_blank_lines_and_long_unicode_words() {
        for font in TextFont::ALL {
            let word = "Šifra0123456789Čć";
            let (lines, width) = font.layout(word, 20.0, 76.0);
            assert!(lines.len() > 1);
            assert_eq!(lines.concat(), word);
            assert!(width <= 76.0);
            let (lines, _) = font.layout("  a  b\n\nc", 20.0, 400.0);
            assert_eq!(lines, ["  a  b", "", "c"]);
        }
    }

    #[test]
    fn selection_clamp_move_and_all_eight_handles() {
        let bounds = (-100, 0, 2000, 1080);
        let base = SelectionRect::from_points([400, 300], [100, 100]);
        assert_eq!(base.x, 100);
        assert_eq!(base.y, 100);
        assert_eq!(base.width, 300);
        assert_eq!(base.height, 200);

        let moved = base.move_by(-500, 950, bounds);
        assert_eq!(moved.x, -100);
        assert_eq!(moved.y, 880);
        assert_eq!(moved.width, 300);
        assert_eq!(moved.height, 200);

        for &handle in ALL_HANDLES {
            let resized = SelectionRect::resized(base, handle, 20, -15, bounds);
            assert!(resized.width >= 1 && resized.height >= 1);
            assert!(resized.x >= bounds.0 && resized.y >= bounds.1);
            assert!(resized.right() <= bounds.0 + bounds.2 as i32);
            assert!(resized.bottom() <= bounds.1 + bounds.3 as i32);
        }

        // Inverted drag across opposite corner stays normalized.
        let flipped = SelectionRect::resized(base, ResizeHandle::NorthWest, 350, 250, bounds);
        assert_eq!(flipped.x, 400);
        assert_eq!(flipped.y, 300);
        assert_eq!(flipped.width, 50);
        assert_eq!(flipped.height, 50);
    }
}
