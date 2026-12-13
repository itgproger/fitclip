// GUI app in every build: no console window pops up, not even in dev builds.
#![windows_subsystem = "windows"]

mod compress;
mod picture;
mod tools;

use compress::{Cancel, Estimate, Outcome, VideoInfo};
use serde::Serialize;
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, State};

const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "webm", "avi", "m4v", "wmv", "flv", "ts", "mts", "m2ts", "3gp", "mpg", "mpeg"];

#[derive(Serialize, Clone)]
struct Progress<'a> {
    id: u32,
    stage: &'a str,
    percent: f64,
}

fn require_tools() -> Result<tools::Tools, String> {
    tools::locate().ok_or_else(|| "no_ffmpeg".to_string())
}

#[tauri::command]
fn has_ffmpeg() -> bool {
    tools::locate().is_some()
}

/// Files passed on the command line, e.g. from "Open with" or a context-menu entry.
#[tauri::command]
fn initial_files() -> Vec<String> {
    std::env::args().skip(1).filter(|a| PathBuf::from(a).is_file()).collect()
}

#[derive(Serialize)]
struct Inspection {
    info: VideoInfo,
    estimate: Estimate,
}

/// Reads the clip and predicts the output resolution / quality for `target_mb`.
#[tauri::command]
async fn inspect_video(path: String, target_mb: f64) -> Result<Inspection, String> {
    let t = require_tools()?;
    tauri::async_runtime::spawn_blocking(move || {
        let info = compress::probe(&t, &PathBuf::from(path))?;
        let estimate = compress::estimate(&info, target_mb);
        Ok(Inspection { info, estimate })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn compress_video(app: AppHandle, cancel: State<'_, Cancel>, id: u32, path: String, target_mb: f64) -> Result<Outcome, String> {
    let t = require_tools()?;
    let cancel = cancel.inner().clone();
    cancel.reset();
    tauri::async_runtime::spawn_blocking(move || {
        let mut last = -1.0;
        compress::compress(&t, &PathBuf::from(path), target_mb, &cancel, |stage, f| {
            let percent = (f * 1000.0).round() / 10.0;
            if percent != last {
                last = percent;
                let _ = app.emit("progress", Progress { id, stage, percent });
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn inspect_image(path: String) -> Result<picture::ImageInfo, String> {
    tauri::async_runtime::spawn_blocking(move || picture::inspect(&PathBuf::from(path)))
        .await
        .map_err(|e| e.to_string())?
}

/// Images don't need ffmpeg: decoding and encoding are done in Rust.
#[tauri::command]
async fn compress_image(path: String, mode: picture::Mode) -> Result<picture::ImageOutcome, String> {
    tauri::async_runtime::spawn_blocking(move || picture::compress(&PathBuf::from(path), mode))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn cancel_job(cancel: State<'_, Cancel>) {
    cancel.cancel();
}

#[tauri::command]
async fn pick_files() -> Vec<String> {
    rfd::AsyncFileDialog::new()
        .add_filter("Video & images", &[VIDEO_EXTS, picture::IMAGE_EXTS].concat())
        .add_filter("Video", VIDEO_EXTS)
        .add_filter("Images", picture::IMAGE_EXTS)
        .pick_files()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|f| f.path().to_string_lossy().into_owned())
        .collect()
}

#[tauri::command]
fn reveal(path: String) -> Result<(), String> {
    #[cfg(windows)]
    let r = {
        use std::os::windows::process::CommandExt;
        tools::command(std::path::Path::new("explorer")).raw_arg(format!("/select,\"{path}\"")).spawn()
    };
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").args(["-R", &path]).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let r = std::process::Command::new("xdg-open")
        .arg(PathBuf::from(&path).parent().unwrap_or(std::path::Path::new("/")))
        .spawn();
    r.map(|_| ()).map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .manage(Cancel::default())
        .invoke_handler(tauri::generate_handler![
            has_ffmpeg,
            initial_files,
            inspect_video,
            compress_video,
            inspect_image,
            compress_image,
            cancel_job,
            pick_files,
            reveal
        ])
        .run(tauri::generate_context!())
        .expect("error while running FitClip");
}
