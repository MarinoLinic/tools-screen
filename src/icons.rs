use crate::annotations::Tool;
use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2, pos2, vec2};

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    Viewfinder,
    Crop,
    Fullscreen,
    Window,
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
    Undo,
    Redo,
    Trash,
    Copy,
    Save,
    QuickSave,
    Record,
    Stop,
    Pin,
    Close,
    Folder,
    Play,
    Refresh,
    Recover,
}

impl From<Tool> for Icon {
    fn from(tool: Tool) -> Self {
        match tool {
            Tool::Select => Icon::Select,
            Tool::Pen => Icon::Pen,
            Tool::Line => Icon::Line,
            Tool::Arrow => Icon::Arrow,
            Tool::Rect => Icon::Rect,
            Tool::Ellipse => Icon::Ellipse,
            Tool::Highlighter => Icon::Highlighter,
            Tool::Text => Icon::Text,
            Tool::Blur => Icon::Blur,
            Tool::Step => Icon::Step,
        }
    }
}

pub fn draw(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let side = rect.width().min(rect.height()) * 0.72;
    let c = rect.center();
    let r = Rect::from_center_size(c, Vec2::splat(side));
    let stroke = Stroke::new((side * 0.105).clamp(1.3, 2.0), color);

    match icon {
        Icon::Viewfinder => {
            let l = side * 0.28;
            let corners = [
                (r.left_top(), vec2(l, 0.0), vec2(0.0, l)),
                (r.right_top(), vec2(-l, 0.0), vec2(0.0, l)),
                (r.left_bottom(), vec2(l, 0.0), vec2(0.0, -l)),
                (r.right_bottom(), vec2(-l, 0.0), vec2(0.0, -l)),
            ];
            for (pt, dx, dy) in corners {
                painter.line_segment([pt + dy, pt], stroke);
                painter.line_segment([pt, pt + dx], stroke);
            }
            painter.circle_filled(c, side * 0.16, Color32::from_rgb(240, 138, 116));
        }
        Icon::Crop => {
            let m = side * 0.16;
            painter.line_segment([r.left_top() + vec2(m, 0.0), r.left_bottom() - vec2(-m, m)], stroke);
            painter.line_segment([r.left_bottom() - vec2(-m, m), r.right_bottom() - vec2(0.0, m)], stroke);
            painter.line_segment([r.left_top() + vec2(0.0, m), r.right_top() - vec2(m, -m)], stroke);
            painter.line_segment([r.right_top() - vec2(m, -m), r.right_bottom() - vec2(m, 0.0)], stroke);
        }
        Icon::Fullscreen => {
            let b = r.shrink(side * 0.08);
            painter.rect_stroke(b, 2.0, stroke, egui::StrokeKind::Middle);
            let k = side * 0.20;
            painter.line_segment([b.left_top() + vec2(k, k * 0.6), b.right_top() - vec2(k, -k * 0.6)], stroke);
        }
        Icon::Window => {
            let b = r.shrink(side * 0.06);
            painter.rect_stroke(b, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment([pos2(b.left(), b.top() + side * 0.24), pos2(b.right(), b.top() + side * 0.24)], stroke);
        }
        Icon::Select => {
            let tip = pos2(r.left() + side * 0.22, r.top() + side * 0.10);
            let bottom = pos2(r.left() + side * 0.22, r.bottom() - side * 0.12);
            let notch = pos2(r.left() + side * 0.44, r.center().y + side * 0.08);
            let right = pos2(r.right() - side * 0.14, r.center().y + side * 0.08);
            painter.add(egui::Shape::convex_polygon(
                vec![tip, bottom, notch, right],
                Color32::TRANSPARENT,
                stroke,
            ));
            painter.line_segment([notch, pos2(r.left() + side * 0.56, r.bottom() - side * 0.08)], stroke);
        }
        Icon::Pen => {
            let pts = [
                pos2(r.left() + side * 0.12, r.bottom() - side * 0.18),
                pos2(r.left() + side * 0.32, r.top() + side * 0.30),
                pos2(r.left() + side * 0.56, r.bottom() - side * 0.26),
                pos2(r.right() - side * 0.12, r.top() + side * 0.20),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        Icon::Line => {
            painter.line_segment(
                [r.left_bottom() + vec2(side * 0.14, -side * 0.14), r.right_top() + vec2(-side * 0.14, side * 0.14)],
                stroke,
            );
        }
        Icon::Arrow => {
            let p0 = r.left_bottom() + vec2(side * 0.14, -side * 0.14);
            let p1 = r.right_top() + vec2(-side * 0.14, side * 0.14);
            painter.line_segment([p0, p1], stroke);
            painter.line_segment([p1, p1 + vec2(-side * 0.34, 0.0)], stroke);
            painter.line_segment([p1, p1 + vec2(0.0, side * 0.34)], stroke);
        }
        Icon::Rect => {
            painter.rect_stroke(r.shrink(side * 0.10), 2.0, stroke, egui::StrokeKind::Middle);
        }
        Icon::Ellipse => {
            painter.circle_stroke(c, side * 0.38, stroke);
        }
        Icon::Highlighter => {
            let p0 = pos2(r.left() + side * 0.18, r.bottom() - side * 0.18);
            let p1 = pos2(r.right() - side * 0.22, r.top() + side * 0.22);
            painter.line_segment([p0, p1], Stroke::new((side * 0.28).clamp(3.0, 5.0), color.gamma_multiply(0.55)));
            painter.line_segment([pos2(r.left() + side * 0.14, r.bottom() - side * 0.08), pos2(r.right() - side * 0.14, r.bottom() - side * 0.08)], stroke);
        }
        Icon::Text => {
            let top = r.top() + side * 0.16;
            let bot = r.bottom() - side * 0.14;
            painter.line_segment([pos2(r.left() + side * 0.16, top), pos2(r.right() - side * 0.16, top)], stroke);
            painter.line_segment([pos2(c.x, top), pos2(c.x, bot)], stroke);
            painter.line_segment([pos2(c.x - side * 0.14, bot), pos2(c.x + side * 0.14, bot)], stroke);
        }
        Icon::Blur => {
            let b = r.shrink(side * 0.12);
            let cell = b.width() / 3.0;
            for gy in 0..3 {
                for gx in 0..3 {
                    if (gx + gy) % 2 == 0 {
                        let cr = Rect::from_min_size(
                            pos2(b.left() + gx as f32 * cell, b.top() + gy as f32 * cell),
                            Vec2::splat(cell * 0.92),
                        );
                        painter.rect_filled(cr, 1.0, color);
                    }
                }
            }
        }
        Icon::Step => {
            painter.circle_stroke(c, side * 0.42, stroke);
            painter.text(
                c,
                egui::Align2::CENTER_CENTER,
                "1",
                egui::FontId::proportional((side * 0.66).clamp(10.0, 14.0)),
                color,
            );
        }
        Icon::Undo => {
            let y = c.y - side * 0.08;
            let left = r.left() + side * 0.14;
            let right = r.right() - side * 0.16;
            painter.line_segment([pos2(left, y), pos2(right, y)], stroke);
            painter.line_segment([pos2(right, y), pos2(right, c.y + side * 0.24)], stroke);
            painter.line_segment([pos2(right, c.y + side * 0.24), pos2(c.x, c.y + side * 0.24)], stroke);
            painter.line_segment([pos2(left, y), pos2(left + side * 0.22, y - side * 0.20)], stroke);
            painter.line_segment([pos2(left, y), pos2(left + side * 0.22, y + side * 0.20)], stroke);
        }
        Icon::Redo => {
            let y = c.y - side * 0.08;
            let left = r.left() + side * 0.16;
            let right = r.right() - side * 0.14;
            painter.line_segment([pos2(left, y), pos2(right, y)], stroke);
            painter.line_segment([pos2(left, y), pos2(left, c.y + side * 0.24)], stroke);
            painter.line_segment([pos2(left, c.y + side * 0.24), pos2(c.x, c.y + side * 0.24)], stroke);
            painter.line_segment([pos2(right, y), pos2(right - side * 0.22, y - side * 0.20)], stroke);
            painter.line_segment([pos2(right, y), pos2(right - side * 0.22, y + side * 0.20)], stroke);
        }
        Icon::Trash => {
            let top = r.top() + side * 0.24;
            painter.line_segment([pos2(r.left() + side * 0.16, top), pos2(r.right() - side * 0.16, top)], stroke);
            painter.rect_stroke(
                Rect::from_min_max(pos2(r.left() + side * 0.24, top), pos2(r.right() - side * 0.24, r.bottom() - side * 0.10)),
                1.5,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        Icon::Copy => {
            let back = Rect::from_min_max(r.left_top() + vec2(side * 0.22, side * 0.06), r.right_bottom() - vec2(side * 0.06, side * 0.22));
            let front = Rect::from_min_max(r.left_top() + vec2(side * 0.06, side * 0.24), r.right_bottom() - vec2(side * 0.22, side * 0.06));
            painter.rect_stroke(back, 1.5, stroke, egui::StrokeKind::Middle);
            painter.rect_stroke(front, 1.5, stroke, egui::StrokeKind::Middle);
        }
        Icon::Save | Icon::QuickSave => {
            let b = r.shrink(side * 0.10);
            painter.rect_stroke(b, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment([pos2(c.x, b.top() + side * 0.16), pos2(c.x, b.bottom() - side * 0.22)], stroke);
            painter.line_segment([pos2(c.x - side * 0.18, b.bottom() - side * 0.36), pos2(c.x, b.bottom() - side * 0.20)], stroke);
            painter.line_segment([pos2(c.x + side * 0.18, b.bottom() - side * 0.36), pos2(c.x, b.bottom() - side * 0.20)], stroke);
        }
        Icon::Record => {
            painter.circle_stroke(c, side * 0.42, stroke);
            painter.circle_filled(c, side * 0.24, color);
        }
        Icon::Stop => {
            painter.rect_filled(r.shrink(side * 0.20), 2.0, color);
        }
        Icon::Pin => {
            painter.circle_stroke(pos2(c.x, r.top() + side * 0.32), side * 0.20, stroke);
            painter.line_segment([pos2(c.x, r.top() + side * 0.52), pos2(c.x, r.bottom() - side * 0.10)], stroke);
        }
        Icon::Close => {
            let d = side * 0.28;
            painter.line_segment([c + vec2(-d, -d), c + vec2(d, d)], stroke);
            painter.line_segment([c + vec2(-d, d), c + vec2(d, -d)], stroke);
        }
        Icon::Folder => {
            let b = Rect::from_min_max(pos2(r.left() + side * 0.08, r.top() + side * 0.24), pos2(r.right() - side * 0.08, r.bottom() - side * 0.14));
            painter.rect_stroke(b, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment([pos2(b.left(), b.top()), pos2(b.left() + side * 0.32, b.top() - side * 0.12)], stroke);
        }
        Icon::Play => {
            let pts = vec![
                pos2(r.left() + side * 0.24, r.top() + side * 0.16),
                pos2(r.right() - side * 0.16, c.y),
                pos2(r.left() + side * 0.24, r.bottom() - side * 0.16),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Refresh | Icon::Recover => {
            let rad = side * 0.34;
            let segs = 12;
            let pts: Vec<Pos2> = (0..=segs)
                .map(|i| {
                    let a = -0.3 + (i as f32 / segs as f32) * std::f32::consts::TAU * 0.78;
                    pos2(c.x + rad * a.cos(), c.y + rad * a.sin())
                })
                .collect();
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
            if let Some(&tip) = pts.last() {
                painter.line_segment([tip, tip + vec2(side * 0.20, -side * 0.06)], stroke);
                painter.line_segment([tip, tip + vec2(side * 0.02, -side * 0.22)], stroke);
            }
        }
    }
}
