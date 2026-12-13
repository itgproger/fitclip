//! Size-targeted video compression: probe the source, plan a bitrate / resolution
//! budget that fits the limit, encode with two-pass x264 and verify the result.

use crate::tools::{self, Tools};
use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const CANCELLED: &str = "cancelled";

// ---------------------------------------------------------------- probing

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_audio: bool,
    pub size_bytes: u64,
}

fn parse_rate(s: &str) -> Option<f64> {
    match s.split_once('/') {
        Some((n, d)) => {
            let (n, d) = (n.parse::<f64>().ok()?, d.parse::<f64>().ok()?);
            (d > 0.0).then(|| n / d)
        }
        None => s.parse().ok(),
    }
}

fn rotation(stream: &Value) -> i64 {
    let from_side = stream["side_data_list"]
        .as_array()
        .and_then(|l| l.iter().find_map(|sd| sd["rotation"].as_f64()));
    let from_tag = stream["tags"]["rotate"].as_str().and_then(|s| s.parse::<f64>().ok());
    from_side.or(from_tag).unwrap_or(0.0) as i64
}

pub fn probe(t: &Tools, input: &Path) -> Result<VideoInfo, String> {
    let out = tools::command(&t.ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
        .arg(input)
        .output()
        .map_err(|e| format!("ffprobe failed to start: {e}"))?;
    if !out.status.success() {
        return Err("not_video".into());
    }
    let json: Value = serde_json::from_slice(&out.stdout).map_err(|_| "not_video".to_string())?;
    let streams = json["streams"].as_array().cloned().unwrap_or_default();

    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64() != Some(1))
        .ok_or("not_video")?;
    let has_audio = streams.iter().any(|s| s["codec_type"] == "audio");

    let mut width = video["width"].as_u64().unwrap_or(0) as u32;
    let mut height = video["height"].as_u64().unwrap_or(0) as u32;
    if rotation(video).abs() % 180 == 90 {
        std::mem::swap(&mut width, &mut height);
    }
    let fps = video["avg_frame_rate"]
        .as_str()
        .and_then(parse_rate)
        .filter(|f| *f > 0.0)
        .or_else(|| video["r_frame_rate"].as_str().and_then(parse_rate))
        .unwrap_or(30.0);
    let duration = json["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .or_else(|| video["duration"].as_str().and_then(|s| s.parse().ok()))
        .unwrap_or(0.0);
    if duration <= 0.0 || width == 0 {
        return Err("not_video".into());
    }
    let size_bytes = std::fs::metadata(input).map(|m| m.len()).unwrap_or(0);

    Ok(VideoInfo { duration, width, height, fps, has_audio, size_bytes })
}

// ---------------------------------------------------------------- planning

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub video_kbps: u32,
    pub audio_kbps: u32,
    /// New length of the shorter side (keeps vertical videos vertical).
    pub short_side: Option<u32>,
    pub fps: Option<u32>,
}

/// Budget for `target_bytes`. `squeeze` < 1.0 is used on retries when the
/// first encode overshot.
pub fn plan(info: &VideoInfo, target_bytes: u64, squeeze: f64) -> Result<Plan, String> {
    // ~4% headroom for the MP4 container and encoder rate-control error.
    let total_kbps = target_bytes as f64 * 8.0 * 0.96 * squeeze / info.duration / 1000.0;

    let audio_kbps = match (info.has_audio, total_kbps) {
        (false, _) => 0,
        (_, t) if t >= 1200.0 => 128,
        (_, t) if t >= 400.0 => 96,
        (_, t) if t >= 160.0 => 64,
        _ => 32,
    };
    let video_kbps = total_kbps - audio_kbps as f64;
    if video_kbps < 40.0 {
        return Err("too_long".into());
    }

    let short = info.width.min(info.height);
    let wanted_short = match video_kbps {
        v if v < 250.0 => 360,
        v if v < 600.0 => 480,
        v if v < 1500.0 => 720,
        v if v < 4000.0 => 1080,
        _ => short,
    };
    let short_side = (wanted_short < short).then_some(wanted_short & !1);
    let fps = (info.fps > 31.0 && video_kbps < 3000.0).then_some(30);

    Ok(Plan { video_kbps: video_kbps as u32, audio_kbps, short_side, fps })
}

/// What the user will get, shown before encoding starts.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    /// "original" (already fits) | "great" | "good" | "fair" | "low" | "too_long"
    pub quality: &'static str,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

pub fn estimate(info: &VideoInfo, target_mb: f64) -> Estimate {
    let target_bytes = (target_mb * 1024.0 * 1024.0) as u64;
    let same = |quality| Estimate { quality, width: info.width, height: info.height, fps: info.fps };
    if info.size_bytes <= target_bytes {
        return same("original");
    }
    let Ok(p) = plan(info, target_bytes, 1.0) else {
        return same("too_long");
    };
    let fps = p.fps.map(f64::from).unwrap_or(info.fps);
    let Some(s) = p.short_side else {
        return Estimate { fps, ..same("great") };
    };
    let scale = s as f64 / info.width.min(info.height) as f64;
    let quality = match s {
        720.. => "good",
        480.. => "fair",
        _ => "low",
    };
    Estimate {
        quality,
        width: ((info.width as f64 * scale) as u32) & !1,
        height: ((info.height as f64 * scale) as u32) & !1,
        fps,
    }
}

// ---------------------------------------------------------------- running

/// Shared handle the UI uses to stop the encode that is currently running.
#[derive(Clone, Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Cancel {
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        if let Some(child) = self.child.lock().unwrap().as_mut() {
            let _ = child.kill();
        }
    }
    pub fn reset(&self) {
        self.flag.store(false, Ordering::SeqCst);
    }
    fn cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

/// Runs ffmpeg with `-progress pipe:1`, reporting 0..1 through `on_progress`.
fn run_ffmpeg(
    t: &Tools,
    args: &[String],
    duration: f64,
    cancel: &Cancel,
    mut on_progress: impl FnMut(f64),
) -> Result<(), String> {
    if cancel.cancelled() {
        return Err(CANCELLED.into());
    }
    let mut child = tools::command(&t.ffmpeg)
        .args(["-hide_banner", "-nostdin", "-y", "-nostats", "-progress", "pipe:1"])
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg failed to start: {e}"))?;

    let stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    *cancel.child.lock().unwrap() = Some(child);

    // Drain stderr on its own thread so ffmpeg never blocks on a full pipe.
    let err_reader = std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = stderr.read_to_string(&mut buf);
        buf
    });

    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<f64>().ok()) {
            on_progress((us / 1_000_000.0 / duration).clamp(0.0, 1.0));
        }
    }

    let status = cancel.child.lock().unwrap().take().map(|mut c| c.wait());
    let stderr_text = err_reader.join().unwrap_or_default();
    if cancel.cancelled() {
        return Err(CANCELLED.into());
    }
    match status {
        Some(Ok(s)) if s.success() => Ok(()),
        _ => {
            let tail: String = stderr_text.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
            Err(format!("ffmpeg error:\n{tail}"))
        }
    }
}

fn video_args(p: &Plan) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "-c:v".into(), "libx264".into(),
        "-preset".into(), "medium".into(),
        "-b:v".into(), format!("{}k", p.video_kbps),
        "-pix_fmt".into(), "yuv420p".into(),
    ];
    let mut filters = Vec::new();
    if let Some(s) = p.short_side {
        // Scale the shorter side, whichever orientation the clip has.
        filters.push(format!("scale='if(gt(iw,ih),-2,{s})':'if(gt(iw,ih),{s},-2)'"));
    }
    if let Some(f) = p.fps {
        filters.push(format!("fps={f}"));
    }
    if !filters.is_empty() {
        a.push("-vf".into());
        a.push(filters.join(","));
    }
    a
}

fn null_sink() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn unique_output(input: &Path, target_mb: f64) -> PathBuf {
    let dir = input.parent().unwrap_or(Path::new("."));
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
    let base = format!("{stem}_{}MB", trim_num(target_mb));
    let mut out = dir.join(format!("{base}.mp4"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{base} ({n}).mp4"));
        n += 1;
    }
    out
}

fn trim_num(x: f64) -> String {
    if x.fract() == 0.0 { format!("{}", x as u64) } else { format!("{x:.1}") }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub output: Option<String>,
    pub size_bytes: u64,
    pub already_fits: bool,
    pub fits: bool,
}

/// `on_progress(stage, fraction_0_to_1)`; stage is "analyze" | "pass1" | "pass2" | "retry".
pub fn compress(
    t: &Tools,
    input: &Path,
    target_mb: f64,
    cancel: &Cancel,
    mut on_progress: impl FnMut(&str, f64),
) -> Result<Outcome, String> {
    on_progress("analyze", 0.0);
    let info = probe(t, input)?;
    let target_bytes = (target_mb * 1024.0 * 1024.0) as u64;

    if info.size_bytes <= target_bytes {
        return Ok(Outcome { output: None, size_bytes: info.size_bytes, already_fits: true, fits: true });
    }

    let output = unique_output(input, target_mb);
    let passlog = std::env::temp_dir().join(format!(
        "fitclip-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
    ));
    let passlog_s = passlog.to_string_lossy().into_owned();
    let input_s = input.to_string_lossy().into_owned();
    let output_s = output.to_string_lossy().into_owned();

    let cleanup_logs = || {
        for ext in ["-0.log", "-0.log.mbtree", "-0.log.temp", "-0.log.mbtree.temp"] {
            let _ = std::fs::remove_file(format!("{passlog_s}{ext}"));
        }
    };

    let mut squeeze = 1.0;
    let mut result_size = 0;
    for attempt in 0..3 {
        let p = match plan(&info, target_bytes, squeeze) {
            Ok(p) => p,
            Err(e) => {
                cleanup_logs();
                return Err(e);
            }
        };
        let stage2 = if attempt == 0 { "pass2" } else { "retry" };

        let mut pass1: Vec<String> = vec!["-i".into(), input_s.clone()];
        pass1.extend(video_args(&p));
        pass1.extend(["-pass".into(), "1".into(), "-passlogfile".into(), passlog_s.clone(), "-an".into(), "-f".into(), "null".into(), null_sink().into()]);

        let mut pass2: Vec<String> = vec!["-i".into(), input_s.clone()];
        pass2.extend(video_args(&p));
        pass2.extend(["-pass".into(), "2".into(), "-passlogfile".into(), passlog_s.clone()]);
        if p.audio_kbps > 0 {
            pass2.extend(["-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", p.audio_kbps), "-ac".into(), "2".into()]);
        } else {
            pass2.push("-an".into());
        }
        pass2.extend(["-map_metadata".into(), "-1".into(), "-movflags".into(), "+faststart".into(), output_s.clone()]);

        let run = run_ffmpeg(t, &pass1, info.duration, cancel, |f| on_progress("pass1", f * 0.4))
            .and_then(|_| run_ffmpeg(t, &pass2, info.duration, cancel, |f| on_progress(stage2, 0.4 + f * 0.6)));
        if let Err(e) = run {
            cleanup_logs();
            let _ = std::fs::remove_file(&output);
            return Err(e);
        }

        result_size = std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
        if result_size <= target_bytes {
            break;
        }
        // Overshot (rare: very short clips, heavy audio). Shrink the budget and redo.
        squeeze *= (target_bytes as f64 / result_size as f64) * 0.95;
    }
    cleanup_logs();
    on_progress("done", 1.0);

    Ok(Outcome {
        output: Some(output_s),
        size_bytes: result_size,
        already_fits: false,
        fits: result_size <= target_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(duration: f64, w: u32, h: u32, fps: f64) -> VideoInfo {
        VideoInfo { duration, width: w, height: h, fps, has_audio: true, size_bytes: 500 << 20 }
    }

    #[test]
    fn short_1080p_clip_keeps_resolution() {
        // 15 s into 10 MB is roughly 5.2 Mbit/s: no need to downscale.
        let p = plan(&info(15.0, 1920, 1080, 30.0), 10 << 20, 1.0).unwrap();
        assert_eq!(p.short_side, None);
        assert_eq!(p.audio_kbps, 128);
        assert!(p.video_kbps > 4000);
    }

    #[test]
    fn minute_long_clip_drops_to_720p_30fps() {
        let p = plan(&info(60.0, 1920, 1080, 60.0), 10 << 20, 1.0).unwrap();
        assert_eq!(p.short_side, Some(720));
        assert_eq!(p.fps, Some(30));
    }

    #[test]
    fn vertical_video_scales_its_short_side() {
        let p = plan(&info(120.0, 1080, 1920, 30.0), 10 << 20, 1.0).unwrap();
        assert_eq!(p.short_side, Some(480));
    }

    #[test]
    fn hour_long_video_into_10mb_is_refused() {
        assert_eq!(plan(&info(3600.0, 1920, 1080, 30.0), 10 << 20, 1.0), Err("too_long".into()));
    }

    #[test]
    fn budget_never_exceeds_target() {
        for secs in [5.0, 30.0, 90.0, 300.0] {
            let p = plan(&info(secs, 1920, 1080, 30.0), 10 << 20, 1.0).unwrap();
            let bytes = (p.video_kbps + p.audio_kbps) as f64 * 1000.0 / 8.0 * secs;
            assert!(bytes < (10 << 20) as f64, "{secs}s -> {bytes}");
        }
    }

    /// End-to-end: generate a heavy clip with ffmpeg, compress it, check it fits.
    /// Needs ffmpeg installed; run with `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn real_encode_fits_under_limit() {
        let t = crate::tools::locate().expect("ffmpeg not found");
        let dir = std::env::temp_dir().join(format!("fitclip-e2e-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("heavy.mp4");
        // 40 s of 1080p60 noise + tone at high bitrate: a worst case for compression.
        let ok = crate::tools::command(&t.ffmpeg)
            .args(["-y", "-v", "error",
                "-f", "lavfi", "-i", "testsrc2=size=1920x1080:rate=60:duration=40,noise=alls=25:allf=t",
                "-f", "lavfi", "-i", "sine=frequency=440:duration=40",
                "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "20M", "-c:a", "aac", "-shortest"])
            .arg(&src)
            .status()
            .unwrap()
            .success();
        assert!(ok, "failed to generate test clip");
        let before = std::fs::metadata(&src).unwrap().len();
        assert!(before > 30 << 20, "test clip should be heavy, got {before}");

        let mut stages = Vec::new();
        let out = compress(&t, &src, 10.0, &Cancel::default(), |s, _| {
            if stages.last().map(String::as_str) != Some(s) {
                stages.push(s.to_string());
            }
        })
        .unwrap();

        let path = PathBuf::from(out.output.unwrap());
        let after = std::fs::metadata(&path).unwrap().len();
        let info = probe(&t, &path).unwrap();
        println!("{before} -> {after} bytes, {}x{} @ {:.0} fps, stages {stages:?}", info.width, info.height, info.fps);
        assert!(out.fits && after <= 10 << 20);
        assert!(after > 8 << 20, "should use the budget, not waste it: {after}");
        assert!((info.duration - 40.0).abs() < 0.5);
        assert!(info.has_audio);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn estimate_describes_the_result() {
        assert_eq!(estimate(&info(15.0, 1920, 1080, 30.0), 10.0).quality, "great");
        let e = estimate(&info(60.0, 1920, 1080, 60.0), 10.0);
        assert_eq!((e.quality, e.width, e.height, e.fps), ("good", 1280, 720, 30.0));
        assert_eq!(estimate(&info(150.0, 1920, 1080, 30.0), 10.0).quality, "fair");
        assert_eq!(estimate(&info(300.0, 1920, 1080, 30.0), 10.0).quality, "low");
        assert_eq!(estimate(&info(3600.0, 1920, 1080, 30.0), 10.0).quality, "too_long");
        let small = VideoInfo { size_bytes: 3 << 20, ..info(10.0, 1280, 720, 30.0) };
        assert_eq!(estimate(&small, 10.0).quality, "original");
    }

    #[test]
    fn rates_parse() {
        assert!((parse_rate("30000/1001").unwrap() - 29.97).abs() < 0.01);
        assert_eq!(parse_rate("0/0"), None);
    }
}
