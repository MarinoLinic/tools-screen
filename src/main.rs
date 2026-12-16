#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result};
use shutterpane::{
    annotations::SelectionRect,
    app::{self, LaunchMode},
};
use std::{path::PathBuf, process::ExitCode};

fn parse_mode() -> Result<LaunchMode> {
    let mut args = std::env::args_os().skip(1);
    let Some(first) = args.next() else {
        return Ok(LaunchMode::Hub {
            initial_record_region: None,
        });
    };
    if first == "--tray" {
        if let Some(extra) = args.next() {
            anyhow::bail!("Unknown --tray option: {}", extra.to_string_lossy());
        }
        return Ok(LaunchMode::Tray);
    }
    if first == "--capture" {
        let mut preselect_primary = false;
        let mut record_area = false;
        let mut result_file = None;
        while let Some(arg) = args.next() {
            if arg == "--full" {
                preselect_primary = true;
            } else if arg == "--record-area" {
                record_area = true;
            } else if arg == "--result-file" {
                let path = args
                    .next()
                    .map(PathBuf::from)
                    .context("Provide a result file path after --result-file.")?;
                result_file = Some(path);
            } else {
                anyhow::bail!("Unknown --capture option: {}", arg.to_string_lossy());
            }
        }
        return Ok(LaunchMode::CaptureQuick {
            preselect_primary,
            record_area,
            result_file,
        });
    }
    if first == "--pin" {
        let image_path = args
            .next()
            .map(PathBuf::from)
            .context("Provide an image path after --pin.")?;
        let mut delete_after_load = false;
        for arg in args {
            if arg == "--temp" {
                delete_after_load = true;
            } else {
                anyhow::bail!("Unknown --pin option: {}", arg.to_string_lossy());
            }
        }
        return Ok(LaunchMode::Pin {
            image_path,
            delete_after_load,
        });
    }
    if first == "--hud" {
        let mut pos = None;
        while let Some(arg) = args.next() {
            if arg == "--pos" {
                let x_raw = args
                    .next()
                    .context("Provide X coordinate after --pos.")?;
                let y_raw = args
                    .next()
                    .context("Provide Y coordinate after --pos.")?;
                let x: f32 = x_raw
                    .to_string_lossy()
                    .parse()
                    .context("Invalid X coordinate for --pos.")?;
                let y: f32 = y_raw
                    .to_string_lossy()
                    .parse()
                    .context("Invalid Y coordinate for --pos.")?;
                pos = Some([x, y]);
            } else {
                anyhow::bail!("Unknown --hud option: {}", arg.to_string_lossy());
            }
        }
        return Ok(LaunchMode::Hud { pos });
    }
    if first == "--record-region" {
        let parse_i32 = |raw: Option<std::ffi::OsString>, label: &str| -> Result<i32> {
            raw.with_context(|| format!("Provide {label} after --record-region."))?
                .to_string_lossy()
                .parse()
                .with_context(|| format!("Invalid {label} for --record-region."))
        };
        let parse_u32 = |raw: Option<std::ffi::OsString>, label: &str| -> Result<u32> {
            raw.with_context(|| format!("Provide {label} after --record-region."))?
                .to_string_lossy()
                .parse()
                .with_context(|| format!("Invalid {label} for --record-region."))
        };
        let x = parse_i32(args.next(), "X")?;
        let y = parse_i32(args.next(), "Y")?;
        let width = parse_u32(args.next(), "width")?.max(1);
        let height = parse_u32(args.next(), "height")?.max(1);
        if let Some(extra) = args.next() {
            anyhow::bail!("Unknown --record-region option: {}", extra.to_string_lossy());
        }
        return Ok(LaunchMode::Hub {
            initial_record_region: Some(SelectionRect {
                x,
                y,
                width,
                height,
            }),
        });
    }
    if first == "--render-review" {
        let scenario = args
            .next()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "hub".to_string());
        let output = args
            .next()
            .map(PathBuf::from)
            .context("Provide an output PNG path for --render-review.")?;
        return Ok(LaunchMode::RenderReview { scenario, output });
    }
    anyhow::bail!("Unknown Shutterpane option: {}", first.to_string_lossy());
}

fn main() -> ExitCode {
    match parse_mode().and_then(app::run) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            rfd::MessageDialog::new()
                .set_title("Shutterpane")
                .set_level(rfd::MessageLevel::Error)
                .set_description(format!("{error:#}"))
                .show();
            ExitCode::FAILURE
        }
    }
}
