//! Locating the ffmpeg / ffprobe binaries and spawning them without console windows.

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct Tools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

#[cfg(windows)]
const EXE: &str = ".exe";
#[cfg(not(windows))]
const EXE: &str = "";

fn pair_in(dir: &Path) -> Option<Tools> {
    let ffmpeg = dir.join(format!("ffmpeg{EXE}"));
    let ffprobe = dir.join(format!("ffprobe{EXE}"));
    (ffmpeg.is_file() && ffprobe.is_file()).then_some(Tools { ffmpeg, ffprobe })
}

/// Finds ffmpeg next to the app first (portable / bundled build), then on PATH,
/// then in the usual install locations (winget, scoop, chocolatey, C:\ffmpeg).
pub fn locate() -> Option<Tools> {
    let mut dirs: Vec<PathBuf> = Vec::new();

    if let Some(exe_dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)) {
        dirs.push(exe_dir.clone());
        dirs.push(exe_dir.join("ffmpeg"));
        dirs.push(exe_dir.join("ffmpeg").join("bin"));
    }

    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }

    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
            // winget unpacks Gyan.FFmpeg into Packages\Gyan.FFmpeg_*\ffmpeg-*\bin
            let packages = local.join("Microsoft").join("WinGet").join("Packages");
            if let Ok(entries) = std::fs::read_dir(&packages) {
                for pkg in entries.flatten() {
                    if !pkg.file_name().to_string_lossy().to_lowercase().contains("ffmpeg") {
                        continue;
                    }
                    if let Ok(inner) = std::fs::read_dir(pkg.path()) {
                        for sub in inner.flatten() {
                            dirs.push(sub.path().join("bin"));
                        }
                    }
                }
            }
        }
        if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
            dirs.push(home.join("scoop").join("shims"));
        }
        dirs.push(PathBuf::from(r"C:\ProgramData\chocolatey\bin"));
        dirs.push(PathBuf::from(r"C:\ffmpeg\bin"));
        if let Some(pf) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
            dirs.push(pf.join("ffmpeg").join("bin"));
        }
    }

    dirs.iter().find_map(|d| pair_in(d))
}

/// A `Command` that never flashes a console window on Windows.
pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}
