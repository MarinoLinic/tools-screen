#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{Context, Result};
use shutterpane::app::{self, LaunchMode};
use std::{path::PathBuf, process::ExitCode};

fn parse_mode() -> Result<LaunchMode> {
    let mut args = std::env::args_os().skip(1);
    let Some(first) = args.next() else {
        return Ok(LaunchMode::Hub);
    };
    if first == "--capture" {
        return Ok(LaunchMode::CaptureQuick);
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
