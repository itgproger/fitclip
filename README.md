<p align="center">
  <img src="icons/icon.png" width="96" alt="FitClip icon" />
</p>

<h1 align="center">FitClip</h1>

<p align="center">
  <b>Drop a video and get one that fits Discord's 10 MB limit. Drop a photo and get it 3× smaller.</b><br/>
  Free, offline, no ads, no watermark. Built with Rust + Tauri.
</p>

<p align="center">
  <img src="docs/working.png" width="380" alt="FitClip compressing a clip: the press plates close as the size counts down" />
  &nbsp;
  <img src="docs/done.png" width="380" alt="FitClip result: 74.6 MB clip pressed to 9.6 MB" />
</p>

---

## Why

Every "compress video online" site gives you a queue, a watermark, a 100 MB upload cap,
and you still have to guess the quality setting until the file finally fits.

FitClip asks one question, **what's the limit**, and does the math for you:

1. Measures the clip (duration, resolution, fps, audio).
2. Splits the byte budget between video and audio.
3. Lowers resolution and fps only as far as the bitrate needs (a 15 s clip stays 1080p, a 2 min one drops to 480p).
4. Encodes with **two-pass x264**, so the file lands just under the limit and doesn't overshoot.
5. Checks the result and re-encodes tighter if it's still over.

## Features

- 🎯 Presets: **Discord 10 MB · WhatsApp 16 MB · Email 25 MB · Nitro Basic 50 MB**, or any custom size
- 🖼️ **Images too** (JPEG, PNG, BMP, TIFF), two modes:
  - *No visible difference*: JPEGs re-encoded at high quality, PNGs reduced to a palette only when it measures as identical (PSNR ≥ 40 dB). Typically −50–80%.
  - *Strictly lossless*: pixels untouched. PNGs re-packed with oxipng, JPEGs lose only camera metadata / GPS / thumbnails (orientation and colour profile are kept), BMP/TIFF become PNG.
  - Never makes a file bigger: if nothing smaller is possible, the original is left alone.
- 🔍 Shows the result before you start: "will be 720p 30 fps, good quality"
- 🖱️ Drag & drop, batch queue, live progress, cancel at any time
- 📱 Vertical phone videos stay vertical (rotation metadata respected)
- 🔒 100% local, files never leave your machine
- 🌍 English / Russian UI (picked automatically)
- 🪶 Tiny native app (Tauri, not Electron)

## Install

**[⬇ Download the latest release](https://github.com/itgproger/fitclip/releases/latest)** (Windows 10/11, 64-bit)

- `FitClip_x.y.z_x64-setup.exe` is the installer, no admin rights needed
- `FitClip-portable.zip`: unzip anywhere and run `FitClip.exe`

FFmpeg is bundled, nothing else to install. The app isn't code-signed yet, so Windows may say
"Windows protected your PC": click **More info → Run anyway**.

## Build from source

```powershell
# prerequisites: Rust (rustup), MSVC C++ build tools, FFmpeg on PATH (winget install Gyan.FFmpeg)
cargo run                      # dev build
cargo test                     # bitrate-planner unit tests
cargo install tauri-cli --version "^2"
cargo tauri build              # installer -> target/release/bundle/nsis
```

## How it works

```
src/
  main.rs      Tauri commands: probe, compress, cancel, file picker, reveal in Explorer
  compress.rs  probe -> plan (bitrate/resolution budget) -> 2-pass encode -> verify/retry
  picture.rs   image pipeline: JPEG metadata strip / re-encode, PNG oxipng / palette with PSNR gate
  tools.rs     finds ffmpeg (next to exe, PATH, winget/scoop/choco), hides console windows
ui/            plain HTML/CSS/JS, no framework, no bundler
```

The budget planner (`compress::plan`) is a pure function with unit tests covering
short clips, long clips, vertical video and impossible targets.

## Roadmap

- [ ] "Compress for Discord" in the Explorer right-click menu
- [x] Bundle FFmpeg in the installer
- [ ] GPU encoding (NVENC / QSV / AMF) for 5–10× speed
- [ ] Trim before compressing
- [ ] macOS / Linux builds via GitHub Actions

## Releasing

Push a tag and GitHub Actions builds the installer and portable zip and publishes the release:

```powershell
git tag v0.1.1
git push origin v0.1.1
```

## License

FitClip is MIT. Release builds bundle an [FFmpeg build by gyan.dev](https://www.gyan.dev/ffmpeg/builds/), which is licensed under GPLv3;
its license ships in the `ffmpeg` folder and its source is available at [ffmpeg.org](https://ffmpeg.org/download.html).
