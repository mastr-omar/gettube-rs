# gettube-rs

![Version](https://img.shields.io/badge/version-2.0.0-blue)
![Language](https://img.shields.io/badge/rust-1.75%2B-orange)
![GUI](https://img.shields.io/badge/GUI-egui%20%2F%20eframe-brightgreen)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey)
![License](https://img.shields.io/badge/license-MIT-yellow)

A fast, lightweight, cross-platform desktop GUI downloader for **YouTube**, **YouTube Music**, playlists, channels, and other `yt-dlp`-supported sites — built with **Rust** (`egui`/`eframe`) and powered by `yt-dlp`, `ffmpeg`, and optional `aria2c` acceleration.

---

## Features

- **All Download Modes:** Single video, playlist, full channel backup (`playlists`, `videos`, `shorts`, `streams`, or `all`), and multi-URL **Batch Queue**.
- **High-Resolution Video & Multi-Format Audio:**
  - Containers: `mp4`, `mkv`, `webm`, `auto` with `best`, `2160`, `1440`, `1080`, `720`, `480`, `360`, or `worst`.
  - Audio extraction: `mp3`, `m4a`, `opus`, `flac`, `wav` with configurable bitrate (`best VBR`, `320`–`96` kbps).
- **Rich Media & Subtitle Options** *(Settings → Media & Subs)*:
  - **Subtitles:** custom languages (`en`, `en,ar,fr`, `all`), auto-generated subtitles, embed into video or save as `.srt`.
  - **Metadata & Chapters:** embed metadata, embed chapters, or split video/audio into separate files by chapter.
  - **SponsorBlock:** `none`, `mark`, or `remove` (`sponsor`, `selfpromo`, `interaction`).
  - **Filename Templates:** presets & custom tokens (`{index}`, `{title}`, `{date}`, `{uploader}`, `{id}`) with Unicode/Arabic-safe and Windows-reserved-name sanitization (`CON`, `PRN`, `AUX`, `NUL`, …).
  - **Clip Trimming:** download a specific time range for single videos (e.g. `00:30-02:15`).
  - Smart cover embedding (auto-skips `wav` and `webm` where `ffmpeg` cannot embed thumbnails).
- **Interactive Preview & Selection:**
  - Expandable channel playlists with background loading, `Duration` & estimated size columns, **Archived** badges, and live selected count / duration / total size.
  - Search/filter bar, **New Only**, **Invert**, **Expand All**, **Collapse All**, clickable header Select All/None, `Items` range box (`1-5,8`), and right-click context menu (**Open in Browser**, **Copy URL**, **Copy Title**, **Toggle Check**, **Open Download Folder**).
- **Resilient Engine & Real-Time Progress:**
  - Global progress bar with `done/total`, failed count, combined speed, and **ETA**.
  - True per-item **aria2c** progress parsing (reads both `\r` and `\n` output cleanly, even with parallel downloads in the same folder) with `--file-allocation=none`.
  - **Retry Failed (N)** button, exponential backoff (`2s → 4s → 8s → … → 30s`), configurable **Max Retries**, **Force (∞ Retry)**, and permanent-error detection (skips private/deleted/unavailable videos).
  - Instant **Pause / Resume / Cancel** with full Windows process-tree cleanup (`taskkill /F /T /PID`) so no orphan `ffmpeg.exe` or `aria2c.exe` locks files.
- **Windows Portable-First Design:**
  - Automatically detects bundled `yt-dlp.exe`, `ffmpeg.exe`, and `aria2c.exe` beside `gettube-rs.exe` (or inside `tools/` / `bin/`), even when launched from a shortcut or different working directory, and passes `--ffmpeg-location` automatically.
  - Portable `settings.json` stored beside the executable when bundled with `yt-dlp.exe` (or `portable.flag`), otherwise `%APPDATA%\gettube-rs\settings.json` (Windows) / `~/.config/gettube-rs/settings.json` (Linux).
  - Built-in **Update yt-dlp** (`yt-dlp -U`) button — works directly on standalone Windows `yt-dlp.exe`.
- **Network, Auth & Quality of Life:**
  - Engine selector (`auto`, `native`, `aria2c`), parallel jobs, connections, proxy (`http://...`, `socks5://...`), speed limit (`KiB/s`), upload-date filters (`YYYYMMDD`).
  - Browser cookies (`firefox`, `chrome`, `brave`, `edge`, `chromium`, `opera`, `vivaldi`) and `cookies.txt` file picker.
  - Drag-and-drop folders or `.txt` URL lists onto the window to load directly into the Batch Queue.
  - **System / Dark / Light** themes, full Arabic shaping + BiDi (RTL) rendering for video titles, and timestamped saveable **Events** log (capped at 2,000 lines).

---

## Installation

### Windows (Portable — Recommended)
1. Go to the [Releases](https://github.com/mastr-omar/gettube-rs/releases) page.
2. Download **`gettube-windows-portable.zip`**.
3. Extract the archive and run **`gettube-rs.exe`**.

> Keep `yt-dlp.exe`, `ffmpeg.exe`, and (optionally) `aria2c.exe` in the same folder as `gettube-rs.exe` (or inside a `tools\` subfolder). No installation or `PATH` setup required.

---

### Linux

#### Option 1: Prebuilt Binary
1. Install runtime dependencies:
   ```bash
   # Arch Linux
   sudo pacman -S yt-dlp ffmpeg aria2

   # Ubuntu / Debian
   sudo apt install yt-dlp ffmpeg aria2

   # Fedora
   sudo dnf install yt-dlp ffmpeg aria2
   ```
2. Download **`gettube-linux-x86_64.tar.gz`** from the [Releases](https://github.com/mastr-omar/gettube-rs/releases) page, extract it, and run `./gettube-rs`.

#### Option 2: Build & Install to Applications Menu (Recommended)
Requires the Rust toolchain (`cargo`):
```bash
git clone https://github.com/mastr-omar/gettube-rs.git
cd gettube-rs
bash install.sh
```
This builds the release binary, installs it to `~/.local/bin/gettube-rs`, extracts the desktop icon from `icon.ico`, registers **GetTube RS** in your Applications menu, and checks for missing runtime tools (`yt-dlp`, `ffmpeg`, `aria2c`).

To uninstall:
```bash
bash uninstall.sh          # Keep saved settings
bash uninstall.sh --purge  # Also remove ~/.config/gettube-rs
```

---

## Building from Source

```bash
# Run unit tests
cargo test

# Linux release build
cargo build --release

# Cross-compile for Windows (from Linux with mingw-w64)
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc cargo build --release --target x86_64-pc-windows-gnu
```

> `build.rs` embeds `icon.ico` automatically on Windows targets via `winresource`.

---

## Keyboard Shortcuts

| Shortcut | Action |
|---|---|
| `Ctrl+Enter` | Start download |
| `F5` | Refresh preview |
| `Ctrl+L` | Toggle Events log drawer |

---

## Project Structure

```text
gettube-rs/
├── Cargo.toml
├── Cargo.lock
├── build.rs          # Embeds icon.ico on Windows
├── icon.ico          # App icon (Windows + Linux menu extraction)
├── icon.rgba         # 64x64 RGBA window icon embedded at compile time
├── install.sh        # Linux build + menu installer
├── uninstall.sh      # Linux uninstaller (supports --purge)
└── src/
    ├── main.rs       # eframe/egui GUI, tabs, Batch Queue window, shortcuts
    ├── core.rs       # Pure logic, settings, tool discovery, parsers, unit tests
    ├── engine.rs     # Subprocess runner, preview, aria2c parser, retries, updater
    └── bidi.rs       # Arabic shaping, BiDi reordering & lazy OS font loading
```

---

## What's New in v2.0.0

- Modular architecture (`src/core.rs`, `src/engine.rs`, `src/bidi.rs`, `src/main.rs`) with built-in unit tests and `build.rs` Windows icon embedding.
- Windows portable zero-config binary discovery (`exe_dir` / `tools/` / `bin/`), automatic `--ffmpeg-location`, portable `settings.json`, and `taskkill /F /T /PID` process-tree termination.
- Real-time `aria2c` progress parsing (`\r`/`\n` streaming reader) eliminating parallel directory-size polling bugs.
- Fixed retry deadline bug, added exponential backoff, configurable **Max Retries**, **Force (∞ Retry)**, permanent-error skipping, and **Retry Failed (N)** button.
- Added global progress bar with combined speed & ETA, `Duration` column, **Archived** badges, filter bar, **New Only / Invert / Expand All / Collapse All**, and right-click context menu.
- Added collapsible 3-tab settings (**Basic**, **Media & Subs**, **Network & Retry**) with containers, audio formats/bitrates, subtitles, chapters (embed/split), metadata, SponsorBlock, filename templates, clip trimming, proxy, speed limit, date filters, **Dark/Light/System** themes, and persistent settings.
- Added multi-URL **Batch Queue** window with `.txt` import/export and drag-and-drop support.
- Fixed `base_channel_url()` stripping (`/videos`, `/shorts`, `/streams`, `/playlists`, `/podcasts`, `/releases`, `/live`) and added `streams` + `all` channel sections.
- Fixed Windows reserved filename sanitization, duplicate `apply_items_range()` call, URL hint typo, log capping with timestamps & Save/Clear, and added `yt-dlp -U` updater.

---

## Related Projects

- **[gettube](https://github.com/mastr-omar/gettube):** The original Python Linux CLI downloader.
- **[gettube-gui](https://github.com/mastr-omar/gettube-gui):** The Python (PyQt6) desktop GUI edition.

---

## License

This project is licensed under the **MIT License** — see the [LICENSE](LICENSE) file for details.
