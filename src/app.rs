use crate::{
    annotations::SelectionRect,
    icons::{self, Icon},
    overlay::{OverlayMode, OverlayOutcome, OverlayState, build_synthetic_review_desktop},
    platform,
    recorder_bridge::{RecordStartRequest, RecorderEvent, RecordingSession, run_recover},
    render::{FontCache, copy_image_to_clipboard, save_image},
    settings::{
        AUDIO_MODES, AppSettings, DELAY_CHOICES, FPS_CHOICES, resolve_repo_root,
        unique_recording_path, unique_screenshot_path,
    },
};
use anyhow::{Context, Result};
use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2, ViewportBuilder,
    ViewportCommand, ViewportId, pos2, vec2,
};
use image::RgbaImage;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const BG: Color32 = Color32::from_rgb(19, 18, 23);
const CARD: Color32 = Color32::from_rgb(28, 26, 34);
const CTRL: Color32 = Color32::from_rgb(38, 35, 48);
const CTRL_HOVER: Color32 = Color32::from_rgb(52, 47, 66);
const BORDER: Color32 = Color32::from_rgb(53, 48, 66);
const INK: Color32 = Color32::from_rgb(245, 241, 236);
const MUTED: Color32 = Color32::from_rgb(167, 159, 169);
const CORAL: Color32 = Color32::from_rgb(240, 138, 116);
const CORAL_DARK: Color32 = Color32::from_rgb(25, 14, 17);
const CRIMSON: Color32 = Color32::from_rgb(199, 50, 67);
const SAGE: Color32 = Color32::from_rgb(56, 184, 134);
const AMBER: Color32 = Color32::from_rgb(240, 185, 66);

#[derive(Debug, Clone)]
pub enum LaunchMode {
    Hub,
    CaptureQuick,
    RenderReview { scenario: String, output: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecordSource {
    Area,
    Desktop,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RecentKind {
    Image,
    Video,
}

struct RecentItem {
    path: Option<PathBuf>,
    label: String,
    detail: String,
    kind: RecentKind,
    image: Option<RgbaImage>,
}

struct PinnedCapture {
    id: u64,
    image: RgbaImage,
    texture: Option<TextureHandle>,
    zoom: f32,
    size_dirty: bool,
}

struct PendingCapture {
    due: Instant,
    mode: OverlayMode,
    preselect_primary: bool,
}

struct ActiveRecording {
    session: Option<RecordingSession>,
    elapsed: f64,
    fragments: u32,
    phase: String,
    source_label: String,
    audio_label: String,
    region: Option<SelectionRect>,
    hud_excluded: bool,
    stopping: bool,
}

#[derive(Debug, Clone)]
enum StatusLevel {
    Neutral,
    Recording,
    Working,
    Success,
    Error,
}

struct StatusBanner {
    level: StatusLevel,
    text: String,
}

enum BackgroundResult {
    SavedImage {
        path: PathBuf,
        image: RgbaImage,
        from_capture_quick: bool,
    },
    SaveCancelled {
        from_capture_quick: bool,
    },
    SaveError {
        error: String,
        from_capture_quick: bool,
    },
    FolderScreenshots(PathBuf),
    FolderRecordings(PathBuf),
    Recovered(Result<PathBuf, String>),
}

pub fn app_icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../assets/app-icon.png"))
        .expect("embedded Shutterpane icon")
}

pub fn run(mode: LaunchMode) -> Result<()> {
    platform::enable_dpi_awareness();
    let settings = AppSettings::load();
    let fonts = FontCache::load();

    match mode {
        LaunchMode::Hub => {
            let options = eframe::NativeOptions {
                viewport: ViewportBuilder::default()
                    .with_inner_size([650.0, 585.0])
                    .with_min_inner_size([560.0, 500.0])
                    .with_title("Shutterpane")
                    .with_app_id("shutterpane")
                    .with_icon(app_icon()),
                ..Default::default()
            };
            eframe::run_native(
                "Shutterpane",
                options,
                Box::new(move |cc| {
                    configure_theme(&cc.egui_ctx, &fonts);
                    Ok(Box::new(ShutterpaneApp::new_hub(settings, fonts)))
                }),
            )
            .map_err(|err| anyhow::anyhow!(err.to_string()))
        }
        LaunchMode::CaptureQuick => {
            let desktop = platform::capture_virtual_desktop()
                .context("Capture virtual desktop before opening overlay")?;
            let (vx, vy, vw, vh) = desktop.bounds();
            let options = eframe::NativeOptions {
                viewport: ViewportBuilder::default()
                    .with_decorations(false)
                    .with_always_on_top()
                    .with_position([vx as f32, vy as f32])
                    .with_inner_size([vw as f32, vh as f32])
                    .with_title("Shutterpane Capture")
                    .with_app_id("shutterpane")
                    .with_icon(app_icon()),
                ..Default::default()
            };
            eframe::run_native(
                "Shutterpane Capture",
                options,
                Box::new(move |cc| {
                    configure_theme(&cc.egui_ctx, &fonts);
                    let mut app = ShutterpaneApp::new_capture_quick(desktop, settings, fonts);
                    // Ensure exact DPI-scaled position and size once context is ready.
                    let ppp = cc.egui_ctx.pixels_per_point().max(1.0);
                    cc.egui_ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                        vx as f32 / ppp,
                        vy as f32 / ppp,
                    )));
                    cc.egui_ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                        vw as f32 / ppp,
                        vh as f32 / ppp,
                    )));
                    app.root_scaled_applied = true;
                    Ok(Box::new(app))
                }),
            )
            .map_err(|err| anyhow::anyhow!(err.to_string()))
        }
        LaunchMode::RenderReview { scenario, output } => {
            let mut review_settings = settings;
            review_settings.screenshots_dir = PathBuf::from(r"Captures\Screenshots");
            review_settings.recordings_dir = PathBuf::from(r"Captures\Recordings");
            run_render_review(scenario, output, review_settings, fonts)
        }
    }
}

fn run_render_review(
    scenario: String,
    output: PathBuf,
    settings: AppSettings,
    fonts: FontCache,
) -> Result<()> {
    let (w, h, decorations) = match scenario.as_str() {
        "overlay" => (1240.0, 740.0, false),
        "hud" => (340.0, 48.0, false),
        _ => (650.0, 585.0, true),
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([w, h])
            .with_decorations(decorations)
            .with_title("Shutterpane Review")
            .with_icon(app_icon()),
        ..Default::default()
    };
    let verify = output.clone();
    eframe::run_native(
        "Shutterpane Review",
        options,
        Box::new(move |cc| {
            configure_theme(&cc.egui_ctx, &fonts);
            let mut app = ShutterpaneApp::new_hub(settings, fonts);
            app.repo_root = Some(PathBuf::from("."));
            app.review_mode = Some(ReviewCapture {
                scenario: scenario.clone(),
                output: Some(output),
                frames: 0,
            });
            match scenario.as_str() {
                "overlay" => {
                    let desktop = build_synthetic_review_desktop(1240, 740);
                    let mut st = OverlayState::new(desktop, OverlayMode::Capture, &app.settings);
                    st.setup_review_fixture();
                    app.overlay = Some(st);
                }
                "recording" => {
                    app.record_source = RecordSource::Area;
                    app.recording = Some(ActiveRecording {
                        session: None,
                        elapsed: 14.2,
                        fragments: 7,
                        phase: "recording".into(),
                        source_label: "Area 960 × 540".into(),
                        audio_label: "Off".into(),
                        region: Some(SelectionRect {
                            x: 160,
                            y: 100,
                            width: 960,
                            height: 540,
                        }),
                        hud_excluded: true,
                        stopping: false,
                    });
                    app.status = StatusBanner {
                        level: StatusLevel::Recording,
                        text: "Recording Area 960 × 540 · 7 written segments".into(),
                    };
                }
                "hud" => {
                    app.recording = Some(ActiveRecording {
                        session: None,
                        elapsed: 14.2,
                        fragments: 7,
                        phase: "recording".into(),
                        source_label: "Area 960 × 540".into(),
                        audio_label: "Mic".into(),
                        region: None,
                        hud_excluded: true,
                        stopping: false,
                    });
                }
                _ => {
                    app.recent.push(RecentItem {
                        path: None,
                        label: "Screenshot_20261216_120000.png".into(),
                        detail: "960 × 540 px · Copied & saved".into(),
                        kind: RecentKind::Image,
                        image: None,
                    });
                }
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|err| anyhow::anyhow!(err.to_string()))?;
    anyhow::ensure!(verify.is_file(), "Review mode did not save {}", verify.display());
    Ok(())
}

struct ReviewCapture {
    scenario: String,
    output: Option<PathBuf>,
    frames: u8,
}

fn configure_theme(ctx: &egui::Context, fonts: &FontCache) {
    fonts.apply_to_egui(ctx);
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(12.0, 6.0);
    style.spacing.interact_size.y = 30.0;
    style.interaction.selectable_labels = false;

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.faint_bg_color = CTRL;
    v.extreme_bg_color = Color32::from_rgb(14, 13, 18);
    v.override_text_color = Some(INK);
    v.widgets.noninteractive.bg_fill = CARD;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    v.widgets.inactive.bg_fill = CTRL;
    v.widgets.inactive.weak_bg_fill = CTRL;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, INK);
    v.widgets.hovered.bg_fill = CTRL_HOVER;
    v.widgets.hovered.weak_bg_fill = CTRL_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, CORAL);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, INK);
    v.widgets.active.bg_fill = Color32::from_rgb(66, 58, 84);
    v.widgets.active.bg_stroke = Stroke::new(1.0, CORAL);
    v.selection.bg_fill = Color32::from_rgb(132, 62, 82);
    v.selection.stroke = Stroke::new(1.0, CORAL);
    style.visuals = v;
    ctx.set_global_style(style);
}

struct ShutterpaneApp {
    settings: AppSettings,
    fonts: FontCache,
    repo_root: Option<PathBuf>,
    capture_quick_mode: bool,
    root_hidden: bool,
    root_scaled_applied: bool,
    overlay: Option<OverlayState>,
    overlay_viewport_sized: bool,
    pending_capture: Option<PendingCapture>,
    record_source: RecordSource,
    window_titles: Vec<String>,
    selected_window: String,
    recording: Option<ActiveRecording>,
    status: StatusBanner,
    recent: Vec<RecentItem>,
    pins: Vec<PinnedCapture>,
    next_pin_id: u64,
    bg_rx: Option<mpsc::Receiver<BackgroundResult>>,
    bg_busy: bool,
    pending_close: bool,
    review_mode: Option<ReviewCapture>,
}

impl ShutterpaneApp {
    fn new_hub(settings: AppSettings, fonts: FontCache) -> Self {
        let repo_root = resolve_repo_root();
        let window_titles = platform::visible_window_titles();
        let selected_window = window_titles.first().cloned().unwrap_or_default();
        let status = if repo_root.is_some() {
            StatusBanner {
                level: StatusLevel::Neutral,
                text: "Ready".into(),
            }
        } else {
            StatusBanner {
                level: StatusLevel::Neutral,
                text: "Screenshots ready · recording engine folder not linked".into(),
            }
        };
        Self {
            settings,
            fonts,
            repo_root,
            capture_quick_mode: false,
            root_hidden: false,
            root_scaled_applied: true,
            overlay: None,
            overlay_viewport_sized: false,
            pending_capture: None,
            record_source: RecordSource::Area,
            window_titles,
            selected_window,
            recording: None,
            status,
            recent: Vec::new(),
            pins: Vec::new(),
            next_pin_id: 1,
            bg_rx: None,
            bg_busy: false,
            pending_close: false,
            review_mode: None,
        }
    }

    fn new_capture_quick(desktop: platform::CapturedDesktop, settings: AppSettings, fonts: FontCache) -> Self {
        let mut app = Self::new_hub(settings, fonts);
        app.capture_quick_mode = true;
        app.root_scaled_applied = false;
        app.overlay = Some(OverlayState::new(desktop, OverlayMode::Capture, &app.settings));
        app
    }

    fn set_root_hidden(&mut self, ctx: &egui::Context, hidden: bool) {
        if self.root_hidden == hidden {
            return;
        }
        self.root_hidden = hidden;
        ctx.send_viewport_cmd(ViewportCommand::Visible(!hidden));
        if hidden {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        } else {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
    }

    fn trigger_capture(&mut self, ctx: &egui::Context, mode: OverlayMode, preselect_primary: bool) {
        let delay = self.settings.capture_delay_secs as u64;
        self.pending_capture = Some(PendingCapture {
            due: Instant::now() + Duration::from_millis(260 + delay * 1000),
            mode,
            preselect_primary,
        });
        self.set_root_hidden(ctx, true);
        ctx.request_repaint();
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        let mut messages = Vec::new();
        if let Some(rx) = &self.bg_rx {
            while let Ok(msg) = rx.try_recv() {
                messages.push(msg);
            }
        }
        if messages.is_empty() {
            return;
        }
        self.bg_busy = false;
        self.bg_rx = None;
        for msg in messages {
            match msg {
                BackgroundResult::SavedImage {
                    path,
                    image,
                    from_capture_quick,
                } => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Screenshot.png")
                        .to_string();
                    self.status = StatusBanner {
                        level: StatusLevel::Success,
                        text: format!("Saved {name}"),
                    };
                    self.push_recent(RecentItem {
                        path: Some(path),
                        label: name,
                        detail: format!("{} × {} px", image.width(), image.height()),
                        kind: RecentKind::Image,
                        image: Some(image),
                    });
                    if from_capture_quick && self.pins.is_empty() && self.recording.is_none() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                BackgroundResult::SaveCancelled { from_capture_quick } => {
                    if from_capture_quick && self.pins.is_empty() && self.recording.is_none() {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                }
                BackgroundResult::SaveError {
                    error,
                    from_capture_quick,
                } => {
                    self.status = StatusBanner {
                        level: StatusLevel::Error,
                        text: error,
                    };
                    if from_capture_quick {
                        self.capture_quick_mode = false;
                        self.set_root_hidden(ctx, false);
                    }
                }
                BackgroundResult::FolderScreenshots(dir) => {
                    self.settings.screenshots_dir = dir;
                    let _ = self.settings.save();
                }
                BackgroundResult::FolderRecordings(dir) => {
                    self.settings.recordings_dir = dir;
                    let _ = self.settings.save();
                }
                BackgroundResult::Recovered(Ok(path)) => {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("recovered.mp4")
                        .to_string();
                    self.status = StatusBanner {
                        level: StatusLevel::Success,
                        text: format!("Recovered {name}"),
                    };
                    self.push_recent(RecentItem {
                        path: Some(path),
                        label: name,
                        detail: "Recovered MP4".into(),
                        kind: RecentKind::Video,
                        image: None,
                    });
                }
                BackgroundResult::Recovered(Err(err)) => {
                    self.status = StatusBanner {
                        level: StatusLevel::Error,
                        text: err,
                    };
                }
            }
        }
    }

    fn poll_recording(&mut self, ctx: &egui::Context) {
        let Some(rec) = &mut self.recording else {
            return;
        };
        let mut drained = Vec::new();
        if let Some(session) = &rec.session {
            while let Ok(ev) = session.events.try_recv() {
                drained.push(ev);
            }
        }
        let mut clear_recording = false;
        let mut recent_item = None;
        for ev in drained {
            match ev {
                RecorderEvent::Started { .. } => {
                    rec.phase = "recording".into();
                    self.status = StatusBanner {
                        level: StatusLevel::Recording,
                        text: format!("Recording {} · 0 segments", rec.source_label),
                    };
                }
                RecorderEvent::Progress {
                    elapsed,
                    completed_fragments,
                } => {
                    rec.elapsed = elapsed;
                    rec.fragments = completed_fragments;
                    let noun = if completed_fragments == 1 {
                        "segment"
                    } else {
                        "segments"
                    };
                    self.status = StatusBanner {
                        level: StatusLevel::Recording,
                        text: format!("Recording · {} written {noun}", completed_fragments),
                    };
                }
                RecorderEvent::State(state) => {
                    rec.phase = state.clone();
                    let label = match state.as_str() {
                        "verifying" => "Checking audio and video…",
                        "publishing" => "Saving verified recording…",
                        _ => "Finalizing recording…",
                    };
                    self.status = StatusBanner {
                        level: StatusLevel::Working,
                        text: label.into(),
                    };
                }
                RecorderEvent::Saved { file, warning } => {
                    if let Some(mut s) = rec.session.take() {
                        s.wait_and_cleanup();
                    }
                    let name = file
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Recording.mp4")
                        .to_string();
                    self.status = StatusBanner {
                        level: StatusLevel::Success,
                        text: match warning {
                            Some(w) => format!("Saved {name} ({w})"),
                            None => format!("Saved {name}"),
                        },
                    };
                    recent_item = Some(RecentItem {
                        path: Some(file),
                        label: name,
                        detail: format!("{} · {} fps", rec.source_label, self.settings.fps),
                        kind: RecentKind::Video,
                        image: None,
                    });
                    clear_recording = true;
                }
                RecorderEvent::Failed { error, session } => {
                    if let Some(mut s) = rec.session.take() {
                        s.wait_and_cleanup();
                    }
                    self.status = StatusBanner {
                        level: StatusLevel::Error,
                        text: match session {
                            Some(dir) => format!("{error} (session: {})", dir.display()),
                            None => error,
                        },
                    };
                    clear_recording = true;
                }
                RecorderEvent::Exited(_) => {
                    if rec.session.is_some() {
                        self.status = StatusBanner {
                            level: StatusLevel::Error,
                            text: "Recording bridge stopped unexpectedly.".into(),
                        };
                        clear_recording = true;
                    }
                }
            }
        }
        if let Some(item) = recent_item {
            self.push_recent(item);
        }
        if clear_recording {
            self.recording = None;
            if self.pending_close {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            if self.capture_quick_mode && self.pins.is_empty() && self.overlay.is_none() && !self.bg_busy {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else if !self.capture_quick_mode && self.overlay.is_none() && self.pending_capture.is_none() {
                self.set_root_hidden(ctx, false);
            }
        } else if self.recording.is_some() {
            ctx.request_repaint_after(Duration::from_millis(120));
        }
    }

    fn push_recent(&mut self, item: RecentItem) {
        self.recent.insert(0, item);
        self.recent.truncate(5);
    }

    fn handle_overlay_outcome(&mut self, ctx: &egui::Context, outcome: OverlayOutcome) {
        if let Some(ov) = &self.overlay {
            ov.persist_preferences(&mut self.settings);
            let _ = self.settings.save();
        }
        match outcome {
            OverlayOutcome::None => {}
            OverlayOutcome::Cancel => {
                self.overlay = None;
                self.overlay_viewport_sized = false;
                if self.capture_quick_mode && self.pins.is_empty() && self.recording.is_none() && !self.bg_busy {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else if !self.capture_quick_mode {
                    self.set_root_hidden(ctx, false);
                }
            }
            OverlayOutcome::Copy(image) => {
                self.overlay = None;
                self.overlay_viewport_sized = false;
                match copy_image_to_clipboard(&image) {
                    Ok(()) => {
                        self.status = StatusBanner {
                            level: StatusLevel::Success,
                            text: format!("Copied {} × {} px to clipboard", image.width(), image.height()),
                        };
                        self.push_recent(RecentItem {
                            path: None,
                            label: "Clipboard screenshot".into(),
                            detail: format!("{} × {} px", image.width(), image.height()),
                            kind: RecentKind::Image,
                            image: Some(image),
                        });
                    }
                    Err(err) => {
                        self.status = StatusBanner {
                            level: StatusLevel::Error,
                            text: format!("Clipboard error: {err}"),
                        };
                    }
                }
                if self.capture_quick_mode && self.pins.is_empty() && self.recording.is_none() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else if !self.capture_quick_mode {
                    self.set_root_hidden(ctx, false);
                }
            }
            OverlayOutcome::QuickSave(image) => {
                self.overlay = None;
                self.overlay_viewport_sized = false;
                match unique_screenshot_path(&self.settings.screenshots_dir, "png")
                    .and_then(|path| save_image(&image, &path).map(|()| path))
                {
                    Ok(path) => {
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("Screenshot.png")
                            .to_string();
                        self.status = StatusBanner {
                            level: StatusLevel::Success,
                            text: format!("Saved {name}"),
                        };
                        self.push_recent(RecentItem {
                            path: Some(path),
                            label: name,
                            detail: format!("{} × {} px", image.width(), image.height()),
                            kind: RecentKind::Image,
                            image: Some(image),
                        });
                    }
                    Err(err) => {
                        self.status = StatusBanner {
                            level: StatusLevel::Error,
                            text: format!("Save failed: {err}"),
                        };
                    }
                }
                if self.capture_quick_mode && self.pins.is_empty() && self.recording.is_none() {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                } else if !self.capture_quick_mode {
                    self.set_root_hidden(ctx, false);
                }
            }
            OverlayOutcome::SaveDialog(image) => {
                self.overlay = None;
                self.overlay_viewport_sized = false;
                if self.capture_quick_mode {
                    self.set_root_hidden(ctx, true);
                } else {
                    self.set_root_hidden(ctx, false);
                }
                let initial_dir = self.settings.screenshots_dir.clone();
                let default_name = unique_screenshot_path(&initial_dir, "png")
                    .ok()
                    .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .unwrap_or_else(|| "Screenshot.png".into());
                let from_quick = self.capture_quick_mode;
                let (tx, rx) = mpsc::channel();
                self.bg_rx = Some(rx);
                self.bg_busy = true;
                let repaint_ctx = ctx.clone();
                thread::spawn(move || {
                    let chosen = rfd::FileDialog::new()
                        .set_title("Save screenshot")
                        .set_directory(&initial_dir)
                        .set_file_name(&default_name)
                        .add_filter("PNG image (lossless)", &["png"])
                        .add_filter("JPEG image", &["jpg", "jpeg"])
                        .add_filter("WebP image", &["webp"])
                        .save_file();
                    let msg = match chosen {
                        Some(path) => match save_image(&image, &path) {
                            Ok(()) => BackgroundResult::SavedImage {
                                path,
                                image,
                                from_capture_quick: from_quick,
                            },
                            Err(err) => BackgroundResult::SaveError {
                                error: format!("Save failed: {err}"),
                                from_capture_quick: from_quick,
                            },
                        },
                        None => BackgroundResult::SaveCancelled {
                            from_capture_quick: from_quick,
                        },
                    };
                    let _ = tx.send(msg);
                    repaint_ctx.request_repaint();
                });
            }
            OverlayOutcome::Pin(image) => {
                self.overlay = None;
                self.overlay_viewport_sized = false;
                let id = self.next_pin_id;
                self.next_pin_id += 1;
                self.pins.push(PinnedCapture {
                    id,
                    image,
                    texture: None,
                    zoom: 1.0,
                    size_dirty: true,
                });
                if self.capture_quick_mode {
                    self.set_root_hidden(ctx, true);
                } else {
                    self.set_root_hidden(ctx, false);
                }
            }
            OverlayOutcome::RecordRegion(region) => {
                self.overlay = None;
                self.overlay_viewport_sized = false;
                self.start_recording_request(ctx, "desktop", None, Some(region));
            }
        }
    }

    fn start_recording_request(
        &mut self,
        ctx: &egui::Context,
        source: &str,
        window_title: Option<String>,
        region: Option<SelectionRect>,
    ) {
        if self.recording.is_some() {
            return;
        }
        let Some(repo_root) = self.repo_root.clone() else {
            self.status = StatusBanner {
                level: StatusLevel::Error,
                text: "Recording requires the Screen Tools Python checkout (screen_tools.py).".into(),
            };
            self.set_root_hidden(ctx, false);
            return;
        };
        let output = match unique_recording_path(&self.settings.recordings_dir) {
            Ok(p) => p,
            Err(err) => {
                self.status = StatusBanner {
                    level: StatusLevel::Error,
                    text: err.to_string(),
                };
                self.set_root_hidden(ctx, false);
                return;
            }
        };
        let source_label = if let Some(r) = region {
            format!("Area {} × {}", r.width, r.height)
        } else if let Some(t) = &window_title {
            format!("Window: {}", truncate_label(t, 26))
        } else {
            "Primary screen".into()
        };
        let audio_label = AUDIO_MODES
            .iter()
            .find(|(k, _)| *k == self.settings.audio)
            .map(|(_, v)| *v)
            .unwrap_or("Off")
            .to_string();

        if source == "desktop" && region.is_none() {
            self.set_root_hidden(ctx, true);
        } else if self.capture_quick_mode {
            self.set_root_hidden(ctx, true);
        } else {
            self.set_root_hidden(ctx, false);
        }

        let req = RecordStartRequest {
            repo_root,
            output,
            source: source.to_string(),
            window_title,
            region,
            fps: self.settings.fps,
            audio: self.settings.audio.clone(),
        };
        match RecordingSession::start(&req) {
            Ok(session) => {
                self.recording = Some(ActiveRecording {
                    session: Some(session),
                    elapsed: 0.0,
                    fragments: 0,
                    phase: "preparing".into(),
                    source_label: source_label.clone(),
                    audio_label,
                    region,
                    hud_excluded: false,
                    stopping: false,
                });
                self.status = StatusBanner {
                    level: StatusLevel::Working,
                    text: format!("Starting {source_label}…"),
                };
                ctx.request_repaint();
            }
            Err(err) => {
                self.status = StatusBanner {
                    level: StatusLevel::Error,
                    text: format!("Could not start recording: {err}"),
                };
                if !self.capture_quick_mode {
                    self.set_root_hidden(ctx, false);
                }
            }
        }
    }

    fn stop_active_recording(&mut self) {
        if let Some(rec) = &mut self.recording {
            if !rec.stopping {
                rec.stopping = true;
                rec.phase = "finalizing".into();
                if let Some(session) = &mut rec.session {
                    session.stop();
                }
                self.status = StatusBanner {
                    level: StatusLevel::Working,
                    text: "Finalizing recording…".into(),
                };
            }
        }
    }

    fn browse_folder(&mut self, ctx: &egui::Context, for_recordings: bool) {
        if self.bg_busy {
            return;
        }
        let current = if for_recordings {
            self.settings.recordings_dir.clone()
        } else {
            self.settings.screenshots_dir.clone()
        };
        let (tx, rx) = mpsc::channel();
        self.bg_rx = Some(rx);
        self.bg_busy = true;
        let repaint = ctx.clone();
        thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_directory(&current)
                .set_title(if for_recordings {
                    "Choose recordings folder"
                } else {
                    "Choose screenshots folder"
                })
                .pick_folder();
            if let Some(dir) = picked {
                let _ = tx.send(if for_recordings {
                    BackgroundResult::FolderRecordings(dir)
                } else {
                    BackgroundResult::FolderScreenshots(dir)
                });
            } else {
                let _ = tx.send(BackgroundResult::SaveCancelled {
                    from_capture_quick: false,
                });
            }
            repaint.request_repaint();
        });
    }

    fn start_recovery(&mut self, ctx: &egui::Context) {
        if self.bg_busy || self.recording.is_some() {
            return;
        }
        let Some(repo_root) = self.repo_root.clone() else {
            self.status = StatusBanner {
                level: StatusLevel::Error,
                text: "Recovery requires the Screen Tools Python checkout.".into(),
            };
            return;
        };
        let work_dir = self.settings.recordings_dir.join(".screen-work");
        let start_dir = if work_dir.is_dir() {
            work_dir
        } else {
            self.settings.recordings_dir.clone()
        };
        let rec_dir = self.settings.recordings_dir.clone();
        let (tx, rx) = mpsc::channel();
        self.bg_rx = Some(rx);
        self.bg_busy = true;
        self.status = StatusBanner {
            level: StatusLevel::Working,
            text: "Choose capture.json to recover…".into(),
        };
        let repaint = ctx.clone();
        thread::spawn(move || {
            let Some(manifest) = rfd::FileDialog::new()
                .set_title("Choose retained capture.json")
                .set_directory(&start_dir)
                .add_filter("Capture session", &["json"])
                .pick_file()
            else {
                let _ = tx.send(BackgroundResult::SaveCancelled {
                    from_capture_quick: false,
                });
                repaint.request_repaint();
                return;
            };
            let Some(session_dir) = manifest.parent().map(Path::to_path_buf) else {
                let _ = tx.send(BackgroundResult::Recovered(Err("Invalid session folder.".into())));
                repaint.request_repaint();
                return;
            };
            let Some(output_mp4) = rfd::FileDialog::new()
                .set_title("Save recovered recording")
                .set_directory(&rec_dir)
                .set_file_name("recovered-recording.mp4")
                .add_filter("MP4 video", &["mp4"])
                .save_file()
            else {
                let _ = tx.send(BackgroundResult::SaveCancelled {
                    from_capture_quick: false,
                });
                repaint.request_repaint();
                return;
            };
            let res = run_recover(&repo_root, &session_dir, &output_mp4).map_err(|e| e.to_string());
            let _ = tx.send(BackgroundResult::Recovered(res));
            repaint.request_repaint();
        });
    }

    fn show_child_viewports(&mut self, ctx: &egui::Context) {
        // 1. Secondary Overlay viewport when triggered from the Hub.
        if !self.capture_quick_mode && self.overlay.is_some() {
            let (vx, vy, vw, vh) = self
                .overlay
                .as_ref()
                .map(|o| o.desktop.bounds())
                .unwrap_or_else(platform::virtual_screen_rect);
            let ppp = ctx.pixels_per_point().max(1.0);
            let builder = ViewportBuilder::default()
                .with_title("Shutterpane Capture")
                .with_decorations(false)
                .with_always_on_top()
                .with_position([vx as f32 / ppp, vy as f32 / ppp])
                .with_inner_size([vw as f32 / ppp, vh as f32 / ppp]);
            let mut outcome = OverlayOutcome::None;
            let fonts = self.fonts.clone();
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("shutterpane_capture_overlay"),
                builder,
                |ui, _class| {
                    let child_ctx = ui.ctx().clone();
                    if !self.overlay_viewport_sized {
                        let c_ppp = child_ctx.pixels_per_point().max(1.0);
                        child_ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                            vx as f32 / c_ppp,
                            vy as f32 / c_ppp,
                        )));
                        child_ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                            vw as f32 / c_ppp,
                            vh as f32 / c_ppp,
                        )));
                        child_ctx.send_viewport_cmd(ViewportCommand::Focus);
                        self.overlay_viewport_sized = true;
                    }
                    if child_ctx.input(|i| i.viewport().close_requested()) {
                        outcome = OverlayOutcome::Cancel;
                        return;
                    }
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ui, |ui| {
                            if let Some(ov) = &mut self.overlay {
                                outcome = ov.show_ui(ui, &fonts);
                            }
                        });
                },
            );
            if !matches!(outcome, OverlayOutcome::None) {
                self.handle_overlay_outcome(ctx, outcome);
            }
        }

        // 2. Floating Recording HUD viewport while recording.
        if self.recording.is_some() && self.review_mode.is_none() {
            let (hud_x, hud_y) = recording_hud_position(
                ctx,
                self.recording.as_ref().and_then(|r| r.region),
            );
            let hud_title = "Shutterpane HUD";
            let builder = ViewportBuilder::default()
                .with_title(hud_title)
                .with_decorations(false)
                .with_always_on_top()
                .with_resizable(false)
                .with_taskbar(false)
                .with_position([hud_x, hud_y])
                .with_inner_size([340.0, 48.0]);
            let mut stop_clicked = false;
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("shutterpane_recording_hud"),
                builder,
                |ui, _class| {
                    let child_ctx = ui.ctx().clone();
                    if let Some(rec) = &mut self.recording
                        && !rec.hud_excluded
                    {
                        rec.hud_excluded = platform::exclude_window_from_capture_by_title(hud_title);
                    }
                    if child_ctx.input(|i| i.viewport().close_requested()) {
                        stop_clicked = true;
                    }
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ui, |ui| {
                            if let Some(rec) = &self.recording {
                                if draw_recording_hud_pill(ui, rec) {
                                    stop_clicked = true;
                                }
                            }
                        });
                },
            );
            if stop_clicked {
                self.stop_active_recording();
            }
        }

        // 3. Pinned floating screenshot viewports.
        let mut close_ids = Vec::new();
        let mut copy_idx: Option<usize> = None;
        let mut save_idx: Option<usize> = None;
        let ppp = ctx.pixels_per_point().max(1.0);
        for (idx, pin) in self.pins.iter_mut().enumerate() {
            let w0 = (pin.image.width() as f32 / ppp).clamp(160.0, 1100.0);
            let h0 = (pin.image.height() as f32 / ppp).clamp(100.0, 800.0);
            let target_size = vec2((w0 * pin.zoom).clamp(120.0, 1400.0), (h0 * pin.zoom).clamp(80.0, 950.0));
            let builder = ViewportBuilder::default()
                .with_title(format!("Shutterpane Pin {}", pin.id))
                .with_decorations(false)
                .with_always_on_top()
                .with_inner_size(target_size);
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of(("shutterpane_pin", pin.id)),
                builder,
                |ui, _class| {
                    let child_ctx = ui.ctx().clone();
                    if pin.size_dirty {
                        child_ctx.send_viewport_cmd(ViewportCommand::InnerSize(target_size));
                        pin.size_dirty = false;
                    }
                    if child_ctx.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
                        close_ids.push(pin.id);
                        return;
                    }
                    let scroll = child_ctx.input(|i| i.smooth_scroll_delta.y);
                    if scroll.abs() > 1.0 {
                        let factor = if scroll > 0.0 { 1.1 } else { 0.9 };
                        pin.zoom = (pin.zoom * factor).clamp(0.25, 4.0);
                        pin.size_dirty = true;
                    }
                    let tex = pin.texture.get_or_insert_with(|| {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [pin.image.width() as usize, pin.image.height() as usize],
                            pin.image.as_raw(),
                        );
                        child_ctx.load_texture(format!("pin_{}", pin.id), img, TextureOptions::LINEAR)
                    });
                    egui::CentralPanel::default()
                        .frame(Frame::new().fill(BG).stroke(Stroke::new(1.5, CORAL)))
                        .show(ui, |ui| {
                            let rect = ui.max_rect();
                            ui.painter().image(
                                tex.id(),
                                rect,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                Color32::WHITE,
                            );
                            let resp = ui.interact(rect, ui.scope_id().with("pin_drag"), Sense::click_and_drag());
                            if resp.drag_started_by(egui::PointerButton::Primary) {
                                child_ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                            }
                            if resp.double_clicked() {
                                close_ids.push(pin.id);
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Copy image").clicked() {
                                    copy_idx = Some(idx);
                                    ui.close();
                                }
                                if ui.button("Save As…").clicked() {
                                    save_idx = Some(idx);
                                    ui.close();
                                }
                                if ui.button("Reset 100%").clicked() {
                                    pin.zoom = 1.0;
                                    pin.size_dirty = true;
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("Close pin").clicked() {
                                    close_ids.push(pin.id);
                                    ui.close();
                                }
                            });
                            if resp.hovered() {
                                let close_rect = Rect::from_min_size(pos2(rect.right() - 26.0, rect.top() + 6.0), vec2(20.0, 20.0));
                                let close_resp = ui.interact(close_rect, ui.scope_id().with("pin_close"), Sense::click());
                                ui.painter().rect_filled(
                                    close_rect,
                                    5.0,
                                    Color32::from_rgba_unmultiplied(20, 18, 25, 215),
                                );
                                icons::draw(ui.painter(), close_rect.shrink(3.0), Icon::Close, INK);
                                if close_resp.clicked() {
                                    close_ids.push(pin.id);
                                }
                            }
                        });
                },
            );
        }
        if let Some(i) = copy_idx
            && let Some(pin) = self.pins.get(i)
        {
            let _ = copy_image_to_clipboard(&pin.image);
        }
        if let Some(i) = save_idx
            && let Some(pin) = self.pins.get(i)
        {
            let img = pin.image.clone();
            self.handle_overlay_outcome(ctx, OverlayOutcome::SaveDialog(img));
        }
        if !close_ids.is_empty() {
            self.pins.retain(|p| !close_ids.contains(&p.id));
            if self.capture_quick_mode && self.pins.is_empty() && self.recording.is_none() && self.overlay.is_none() && !self.bg_busy {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn show_hub_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(18)))
            .show(ui, |ui| {
                // Header strip: brand icon + title + Capture Delay.
                ui.horizontal(|ui| {
                    let icon_rect = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover()).0;
                    ui.painter().rect_filled(icon_rect, 7.0, Color32::from_rgb(132, 62, 82));
                    icons::draw(ui.painter(), icon_rect.shrink(3.0), Icon::Viewfinder, INK);
                    ui.add_space(4.0);
                    ui.label(RichText::new("Shutterpane").size(20.0).strong().color(INK));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            for &secs in DELAY_CHOICES.iter().rev() {
                                let label = if secs == 0 { "Now".into() } else { format!("{secs}s") };
                                let selected = self.settings.capture_delay_secs == secs;
                                if pill_toggle(ui, &label, selected).clicked() {
                                    self.settings.capture_delay_secs = secs;
                                    let _ = self.settings.save();
                                }
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new("Delay").size(12.0).color(MUTED));
                        });
                    });
                });

                ui.add_space(12.0);

                // Hero Capture Bar.
                ui.horizontal(|ui| {
                    let avail = ui.available_width();
                    let primary_w = (avail * 0.62).max(240.0);
                    let secondary_w = (avail - primary_w - 8.0).max(150.0);

                    if hero_button(
                        ui,
                        vec2(primary_w, 54.0),
                        Icon::Crop,
                        "Capture Area",
                        "Select, annotate, copy, save, pin, or record",
                        true,
                    ) {
                        self.trigger_capture(&ctx, OverlayMode::Capture, false);
                    }
                    ui.add_space(8.0);
                    if hero_button(
                        ui,
                        vec2(secondary_w, 54.0),
                        Icon::Fullscreen,
                        "Full Screen",
                        "Grab full display",
                        false,
                    ) {
                        self.trigger_capture(&ctx, OverlayMode::Capture, true);
                    }
                });

                ui.add_space(12.0);

                // Recording Surface Card.
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        let is_recording = self.recording.is_some();
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Screen Recording").size(14.5).strong().color(INK));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add_enabled_ui(!is_recording, |ui| {
                                    for (src, label) in [
                                        (RecordSource::Window, "Window"),
                                        (RecordSource::Desktop, "Full Screen"),
                                        (RecordSource::Area, "Area"),
                                    ] {
                                        if pill_toggle(ui, label, self.record_source == src).clicked() {
                                            self.record_source = src;
                                            if src == RecordSource::Window {
                                                self.window_titles = platform::visible_window_titles();
                                                if !self.window_titles.contains(&self.selected_window) {
                                                    self.selected_window = self.window_titles.first().cloned().unwrap_or_default();
                                                }
                                            }
                                        }
                                    }
                                });
                            });
                        });

                        if self.record_source == RecordSource::Window {
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Window").size(12.5).color(MUTED));
                                ui.add_enabled_ui(!is_recording, |ui| {
                                    let combo_w = (ui.available_width() - 40.0).max(160.0);
                                    egui::ComboBox::from_id_salt("window_picker")
                                        .width(combo_w)
                                        .selected_text(truncate_label(
                                            if self.selected_window.is_empty() {
                                                "No visible window selected"
                                            } else {
                                                &self.selected_window
                                            },
                                            52,
                                        ))
                                        .show_ui(ui, |ui| {
                                            for title in &self.window_titles {
                                                ui.selectable_value(&mut self.selected_window, title.clone(), title);
                                            }
                                        });
                                    let (rr, rresp) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
                                    ui.painter().rect_filled(rr, 6.0, if rresp.hovered() { CTRL_HOVER } else { CTRL });
                                    icons::draw(ui.painter(), rr.shrink(5.0), Icon::Refresh, INK);
                                    if rresp.on_hover_text("Refresh visible windows").clicked() {
                                        self.window_titles = platform::visible_window_titles();
                                        if !self.window_titles.contains(&self.selected_window) {
                                            self.selected_window = self.window_titles.first().cloned().unwrap_or_default();
                                        }
                                    }
                                });
                            });
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(!is_recording, |ui| {
                                ui.label(RichText::new("FPS").size(12.5).color(MUTED));
                                for &fps in FPS_CHOICES {
                                    if pill_toggle(ui, &fps.to_string(), self.settings.fps == fps).clicked() {
                                        self.settings.fps = fps;
                                        let _ = self.settings.save();
                                    }
                                }
                                ui.add_space(16.0);
                                ui.label(RichText::new("Audio").size(12.5).color(MUTED));
                                let current_audio = AUDIO_MODES
                                    .iter()
                                    .find(|(k, _)| *k == self.settings.audio)
                                    .map(|(_, v)| *v)
                                    .unwrap_or("Off");
                                egui::ComboBox::from_id_salt("audio_picker")
                                    .width(136.0)
                                    .selected_text(current_audio)
                                    .show_ui(ui, |ui| {
                                        for &(key, label) in AUDIO_MODES {
                                            if ui.selectable_value(&mut self.settings.audio, key.to_string(), label).changed() {
                                                let _ = self.settings.save();
                                            }
                                        }
                                    });
                            });
                        });

                        ui.add_space(10.0);
                        // Status banner row.
                        let (dot_color, banner_bg) = match self.status.level {
                            StatusLevel::Neutral => (SAGE, Color32::from_rgb(23, 22, 29)),
                            StatusLevel::Recording => (CRIMSON, Color32::from_rgb(44, 21, 28)),
                            StatusLevel::Working => (AMBER, Color32::from_rgb(38, 32, 22)),
                            StatusLevel::Success => (SAGE, Color32::from_rgb(20, 34, 30)),
                            StatusLevel::Error => (CRIMSON, Color32::from_rgb(48, 22, 26)),
                        };
                        Frame::new()
                            .fill(banner_bg)
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(7)
                            .inner_margin(Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let d = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover()).0;
                                    ui.painter().circle_filled(d.center(), 4.2, dot_color);
                                    ui.label(
                                        RichText::new(truncate_label(&self.status.text, 56))
                                            .size(12.5)
                                            .color(INK),
                                    );
                                    if let Some(rec) = &self.recording {
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(format_elapsed(rec.elapsed))
                                                    .font(FontId::monospace(13.0))
                                                    .strong()
                                                    .color(INK),
                                            );
                                        });
                                    } else {
                                        ui.allocate_space(vec2(ui.available_width().max(0.0), 0.0));
                                    }
                                });
                            });

                        ui.add_space(10.0);
                        // Recording action buttons.
                        ui.horizontal(|ui| {
                            let rec_label = if self.record_source == RecordSource::Area {
                                "Select Area & Record"
                            } else {
                                "Record"
                            };
                            let can_start = self.recording.is_none() && self.repo_root.is_some();
                            if ui
                                .add_enabled(
                                    can_start,
                                    egui::Button::new(RichText::new(rec_label).color(INK).strong())
                                        .fill(CRIMSON)
                                        .min_size(vec2(150.0, 32.0)),
                                )
                                .clicked()
                            {
                                match self.record_source {
                                    RecordSource::Area => {
                                        self.trigger_capture(&ctx, OverlayMode::SelectRecordArea, false);
                                    }
                                    RecordSource::Desktop => {
                                        self.start_recording_request(&ctx, "desktop", None, None);
                                    }
                                    RecordSource::Window => {
                                        let title = self.selected_window.trim().to_string();
                                        if title.is_empty() {
                                            self.status = StatusBanner {
                                                level: StatusLevel::Error,
                                                text: "Choose a visible window first.".into(),
                                            };
                                        } else {
                                            self.start_recording_request(&ctx, "window", Some(title), None);
                                        }
                                    }
                                }
                            }

                            if ui
                                .add_enabled(
                                    self.recording.as_ref().is_some_and(|r| !r.stopping),
                                    egui::Button::new("Stop").min_size(vec2(76.0, 32.0)),
                                )
                                .clicked()
                            {
                                self.stop_active_recording();
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(
                                        self.recording.is_none() && !self.bg_busy && self.repo_root.is_some(),
                                        egui::Button::new("Recover…").min_size(vec2(92.0, 32.0)),
                                    )
                                    .on_hover_text("Recover an interrupted recording session")
                                    .clicked()
                                {
                                    self.start_recovery(&ctx);
                                }
                            });
                        });
                    });

                ui.add_space(10.0);

                // Save Folders Card.
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        let mut browse_ss = false;
                        let mut browse_rec = false;
                        folder_row(
                            ui,
                            "Screenshots",
                            &self.settings.screenshots_dir,
                            &mut browse_ss,
                        );
                        folder_row(
                            ui,
                            "Recordings",
                            &self.settings.recordings_dir,
                            &mut browse_rec,
                        );
                        if browse_ss {
                            self.browse_folder(&ctx, false);
                        }
                        if browse_rec {
                            self.browse_folder(&ctx, true);
                        }
                    });

                ui.add_space(10.0);

                // Recent Captures Strip.
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Session Captures").size(12.5).strong().color(INK));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new("Ctrl+C copy · Ctrl+S save · Ctrl+R record area")
                                        .size(11.5)
                                        .color(MUTED),
                                );
                            });
                        });
                        if self.recent.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("No captures taken in this session yet.")
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        } else {
                            ui.add_space(6.0);
                            let mut copy_item: Option<RgbaImage> = None;
                            let mut open_path: Option<PathBuf> = None;
                            let mut reveal_path: Option<PathBuf> = None;
                            for item in self.recent.iter().take(3) {
                                ui.horizontal(|ui| {
                                    let icon_r = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover()).0;
                                    icons::draw(
                                        ui.painter(),
                                        icon_r,
                                        match item.kind {
                                            RecentKind::Image => Icon::Crop,
                                            RecentKind::Video => Icon::Play,
                                        },
                                        CORAL,
                                    );
                                    ui.label(RichText::new(&item.label).size(12.5).color(INK));
                                    ui.label(RichText::new(&item.detail).size(11.5).color(MUTED));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if let Some(p) = &item.path {
                                            if ui.small_button("Folder").clicked() {
                                                reveal_path = Some(p.clone());
                                            }
                                            if ui.small_button("Open").clicked() {
                                                open_path = Some(p.clone());
                                            }
                                        }
                                        if let Some(img) = &item.image {
                                            if ui.small_button("Copy").clicked() {
                                                copy_item = Some(img.clone());
                                            }
                                        }
                                    });
                                });
                            }
                            if let Some(img) = copy_item {
                                let _ = copy_image_to_clipboard(&img);
                            }
                            if let Some(p) = open_path {
                                let _ = platform::open_path(&p);
                            }
                            if let Some(p) = reveal_path {
                                let _ = platform::reveal_in_explorer(&p);
                            }
                        }
                    });
            });
    }
}

impl eframe::App for ShutterpaneApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.review_mode.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
            ctx.request_repaint();
            return;
        }

        self.poll_background(ctx);
        self.poll_recording(ctx);

        if let Some(pending) = &self.pending_capture {
            if Instant::now() >= pending.due {
                let p = self.pending_capture.take().expect("checked");
                match platform::capture_virtual_desktop() {
                    Ok(desktop) => {
                        let mut ov = OverlayState::new(desktop, p.mode, &self.settings);
                        if p.preselect_primary {
                            let (px, py, pw, ph) = platform::primary_screen_rect();
                            ov.selection = Some(
                                SelectionRect {
                                    x: px,
                                    y: py,
                                    width: pw,
                                    height: ph,
                                }
                                .clamped(ov.desktop.bounds()),
                            );
                        }
                        self.overlay = Some(ov);
                        self.overlay_viewport_sized = false;
                        ctx.request_repaint();
                    }
                    Err(err) => {
                        self.status = StatusBanner {
                            level: StatusLevel::Error,
                            text: format!("Capture failed: {err}"),
                        };
                        self.set_root_hidden(ctx, false);
                    }
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // Intercept Hub window close while a live recording is running so FFmpeg/WASAPI always finalize safely.
        if self.review_mode.is_none()
            && !self.capture_quick_mode
            && ctx.input(|i| i.viewport().close_requested())
            && self.recording.as_ref().is_some_and(|r| r.session.is_some())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.pending_close = true;
            self.stop_active_recording();
        }

        if let Some(scenario) = self.review_mode.as_ref().map(|r| r.scenario.clone()) {
            match scenario.as_str() {
                "overlay" => {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ui, |ui| {
                            if let Some(ov) = &mut self.overlay {
                                let _ = ov.show_ui(ui, &self.fonts);
                            }
                        });
                }
                "hud" => {
                    egui::CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ui, |ui| {
                            if let Some(rec) = &self.recording {
                                let _ = draw_recording_hud_pill(ui, rec);
                            }
                        });
                }
                _ => {
                    self.show_hub_ui(ui);
                }
            }
            if let Some(review) = &mut self.review_mode {
                review.frames = review.frames.saturating_add(1);
                if review.frames == 14
                    && let Some(output) = review.output.take()
                {
                    let close_ctx = ctx.clone();
                    ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(
                        move |image| {
                            let pixels: Vec<u8> =
                                image.pixels.iter().flat_map(|c| c.to_array()).collect();
                            let [w, h] = image.size;
                            let _ = image::save_buffer(
                                &output,
                                &pixels,
                                w as u32,
                                h as u32,
                                image::ColorType::Rgba8,
                            );
                            close_ctx.send_viewport_cmd(ViewportCommand::Close);
                        },
                    )));
                }
                if review.frames >= 100 {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            }
            return;
        }

        if self.capture_quick_mode {
            if !self.root_scaled_applied
                && let Some(ov) = &self.overlay
            {
                let (vx, vy, vw, vh) = ov.desktop.bounds();
                let ppp = ctx.pixels_per_point().max(1.0);
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                    vx as f32 / ppp,
                    vy as f32 / ppp,
                )));
                ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(
                    vw as f32 / ppp,
                    vh as f32 / ppp,
                )));
                ctx.send_viewport_cmd(ViewportCommand::Focus);
                self.root_scaled_applied = true;
            }
            if self.overlay.is_some() {
                let mut outcome = OverlayOutcome::None;
                let fonts = self.fonts.clone();
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        if let Some(ov) = &mut self.overlay {
                            outcome = ov.show_ui(ui, &fonts);
                        }
                    });
                if !matches!(outcome, OverlayOutcome::None) {
                    self.handle_overlay_outcome(&ctx, outcome);
                }
            } else {
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |_ui| {});
            }
            self.show_child_viewports(&ctx);
            return;
        }

        if !self.root_hidden {
            self.show_hub_ui(ui);
        } else {
            egui::CentralPanel::default()
                .frame(Frame::NONE)
                .show(ui, |_ui| {});
        }
        self.show_child_viewports(&ctx);
    }
}

fn draw_recording_hud_pill(ui: &mut egui::Ui, rec: &ActiveRecording) -> bool {
    let mut stop_clicked = false;
    let rect = ui.max_rect();
    Frame::new()
        .fill(Color32::from_rgb(24, 22, 31))
        .stroke(Stroke::new(1.2, BORDER))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let drag = ui.interact(
                    Rect::from_min_size(rect.min, vec2(rect.width() - 84.0, rect.height())),
                    ui.scope_id().with("hud_drag"),
                    Sense::click_and_drag(),
                );
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                }
                let dot = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover()).0;
                ui.painter().circle_filled(
                    dot.center(),
                    5.0,
                    if rec.stopping { AMBER } else { CRIMSON },
                );
                ui.label(
                    RichText::new(format_elapsed(rec.elapsed))
                        .font(FontId::monospace(14.0))
                        .strong()
                        .color(INK),
                );
                ui.label(
                    RichText::new(format!("{} seg · {}", rec.fragments, rec.audio_label))
                        .size(12.0)
                        .color(MUTED),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !rec.stopping,
                            egui::Button::new(RichText::new("Stop").color(INK).strong())
                                .fill(CRIMSON)
                                .min_size(vec2(64.0, 26.0)),
                        )
                        .clicked()
                    {
                        stop_clicked = true;
                    }
                });
            });
        });
    stop_clicked
}

fn recording_hud_position(ctx: &egui::Context, region: Option<SelectionRect>) -> (f32, f32) {
    let ppp = ctx.pixels_per_point().max(1.0);
    let (px, py, pw, ph) = platform::primary_screen_rect();
    let p_right = (px + pw as i32) as f32 / ppp;
    let p_bottom = (py + ph as i32) as f32 / ppp;
    let Some(r) = region else {
        return ((p_right - 360.0).max(16.0), (py as f32 / ppp) + 20.0);
    };
    let rx = r.x as f32 / ppp;
    let ry = r.y as f32 / ppp;
    let rb = r.bottom() as f32 / ppp;
    let y = if rb + 62.0 <= p_bottom {
        rb + 10.0
    } else if ry - 60.0 >= (py as f32 / ppp) {
        ry - 58.0
    } else {
        (ry + 10.0).max(8.0)
    };
    let x = rx.clamp(8.0, (p_right - 350.0).max(8.0));
    (x, y)
}

fn pill_toggle(ui: &mut egui::Ui, label: &str, selected: bool) -> egui::Response {
    let btn = egui::Button::new(
        RichText::new(label)
            .size(12.5)
            .color(if selected { CORAL_DARK } else { INK }),
    )
    .fill(if selected { CORAL } else { CTRL })
    .stroke(Stroke::new(
        1.0,
        if selected { CORAL } else { BORDER },
    ))
    .corner_radius(CornerRadius::same(6));
    ui.add(btn)
}

fn hero_button(
    ui: &mut egui::Ui,
    size: Vec2,
    icon: Icon,
    title: &str,
    subtitle: &str,
    primary: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if primary {
        if resp.hovered() {
            Color32::from_rgb(247, 161, 142)
        } else {
            CORAL
        }
    } else if resp.hovered() {
        CTRL_HOVER
    } else {
        CARD
    };
    let border = if primary {
        CORAL
    } else if resp.hovered() {
        CORAL
    } else {
        BORDER
    };
    let fg = if primary { CORAL_DARK } else { INK };
    let sub_fg = if primary {
        Color32::from_rgb(64, 34, 38)
    } else {
        MUTED
    };

    ui.painter().rect_filled(rect, 10.0, bg);
    ui.painter()
        .rect_stroke(rect, 10.0, Stroke::new(1.0, border), StrokeKind::Inside);

    let icon_rect = Rect::from_center_size(pos2(rect.left() + 26.0, rect.center().y), vec2(22.0, 22.0));
    icons::draw(ui.painter(), icon_rect, icon, fg);
    ui.painter().text(
        pos2(rect.left() + 48.0, rect.center().y - 8.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(14.5),
        fg,
    );
    ui.painter().text(
        pos2(rect.left() + 48.0, rect.center().y + 10.0),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(11.5),
        sub_fg,
    );
    resp.clicked()
}

fn folder_row(ui: &mut egui::Ui, label: &str, path: &Path, browse_clicked: &mut bool) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(86.0, 24.0), Layout::left_to_right(Align::Center), |ui| {
            ui.label(RichText::new(label).size(12.5).color(MUTED));
        });
        let display = truncate_middle(&path.display().to_string(), 44);
        Frame::new()
            .fill(Color32::from_rgb(22, 20, 28))
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 134.0).max(160.0));
                ui.label(RichText::new(display).size(12.0).color(INK))
                    .on_hover_text(path.display().to_string());
            });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button("Open").clicked() {
                let _ = std::fs::create_dir_all(path);
                let _ = platform::open_path(path);
            }
            if ui.small_button("Browse…").clicked() {
                *browse_clicked = true;
            }
        });
    });
}

fn format_elapsed(seconds: f64) -> String {
    let total = seconds.max(0.0).floor() as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

fn truncate_label(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(1);
    let prefix: String = text.chars().take(keep).collect();
    format!("{prefix}…")
}

fn truncate_middle(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let head = max_chars / 2 - 1;
    let tail = max_chars - head - 1;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}
