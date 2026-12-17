use crate::annotations::{TextFont, HighlightStyle, MaskStyle};
use anyhow::{Context, Result};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

pub const DEFAULT_COLOR: [u8; 4] = [255, 59, 48, 255];
pub const DEFAULT_STROKE: f32 = 4.0;
pub const DEFAULT_FONT_SIZE: f32 = 24.0;

pub const TEXT_INK: [u8; 4] = [250, 252, 255, 255];
pub const TEXT_BG: [u8; 4] = [18, 25, 38, 238];
pub const HIGHLIGHT: [u8; 4] = [255, 222, 58, 255];
pub const PALETTE: [[u8; 4]; 8] = [
    DEFAULT_COLOR, [255, 133, 50, 255], HIGHLIGHT, [37, 207, 123, 255],
    [33, 155, 255, 255], [167, 107, 255, 255], [20, 26, 38, 255], TEXT_INK,
];

pub const AUDIO_MODES: &[(&str, &str)] = &[
    ("none", "Off"),
    ("microphone", "Microphone"),
    ("system", "System audio"),
    ("both", "Mic + System"),
];

pub const FPS_CHOICES: &[u32] = &[15, 24, 30, 60];
pub const DELAY_CHOICES: &[u32] = &[0, 3, 5];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub screenshots_dir: PathBuf,
    pub screenshot_folder_chosen: bool,
    pub palette: [[u8; 4]; 8],
    pub text_ink: [u8; 4],
    pub highlight_color: [u8; 4],
    pub highlight_style: HighlightStyle,
    pub mask_style: MaskStyle,
    pub recordings_dir: PathBuf,
    pub fps: u32,
    pub audio: String,
    pub capture_delay_secs: u32,
    pub default_color: [u8; 4],
    pub default_stroke: f32,
    pub text_font: TextFont,
    pub default_font_size: f32,
    pub text_bg_enabled: bool,
    pub text_bg_color: [u8; 4],
    pub shape_fill_enabled: bool,
    pub shape_fill_color: [u8; 4],
    pub highlighter_alpha: u8,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            screenshots_dir: default_screenshots_dir(),
            screenshot_folder_chosen: false,
            palette: PALETTE,
            text_ink: TEXT_INK,
            highlight_color: HIGHLIGHT,
            highlight_style: HighlightStyle::Line,
            mask_style: MaskStyle::Noise,
            recordings_dir: default_recordings_dir(),
            fps: 30,
            audio: "none".to_string(),
            capture_delay_secs: 0,
            default_color: DEFAULT_COLOR,
            default_stroke: DEFAULT_STROKE,
            text_font: TextFont::default(),
            default_font_size: DEFAULT_FONT_SIZE,
            text_bg_enabled: true,
            text_bg_color: TEXT_BG,
            shape_fill_enabled: false,
            shape_fill_color: [255, 59, 48, 72],
            highlighter_alpha: 96,
        }
    }
}

impl AppSettings {
    pub fn load() -> Self {
        let path = settings_file_path();
        let Ok(raw) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut loaded: Self = serde_json::from_str(&raw).unwrap_or_default();
        // Older versions shared drawing ink with text and often saved an invisible backdrop.
        if !raw.contains("\"text_ink\"") && loaded.text_bg_color == [16, 15, 22, 210] {
            loaded.text_bg_enabled = true;
            loaded.text_bg_color = TEXT_BG;
        }
        if !FPS_CHOICES.contains(&loaded.fps) {
            loaded.fps = 30;
        }
        if !AUDIO_MODES.iter().any(|(key, _)| *key == loaded.audio) {
            loaded.audio = "none".to_string();
        }
        if !DELAY_CHOICES.contains(&loaded.capture_delay_secs) {
            loaded.capture_delay_secs = 0;
        }
        loaded.default_stroke = loaded.default_stroke.clamp(1.0, 24.0);
        loaded.default_font_size = loaded.default_font_size.clamp(12.0, 96.0);
        loaded
    }

    pub fn save(&self) -> Result<()> {
        let path = settings_file_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("create settings directory {}", parent.display()))?;
        }
        let body = serde_json::to_string_pretty(self)?;
        let temp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&temp, body)?;
        fs::rename(&temp, &path)
            .with_context(|| format!("save settings to {}", path.display()))?;
        Ok(())
    }
}

pub fn config_dir() -> PathBuf {
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        return PathBuf::from(local).join("Shutterpane");
    }
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg).join("shutterpane");
    }
    if let Some(home) = home_dir() {
        return home.join(".config").join("shutterpane");
    }
    PathBuf::from(".shutterpane")
}

pub fn settings_file_path() -> PathBuf {
    config_dir().join("settings.json")
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("USERPROFILE")
        .or_else(|| env::var_os("HOME"))
        .map(PathBuf::from)
}

pub fn default_screenshots_dir() -> PathBuf {
    if let Some(home) = home_dir() {
        for candidate in [
            home.join("OneDrive").join("Desktop").join("Screenshots"),
            home.join("Desktop").join("Screenshots"),
            home.join("OneDrive").join("Pictures").join("Screenshots"),
            home.join("Pictures").join("Screenshots"),
            home.join("Pictures"),
        ] {
            if candidate.is_dir() {
                return candidate;
            }
        }
        return home.join("Pictures").join("Screenshots");
    }
    default_recordings_dir()
}

pub fn default_recordings_dir() -> PathBuf {
    if let Some(repo) = resolve_repo_root() {
        return repo.join("recordings");
    }
    if let Some(home) = home_dir() {
        let videos = home.join("Videos");
        if videos.is_dir() {
            return videos.join("Shutterpane");
        }
        return home.join("Shutterpane").join("recordings");
    }
    PathBuf::from("recordings")
}

pub fn resolve_repo_root() -> Option<PathBuf> {
    if let Some(configured) = env::var_os("SHUTTERPANE_REPO") {
        let path = PathBuf::from(configured);
        if path.join("screen_tools.py").is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            let pointer = exe_dir.join("repo_path.txt");
            if let Ok(contents) = fs::read_to_string(&pointer) {
                let candidate = PathBuf::from(contents.trim());
                if candidate.join("screen_tools.py").is_file() {
                    return Some(candidate);
                }
            }
        }
        for ancestor in exe.ancestors() {
            if ancestor.join("screen_tools.py").is_file() {
                return Some(ancestor.to_path_buf());
            }
        }
    }
    if let Ok(cwd) = env::current_dir() {
        for ancestor in cwd.ancestors() {
            if ancestor.join("screen_tools.py").is_file() {
                return Some(ancestor.to_path_buf());
            }
        }
    }
    None
}

pub fn unique_path_with_prefix(dir: &Path, prefix: &str, ext: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir).with_context(|| format!("create folder {}", dir.display()))?;
    let clean_ext = ext.trim_start_matches('.');
    let stem = format!("{prefix}_{}", Local::now().format("%Y%m%d_%H%M%S"));
    let first = dir.join(format!("{stem}.{clean_ext}"));
    if !first.exists() {
        return Ok(first);
    }
    for index in 2..=9999 {
        let candidate = dir.join(format!("{stem}-{index}.{clean_ext}"));
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    anyhow::bail!("Could not allocate a unique filename in {}", dir.display());
}

pub fn unique_screenshot_path(dir: &Path, ext: &str) -> Result<PathBuf> {
    unique_path_with_prefix(dir, "Screenshot", ext)
}

pub fn unique_recording_path(dir: &Path) -> Result<PathBuf> {
    unique_path_with_prefix(dir, "Recording", "mp4")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_paths_never_collide() {
        let temp = std::env::temp_dir().join(format!("shutterpane-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(&temp).unwrap();
        let first = unique_path_with_prefix(&temp, "Check", "png").unwrap();
        assert!(!first.exists());
        fs::write(&first, b"one").unwrap();
        // A second capture can claim the chosen path before the encoder opens it.
        assert!(crate::render::save_image(&image::RgbaImage::new(1, 1), &first).is_err());
        assert_eq!(fs::read(&first).unwrap(), b"one");
        let second = unique_path_with_prefix(&temp, "Check", "png").unwrap();
        assert_ne!(first, second);
        assert!(second.to_string_lossy().ends_with(".png"));
        assert!(!second.exists());
        let _ = fs::remove_dir_all(&temp);
    }
}
