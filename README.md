# gettube-rs

![Version](https://img.shields.io/badge/version-1.0.0-blue)
![Language](https://img.shields.io/badge/rust-1.75%2B-orange)
![GUI](https://img.shields.io/badge/GUI-egui-brightgreen)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey)

A fast, lightweight, cross-platform desktop GUI downloader for **YouTube**, **YouTube Music**, playlists, and channels built with **Rust** (`egui`/`eframe`) — powered by `yt-dlp` and `ffmpeg` (with optional `aria2c` acceleration).

---

## Features

* **High-Resolution & Audio Downloads:** Supports `best`, 4K (`2160p`), `1440p`, `1080p`, `720p`, `480p`, `360p`, and `worst`, plus **Audio Only (MP3)** extraction with embedded thumbnails.
* **Smart Channel Playlists View:** Lists channel playlists with expandable dropdowns (`▶ / ▼`), automatically fetches video counts and estimated sizes in the background, and displays the **live total selected size** in the top bar.
* **Full Arabic & Unicode Support:** Built-in Arabic letter shaping, BiDi (RTL) ordering, and on-demand system font loading (Arabic and CJK fonts are loaded only when needed to keep memory usage low).
* **Interactive Selection:** Checkboxes for individual videos or entire playlists, plus quick range selection via the `Items` input (e.g., `1-5,8`).
* **Download Control:** Real-time progress bars, download speed, **Pause / Resume**, **Cancel**, and a collapsible **Events** log panel.
* **Power-User Options:**
  * Multi-connection acceleration via `aria2c`.
  * Browser cookies support (`firefox`, `chrome`, `brave`, `edge`).
  * Automatic numbering, `.txt` description saving, subfolder organization, and download archive (`.gettube_archive.txt`) to skip already-downloaded items.

---

## Installation

### Windows (Portable — Recommended)
1. Go to the [Releases](https://github.com/mastr-omar/gettube-rs/releases) page.
2. Download **`gettube-windows-portable.zip`**.
3. Extract the archive and run **`gettube.exe`**.

> Everything (`yt-dlp.exe`, `ffmpeg.exe`, and `aria2c.exe`) is bundled inside — no installation or `PATH` configuration required.

---

### Linux

#### Option 1: Prebuilt Binary
1. Ensure dependencies are installed on your system:
   ```bash
   # Arch Linux
   sudo pacman -S yt-dlp ffmpeg aria2

   # Ubuntu / Debian
   sudo apt install yt-dlp ffmpeg aria2
   ```
2. Download **`gettube-linux-x86_64.tar.gz`** from the [Releases](https://github.com/mastr-omar/gettube-rs/releases) page, extract it, and run `./gettube-rs`.

#### Option 2: Build & Install to Applications Menu (Recommended)
Requires the Rust toolchain (`cargo`):
```bash
git clone [https://github.com/mastr-omar/gettube-rs.git](https://github.com/mastr-omar/gettube-rs.git)
cd gettube-rs
bash install.sh
```
This builds the release binary, installs it to `~/.local/bin/gettube-rs`, and adds **GetTube RS** with its icon to your desktop Applications menu.

To uninstall:
```bash
bash uninstall.sh
```

---

## Building from Source

```bash
# Linux release build
cargo build --release

# Cross-compile for Windows (from Linux with mingw-w64)
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc cargo build --release --target x86_64-pc-windows-gnu
```

---

## Related Projects

* **[gettube](https://github.com/mastr-omar/gettube):** The original Python Linux CLI downloader.
* **[gettube-gui](https://github.com/mastr-omar/gettube-gui):** The Python (PyQt6) desktop GUI edition for Linux.

---

## License

This project is licensed under the **MIT License** — see the [LICENSE](LICENSE) file for details.
````[cite: 2]
# gettube-rs

![Version](https://img.shields.io/badge/version-1.0.0-blue)
![Language](https://img.shields.io/badge/rust-1.75%2B-orange)
![GUI](https://img.shields.io/badge/GUI-egui-brightgreen)
![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux-lightgrey)

A fast, lightweight, cross-platform desktop GUI downloader for **YouTube**, **YouTube Music**, playlists, and channels built with **Rust** (`egui`/`eframe`) — powered by `yt-dlp` and `ffmpeg` (with optional `aria2c` acceleration).

---

## Features

* **High-Resolution & Audio Downloads:** Supports `best`, 4K (`2160p`), `1440p`, `1080p`, `720p`, `480p`, `360p`, and `worst`, plus **Audio Only (MP3)** extraction with embedded thumbnails.
* **Smart Channel Playlists View:** Lists channel playlists with expandable dropdowns (`▶ / ▼`), automatically fetches video counts and estimated sizes in the background, and displays the **live total selected size** in the top bar.
* **Full Arabic & Unicode Support:** Built-in Arabic letter shaping, BiDi (RTL) ordering, and on-demand system font loading (Arabic and CJK fonts are loaded only when needed to keep memory usage low).
* **Interactive Selection:** Checkboxes for individual videos or entire playlists, plus quick range selection via the `Items` input (e.g., `1-5,8`).
* **Download Control:** Real-time progress bars, download speed, **Pause / Resume**, **Cancel**, and a collapsible **Events** log panel.
* **Power-User Options:**
  * Multi-connection acceleration via `aria2c`.
  * Browser cookies support (`firefox`, `chrome`, `brave`, `edge`).
  * Automatic numbering, `.txt` description saving, subfolder organization, and download archive (`.gettube_archive.txt`) to skip already-downloaded items.

---

## Installation

### Windows (Portable — Recommended)
1. Go to the [Releases](https://github.com/mastr-omar/gettube-rs/releases) page.
2. Download **`gettube-windows-portable.zip`**.
3. Extract the archive and run **`gettube.exe`**.

> Everything (`yt-dlp.exe`, `ffmpeg.exe`, and `aria2c.exe`) is bundled inside — no installation or `PATH` configuration required.

---

### Linux

#### Option 1: Prebuilt Binary
1. Ensure dependencies are installed on your system:
   ```bash
   # Arch Linux
   sudo pacman -S yt-dlp ffmpeg aria2

   # Ubuntu / Debian
   sudo apt install yt-dlp ffmpeg aria2
   ```
2. Download **`gettube-linux-x86_64.tar.gz`** from the [Releases](https://github.com/mastr-omar/gettube-rs/releases) page, extract it, and run `./gettube`.

#### Option 2: Build & Install to Applications Menu (Recommended)
Requires the Rust toolchain (`cargo`):
```bash
git clone [https://github.com/mastr-omar/gettube-rs.git](https://github.com/mastr-omar/gettube-rs.git)
cd gettube-rs
bash install.sh
```
This builds the release binary, installs it to `~/.local/bin/gettube`, and adds **GetTube** with its icon to your desktop Applications menu.

To uninstall:
```bash
bash uninstall.sh
```

---

## Building from Source

```bash
# Linux release build
cargo build --release

# Cross-compile for Windows (from Linux with mingw-w64)
rustup target add x86_64-pc-windows-gnu
CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc cargo build --release --target x86_64-pc-windows-gnu
```

---

## Related Projects

* **[gettube](https://github.com/mastr-omar/gettube):** The original Python Linux CLI downloader.
* **[gettube-gui](https://github.com/mastr-omar/gettube-gui):** The Python (PyQt6) desktop GUI edition for Linux.

---

## License

This project is licensed under the **MIT License** — see the [LICENSE](LICENSE) file for details.
