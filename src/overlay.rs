use crate::{
    annotations::{
        ALL_HANDLES, Annotation, AnnotationDocument, ResizeHandle, SelectionRect, Tool,
        snap_endpoint, wrap_text_lines,
    },
    icons::{self, Icon},
    platform::CapturedDesktop,
    render::{FontCache, composite_selection},
    settings::{AppSettings, COLOR_PALETTE},
};
use anyhow::Result;
use egui::{
    Align2, Color32, CursorIcon, FontId, Frame, Key, Margin, Order, Pos2, Rect, RichText, Sense,
    Stroke, StrokeKind, TextureHandle, TextureOptions, pos2, vec2,
};
use image::RgbaImage;

const INK_PRESETS: &[([u8; 3], &str)] = &[
    ([255, 255, 255], "White ink"),
    ([20, 24, 31], "Dark ink"),
    ([255, 59, 48], "Red ink"),
    ([255, 214, 10], "Amber ink"),
    ([48, 209, 88], "Emerald ink"),
    ([10, 132, 255], "Cobalt ink"),
];

const FILL_PRESETS: &[([u8; 3], &str)] = &[
    ([16, 15, 22], "Charcoal fill"),
    ([248, 246, 242], "Cream fill"),
    ([255, 59, 48], "Red fill"),
    ([255, 214, 10], "Amber fill"),
    ([48, 209, 88], "Emerald fill"),
    ([10, 132, 255], "Cobalt fill"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayMode {
    Capture,
    SelectRecordArea,
}

#[derive(Debug, Clone)]
pub enum OverlayOutcome {
    None,
    Copy(RgbaImage),
    SaveDialog(RgbaImage),
    QuickSave(RgbaImage),
    RecordRegion(SelectionRect),
    Pin(RgbaImage),
    Cancel,
}

#[derive(Debug, Clone)]
struct TextDraft {
    editing_index: Option<usize>,
    pos: [f32; 2],
    max_width: f32,
    text: String,
    color: [u8; 4],
    font_size: f32,
    bg_color: Option<[u8; 4]>,
    just_opened: bool,
}

#[derive(Debug, Clone)]
enum DragAction {
    NewSelection {
        anchor: [i32; 2],
    },
    MoveSelection {
        anchor_mouse: [i32; 2],
        start_rect: SelectionRect,
    },
    ResizeSelection {
        handle: ResizeHandle,
        anchor_mouse: [i32; 2],
        start_rect: SelectionRect,
    },
    DrawAnnotation {
        draft: Annotation,
    },
    MoveAnnotation {
        index: usize,
        last_pos: [f32; 2],
        snapshotted: bool,
    },
    ResizeEndpoint {
        index: usize,
        is_start: bool,
        snapshotted: bool,
    },
    ResizeText {
        index: usize,
        start_y: f32,
        start_size: f32,
        snapshotted: bool,
    },
    ResizeTextWidth {
        index: usize,
        snapshotted: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActivePopover {
    None,
    Color,
    Size,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StyleTarget {
    None,
    Text,
    Shape,
    Highlighter,
}

pub struct OverlayState {
    pub desktop: CapturedDesktop,
    pub mode: OverlayMode,
    pub selection: Option<SelectionRect>,
    pub doc: AnnotationDocument,
    pub tool: Tool,
    pub color: [u8; 4],
    pub stroke: f32,
    pub font_size: f32,
    pub text_bg_enabled: bool,
    pub text_bg_color: [u8; 4],
    pub shape_fill_enabled: bool,
    pub shape_fill_color: [u8; 4],
    pub highlighter_alpha: u8,
    texture: Option<TextureHandle>,
    texture_uploaded: bool,
    drag: Option<DragAction>,
    text_draft: Option<TextDraft>,
    popover: ActivePopover,
    error_banner: Option<String>,
    rail_rect: Option<Rect>,
    action_rect: Option<Rect>,
    popover_rect: Option<Rect>,
    size_pill_rect: Option<Rect>,
    style_bar_rect: Option<Rect>,
    text_editor_rect: Option<Rect>,
    last_action_w: f32,
    last_style_w: f32,
}

impl OverlayState {
    pub fn new(desktop: CapturedDesktop, mode: OverlayMode, settings: &AppSettings) -> Self {
        Self {
            desktop,
            mode,
            selection: None,
            doc: AnnotationDocument::default(),
            tool: Tool::Select,
            color: settings.default_color,
            stroke: settings.default_stroke,
            font_size: settings.default_font_size,
            text_bg_enabled: settings.text_bg_enabled,
            text_bg_color: settings.text_bg_color,
            shape_fill_enabled: settings.shape_fill_enabled,
            shape_fill_color: settings.shape_fill_color,
            highlighter_alpha: settings.highlighter_alpha,
            texture: None,
            texture_uploaded: false,
            drag: None,
            text_draft: None,
            popover: ActivePopover::None,
            error_banner: None,
            rail_rect: None,
            action_rect: None,
            popover_rect: None,
            size_pill_rect: None,
            style_bar_rect: None,
            text_editor_rect: None,
            last_action_w: 396.0,
            last_style_w: 440.0,
        }
    }

    pub fn set_shared_texture(&mut self, tex: TextureHandle) {
        self.texture = Some(tex);
        self.texture_uploaded = false;
    }

    pub fn take_texture(&mut self) -> Option<TextureHandle> {
        self.texture_uploaded = false;
        self.texture.take()
    }

    pub fn persist_preferences(&self, settings: &mut AppSettings) {
        settings.default_color = self.color;
        settings.default_stroke = self.stroke;
        settings.default_font_size = self.font_size;
        settings.text_bg_enabled = self.text_bg_enabled;
        settings.text_bg_color = self.text_bg_color;
        settings.shape_fill_enabled = self.shape_fill_enabled;
        settings.shape_fill_color = self.shape_fill_color;
        settings.highlighter_alpha = self.highlighter_alpha;
    }

    fn ensure_texture(&mut self, ctx: &egui::Context) -> &TextureHandle {
        if !self.texture_uploaded || self.texture.is_none() {
            let color_image = egui::ColorImage::from_rgba_unmultiplied(
                [self.desktop.width as usize, self.desktop.height as usize],
                self.desktop.pixels.as_raw(),
            );
            if let Some(tex) = &mut self.texture {
                if tex.size() == color_image.size {
                    tex.set(color_image, TextureOptions::NEAREST);
                } else {
                    *tex =
                        ctx.load_texture("shutterpane_desktop", color_image, TextureOptions::NEAREST);
                }
            } else {
                self.texture = Some(ctx.load_texture(
                    "shutterpane_desktop",
                    color_image,
                    TextureOptions::NEAREST,
                ));
            }
            self.texture_uploaded = true;
        }
        self.texture.as_ref().expect("desktop texture initialized")
    }

    fn phys_to_ui(&self, screen: Rect, p: [f32; 2]) -> Pos2 {
        let sx = screen.width() / (self.desktop.width.max(1) as f32);
        let sy = screen.height() / (self.desktop.height.max(1) as f32);
        pos2(
            screen.left() + (p[0] - self.desktop.origin_x as f32) * sx,
            screen.top() + (p[1] - self.desktop.origin_y as f32) * sy,
        )
    }

    fn ui_to_phys(&self, screen: Rect, pos: Pos2) -> [f32; 2] {
        let sx = (self.desktop.width.max(1) as f32) / screen.width().max(1.0);
        let sy = (self.desktop.height.max(1) as f32) / screen.height().max(1.0);
        [
            self.desktop.origin_x as f32 + (pos.x - screen.left()) * sx,
            self.desktop.origin_y as f32 + (pos.y - screen.top()) * sy,
        ]
    }

    fn ui_to_phys_i32(&self, screen: Rect, pos: Pos2) -> [i32; 2] {
        let p = self.ui_to_phys(screen, pos);
        let bounds = self.desktop.bounds();
        [
            (p[0].round() as i32).clamp(bounds.0, bounds.0 + bounds.2 as i32),
            (p[1].round() as i32).clamp(bounds.1, bounds.1 + bounds.3 as i32),
        ]
    }

    fn ui_scale(&self, screen: Rect) -> f32 {
        screen.width() / (self.desktop.width.max(1) as f32)
    }

    fn sel_to_ui(&self, screen: Rect, sel: SelectionRect) -> Rect {
        let min = self.phys_to_ui(screen, [sel.x as f32, sel.y as f32]);
        let max = self.phys_to_ui(screen, [sel.right() as f32, sel.bottom() as f32]);
        Rect::from_min_max(min, max)
    }

    fn current_selection_or_desktop(&self) -> SelectionRect {
        self.selection
            .unwrap_or_else(|| SelectionRect {
                x: self.desktop.origin_x,
                y: self.desktop.origin_y,
                width: self.desktop.width,
                height: self.desktop.height,
            })
            .clamped(self.desktop.bounds())
    }

    fn export_selection(&mut self, fonts: &FontCache) -> Result<RgbaImage> {
        self.commit_text_draft();
        let sel = self.current_selection_or_desktop();
        composite_selection(
            &self.desktop.pixels,
            (self.desktop.origin_x, self.desktop.origin_y),
            sel,
            &self.doc.items,
            fonts,
        )
    }

    fn commit_text_draft(&mut self) {
        let Some(draft) = self.text_draft.take() else {
            return;
        };
        self.text_editor_rect = None;
        let trimmed = draft.text.trim_end();
        if trimmed.is_empty() {
            if let Some(idx) = draft.editing_index
                && idx < self.doc.items.len()
            {
                self.doc.snapshot();
                self.doc.items.remove(idx);
                self.doc.selected = None;
            }
            return;
        }
        let item = Annotation::Text {
            pos: draft.pos,
            max_width: draft.max_width,
            content: trimmed.to_string(),
            color: draft.color,
            font_size: draft.font_size,
            bg_color: draft.bg_color,
        };
        if let Some(idx) = draft.editing_index
            && idx < self.doc.items.len()
        {
            self.doc.snapshot();
            self.doc.items[idx] = item;
            self.doc.selected = Some(idx);
        } else {
            self.doc.push(item);
        }
        self.font_size = draft.font_size;
        self.color = draft.color;
        self.text_bg_enabled = draft.bg_color.is_some();
        if let Some(bg) = draft.bg_color {
            self.text_bg_color = bg;
        }
    }

    fn open_text_draft_for_existing(&mut self, idx: usize) {
        let Some(Annotation::Text {
            pos,
            max_width,
            content,
            color,
            font_size,
            bg_color,
        }) = self.doc.items.get(idx).cloned()
        else {
            return;
        };
        let sel = self.current_selection_or_desktop();
        let clamped_w = max_width.clamp(48.0, (sel.right() as f32 - pos[0] - 8.0).max(48.0));
        self.tool = Tool::Text;
        self.color = color;
        self.font_size = font_size;
        self.text_bg_enabled = bg_color.is_some();
        if let Some(bg) = bg_color {
            self.text_bg_color = bg;
        }
        self.text_draft = Some(TextDraft {
            editing_index: Some(idx),
            pos,
            max_width: clamped_w,
            text: content,
            color,
            font_size,
            bg_color,
            just_opened: true,
        });
    }

    fn open_new_text_draft_at(&mut self, pos_phys: [f32; 2]) {
        let sel = self.current_selection_or_desktop();
        let min_w = (sel.width as f32 - 20.0).clamp(48.0, 200.0);
        let max_x = (sel.right() as f32 - min_w - 10.0).max(sel.x as f32 + 10.0);
        let x = pos_phys[0].clamp(sel.x as f32 + 10.0, max_x);
        let min_h = (self.font_size * 1.6).min((sel.height as f32 - 16.0).max(18.0));
        let max_y = (sel.bottom() as f32 - min_h - 8.0).max(sel.y as f32 + 8.0);
        let y = pos_phys[1].clamp(sel.y as f32 + 8.0, max_y);
        let max_width = (sel.right() as f32 - x - 10.0).max(48.0);
        self.text_draft = Some(TextDraft {
            editing_index: None,
            pos: [x, y],
            max_width,
            text: String::new(),
            color: self.color,
            font_size: self.font_size,
            bg_color: self.text_bg_enabled.then_some(self.text_bg_color),
            just_opened: true,
        });
    }

    fn pointer_on_chrome(&self, pos: Pos2) -> bool {
        [
            self.rail_rect,
            self.action_rect,
            self.popover_rect,
            self.size_pill_rect,
            self.style_bar_rect,
            self.text_editor_rect,
        ]
        .into_iter()
        .flatten()
        .any(|r| r.expand(2.0).contains(pos))
    }

    pub fn show_ui(&mut self, ui: &mut egui::Ui, fonts: &FontCache) -> OverlayOutcome {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let tex_id = self.ensure_texture(&ctx).id();

        let painter = ui.painter_at(screen);
        painter.image(
            tex_id,
            screen,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        let mut outcome = OverlayOutcome::None;
        let started_with_text_draft = self.text_draft.is_some();

        // Keyboard shortcuts and scroll resizing.
        let mut shortcut_action: Option<OverlayOutcome> = None;
        ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            if i.key_pressed(Key::Escape) {
                if self.text_draft.is_some() {
                    self.commit_text_draft();
                } else if self.popover != ActivePopover::None {
                    self.popover = ActivePopover::None;
                } else if self.doc.selected.is_some() {
                    self.doc.selected = None;
                } else {
                    shortcut_action = Some(OverlayOutcome::Cancel);
                }
                return;
            }
            if cmd && i.key_pressed(Key::A) && !started_with_text_draft {
                self.selection = Some(SelectionRect {
                    x: self.desktop.origin_x,
                    y: self.desktop.origin_y,
                    width: self.desktop.width,
                    height: self.desktop.height,
                });
                return;
            }
            if cmd && i.key_pressed(Key::Z) && !started_with_text_draft {
                if shift {
                    self.doc.redo();
                } else {
                    self.doc.undo();
                }
                return;
            }
            if cmd && i.key_pressed(Key::Y) && !started_with_text_draft {
                self.doc.redo();
                return;
            }
            let copy_shortcut = !started_with_text_draft
                && (i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                    || (cmd && i.key_pressed(Key::C)));
            if copy_shortcut {
                match self.export_selection(fonts) {
                    Ok(img) => shortcut_action = Some(OverlayOutcome::Copy(img)),
                    Err(err) => self.error_banner = Some(err.to_string()),
                }
                return;
            }
            if cmd && i.key_pressed(Key::S) {
                match self.export_selection(fonts) {
                    Ok(img) => {
                        shortcut_action = Some(if shift {
                            OverlayOutcome::QuickSave(img)
                        } else {
                            OverlayOutcome::SaveDialog(img)
                        });
                    }
                    Err(err) => self.error_banner = Some(err.to_string()),
                }
                return;
            }
            if cmd && i.key_pressed(Key::R) {
                if let Some(sel) = self.selection {
                    shortcut_action = Some(OverlayOutcome::RecordRegion(sel));
                }
                return;
            }
            if cmd && i.key_pressed(Key::P) {
                match self.export_selection(fonts) {
                    Ok(img) => shortcut_action = Some(OverlayOutcome::Pin(img)),
                    Err(err) => self.error_banner = Some(err.to_string()),
                }
                return;
            }

            if started_with_text_draft {
                if cmd && i.key_pressed(Key::Enter) {
                    self.commit_text_draft();
                } else if cmd && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                    if let Some(d) = &mut self.text_draft {
                        d.font_size = (d.font_size + 2.0).clamp(12.0, 96.0);
                        self.font_size = d.font_size;
                    }
                } else if cmd && i.key_pressed(Key::Minus)
                    && let Some(d) = &mut self.text_draft
                {
                    d.font_size = (d.font_size - 2.0).clamp(12.0, 96.0);
                    self.font_size = d.font_size;
                }
                return;
            }

            if (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
                && self.doc.delete_selected()
            {
                return;
            }

            if self.mode == OverlayMode::SelectRecordArea
                && i.key_pressed(Key::Enter)
                && let Some(sel) = self.selection
            {
                shortcut_action = Some(OverlayOutcome::RecordRegion(sel));
                return;
            }

            if !cmd && !i.modifiers.alt {
                let key_tool = [
                    (Key::V, Tool::Select),
                    (Key::P, Tool::Pen),
                    (Key::L, Tool::Line),
                    (Key::A, Tool::Arrow),
                    (Key::R, Tool::Rect),
                    (Key::O, Tool::Ellipse),
                    (Key::H, Tool::Highlighter),
                    (Key::T, Tool::Text),
                    (Key::B, Tool::Blur),
                    (Key::N, Tool::Step),
                ]
                .into_iter()
                .find_map(|(k, t)| i.key_pressed(k).then_some(t));
                if let Some(t) = key_tool {
                    self.tool = t;
                    if t != Tool::Select {
                        self.doc.selected = None;
                    }
                    self.popover = ActivePopover::None;
                }
            }

            let scroll = i.smooth_scroll_delta.y;
            if scroll.abs() > 0.5 {
                let delta = if scroll > 0.0 { 1.0 } else { -1.0 };
                if let Some(d) = &mut self.text_draft {
                    d.font_size = (d.font_size + delta * 2.0).clamp(12.0, 96.0);
                    self.font_size = d.font_size;
                } else if let Some(idx) = self.doc.selected
                    && let Some(item) = self.doc.items.get_mut(idx)
                {
                    let _ = item.adjust_size(delta);
                } else if self.tool.uses_font_size() {
                    self.font_size = (self.font_size + delta * 2.0).clamp(12.0, 96.0);
                } else {
                    self.stroke = (self.stroke + delta).clamp(1.0, 24.0);
                }
            }
        });

        if let Some(act) = shortcut_action {
            return act;
        }

        // Paint dimming veil around selection.
        let veil = Color32::from_rgba_unmultiplied(12, 11, 16, 148);
        if let Some(sel) = self.selection {
            let sel_ui = self.sel_to_ui(screen, sel);
            painter.rect_filled(
                Rect::from_min_max(screen.min, pos2(screen.max.x, sel_ui.top())),
                0.0,
                veil,
            );
            painter.rect_filled(
                Rect::from_min_max(pos2(screen.min.x, sel_ui.bottom()), screen.max),
                0.0,
                veil,
            );
            painter.rect_filled(
                Rect::from_min_max(pos2(screen.min.x, sel_ui.top()), pos2(sel_ui.left(), sel_ui.bottom())),
                0.0,
                veil,
            );
            painter.rect_filled(
                Rect::from_min_max(pos2(sel_ui.right(), sel_ui.top()), pos2(screen.max.x, sel_ui.bottom())),
                0.0,
                veil,
            );

            // Paint committed annotations clipped cleanly to the selected area.
            let clipped = painter.with_clip_rect(sel_ui);
            for (idx, item) in self.doc.items.iter().enumerate() {
                if self
                    .text_draft
                    .as_ref()
                    .and_then(|d| d.editing_index)
                    == Some(idx)
                {
                    continue;
                }
                self.paint_annotation(&clipped, screen, item, self.doc.selected == Some(idx));
            }
            if let Some(DragAction::DrawAnnotation { draft }) = &self.drag {
                self.paint_annotation(&clipped, screen, draft, false);
            }

            // Selection frame & 8 resize handles.
            let border = Color32::from_rgb(255, 180, 155);
            painter.rect_stroke(
                sel_ui,
                0.0,
                Stroke::new(1.5, border),
                StrokeKind::Outside,
            );
            for &handle in ALL_HANDLES {
                let hp = sel.handle_center(handle);
                let hui = self.phys_to_ui(screen, [hp[0] as f32, hp[1] as f32]);
                let box_rect = Rect::from_center_size(hui, vec2(8.0, 8.0));
                painter.rect_filled(box_rect, 1.5, border);
                painter.rect_stroke(
                    box_rect,
                    1.5,
                    Stroke::new(1.0, Color32::from_rgb(20, 18, 25)),
                    StrokeKind::Outside,
                );
            }

            // Pixel dimension badge.
            let badge_text = format!("{} × {} px", sel.width, sel.height);
            let badge_pos = if sel_ui.top() >= 42.0 {
                pos2(sel_ui.left().max(screen.left() + 8.0), sel_ui.top() - 38.0)
            } else {
                pos2(sel_ui.left() + 8.0, sel_ui.top() + 10.0)
            };
            let badge_resp = egui::Area::new(egui::Id::unique("overlay_dim_badge"))
                .order(Order::Middle)
                .fixed_pos(badge_pos)
                .show(&ctx, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(24, 22, 31, 232))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(65, 58, 82)))
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(badge_text)
                                        .font(FontId::monospace(12.0))
                                        .color(Color32::from_rgb(245, 241, 236)),
                                )
                                .extend(),
                            );
                        });
                });
            self.size_pill_rect = Some(badge_resp.response.rect);

            // Floating tool rail + contextual style bar + bottom action bar.
            if !matches!(self.drag, Some(DragAction::NewSelection { .. })) {
                if self.mode == OverlayMode::Capture {
                    outcome = self.show_capture_chrome(&ctx, screen, sel_ui, fonts);
                    self.show_style_bar(&ctx, screen, sel_ui);
                } else {
                    self.style_bar_rect = None;
                    outcome = self.show_record_area_chrome(&ctx, screen, sel_ui);
                }
            } else {
                self.rail_rect = None;
                self.action_rect = None;
                self.popover_rect = None;
                self.size_pill_rect = None;
                self.style_bar_rect = None;
            }
        } else {
            self.rail_rect = None;
            self.action_rect = None;
            self.popover_rect = None;
            self.size_pill_rect = None;
            self.style_bar_rect = None;
            painter.rect_filled(screen, 0.0, veil);
            let hint = match self.mode {
                OverlayMode::Capture => {
                    "Drag to select area   ·   Ctrl+A full screen   ·   Esc cancel"
                }
                OverlayMode::SelectRecordArea => {
                    "Drag area to record   ·   Ctrl+A full screen   ·   Esc cancel"
                }
            };
            egui::Area::new(egui::Id::unique("overlay_start_hint"))
                .order(Order::Middle)
                .anchor(Align2::CENTER_TOP, vec2(0.0, 22.0))
                .show(&ctx, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(24, 22, 31, 238))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(78, 70, 96)))
                        .corner_radius(99)
                        .inner_margin(Margin::symmetric(16, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let icon_rect = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover()).0;
                                icons::draw(ui.painter(), icon_rect, Icon::Viewfinder, Color32::from_rgb(245, 241, 236));
                                ui.label(
                                    RichText::new(hint)
                                        .size(13.0)
                                        .color(Color32::from_rgb(245, 241, 236)),
                                );
                            });
                        });
                });
        }

        if let Some(err) = &self.error_banner {
            egui::Area::new(egui::Id::unique("overlay_error"))
                .order(Order::Tooltip)
                .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
                .show(&ctx, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgb(160, 42, 56))
                        .corner_radius(8)
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.label(RichText::new(err).color(Color32::WHITE).size(13.0));
                        });
                });
        }

        // Inline Text editor over the canvas.
        self.show_inline_text_editor(&ctx, screen);

        let ending_with_text_draft = self.text_draft.is_some();
        if !matches!(outcome, OverlayOutcome::None) || started_with_text_draft || ending_with_text_draft {
            return outcome;
        }
        self.handle_canvas_pointer(&ctx, screen);
        outcome
    }

    fn style_target(&self) -> StyleTarget {
        if self.text_draft.is_some() {
            return StyleTarget::Text;
        }
        if let Some(idx) = self.doc.selected
            && let Some(item) = self.doc.items.get(idx)
        {
            return match item {
                Annotation::Text { .. } => StyleTarget::Text,
                Annotation::Rect { .. } | Annotation::Ellipse { .. } => StyleTarget::Shape,
                Annotation::Highlighter { .. } => StyleTarget::Highlighter,
                _ => StyleTarget::None,
            };
        }
        match self.tool {
            Tool::Text => StyleTarget::Text,
            Tool::Rect | Tool::Ellipse => StyleTarget::Shape,
            Tool::Highlighter => StyleTarget::Highlighter,
            _ => StyleTarget::None,
        }
    }

    fn show_style_bar(&mut self, ctx: &egui::Context, screen: Rect, sel_ui: Rect) {
        let target = self.style_target();
        if target == StyleTarget::None {
            self.style_bar_rect = None;
            return;
        }

        let bar_h = 32.0;
        let est_w = self.style_bar_rect.map(|r| r.width()).unwrap_or(self.last_style_w);
        let bar_y = if sel_ui.top() >= bar_h + 14.0 {
            sel_ui.top() - bar_h - 10.0
        } else {
            (sel_ui.top() + 10.0)
                .clamp(screen.top() + 8.0, (screen.bottom() - bar_h - 8.0).max(screen.top() + 8.0))
        };
        let min_x = self
            .size_pill_rect
            .filter(|r| r.top() < bar_y + bar_h + 2.0 && r.bottom() > bar_y - 2.0)
            .map(|r| r.right() + 8.0)
            .unwrap_or(sel_ui.left())
            .max(screen.left() + 8.0);
        let bar_x = min_x.min((screen.right() - est_w - 8.0).max(screen.left() + 8.0));

        let mut open_edit_idx: Option<usize> = None;
        let mut commit_draft_now = false;

        let resp = egui::Area::new(egui::Id::unique("overlay_style_bar"))
            .order(Order::Foreground)
            .fixed_pos(pos2(bar_x, bar_y))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(28, 26, 36, 246))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(78, 70, 96)))
                    .corner_radius(9)
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            match target {
                                StyleTarget::Text => {
                                    let selected_text_idx = self
                                        .text_draft
                                        .is_none()
                                        .then_some(self.doc.selected)
                                        .flatten()
                                        .filter(|&i| matches!(self.doc.items.get(i), Some(Annotation::Text { .. })));

                                    if self.text_draft.is_some() {
                                        if ui.small_button("Done").clicked() {
                                            commit_draft_now = true;
                                        }
                                        ui.separator();
                                    } else if let Some(idx) = selected_text_idx {
                                        if ui.small_button("Edit").clicked() {
                                            open_edit_idx = Some(idx);
                                        }
                                        ui.separator();
                                    }

                                    let (mut cur_sz, mut cur_ink, mut cur_bg) =
                                        if let Some(d) = &self.text_draft {
                                            (d.font_size, d.color, d.bg_color)
                                        } else if let Some(idx) = selected_text_idx
                                            && let Some(Annotation::Text {
                                                font_size,
                                                color,
                                                bg_color,
                                                ..
                                            }) = self.doc.items.get(idx)
                                        {
                                            (*font_size, *color, *bg_color)
                                        } else {
                                            (
                                                self.font_size,
                                                self.color,
                                                self.text_bg_enabled.then_some(self.text_bg_color),
                                            )
                                        };

                                    let mut changed_text = false;
                                    let mut snapshot_needed = false;
                                    let mut refocus_draft = false;

                                    if ui.small_button("−").clicked() {
                                        snapshot_needed = true;
                                        cur_sz = (cur_sz - 2.0).clamp(12.0, 96.0);
                                        changed_text = true;
                                        refocus_draft = true;
                                    }
                                    ui.label(
                                        RichText::new(format!("{}pt", cur_sz.round() as i32))
                                            .font(FontId::monospace(11.0))
                                            .color(Color32::from_rgb(245, 241, 236)),
                                    );
                                    if ui.small_button("+").clicked() {
                                        snapshot_needed = true;
                                        cur_sz = (cur_sz + 2.0).clamp(12.0, 96.0);
                                        changed_text = true;
                                        refocus_draft = true;
                                    }
                                    ui.separator();

                                    for &(rgb, tip) in INK_PRESETS {
                                        let active = cur_ink[0] == rgb[0]
                                            && cur_ink[1] == rgb[1]
                                            && cur_ink[2] == rgb[2];
                                        if mini_swatch(ui, [rgb[0], rgb[1], rgb[2], 255], active, tip)
                                        {
                                            snapshot_needed = true;
                                            cur_ink = [rgb[0], rgb[1], rgb[2], cur_ink[3].max(16)];
                                            changed_text = true;
                                            refocus_draft = true;
                                        }
                                    }
                                    ui.separator();

                                    let mut fill_on = cur_bg.is_some();
                                    if ui
                                        .selectable_label(fill_on, "Fill")
                                        .on_hover_text("Toggle background box fill")
                                        .clicked()
                                    {
                                        snapshot_needed = true;
                                        fill_on = !fill_on;
                                        if fill_on {
                                            let a = self.text_bg_color[3].max(40);
                                            cur_bg = Some([
                                                self.text_bg_color[0],
                                                self.text_bg_color[1],
                                                self.text_bg_color[2],
                                                a,
                                            ]);
                                        } else {
                                            cur_bg = None;
                                        }
                                        changed_text = true;
                                        refocus_draft = true;
                                    }

                                    if let Some(mut bg) = cur_bg {
                                        for &(rgb, tip) in FILL_PRESETS {
                                            let active = bg[0] == rgb[0]
                                                && bg[1] == rgb[1]
                                                && bg[2] == rgb[2];
                                            if mini_swatch(ui, [rgb[0], rgb[1], rgb[2], 255], active, tip)
                                            {
                                                snapshot_needed = true;
                                                bg = [rgb[0], rgb[1], rgb[2], bg[3].max(20)];
                                                changed_text = true;
                                                refocus_draft = true;
                                            }
                                        }
                                        let mut pct = ((bg[3] as f32 / 255.0) * 100.0).round() as u32;
                                        ui.spacing_mut().slider_width = 58.0;
                                        let sl = ui.add(
                                            egui::Slider::new(&mut pct, 0..=100)
                                                .suffix("%")
                                                .clamping(egui::SliderClamping::Always),
                                        );
                                        if sl.drag_started() {
                                            snapshot_needed = true;
                                        }
                                        if sl.changed() {
                                            bg[3] = ((pct as f32 / 100.0) * 255.0).round() as u8;
                                            changed_text = true;
                                        }
                                        if sl.drag_stopped() {
                                            refocus_draft = true;
                                        }
                                        if changed_text {
                                            cur_bg = Some(bg);
                                        }
                                    }

                                    if changed_text {
                                        self.font_size = cur_sz;
                                        self.color = cur_ink;
                                        self.text_bg_enabled = cur_bg.is_some();
                                        if let Some(bg) = cur_bg {
                                            self.text_bg_color = bg;
                                        }
                                        if let Some(d) = &mut self.text_draft {
                                            d.font_size = cur_sz;
                                            d.color = cur_ink;
                                            d.bg_color = cur_bg;
                                            if refocus_draft {
                                                d.just_opened = true;
                                            }
                                        } else if let Some(idx) = selected_text_idx {
                                            if snapshot_needed {
                                                self.doc.snapshot();
                                            }
                                            if let Some(Annotation::Text {
                                                font_size,
                                                color,
                                                bg_color,
                                                ..
                                            }) = self.doc.items.get_mut(idx)
                                            {
                                                *font_size = cur_sz;
                                                *color = cur_ink;
                                                *bg_color = cur_bg;
                                            }
                                        }
                                    }
                                }
                                StyleTarget::Shape => {
                                    let selected_shape_idx = self.doc.selected.filter(|&i| {
                                        matches!(
                                            self.doc.items.get(i),
                                            Some(Annotation::Rect { .. } | Annotation::Ellipse { .. })
                                        )
                                    });
                                    let (mut cur_stroke, mut cur_fill) = if let Some(idx) =
                                        selected_shape_idx
                                        && let Some(
                                            Annotation::Rect { stroke, fill, .. }
                                            | Annotation::Ellipse { stroke, fill, .. },
                                        ) = self.doc.items.get(idx)
                                    {
                                        (*stroke, *fill)
                                    } else {
                                        (
                                            self.stroke,
                                            self.shape_fill_enabled.then_some(self.shape_fill_color),
                                        )
                                    };

                                    let mut changed_shape = false;
                                    let mut snapshot_needed = false;

                                    if ui.small_button("−").clicked() {
                                        snapshot_needed = true;
                                        cur_stroke = (cur_stroke - 1.0).clamp(1.0, 24.0);
                                        changed_shape = true;
                                    }
                                    ui.label(
                                        RichText::new(format!("{}px", cur_stroke.round() as i32))
                                            .font(FontId::monospace(11.0))
                                            .color(Color32::from_rgb(245, 241, 236)),
                                    );
                                    if ui.small_button("+").clicked() {
                                        snapshot_needed = true;
                                        cur_stroke = (cur_stroke + 1.0).clamp(1.0, 24.0);
                                        changed_shape = true;
                                    }
                                    ui.separator();

                                    let mut fill_on = cur_fill.is_some();
                                    if ui
                                        .selectable_label(fill_on, "Fill")
                                        .on_hover_text("Toggle shape interior fill")
                                        .clicked()
                                    {
                                        snapshot_needed = true;
                                        fill_on = !fill_on;
                                        cur_fill = if fill_on {
                                            Some([
                                                self.shape_fill_color[0],
                                                self.shape_fill_color[1],
                                                self.shape_fill_color[2],
                                                self.shape_fill_color[3].max(48),
                                            ])
                                        } else {
                                            None
                                        };
                                        changed_shape = true;
                                    }

                                    if let Some(mut fc) = cur_fill {
                                        for &(rgb, tip) in FILL_PRESETS {
                                            let active = fc[0] == rgb[0]
                                                && fc[1] == rgb[1]
                                                && fc[2] == rgb[2];
                                            if mini_swatch(ui, [rgb[0], rgb[1], rgb[2], 255], active, tip)
                                            {
                                                snapshot_needed = true;
                                                fc = [rgb[0], rgb[1], rgb[2], fc[3].max(24)];
                                                changed_shape = true;
                                            }
                                        }
                                        let mut pct = ((fc[3] as f32 / 255.0) * 100.0).round() as u32;
                                        ui.spacing_mut().slider_width = 58.0;
                                        let sl = ui.add(
                                            egui::Slider::new(&mut pct, 5..=100)
                                                .suffix("%")
                                                .clamping(egui::SliderClamping::Always),
                                        );
                                        if sl.drag_started() {
                                            snapshot_needed = true;
                                        }
                                        if sl.changed() {
                                            fc[3] = ((pct as f32 / 100.0) * 255.0).round() as u8;
                                            changed_shape = true;
                                        }
                                        if changed_shape {
                                            cur_fill = Some(fc);
                                        }
                                    }

                                    if changed_shape {
                                        self.stroke = cur_stroke;
                                        self.shape_fill_enabled = cur_fill.is_some();
                                        if let Some(fc) = cur_fill {
                                            self.shape_fill_color = fc;
                                        }
                                        if let Some(idx) = selected_shape_idx {
                                            if snapshot_needed {
                                                self.doc.snapshot();
                                            }
                                            if let Some(
                                                Annotation::Rect { stroke, fill, .. }
                                                | Annotation::Ellipse { stroke, fill, .. },
                                            ) = self.doc.items.get_mut(idx)
                                            {
                                                *stroke = cur_stroke;
                                                *fill = cur_fill;
                                            }
                                        }
                                    }
                                }
                                StyleTarget::Highlighter => {
                                    let selected_hl = self.doc.selected.filter(|&i| {
                                        matches!(self.doc.items.get(i), Some(Annotation::Highlighter { .. }))
                                    });
                                    let cur_alpha = if let Some(idx) = selected_hl
                                        && let Some(Annotation::Highlighter { color, .. }) =
                                            self.doc.items.get(idx)
                                    {
                                        color[3]
                                    } else {
                                        self.highlighter_alpha
                                    };
                                    let mut pct = ((cur_alpha as f32 / 255.0) * 100.0).round() as u32;
                                    ui.label(
                                        RichText::new("Opacity")
                                            .size(11.5)
                                            .color(Color32::from_rgb(190, 184, 198)),
                                    );
                                    ui.spacing_mut().slider_width = 58.0;
                                    let sl = ui.add(
                                        egui::Slider::new(&mut pct, 15..=85)
                                            .suffix("%")
                                            .clamping(egui::SliderClamping::Always),
                                    );
                                    if sl.drag_started() && selected_hl.is_some() {
                                        self.doc.snapshot();
                                    }
                                    if sl.changed() {
                                        let next_a = ((pct as f32 / 100.0) * 255.0).round() as u8;
                                        self.highlighter_alpha = next_a;
                                        if let Some(idx) = selected_hl
                                            && let Some(Annotation::Highlighter { color, .. }) =
                                                self.doc.items.get_mut(idx)
                                        {
                                            color[3] = next_a;
                                        }
                                    }
                                }
                                StyleTarget::None => {}
                            }
                        });
                    });
            });
        self.style_bar_rect = Some(resp.response.rect);
        self.last_style_w = resp.response.rect.width();

        if commit_draft_now {
            self.commit_text_draft();
        } else if let Some(idx) = open_edit_idx {
            self.open_text_draft_for_existing(idx);
            ctx.request_repaint();
        }
    }

    fn show_inline_text_editor(&mut self, ctx: &egui::Context, screen: Rect) {
        let Some(mut draft) = self.text_draft.take() else {
            self.text_editor_rect = None;
            return;
        };
        let sel = self.current_selection_or_desktop();
        let sel_ui = self.sel_to_ui(screen, sel);
        let ui_scale = self.ui_scale(screen);

        // Keep starting X and max_width inside selection bounds.
        draft.pos[0] = draft.pos[0].clamp(
            sel.x as f32 + 6.0,
            (sel.right() as f32 - 54.0).max(sel.x as f32 + 6.0),
        );
        draft.max_width = draft
            .max_width
            .clamp(48.0, (sel.right() as f32 - draft.pos[0] - 12.0).max(48.0));

        let ui_pos = self.phys_to_ui(screen, draft.pos);
        let max_ui_w = (draft.max_width * ui_scale).clamp(48.0, (sel_ui.right() - ui_pos.x - 8.0).max(48.0));
        let scaled_font = (draft.font_size * ui_scale).clamp(10.0, 96.0);
        let color = Color32::from_rgba_unmultiplied(
            draft.color[0],
            draft.color[1],
            draft.color[2],
            draft.color[3],
        );
        let fill = match draft.bg_color {
            Some(bg) if bg[3] > 0 => Color32::from_rgba_unmultiplied(bg[0], bg[1], bg[2], bg[3]),
            _ => Color32::from_rgba_unmultiplied(16, 15, 22, 24),
        };

        let still_opening_click = ctx.input(|i| i.pointer.primary_down() || i.pointer.any_released());
        let mut settled_focus = false;
        let area_resp = egui::Area::new(egui::Id::unique("overlay_inline_text"))
            .order(Order::Foreground)
            .fixed_pos(ui_pos - vec2(6.0, 4.0))
            .show(ctx, |ui| {
                ui.set_max_width(max_ui_w + 16.0);
                Frame::new()
                    .fill(fill)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(240, 138, 116)))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.set_max_width(max_ui_w);
                        let edit = egui::TextEdit::multiline(&mut draft.text)
                            .id(egui::Id::unique("overlay_inline_text_edit"))
                            .frame(Frame::NONE)
                            .font(FontId::proportional(scaled_font))
                            .text_color(color)
                            .desired_width(max_ui_w)
                            .desired_rows(1);
                        let resp = ui.add(edit);
                        if draft.just_opened {
                            if !ui.is_sizing_pass() && resp.has_focus() && !still_opening_click {
                                settled_focus = true;
                            } else {
                                resp.request_focus();
                                ctx.request_repaint();
                            }
                        } else if resp.clicked() {
                            resp.request_focus();
                        }
                    });
            });
        if settled_focus {
            draft.just_opened = false;
        }

        let rect = area_resp.response.rect;
        self.text_editor_rect = Some(rect);

        // If multi-line typing expands past the bottom of the selection box, nudge upward cleanly.
        if rect.bottom() > sel_ui.bottom() - 4.0 {
            let dy_phys = (rect.bottom() - (sel_ui.bottom() - 4.0)) / ui_scale.max(0.1);
            draft.pos[1] = (draft.pos[1] - dy_phys).max(sel.y as f32 + 6.0);
            ctx.request_repaint();
        }

        self.text_draft = Some(draft);
        let guard_just_opened = self.text_draft.as_ref().is_some_and(|d| d.just_opened);
        // Commit if user clicked outside the text editor AND outside toolbar/style chrome.
        let clicked_outside = ctx.input(|i| {
            i.pointer.primary_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !rect.expand(4.0).contains(p) && !self.pointer_on_chrome(p))
        });
        if !guard_just_opened && clicked_outside {
            self.commit_text_draft();
        }
    }

    fn show_capture_chrome(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        sel_ui: Rect,
        fonts: &FontCache,
    ) -> OverlayOutcome {
        let mut outcome = OverlayOutcome::None;
        let rail_w = 40.0;
        let rail_h = 460.0;
        let rail_x = if sel_ui.right() + rail_w + 16.0 <= screen.right() {
            sel_ui.right() + 8.0
        } else if sel_ui.left() - rail_w - 16.0 >= screen.left() {
            sel_ui.left() - rail_w - 8.0
        } else {
            (sel_ui.right() - rail_w - 10.0).max(screen.left() + 8.0)
        };
        let rail_y = sel_ui
            .top()
            .clamp(screen.top() + 8.0, (screen.bottom() - rail_h - 48.0).max(screen.top() + 8.0));

        let rail_resp = egui::Area::new(egui::Id::unique("overlay_tool_rail"))
            .order(Order::Middle)
            .fixed_pos(pos2(rail_x, rail_y))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(28, 26, 36, 244))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(68, 60, 86)))
                    .corner_radius(10)
                    .inner_margin(Margin::same(5))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
                        for &tool in Tool::RAIL {
                            let active = self.tool == tool;
                            let clicked = icon_button(
                                ui,
                                Icon::from(tool),
                                active,
                                &format!("{} ({})", tool.label(), tool.shortcut()),
                            );
                            if clicked {
                                if self.text_draft.is_some() && tool != Tool::Text {
                                    self.commit_text_draft();
                                }
                                self.tool = tool;
                                if tool != Tool::Select {
                                    self.doc.selected = None;
                                }
                                self.popover = ActivePopover::None;
                            }
                        }

                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);

                        // Color swatch button.
                        let active_c = Color32::from_rgba_unmultiplied(
                            self.color[0],
                            self.color[1],
                            self.color[2],
                            255,
                        );
                        let (swatch_rect, swatch_resp) =
                            ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
                        ui.painter().rect_filled(
                            swatch_rect,
                            6.0,
                            if self.popover == ActivePopover::Color {
                                Color32::from_rgb(56, 48, 74)
                            } else {
                                Color32::TRANSPARENT
                            },
                        );
                        ui.painter().circle_filled(swatch_rect.center(), 8.5, active_c);
                        ui.painter().circle_stroke(
                            swatch_rect.center(),
                            9.0,
                            Stroke::new(1.2, Color32::from_rgb(245, 241, 236)),
                        );
                        if swatch_resp.on_hover_text("Color").clicked() {
                            self.popover = if self.popover == ActivePopover::Color {
                                ActivePopover::None
                            } else {
                                ActivePopover::Color
                            };
                        }

                        // Stroke / font size button.
                        let size_label = if self.tool.uses_font_size()
                            || self.text_draft.is_some()
                            || self
                                .doc
                                .selected
                                .and_then(|i| self.doc.items.get(i))
                                .is_some_and(|a| matches!(a, Annotation::Text { .. }))
                        {
                            format!("{}p", self.font_size.round() as i32)
                        } else {
                            format!("{}px", self.stroke.round() as i32)
                        };
                        let (size_rect, size_resp) =
                            ui.allocate_exact_size(vec2(30.0, 26.0), Sense::click());
                        ui.painter().rect_filled(
                            size_rect,
                            6.0,
                            if self.popover == ActivePopover::Size || size_resp.hovered() {
                                Color32::from_rgb(52, 46, 68)
                            } else {
                                Color32::from_rgb(38, 35, 50)
                            },
                        );
                        ui.painter().text(
                            size_rect.center(),
                            Align2::CENTER_CENTER,
                            size_label,
                            FontId::monospace(10.5),
                            Color32::from_rgb(245, 241, 236),
                        );
                        if size_resp
                            .on_hover_text("Stroke / text size (or scroll mouse wheel)")
                            .clicked()
                        {
                            self.popover = if self.popover == ActivePopover::Size {
                                ActivePopover::None
                            } else {
                                ActivePopover::Size
                            };
                        }

                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);

                        if icon_button_enabled(
                            ui,
                            Icon::Undo,
                            self.doc.can_undo(),
                            "Undo (Ctrl+Z)",
                        ) {
                            self.doc.undo();
                        }
                        if icon_button_enabled(
                            ui,
                            Icon::Redo,
                            self.doc.can_redo(),
                            "Redo (Ctrl+Y)",
                        ) {
                            self.doc.redo();
                        }
                        if icon_button_enabled(
                            ui,
                            Icon::Trash,
                            self.doc.selected.is_some(),
                            "Delete selected mark (Del)",
                        ) {
                            self.doc.delete_selected();
                        }
                    });
            });
        self.rail_rect = Some(rail_resp.response.rect);

        // Popover next to the tool rail.
        self.popover_rect = None;
        if self.popover != ActivePopover::None {
            let pop_x = if rail_resp.response.rect.right() + 170.0 <= screen.right() {
                rail_resp.response.rect.right() + 8.0
            } else {
                (rail_resp.response.rect.left() - 170.0).max(screen.left() + 8.0)
            };
            let pop_y = (rail_resp.response.rect.bottom() - 150.0).max(screen.top() + 8.0);
            let pop_resp = egui::Area::new(egui::Id::unique("overlay_popover"))
                .order(Order::Foreground)
                .fixed_pos(pos2(pop_x, pop_y))
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgb(28, 26, 36))
                        .stroke(Stroke::new(1.0, Color32::from_rgb(78, 70, 96)))
                        .corner_radius(10)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| match self.popover {
                            ActivePopover::Color => {
                                ui.label(RichText::new("Ink color").size(12.0).color(Color32::from_rgb(184, 176, 188)));
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.set_max_width(136.0);
                                    for &(rgba, name) in COLOR_PALETTE {
                                        let c = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], 255);
                                        let (r, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
                                        ui.painter().circle_filled(r.center(), 10.0, c);
                                        if self.color[..3] == rgba[..3] {
                                            ui.painter().circle_stroke(
                                                r.center(),
                                                12.0,
                                                Stroke::new(2.0, Color32::from_rgb(240, 138, 116)),
                                            );
                                        }
                                        if resp.on_hover_text(name).clicked() {
                                            self.color = rgba;
                                            if let Some(d) = &mut self.text_draft {
                                                d.color = rgba;
                                            } else if let Some(idx) = self.doc.selected
                                                && idx < self.doc.items.len()
                                            {
                                                self.doc.snapshot();
                                                if let Some(item) = self.doc.items.get_mut(idx) {
                                                    let next = if matches!(
                                                        item,
                                                        Annotation::Highlighter { .. }
                                                    ) {
                                                        [
                                                            rgba[0],
                                                            rgba[1],
                                                            rgba[2],
                                                            self.highlighter_alpha,
                                                        ]
                                                    } else {
                                                        rgba
                                                    };
                                                    item.set_color(next);
                                                }
                                            }
                                            self.popover = ActivePopover::None;
                                        }
                                    }
                                });
                            }
                            ActivePopover::Size => {
                                let is_text = self.tool.uses_font_size()
                                    || self.text_draft.is_some()
                                    || self
                                        .doc
                                        .selected
                                        .and_then(|i| self.doc.items.get(i))
                                        .is_some_and(|a| matches!(a, Annotation::Text { .. }));
                                ui.label(
                                    RichText::new(if is_text { "Text size" } else { "Stroke width" })
                                        .size(12.0)
                                        .color(Color32::from_rgb(184, 176, 188)),
                                );
                                ui.add_space(6.0);
                                if is_text {
                                    ui.horizontal(|ui| {
                                        for (label, sz) in [("S", 16.0), ("M", 24.0), ("L", 36.0), ("XL", 52.0)] {
                                            if ui.selectable_label((self.font_size - sz).abs() < 2.0, label).clicked() {
                                                self.font_size = sz;
                                                if let Some(d) = &mut self.text_draft {
                                                    d.font_size = sz;
                                                } else if let Some(idx) = self.doc.selected
                                                    && let Some(Annotation::Text { font_size, .. }) = self.doc.items.get_mut(idx)
                                                {
                                                    *font_size = sz;
                                                }
                                            }
                                        }
                                    });
                                    ui.add(egui::Slider::new(&mut self.font_size, 12.0..=96.0).suffix(" pt"));
                                    if let Some(d) = &mut self.text_draft {
                                        d.font_size = self.font_size;
                                    } else if let Some(idx) = self.doc.selected
                                        && let Some(Annotation::Text { font_size, .. }) = self.doc.items.get_mut(idx)
                                    {
                                        *font_size = self.font_size;
                                    }
                                    if ui.checkbox(&mut self.text_bg_enabled, "Background fill").changed() {
                                        let next_bg = self.text_bg_enabled.then_some(self.text_bg_color);
                                        if let Some(d) = &mut self.text_draft {
                                            d.bg_color = next_bg;
                                        } else if let Some(idx) = self.doc.selected
                                            && let Some(Annotation::Text { bg_color, .. }) = self.doc.items.get_mut(idx)
                                        {
                                            *bg_color = next_bg;
                                        }
                                    }
                                } else {
                                    ui.horizontal(|ui| {
                                        for (label, w) in [("Thin", 2.0), ("Med", 4.0), ("Bold", 8.0), ("Wide", 14.0)] {
                                            if ui.selectable_label((self.stroke - w).abs() < 0.8, label).clicked() {
                                                self.stroke = w;
                                            }
                                        }
                                    });
                                    ui.add(egui::Slider::new(&mut self.stroke, 1.0..=24.0).suffix(" px"));
                                }
                            }
                            ActivePopover::None => {}
                        });
                });
            self.popover_rect = Some(pop_resp.response.rect);
        }

        // Horizontal bottom action bar.
        let bar_w = self.action_rect.map(|r| r.width()).unwrap_or(self.last_action_w);
        let bar_h = 40.0;
        let bar_x = (sel_ui.right() - bar_w).clamp(screen.left() + 8.0, (screen.right() - bar_w - 8.0).max(screen.left() + 8.0));
        let bar_y = if sel_ui.bottom() + bar_h + 14.0 <= screen.bottom() {
            sel_ui.bottom() + 8.0
        } else if sel_ui.top() - bar_h - 14.0 >= screen.top() {
            sel_ui.top() - bar_h - 8.0
        } else {
            (sel_ui.bottom() - bar_h - 10.0).max(screen.top() + 8.0)
        };

        let bar_resp = egui::Area::new(egui::Id::unique("overlay_action_bar"))
            .order(Order::Middle)
            .fixed_pos(pos2(bar_x, bar_y))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(28, 26, 36, 244))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(68, 60, 86)))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            if action_pill(ui, Icon::Copy, "Copy", true, false, "Copy image to clipboard (Ctrl+C)") {
                                match self.export_selection(fonts) {
                                    Ok(img) => outcome = OverlayOutcome::Copy(img),
                                    Err(err) => self.error_banner = Some(err.to_string()),
                                }
                            }
                            if action_pill(ui, Icon::Save, "Save…", false, false, "Choose folder & file (Ctrl+S)") {
                                match self.export_selection(fonts) {
                                    Ok(img) => outcome = OverlayOutcome::SaveDialog(img),
                                    Err(err) => self.error_banner = Some(err.to_string()),
                                }
                            }
                            if action_pill(ui, Icon::QuickSave, "Quick", false, false, "Save immediately to Screenshots folder (Ctrl+Shift+S)") {
                                match self.export_selection(fonts) {
                                    Ok(img) => outcome = OverlayOutcome::QuickSave(img),
                                    Err(err) => self.error_banner = Some(err.to_string()),
                                }
                            }
                            if action_pill(ui, Icon::Record, "Record", false, true, "Record this area as MP4 (Ctrl+R)")
                                && let Some(sel) = self.selection
                            {
                                outcome = OverlayOutcome::RecordRegion(sel);
                            }
                            if icon_button(ui, Icon::Pin, false, "Pin on screen (Ctrl+P)") {
                                match self.export_selection(fonts) {
                                    Ok(img) => outcome = OverlayOutcome::Pin(img),
                                    Err(err) => self.error_banner = Some(err.to_string()),
                                }
                            }
                            if icon_button(ui, Icon::Close, false, "Cancel (Esc)") {
                                outcome = OverlayOutcome::Cancel;
                            }
                        });
                    });
            });
        self.action_rect = Some(bar_resp.response.rect);
        self.last_action_w = bar_resp.response.rect.width();
        outcome
    }

    fn show_record_area_chrome(
        &mut self,
        ctx: &egui::Context,
        screen: Rect,
        sel_ui: Rect,
    ) -> OverlayOutcome {
        let mut outcome = OverlayOutcome::None;
        self.rail_rect = None;
        self.popover_rect = None;
        let bar_w = 270.0;
        let bar_h = 40.0;
        let bar_x = (sel_ui.right() - bar_w).clamp(screen.left() + 8.0, (screen.right() - bar_w - 8.0).max(screen.left() + 8.0));
        let bar_y = if sel_ui.bottom() + bar_h + 14.0 <= screen.bottom() {
            sel_ui.bottom() + 8.0
        } else {
            (sel_ui.bottom() - bar_h - 10.0).max(screen.top() + 8.0)
        };
        let bar_resp = egui::Area::new(egui::Id::unique("overlay_record_bar"))
            .order(Order::Middle)
            .fixed_pos(pos2(bar_x, bar_y))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(28, 26, 36, 244))
                    .stroke(Stroke::new(1.0, Color32::from_rgb(68, 60, 86)))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if action_pill(ui, Icon::Record, "Start Recording", false, true, "Record this region (Enter)")
                                && let Some(sel) = self.selection
                            {
                                outcome = OverlayOutcome::RecordRegion(sel);
                            }
                            if action_pill(ui, Icon::Crop, "Annotate", false, false, "Switch to screenshot markup tools") {
                                self.mode = OverlayMode::Capture;
                            }
                            if icon_button(ui, Icon::Close, false, "Cancel (Esc)") {
                                outcome = OverlayOutcome::Cancel;
                            }
                        });
                    });
            });
        self.action_rect = Some(bar_resp.response.rect);
        outcome
    }

    fn handle_canvas_pointer(&mut self, ctx: &egui::Context, screen: Rect) {
        let (pointer_pos, primary_pressed, primary_down, primary_released, double_clicked, shift, space) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.button_double_clicked(egui::PointerButton::Primary),
                i.modifiers.shift,
                i.key_down(Key::Space),
            )
        });

        let Some(pos_ui) = pointer_pos else {
            return;
        };
        let over_chrome = self.pointer_on_chrome(pos_ui);
        let pos_phys = self.ui_to_phys(screen, pos_ui);
        let pos_i32 = self.ui_to_phys_i32(screen, pos_ui);

        // Update hover cursor cleanly.
        if !over_chrome && self.text_draft.is_none() {
            let cursor = if let Some(sel) = self.selection {
                if let Some(h) = self.hit_test_selection_handle(screen, sel, pos_ui) {
                    handle_cursor(h)
                } else if self.tool == Tool::Select && sel.contains(pos_i32[0], pos_i32[1]) {
                    CursorIcon::Grab
                } else if self.tool == Tool::Text {
                    CursorIcon::Text
                } else {
                    CursorIcon::Crosshair
                }
            } else {
                CursorIcon::Crosshair
            };
            ctx.set_cursor_icon(cursor);
        }

        if primary_pressed && !over_chrome {
            self.popover = ActivePopover::None;
            self.error_banner = None;

            if self.selection.is_none() {
                self.drag = Some(DragAction::NewSelection { anchor: pos_i32 });
                self.selection = Some(SelectionRect::from_points(pos_i32, pos_i32));
                return;
            }

            let sel = self.selection.expect("checked above");
            if let Some(handle) = self.hit_test_selection_handle(screen, sel, pos_ui) {
                self.drag = Some(DragAction::ResizeSelection {
                    handle,
                    anchor_mouse: pos_i32,
                    start_rect: sel,
                });
                return;
            }

            // Selected annotation endpoint / text-size / text-width handle check when in Select mode.
            if self.tool == Tool::Select
                && let Some(sel_idx) = self.doc.selected
                && let Some(item) = self.doc.items.get(sel_idx)
            {
                let tol = 10.0 / self.ui_scale(screen).max(0.5);
                match item {
                    Annotation::Line { start, end, .. } | Annotation::Arrow { start, end, .. } => {
                        if dist(pos_phys, *start) <= tol {
                            self.drag = Some(DragAction::ResizeEndpoint {
                                index: sel_idx,
                                is_start: true,
                                snapshotted: false,
                            });
                            return;
                        }
                        if dist(pos_phys, *end) <= tol {
                            self.drag = Some(DragAction::ResizeEndpoint {
                                index: sel_idx,
                                is_start: false,
                                snapshotted: false,
                            });
                            return;
                        }
                    }
                    Annotation::Text {
                        pos,
                        max_width,
                        font_size,
                        ..
                    } => {
                        let (bmin, bmax) = item.bounding_box();
                        let mid_y = (bmin[1] + bmax[1]) * 0.5;
                        let right_handle = [(pos[0] + max_width).max(bmax[0]), mid_y];
                        if dist(pos_phys, right_handle) <= tol {
                            self.drag = Some(DragAction::ResizeTextWidth {
                                index: sel_idx,
                                snapshotted: false,
                            });
                            return;
                        }
                        if dist(pos_phys, bmax) <= tol {
                            self.drag = Some(DragAction::ResizeText {
                                index: sel_idx,
                                start_y: pos_phys[1],
                                start_size: *font_size,
                                snapshotted: false,
                            });
                            return;
                        }
                    }
                    _ => {}
                }
            }

            // Double-click existing text in Select mode opens inline editing.
            if double_clicked
                && let Some(idx) = self.doc.hit_test(pos_phys, 8.0 / self.ui_scale(screen).max(0.5))
                && matches!(self.doc.items.get(idx), Some(Annotation::Text { .. }))
            {
                self.open_text_draft_for_existing(idx);
                ctx.request_repaint();
                return;
            }

            if (self.tool == Tool::Select || space) && sel.contains(pos_i32[0], pos_i32[1]) {
                if !space {
                    let tol = 8.0 / self.ui_scale(screen).max(0.5);
                    if let Some(hit_idx) = self.doc.hit_test(pos_phys, tol) {
                        self.doc.selected = Some(hit_idx);
                        self.drag = Some(DragAction::MoveAnnotation {
                            index: hit_idx,
                            last_pos: pos_phys,
                            snapshotted: false,
                        });
                        return;
                    }
                    self.doc.selected = None;
                }
                self.drag = Some(DragAction::MoveSelection {
                    anchor_mouse: pos_i32,
                    start_rect: sel,
                });
                return;
            }

            if !sel.contains(pos_i32[0], pos_i32[1]) {
                self.drag = Some(DragAction::NewSelection { anchor: pos_i32 });
                self.selection = Some(SelectionRect::from_points(pos_i32, pos_i32));
                self.doc.selected = None;
                return;
            }

            // Inside selection with an active markup tool.
            match self.tool {
                Tool::Select => {}
                Tool::Text => {
                    let tol = 8.0 / self.ui_scale(screen).max(0.5);
                    if let Some(hit_idx) = self.doc.hit_test(pos_phys, tol)
                        && matches!(self.doc.items.get(hit_idx), Some(Annotation::Text { .. }))
                    {
                        self.open_text_draft_for_existing(hit_idx);
                    } else {
                        self.open_new_text_draft_at(pos_phys);
                    }
                    ctx.request_repaint();
                }
                Tool::Step => {
                    let number = self.doc.next_step_number();
                    self.doc.push(Annotation::Step {
                        center: pos_phys,
                        number,
                        color: self.color,
                        radius: 15.0,
                    });
                }
                Tool::Pen => {
                    self.drag = Some(DragAction::DrawAnnotation {
                        draft: Annotation::Pen {
                            points: vec![pos_phys],
                            color: self.color,
                            stroke: self.stroke,
                        },
                    });
                }
                Tool::Highlighter => {
                    self.drag = Some(DragAction::DrawAnnotation {
                        draft: Annotation::Highlighter {
                            points: vec![pos_phys],
                            color: [
                                self.color[0],
                                self.color[1],
                                self.color[2],
                                self.highlighter_alpha,
                            ],
                            stroke: self.stroke,
                        },
                    });
                }
                Tool::Line => {
                    self.drag = Some(DragAction::DrawAnnotation {
                        draft: Annotation::Line {
                            start: pos_phys,
                            end: pos_phys,
                            color: self.color,
                            stroke: self.stroke,
                        },
                    });
                }
                Tool::Arrow => {
                    self.drag = Some(DragAction::DrawAnnotation {
                        draft: Annotation::Arrow {
                            start: pos_phys,
                            end: pos_phys,
                            color: self.color,
                            stroke: self.stroke,
                        },
                    });
                }
                Tool::Rect => {
                    self.drag = Some(DragAction::DrawAnnotation {
                        draft: Annotation::Rect {
                            min: pos_phys,
                            max: pos_phys,
                            color: self.color,
                            stroke: self.stroke,
                            fill: self.shape_fill_enabled.then_some(self.shape_fill_color),
                        },
                    });
                }
                Tool::Ellipse => {
                    self.drag = Some(DragAction::DrawAnnotation {
                        draft: Annotation::Ellipse {
                            min: pos_phys,
                            max: pos_phys,
                            color: self.color,
                            stroke: self.stroke,
                            fill: self.shape_fill_enabled.then_some(self.shape_fill_color),
                        },
                    });
                }
                Tool::Blur => {
                    self.drag = Some(DragAction::DrawAnnotation {
                        draft: Annotation::Blur {
                            min: pos_phys,
                            max: pos_phys,
                            block_size: 12,
                        },
                    });
                }
            }
        }

        if primary_down && let Some(action) = self.drag.as_mut() {
            let bounds = self.desktop.bounds();
            match action {
                DragAction::NewSelection { anchor } => {
                    self.selection = Some(SelectionRect::from_points(*anchor, pos_i32).clamped(bounds));
                }
                DragAction::MoveSelection {
                    anchor_mouse,
                    start_rect,
                } => {
                    let dx = pos_i32[0] - anchor_mouse[0];
                    let dy = pos_i32[1] - anchor_mouse[1];
                    self.selection = Some(start_rect.move_by(dx, dy, bounds));
                }
                DragAction::ResizeSelection {
                    handle,
                    anchor_mouse,
                    start_rect,
                } => {
                    let dx = pos_i32[0] - anchor_mouse[0];
                    let dy = pos_i32[1] - anchor_mouse[1];
                    self.selection = Some(SelectionRect::resized(*start_rect, *handle, dx, dy, bounds));
                }
                DragAction::MoveAnnotation {
                    index,
                    last_pos,
                    snapshotted,
                } => {
                    let dx = pos_phys[0] - last_pos[0];
                    let dy = pos_phys[1] - last_pos[1];
                    if dx.abs() > 0.1 || dy.abs() > 0.1 {
                        if !*snapshotted {
                            self.doc.snapshot();
                            *snapshotted = true;
                        }
                        if let Some(item) = self.doc.items.get_mut(*index) {
                            item.translate(dx, dy);
                            if let (Annotation::Text { pos, .. }, Some(sel)) = (item, self.selection) {
                                pos[0] = pos[0].clamp(
                                    sel.x as f32 + 4.0,
                                    (sel.right() as f32 - 48.0).max(sel.x as f32 + 4.0),
                                );
                                pos[1] = pos[1].clamp(
                                    sel.y as f32 + 4.0,
                                    (sel.bottom() as f32 - 20.0).max(sel.y as f32 + 4.0),
                                );
                            }
                        }
                        *last_pos = pos_phys;
                    }
                }
                DragAction::ResizeEndpoint {
                    index,
                    is_start,
                    snapshotted,
                } => {
                    if !*snapshotted {
                        self.doc.snapshot();
                        *snapshotted = true;
                    }
                    if let Some(
                        Annotation::Line { start, end, .. } | Annotation::Arrow { start, end, .. },
                    ) = self.doc.items.get_mut(*index)
                    {
                        if *is_start {
                            *start = if shift { snap_endpoint(*end, pos_phys, false) } else { pos_phys };
                        } else {
                            *end = if shift { snap_endpoint(*start, pos_phys, false) } else { pos_phys };
                        }
                    }
                }
                DragAction::ResizeText {
                    index,
                    start_y,
                    start_size,
                    snapshotted,
                } => {
                    if !*snapshotted {
                        self.doc.snapshot();
                        *snapshotted = true;
                    }
                    let dy = pos_phys[1] - *start_y;
                    let next = (*start_size + dy * 0.45).clamp(12.0, 96.0);
                    if let Some(Annotation::Text { font_size, .. }) = self.doc.items.get_mut(*index) {
                        *font_size = next;
                        self.font_size = next;
                    }
                }
                DragAction::ResizeTextWidth { index, snapshotted } => {
                    if !*snapshotted {
                        self.doc.snapshot();
                        *snapshotted = true;
                    }
                    let sel = self.selection.unwrap_or(SelectionRect {
                        x: bounds.0,
                        y: bounds.1,
                        width: bounds.2,
                        height: bounds.3,
                    });
                    if let Some(Annotation::Text { pos, max_width, .. }) =
                        self.doc.items.get_mut(*index)
                    {
                        let avail = (sel.right() as f32 - pos[0] - 8.0).max(60.0);
                        *max_width = (pos_phys[0] - pos[0]).clamp(60.0, avail);
                    }
                }
                DragAction::DrawAnnotation { draft } => match draft {
                    Annotation::Pen { points, .. } | Annotation::Highlighter { points, .. } => {
                        if points.last().is_none_or(|p| dist(*p, pos_phys) >= 2.0) {
                            points.push(pos_phys);
                        }
                    }
                    Annotation::Line { start, end, .. } | Annotation::Arrow { start, end, .. } => {
                        *end = if shift {
                            snap_endpoint(*start, pos_phys, false)
                        } else {
                            pos_phys
                        };
                    }
                    Annotation::Rect { min, max, .. } | Annotation::Ellipse { min, max, .. } => {
                        *max = if shift {
                            snap_endpoint(*min, pos_phys, true)
                        } else {
                            pos_phys
                        };
                    }
                    Annotation::Blur { max, .. } => {
                        *max = pos_phys;
                    }
                    _ => {}
                },
            }
        }

        if primary_released && let Some(action) = self.drag.take() {
            match action {
                DragAction::NewSelection { .. } => {
                    if let Some(sel) = self.selection
                        && sel.width < 4
                        && sel.height < 4
                    {
                        self.selection = None;
                    }
                }
                DragAction::DrawAnnotation { draft } => {
                    let valid = match &draft {
                        Annotation::Line { start, end, .. }
                        | Annotation::Arrow { start, end, .. } => dist(*start, *end) >= 4.0,
                        Annotation::Rect { min, max, .. }
                        | Annotation::Ellipse { min, max, .. }
                        | Annotation::Blur { min, max, .. } => {
                            (min[0] - max[0]).abs() >= 4.0 && (min[1] - max[1]).abs() >= 4.0
                        }
                        _ => true,
                    };
                    if valid {
                        self.doc.push(draft);
                    }
                }
                _ => {}
            }
        }
    }

    fn hit_test_selection_handle(
        &self,
        screen: Rect,
        sel: SelectionRect,
        pos_ui: Pos2,
    ) -> Option<ResizeHandle> {
        ALL_HANDLES.iter().copied().find(|&h| {
            let hp = sel.handle_center(h);
            let hui = self.phys_to_ui(screen, [hp[0] as f32, hp[1] as f32]);
            hui.distance(pos_ui) <= 10.0
        })
    }

    fn paint_annotation(
        &self,
        painter: &egui::Painter,
        screen: Rect,
        item: &Annotation,
        selected: bool,
    ) {
        let scale = self.ui_scale(screen);
        match item {
            Annotation::Blur {
                min,
                max,
                block_size,
            } => {
                let x0 = (min[0].min(max[0]).floor() as i32)
                    .clamp(self.desktop.origin_x, self.desktop.origin_x + self.desktop.width as i32);
                let y0 = (min[1].min(max[1]).floor() as i32)
                    .clamp(self.desktop.origin_y, self.desktop.origin_y + self.desktop.height as i32);
                let x1 = (min[0].max(max[0]).ceil() as i32)
                    .clamp(self.desktop.origin_x, self.desktop.origin_x + self.desktop.width as i32);
                let y1 = (min[1].max(max[1]).ceil() as i32)
                    .clamp(self.desktop.origin_y, self.desktop.origin_y + self.desktop.height as i32);
                let step = (*block_size as i32).max(4);
                let mut by = y0;
                while by < y1 {
                    let bh = step.min(y1 - by);
                    let mut bx = x0;
                    while bx < x1 {
                        let bw = step.min(x1 - bx);
                        let sx = ((bx + bw / 2) - self.desktop.origin_x)
                            .clamp(0, self.desktop.width.saturating_sub(1) as i32) as u32;
                        let sy = ((by + bh / 2) - self.desktop.origin_y)
                            .clamp(0, self.desktop.height.saturating_sub(1) as i32) as u32;
                        let px = self.desktop.pixels.get_pixel(sx, sy);
                        let r = Rect::from_min_max(
                            self.phys_to_ui(screen, [bx as f32, by as f32]),
                            self.phys_to_ui(screen, [(bx + bw) as f32, (by + bh) as f32]),
                        );
                        painter.rect_filled(r, 0.0, Color32::from_rgb(px[0], px[1], px[2]));
                        bx += step;
                    }
                    by += step;
                }
            }
            Annotation::Pen {
                points,
                color,
                stroke,
            } => {
                let c = to_color32(*color);
                let w = (*stroke * scale).max(1.0);
                let ui_pts: Vec<Pos2> = points.iter().map(|p| self.phys_to_ui(screen, *p)).collect();
                if ui_pts.len() == 1 {
                    painter.circle_filled(ui_pts[0], w * 0.5, c);
                } else {
                    for seg in ui_pts.windows(2) {
                        painter.line_segment([seg[0], seg[1]], Stroke::new(w, c));
                    }
                }
            }
            Annotation::Highlighter {
                points,
                color,
                stroke,
            } => {
                let c = to_color32(*color);
                let w = ((*stroke * 2.4).clamp(16.0, 56.0) * scale).max(6.0);
                let ui_pts: Vec<Pos2> = points.iter().map(|p| self.phys_to_ui(screen, *p)).collect();
                if ui_pts.len() == 1 {
                    painter.circle_filled(ui_pts[0], w * 0.5, c);
                } else {
                    for seg in ui_pts.windows(2) {
                        painter.line_segment([seg[0], seg[1]], Stroke::new(w, c));
                    }
                }
            }
            Annotation::Line {
                start,
                end,
                color,
                stroke,
            } => {
                painter.line_segment(
                    [self.phys_to_ui(screen, *start), self.phys_to_ui(screen, *end)],
                    Stroke::new((*stroke * scale).max(1.0), to_color32(*color)),
                );
            }
            Annotation::Arrow {
                start,
                end,
                color,
                stroke,
            } => {
                let a = self.phys_to_ui(screen, *start);
                let b = self.phys_to_ui(screen, *end);
                let c = to_color32(*color);
                let w = (*stroke * scale).max(1.0);
                let d = b - a;
                let len = d.length();
                if len > 1.0 {
                    let u = d / len;
                    let n = vec2(-u.y, u.x);
                    let head_len = ((w * 3.6 + 6.0 * scale).clamp(10.0, 40.0)).min(len * 0.65);
                    let half_w = head_len * 0.44;
                    let shaft_end = b - u * (head_len * 0.68);
                    painter.line_segment([a, shaft_end], Stroke::new(w, c));
                    let base = b - u * head_len;
                    painter.add(egui::Shape::convex_polygon(
                        vec![b, base + n * half_w, base - n * half_w],
                        c,
                        Stroke::NONE,
                    ));
                }
            }
            Annotation::Rect {
                min,
                max,
                color,
                stroke,
                fill,
            } => {
                let r = Rect::from_two_pos(
                    self.phys_to_ui(screen, *min),
                    self.phys_to_ui(screen, *max),
                );
                if let Some(fc) = fill
                    && fc[3] > 0
                {
                    painter.rect_filled(r, 0.0, to_color32(*fc));
                }
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new((*stroke * scale).max(1.0), to_color32(*color)),
                    StrokeKind::Middle,
                );
            }
            Annotation::Ellipse {
                min,
                max,
                color,
                stroke,
                fill,
            } => {
                let r = Rect::from_two_pos(
                    self.phys_to_ui(screen, *min),
                    self.phys_to_ui(screen, *max),
                );
                let c = to_color32(*color);
                let st = Stroke::new((*stroke * scale).max(1.0), c);
                let rx = r.width() * 0.5;
                let ry = r.height() * 0.5;
                let center = r.center();
                let segs = 40;
                let pts: Vec<Pos2> = (0..=segs)
                    .map(|k| {
                        let th = (k as f32 / segs as f32) * std::f32::consts::TAU;
                        pos2(center.x + rx * th.cos(), center.y + ry * th.sin())
                    })
                    .collect();
                if let Some(fc) = fill
                    && fc[3] > 0
                {
                    painter.add(egui::Shape::convex_polygon(
                        pts[..segs].to_vec(),
                        to_color32(*fc),
                        Stroke::NONE,
                    ));
                }
                painter.add(egui::Shape::line(pts, st));
            }
            Annotation::Step {
                center,
                number,
                color,
                radius,
            } => {
                let p = self.phys_to_ui(screen, *center);
                let r = (*radius * scale).max(8.0);
                painter.circle_filled(p, r + 2.0, Color32::from_rgba_unmultiplied(255, 255, 255, 235));
                painter.circle_filled(p, r, to_color32(*color));
                let luma = 0.299 * (color[0] as f32)
                    + 0.587 * (color[1] as f32)
                    + 0.114 * (color[2] as f32);
                let fg = if luma > 175.0 {
                    Color32::from_rgb(20, 24, 31)
                } else {
                    Color32::WHITE
                };
                painter.text(
                    p,
                    Align2::CENTER_CENTER,
                    number.to_string(),
                    FontId::proportional(r * 1.15),
                    fg,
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
                let p = self.phys_to_ui(screen, *pos);
                let sz = (*font_size * scale).max(10.0);
                let line_h = (*font_size * 1.28) * scale;
                let wrapped = wrap_text_lines(content, *font_size, *max_width);
                let mut galleys = Vec::with_capacity(wrapped.len());
                let mut max_w = 0.0f32;
                for line in &wrapped {
                    let g = painter.layout_no_wrap(
                        line.clone(),
                        FontId::proportional(sz),
                        to_color32(*color),
                    );
                    max_w = max_w.max(g.size().x);
                    galleys.push(g);
                }
                let total_h = (galleys.len().max(1) as f32) * line_h;
                let text_rect = Rect::from_min_size(p, vec2(max_w.max(4.0), total_h.max(sz)));
                if let Some(bg) = bg_color
                    && bg[3] > 0
                {
                    let pad_x = ((*font_size * 0.34).clamp(5.0, 14.0)) * scale;
                    let pad_y = ((*font_size * 0.22).clamp(3.0, 10.0)) * scale;
                    painter.rect_filled(text_rect.expand2(vec2(pad_x, pad_y)), 6.0, to_color32(*bg));
                }
                for (idx, g) in galleys.into_iter().enumerate() {
                    painter.galley(pos2(p.x, p.y + (idx as f32) * line_h), g, to_color32(*color));
                }
            }
        }

        if selected {
            let (bmin, bmax) = item.bounding_box();
            let ui_box = Rect::from_two_pos(
                self.phys_to_ui(screen, bmin),
                self.phys_to_ui(screen, bmax),
            );
            painter.rect_stroke(
                ui_box,
                4.0,
                Stroke::new(1.2, Color32::from_rgb(240, 138, 116)),
                StrokeKind::Outside,
            );
            match item {
                Annotation::Line { start, end, .. } | Annotation::Arrow { start, end, .. } => {
                    for ep in [*start, *end] {
                        let p = self.phys_to_ui(screen, ep);
                        painter.circle_filled(p, 5.0, Color32::from_rgb(240, 138, 116));
                        painter.circle_stroke(p, 5.0, Stroke::new(1.0, Color32::WHITE));
                    }
                }
                Annotation::Text { pos, max_width, .. } => {
                    let corner = ui_box.right_bottom();
                    painter.rect_filled(
                        Rect::from_center_size(corner, vec2(9.0, 9.0)),
                        2.0,
                        Color32::from_rgb(240, 138, 116),
                    );
                    let width_x = self.phys_to_ui(screen, [pos[0] + max_width, 0.0]).x.max(ui_box.right());
                    let width_handle = pos2(width_x, ui_box.center().y);
                    painter.rect_filled(
                        Rect::from_center_size(width_handle, vec2(7.0, 12.0)),
                        2.0,
                        Color32::from_rgb(245, 241, 236),
                    );
                    painter.rect_stroke(
                        Rect::from_center_size(width_handle, vec2(7.0, 12.0)),
                        2.0,
                        Stroke::new(1.0, Color32::from_rgb(240, 138, 116)),
                        StrokeKind::Outside,
                    );
                }
                _ => {}
            }
        }
    }

    pub fn setup_review_fixture(&mut self) {
        let sel = SelectionRect {
            x: 190,
            y: 120,
            width: 820,
            height: 490,
        };
        self.selection = Some(sel);
        self.tool = Tool::Arrow;
        self.doc.push(Annotation::Blur {
            min: [230.0, 480.0],
            max: [510.0, 532.0],
            block_size: 12,
        });
        self.doc.push(Annotation::Highlighter {
            points: vec![[235.0, 232.0], [560.0, 232.0]],
            color: [255, 214, 10, 96],
            stroke: 8.0,
        });
        self.doc.push(Annotation::Rect {
            min: [600.0, 260.0],
            max: [950.0, 420.0],
            color: [48, 209, 88, 255],
            stroke: 3.5,
            fill: Some([48, 209, 88, 36]),
        });
        self.doc.push(Annotation::Arrow {
            start: [502.0, 338.0],
            end: [596.0, 326.0],
            color: [240, 138, 116, 255],
            stroke: 4.5,
        });
        self.doc.push(Annotation::Step {
            center: [586.0, 260.0],
            number: 1,
            color: [255, 59, 48, 255],
            radius: 15.0,
        });
        self.doc.push(Annotation::Text {
            pos: [235.0, 320.0],
            max_width: 260.0,
            content: "Čaj – Šuma · Check latency".to_string(),
            color: [255, 255, 255, 255],
            font_size: 22.0,
            bg_color: Some([16, 15, 22, 210]),
        });
        self.doc.selected = None;
    }
}

fn mini_swatch(ui: &mut egui::Ui, rgba: [u8; 4], selected: bool, tooltip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(17.0, 17.0), Sense::click());
    let c = Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3]);
    ui.painter().circle_filled(r.center(), 6.0, c);
    ui.painter().circle_stroke(
        r.center(),
        6.5,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(245, 241, 236, 90)),
    );
    if selected {
        ui.painter().circle_stroke(
            r.center(),
            8.0,
            Stroke::new(1.6, Color32::from_rgb(240, 138, 116)),
        );
    }
    resp.on_hover_text(tooltip).clicked()
}

fn to_color32(c: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

fn handle_cursor(handle: ResizeHandle) -> CursorIcon {
    match handle {
        ResizeHandle::North | ResizeHandle::South => CursorIcon::ResizeVertical,
        ResizeHandle::East | ResizeHandle::West => CursorIcon::ResizeHorizontal,
        ResizeHandle::NorthWest | ResizeHandle::SouthEast => CursorIcon::ResizeNwSe,
        ResizeHandle::NorthEast | ResizeHandle::SouthWest => CursorIcon::ResizeNeSw,
    }
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, active: bool, tooltip: &str) -> bool {
    icon_button_state(ui, icon, active, true, tooltip)
}

fn icon_button_enabled(ui: &mut egui::Ui, icon: Icon, enabled: bool, tooltip: &str) -> bool {
    icon_button_state(ui, icon, false, enabled, tooltip)
}

fn icon_button_state(
    ui: &mut egui::Ui,
    icon: Icon,
    active: bool,
    enabled: bool,
    tooltip: &str,
) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), sense);
    let bg = if active {
        Color32::from_rgb(240, 138, 116)
    } else if enabled && resp.hovered() {
        Color32::from_rgb(54, 48, 70)
    } else {
        Color32::TRANSPARENT
    };
    let fg = if !enabled {
        Color32::from_rgb(94, 88, 108)
    } else if active {
        Color32::from_rgb(25, 14, 17)
    } else {
        Color32::from_rgb(245, 241, 236)
    };
    ui.painter().rect_filled(rect, 6.0, bg);
    icons::draw(ui.painter(), rect.shrink(4.0), icon, fg);
    resp.on_hover_text(tooltip).clicked() && enabled
}

fn action_pill(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    primary: bool,
    record_accent: bool,
    tooltip: &str,
) -> bool {
    let font = FontId::proportional(13.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let size = vec2(text_w + 34.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if primary {
        if resp.hovered() {
            Color32::from_rgb(247, 161, 142)
        } else {
            Color32::from_rgb(240, 138, 116)
        }
    } else if record_accent {
        if resp.hovered() {
            Color32::from_rgb(220, 60, 78)
        } else {
            Color32::from_rgb(186, 44, 60)
        }
    } else if resp.hovered() {
        Color32::from_rgb(56, 50, 74)
    } else {
        Color32::from_rgb(40, 36, 52)
    };
    let fg = if primary {
        Color32::from_rgb(25, 14, 17)
    } else {
        Color32::from_rgb(245, 241, 236)
    };
    ui.painter().rect_filled(rect, 7.0, bg);
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), vec2(15.0, 15.0));
    icons::draw(ui.painter(), icon_rect, icon, fg);
    ui.painter().text(
        pos2(rect.left() + 26.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp.on_hover_text(tooltip).clicked()
}

pub fn build_synthetic_review_desktop(width: u32, height: u32) -> CapturedDesktop {
    let mut d = CapturedDesktop::synthetic(width, height);
    // Paint clean synthetic card geometry so the overlay review clearly demonstrates crop, blur, and markup.
    for y in 140..580 {
        for x in 205..985 {
            if x < width && y < height {
                let border = x < 207 || x >= 983 || y < 142 || y >= 578;
                let header = y < 192;
                let px = if border {
                    [74, 70, 92, 255]
                } else if header {
                    [30, 28, 38, 255]
                } else {
                    [22, 21, 29, 255]
                };
                d.pixels.put_pixel(x, y, image::Rgba(px));
            }
        }
    }
    for y in 486..524 {
        for x in 236..498 {
            if x < width && y < height {
                let stripe = ((x + y) / 9) % 2 == 0;
                let px = if stripe {
                    [200, 96, 84, 255]
                } else {
                    [92, 130, 198, 255]
                };
                d.pixels.put_pixel(x, y, image::Rgba(px));
            }
        }
    }
    d
}
