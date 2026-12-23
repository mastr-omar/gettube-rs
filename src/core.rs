use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub const VIDEO_CONTAINERS: &[&str] = &["mp4", "mkv", "webm", "auto"];
pub const AUDIO_FORMATS: &[&str] = &["mp3", "m4a", "opus", "flac", "wav"];
pub const AUDIO_BITRATES: &[&str] = &["0", "320", "256", "192", "128", "96"];
pub const ENGINES: &[&str] = &["auto", "native", "aria2c"];
pub const SPONSORBLOCK_MODES: &[&str] = &["none", "mark", "remove"];
pub const THEMES: &[&str] = &["system", "dark", "light"];
pub const CHANNEL_TYPES: &[&str] = &["playlists", "videos", "shorts", "streams", "all"];
pub const COOKIE_BROWSERS: &[&str] = &[
    "None",
    "cookies.txt",
    "firefox",
    "chrome",
    "brave",
    "edge",
    "chromium",
    "opera",
    "vivaldi",
];
pub const FILENAME_PRESETS: &[&str] = &[
    "{index} - {title}",
    "{title}",
    "{date} - {title}",
    "{uploader} - {title}",
    "{index} - {uploader} - {title}",
    "{title} [{id}]",
];

const PERMANENT_ERROR_PATTERNS: &[&str] = &[
    "video unavailable",
    "private video",
    "this video has been removed",
    "this video is no longer available",
    "account associated with this video has been terminated",
    "copyright claim",
    "members-only content",
    "join this channel to get access",
    "unsupported url",
    "is not a valid url",
    "does not exist",
    "http error 404",
    "this live event will begin",
    "premieres in",
];

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub save_dir: String,
    pub mode: String,
    pub ch_type: String,
    pub quality: String,
    pub container: String,
    pub audio_only: bool,
    pub audio_format: String,
    pub audio_bitrate: String,
    pub parallel: usize,
    pub connections: usize,
    pub engine: String,
    pub cookies_browser: String,
    pub cookies_file: String,
    pub proxy: String,
    pub speed_limit_kbps: u32,
    pub max_retries: u32,
    pub force_download: bool,
    pub number_files: bool,
    pub create_subfolders: bool,
    pub use_archive: bool,
    pub embed_cover: bool,
    pub embed_metadata: bool,
    pub embed_chapters: bool,
    pub split_chapters: bool,
    pub save_desc: bool,
    pub subtitles: bool,
    pub auto_subs: bool,
    pub embed_subs: bool,
    pub sub_langs: String,
    pub sponsorblock: String,
    pub filename_template: String,
    pub max_filename_len: usize,
    pub date_after: String,
    pub date_before: String,
    pub theme: String,
    pub settings_minimized: bool,
    pub active_settings_tab: usize,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            save_dir: default_videos_dir(),
            mode: "video".to_string(),
            ch_type: "playlists".to_string(),
            quality: "best".to_string(),
            container: "mp4".to_string(),
            audio_only: false,
            audio_format: "mp3".to_string(),
            audio_bitrate: "0".to_string(),
            parallel: 2,
            connections: 4,
            engine: "auto".to_string(),
            cookies_browser: "None".to_string(),
            cookies_file: String::new(),
            proxy: String::new(),
            speed_limit_kbps: 0,
            max_retries: 3,
            force_download: false,
            number_files: true,
            create_subfolders: true,
            use_archive: true,
            embed_cover: true,
            embed_metadata: true,
            embed_chapters: false,
            split_chapters: false,
            save_desc: false,
            subtitles: false,
            auto_subs: false,
            embed_subs: true,
            sub_langs: "en".to_string(),
            sponsorblock: "none".to_string(),
            filename_template: "{index} - {title}".to_string(),
            max_filename_len: 80,
            date_after: String::new(),
            date_before: String::new(),
            theme: "system".to_string(),
            settings_minimized: false,
            active_settings_tab: 0,
        }
    }
}

pub fn default_videos_dir() -> String {
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return PathBuf::from(home)
            .join("Videos")
            .to_string_lossy()
            .to_string();
    }
    ".".to_string()
}

/// Returns settings.json path.
/// On Windows portable builds (when `settings.json` or `yt-dlp.exe` sits beside the executable),
/// keeps config portable beside the executable; otherwise uses XDG / APPDATA config dir.
pub fn config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let portable_cfg = dir.join("settings.json");
            let portable_marker = dir.join("portable.flag");
            let bundled_ytdlp = dir.join(if cfg!(windows) {
                "yt-dlp.exe"
            } else {
                "yt-dlp"
            });
            if portable_cfg.is_file() || portable_marker.is_file() || (cfg!(windows) && bundled_ytdlp.is_file()) {
                return portable_cfg;
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            return PathBuf::from(appdata).join("gettube-rs").join("settings.json");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return PathBuf::from(xdg).join("gettube-rs").join("settings.json");
        }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return PathBuf::from(home)
            .join(".config")
            .join("gettube-rs")
            .join("settings.json");
    }
    PathBuf::from("settings.json")
}

pub fn load_settings_from(path: &Path) -> AppSettings {
    if let Ok(raw) = fs::read_to_string(path) {
        if let Ok(cfg) = serde_json::from_str::<AppSettings>(&raw) {
            return cfg;
        }
    }
    AppSettings::default()
}

pub fn save_settings_to(cfg: &AppSettings, path: &Path) -> bool {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let Ok(json) = serde_json::to_string_pretty(cfg) else {
        return false;
    };
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, json.as_bytes()).is_ok() {
        if fs::rename(&tmp, path).is_ok() {
            return true;
        }
        let _ = fs::remove_file(&tmp);
    }
    fs::write(path, json.as_bytes()).is_ok()
}

/// Resolve an external helper binary (`yt-dlp`, `ffmpeg`, `aria2c`).
/// Searches beside the running executable and in `<exe_dir>/tools/` first so
/// Windows portable builds work from any working directory or shortcut.
pub fn resolve_tool(name: &str) -> PathBuf {
    let exe_name = if cfg!(windows) && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    };

    if let Ok(cur_exe) = std::env::current_exe() {
        if let Some(dir) = cur_exe.parent() {
            for candidate in [
                dir.join(&exe_name),
                dir.join("tools").join(&exe_name),
                dir.join("bin").join(&exe_name),
            ] {
                if candidate.is_file() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from(name)
}

/// If ffmpeg lives beside the executable (portable bundle), return its parent directory
/// so we can pass `--ffmpeg-location <dir>` to yt-dlp.
pub fn bundled_ffmpeg_dir() -> Option<PathBuf> {
    let resolved = resolve_tool("ffmpeg");
    if resolved.is_file() {
        return resolved.parent().map(|p| p.to_path_buf());
    }
    None
}

// ── URL Helpers ──────────────────────────────────────────────────────────────

pub fn normalize_url(raw: &str) -> String {
    let url = raw.trim();
    if url.is_empty() {
        return String::new();
    }
    let low = url.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return url.to_string();
    }
    let known_prefixes = [
        "www.",
        "youtube.com/",
        "m.youtube.com/",
        "music.youtube.com/",
        "youtu.be/",
        "vimeo.com/",
        "tiktok.com/",
        "twitter.com/",
        "x.com/",
        "soundcloud.com/",
        "dailymotion.com/",
        "twitch.tv/",
        "facebook.com/",
        "instagram.com/",
        "reddit.com/",
        "bilibili.com/",
    ];
    if known_prefixes.iter().any(|p| low.starts_with(p)) {
        return format!("https://{url}");
    }
    url.to_string()
}

pub fn parse_batch_urls(text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let url = normalize_url(trimmed);
        let low = url.to_ascii_lowercase();
        if (low.starts_with("http://") || low.starts_with("https://")) && seen.insert(url.clone()) {
            out.push(url);
        }
    }
    out
}

pub fn is_youtube_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("youtube.com") || u.contains("youtu.be")
}

pub fn is_yt_music(url: &str) -> bool {
    url.to_ascii_lowercase().contains("music.youtube.com")
}

pub fn is_channel_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("youtube.com/@")
        || u.contains("youtube.com/channel/")
        || u.contains("youtube.com/c/")
        || u.contains("youtube.com/user/")
}

pub fn is_playlist_url(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    u.contains("list=") && u.contains("/playlist")
}

pub fn has_embedded_playlist(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    (u.contains("?list=") || u.contains("&list=")) && !u.contains("/playlist")
}

/// Strip channel tab suffixes (/videos, /shorts, /streams, /playlists, /podcasts, etc.)
/// so building `{base}/playlists` or `{base}/videos` always yields a valid channel URL.
pub fn base_channel_url(raw_url: &str) -> String {
    let norm = normalize_url(raw_url);
    let no_query = norm.split(&['?', '#'][..]).next().unwrap_or(&norm);
    let trimmed = no_query.trim_end_matches('/');
    let suffixes = [
        "/videos",
        "/shorts",
        "/streams",
        "/playlists",
        "/featured",
        "/community",
        "/podcasts",
        "/releases",
        "/live",
    ];
    let low = trimmed.to_ascii_lowercase();
    for sfx in suffixes {
        if low.ends_with(sfx) {
            return trimmed[..trimmed.len() - sfx.len()].to_string();
        }
    }
    trimmed.to_string()
}

pub fn extract_video_id(url: &str) -> String {
    if let Some(pos) = url.find("v=") {
        let rest = &url[pos + 2..];
        return rest.split(&['&', '#'][..]).next().unwrap_or("").to_string();
    }
    if let Some(pos) = url.find("youtu.be/") {
        let rest = &url[pos + 9..];
        return rest
            .split(&['?', '&', '/', '#'][..])
            .next()
            .unwrap_or("")
            .to_string();
    }
    if let Some(pos) = url.find("/shorts/") {
        let rest = &url[pos + 8..];
        return rest
            .split(&['?', '&', '/', '#'][..])
            .next()
            .unwrap_or("")
            .to_string();
    }
    if let Some(pos) = url.find("/live/") {
        let rest = &url[pos + 6..];
        return rest
            .split(&['?', '&', '/', '#'][..])
            .next()
            .unwrap_or("")
            .to_string();
    }
    String::new()
}

// ── Formatting & Sanitization ────────────────────────────────────────────────

pub fn strip_bidi_controls(input: &str) -> String {
    input
        .chars()
        .filter(|&c| {
            !matches!(
                c,
                '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
            )
        })
        .collect()
}

pub fn sanitize_name(name: &str, max_len: usize, fallback: &str) -> String {
    let mut cleaned: String = strip_bidi_controls(name)
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => ' ',
            _ => c,
        })
        .collect();
    // Collapse whitespace
    cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut trimmed = cleaned.trim().trim_end_matches('.').to_string();
    if max_len > 0 && trimmed.chars().count() > max_len {
        trimmed = trimmed
            .chars()
            .take(max_len)
            .collect::<String>()
            .trim()
            .trim_end_matches('.')
            .to_string();
    }
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    let upper = trimmed.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    if WINDOWS_RESERVED_NAMES.contains(&stem) {
        return format!("_{trimmed}");
    }
    trimmed
}

pub fn sanitize_folder_name(name: &str) -> String {
    sanitize_name(name, 80, "Downloads")
}

/// Convert our friendly filename template (`{index} - {title}`, `{date}`, `{uploader}`, `{id}`)
/// into a safe `yt-dlp` output template string while keeping Unicode/Arabic intact.
pub fn build_ytdlp_out_template(
    template: &str,
    index: usize,
    pad_width: usize,
    use_number: bool,
    max_len: usize,
    is_whole_playlist: bool,
) -> String {
    let mut tpl = template.trim().to_string();
    if tpl.is_empty() {
        tpl = "{index} - {title}".to_string();
    }
    let len_cap = max_len.clamp(20, 180);

    if !use_number {
        // Strip leading "{index} - " style prefix cleanly
        if let Some(rest) = tpl.strip_prefix("{index}") {
            let stripped = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == '.');
            tpl = if stripped.is_empty() {
                "{title}".to_string()
            } else {
                stripped.to_string()
            };
        } else {
            tpl = tpl.replace("{index}", "");
        }
    }

    let idx_token = if is_whole_playlist {
        let w = pad_width.max(2);
        format!("%(playlist_index&{{:0{w}d}}|)s")
    } else if index > 0 {
        format!("{index:0width$}", width = pad_width.max(2))
    } else {
        String::new()
    };

    let mut rendered = tpl
        .replace("{index}", &idx_token)
        .replace("{title}", &format!("%(title).{len_cap}B"))
        .replace("{uploader}", "%(uploader,channel|Unknown)s")
        .replace("{date}", "%(upload_date>%Y-%m-%d|Unknown)s")
        .replace("{id}", "%(id)s");

    // Clean accidental double spaces or dangling separators
    while rendered.contains("  ") {
        rendered = rendered.replace("  ", " ");
    }
    // Note: use yt-dlp's `.s` syntax correctly for title truncation
    rendered = rendered.replace(&format!("%(title).{len_cap}B"), &format!("%(title).{len_cap}s"));
    rendered = rendered.trim().trim_matches(|c| c == '-' || c == '.' || c == ' ').to_string();
    if rendered.is_empty() {
        format!("%(title).{len_cap}s.%(ext)s")
    } else {
        format!("{rendered}.%(ext)s")
    }
}

pub fn fmt_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "—".to_string();
    }
    let mut b = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if b < 1024.0 || unit == "TiB" {
            return format!("{b:.1} {unit}");
        }
        b /= 1024.0;
    }
    "—".to_string()
}

pub fn fmt_speed(bytes_per_sec: f64) -> String {
    if bytes_per_sec <= 0.0 || !bytes_per_sec.is_finite() {
        return "-".to_string();
    }
    let mut b = bytes_per_sec;
    for unit in ["B/s", "KiB/s", "MiB/s", "GiB/s"] {
        if b < 1024.0 || unit == "GiB/s" {
            return format!("{b:.1} {unit}");
        }
        b /= 1024.0;
    }
    "-".to_string()
}

pub fn fmt_duration(seconds: f64) -> String {
    if seconds <= 0.0 || !seconds.is_finite() {
        return "—".to_string();
    }
    let total = seconds.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn fmt_eta(seconds: f64) -> String {
    if seconds < 0.0 || !seconds.is_finite() || seconds > 99.0 * 3600.0 {
        return "—".to_string();
    }
    let total = seconds.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}h{m:02}m")
    } else if m > 0 {
        format!("{m:02}:{s:02}")
    } else {
        format!("{s}s")
    }
}

pub fn parse_timestamp(ts: &str) -> Option<f64> {
    let s = ts.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(sec) = s.parse::<f64>() {
        if sec >= 0.0 && sec.is_finite() {
            return Some(sec);
        }
    }
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    let mut nums = Vec::with_capacity(parts.len());
    for p in parts {
        let v = p.trim().parse::<f64>().ok()?;
        if v < 0.0 || !v.is_finite() {
            return None;
        }
        nums.push(v);
    }
    if nums.len() == 2 {
        Some(nums[0] * 60.0 + nums[1])
    } else {
        Some(nums[0] * 3600.0 + nums[1] * 60.0 + nums[2])
    }
}

pub fn parse_clip_range(spec: &str) -> Option<(f64, f64)> {
    let raw = spec.trim();
    if raw.is_empty() {
        return None;
    }
    let (left, right) = raw.split_once('-')?;
    let start = parse_timestamp(left)?;
    let end = parse_timestamp(right)?;
    if end > start {
        Some((start, end))
    } else {
        None
    }
}

pub fn parse_index_ranges(spec: &str) -> HashSet<usize> {
    let mut result = HashSet::new();
    for part in spec.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(start), Ok(end)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                if start <= end {
                    for n in start..=end {
                        result.insert(n);
                    }
                }
            }
        } else if let Ok(n) = p.parse::<usize>() {
            result.insert(n);
        }
    }
    result
}

pub fn format_index_ranges(indices: &[usize]) -> String {
    if indices.is_empty() {
        return String::new();
    }
    let mut nums = indices.to_vec();
    nums.sort_unstable();
    nums.dedup();
    let mut parts = Vec::new();
    let mut start = nums[0];
    let mut prev = nums[0];
    for &n in &nums[1..] {
        if n == prev + 1 {
            prev = n;
        } else {
            if start == prev {
                parts.push(start.to_string());
            } else {
                parts.push(format!("{start}-{prev}"));
            }
            start = n;
            prev = n;
        }
    }
    if start == prev {
        parts.push(start.to_string());
    } else {
        parts.push(format!("{start}-{prev}"));
    }
    parts.join(",")
}

// ── Format & Size Estimation ─────────────────────────────────────────────────

pub fn build_format_selector(quality: &str, audio_only: bool, container: &str) -> String {
    if audio_only {
        return "bestaudio/best".to_string();
    }
    let q = quality.trim().to_ascii_lowercase();
    let c = container.trim().to_ascii_lowercase();
    if q == "worst" {
        return "worstvideo+worstaudio/worst".to_string();
    }
    if q == "best" || q.is_empty() {
        return match c.as_str() {
            "mp4" => "bestvideo[ext=mp4]+bestaudio[ext=m4a]/bestvideo+bestaudio/best".to_string(),
            "webm" => "bestvideo[ext=webm]+bestaudio[ext=webm]/bestvideo+bestaudio/best".to_string(),
            _ => "bestvideo+bestaudio/best".to_string(),
        };
    }
    if q.chars().all(|ch| ch.is_ascii_digit()) {
        return match c.as_str() {
            "mp4" => format!(
                "bestvideo[height<={q}][ext=mp4]+bestaudio[ext=m4a]/bestvideo[height<={q}]+bestaudio/bestvideo[width<={q}][height>{q}]+bestaudio/best[height<={q}]/best"
            ),
            "webm" => format!(
                "bestvideo[height<={q}][ext=webm]+bestaudio[ext=webm]/bestvideo[height<={q}]+bestaudio/bestvideo[width<={q}][height>{q}]+bestaudio/best[height<={q}]/best"
            ),
            _ => format!(
                "bestvideo[height<={q}]+bestaudio/bestvideo[width<={q}][height>{q}]+bestaudio/best[height<={q}]/best"
            ),
        };
    }
    "bestvideo+bestaudio/best".to_string()
}

pub fn estimate_bytes(
    duration_sec: f64,
    quality: &str,
    audio_only: bool,
    audio_format: &str,
    audio_bitrate: &str,
) -> u64 {
    if duration_sec <= 0.0 || !duration_sec.is_finite() {
        return 0;
    }
    let kbps: f64 = if audio_only {
        match audio_format.to_ascii_lowercase().as_str() {
            "flac" => 900.0,
            "wav" => 1411.0,
            _ => {
                if let Ok(br) = audio_bitrate.parse::<f64>() {
                    if br > 0.0 {
                        br
                    } else if audio_format.eq_ignore_ascii_case("mp3") {
                        192.0
                    } else {
                        160.0
                    }
                } else {
                    192.0
                }
            }
        }
    } else {
        match quality.trim().to_ascii_lowercase().as_str() {
            "2160" => 14000.0,
            "1440" => 7500.0,
            "1080" => 3200.0,
            "720" => 1600.0,
            "480" => 900.0,
            "360" => 500.0,
            "worst" => 250.0,
            _ => 4500.0,
        }
    };
    ((kbps * 1000.0 / 8.0) * duration_sec) as u64
}

// ── Progress Parsing (yt-dlp template + native + aria2c!) ────────────────────

/// Parses progress lines from `yt-dlp` (`GETTUBE_PROG|...` or `[download]`),
/// and `aria2c` (`[#abcd12 12MiB/50MiB(24%) CN:4 DL:5.2MiB ETA:7s]`).
/// Returns `(progress 0.0..=1.0, speed_str, eta_str_opt, speed_bps_opt)`.
pub fn parse_progress_line(line: &str) -> Option<(f32, String, Option<String>, Option<f64>)> {
    if let Some(rest) = line.strip_prefix("GETTUBE_PROG|") {
        let parts: Vec<&str> = rest.split('|').collect();
        if parts.len() >= 4 {
            let dl = parts[0].trim().parse::<f64>().unwrap_or(0.0);
            let tot = parts[1]
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|&v| v > 0.0)
                .or_else(|| parts[2].trim().parse::<f64>().ok().filter(|&v| v > 0.0))
                .unwrap_or(0.0);
            let pct = if tot > 0.0 { (dl / tot) as f32 } else { 0.0 };
            let spd_bps = parts[3].trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v > 0.0);
            let spd = spd_bps.map(fmt_speed).unwrap_or_else(|| "-".to_string());
            let eta = if parts.len() >= 5 {
                parts[4].trim().parse::<f64>().ok().map(fmt_eta)
            } else {
                None
            };
            return Some((pct.clamp(0.0, 1.0), spd, eta, spd_bps));
        }
    }

    // aria2c console progress: "[#1a2b3c 15MiB/100MiB(15%) CN:4 DL:4.2MiB ETA:20s]"
    let trimmed = line.trim();
    if trimmed.starts_with("[#") && trimmed.contains("%)") {
        let pct_end = trimmed.find("%)")?;
        let pct_start = trimmed[..pct_end].rfind('(')? + 1;
        let pct = trimmed[pct_start..pct_end].trim().parse::<f32>().ok()? / 100.0;

        let mut spd_str = "-".to_string();
        let mut spd_bps = None;
        if let Some(dl_pos) = trimmed.find("DL:") {
            let after = &trimmed[dl_pos + 3..];
            let token = after.split_whitespace().next().unwrap_or("");
            if !token.is_empty() {
                spd_str = format!("{token}/s");
                spd_bps = parse_human_size_bytes(token);
            }
        }
        let eta = trimmed.find("ETA:").map(|ep| {
            let after = &trimmed[ep + 4..];
            after
                .split(|c: char| c.is_whitespace() || c == ']')
                .next()
                .unwrap_or("—")
                .to_string()
        });
        return Some((pct.clamp(0.0, 1.0), spd_str, eta, spd_bps));
    }

    // Fallback: standard yt-dlp "[download]  42.3% of ~50.00MiB at 3.21MiB/s ETA 00:08"
    if !line.contains("[download]") || !line.contains('%') {
        return None;
    }
    let pct_part = line.split('%').next()?;
    let pct_str = pct_part.split_whitespace().last()?;
    let pct = pct_str.parse::<f32>().ok()? / 100.0;

    let speed = if let Some(at_idx) = line.find(" at ") {
        let after = &line[at_idx + 4..];
        after.split_whitespace().next().unwrap_or("-").to_string()
    } else {
        "-".to_string()
    };
    let eta = line.find("ETA ").map(|idx| {
        line[idx + 4..]
            .split_whitespace()
            .next()
            .unwrap_or("—")
            .to_string()
    });
    let spd_bps = speed.strip_suffix("/s").and_then(parse_human_size_bytes);
    Some((pct.clamp(0.0, 1.0), speed, eta, spd_bps))
}

fn parse_human_size_bytes(token: &str) -> Option<f64> {
    let t = token.trim();
    let idx = t
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(t.len());
    let num = t[..idx].parse::<f64>().ok()?;
    let unit = t[idx..].trim().to_ascii_lowercase();
    let mult = match unit.as_str() {
        "b" | "" => 1.0,
        "kib" | "k" => 1024.0,
        "kb" => 1000.0,
        "mib" | "m" => 1024.0 * 1024.0,
        "mb" => 1000.0 * 1000.0,
        "gib" | "g" => 1024.0 * 1024.0 * 1024.0,
        "gb" => 1000.0 * 1000.0 * 1000.0,
        _ => return None,
    };
    Some(num * mult)
}

// ── Errors, Retries & Archive ────────────────────────────────────────────────

pub fn is_permanent_error(msg: &str) -> bool {
    let low = msg.to_ascii_lowercase();
    PERMANENT_ERROR_PATTERNS.iter().any(|pat| low.contains(pat))
}

pub fn retry_backoff_secs(attempt: u32) -> u64 {
    let exp = attempt.saturating_sub(1).min(4);
    (2u64 << exp).min(30)
}

pub fn load_archive_ids(archive_path: &Path) -> HashSet<String> {
    let mut ids = HashSet::new();
    if let Ok(content) = fs::read_to_string(archive_path) {
        for line in content.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                ids.insert(parts[1].to_string());
            } else if let Some(first) = parts.first() {
                if !first.is_empty() {
                    ids.insert((*first).to_string());
                }
            }
        }
    }
    ids
}

pub fn mark_as_archived(
    archive_path: &Path,
    extractor: &str,
    video_id: &str,
    downloaded_file: Option<&Path>,
    known: &mut HashSet<String>,
) -> bool {
    if video_id.is_empty() || known.contains(video_id) {
        return false;
    }
    if let Some(path) = downloaded_file {
        let valid = fs::metadata(path).map(|m| m.len() > 0).unwrap_or(false);
        if !valid {
            return false;
        }
    } else {
        return false;
    }
    let ext: String = extractor
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let ext = if ext.is_empty() { "youtube" } else { &ext };
    if let Some(parent) = archive_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new()
        .create(true)
        .append(true)
        .open(archive_path)
    {
        if writeln!(file, "{ext} {video_id}").is_ok() {
            known.insert(video_id.to_string());
            return true;
        }
    }
    false
}

/// Decides whether `aria2c` should be used for this item.
pub fn should_use_aria2(
    engine: &str,
    audio_only: bool,
    connections: usize,
    clip_range: &str,
    aria2_available: bool,
    target_path_is_ascii: bool,
) -> bool {
    if !aria2_available || audio_only || connections <= 1 || parse_clip_range(clip_range).is_some() {
        return false;
    }
    match engine.to_ascii_lowercase().as_str() {
        "native" => false,
        "aria2c" => true,
        _ => target_path_is_ascii,
    }
}

/// Build yt-dlp CLI arguments for downloading one item or whole playlist.
#[allow(clippy::too_many_arguments)]
pub fn build_ytdlp_download_args(
    cfg: &AppSettings,
    out_tmpl: &str,
    item_url: &str,
    is_single_video: bool,
    use_aria2: bool,
    aria2_path: Option<&Path>,
    ffmpeg_dir: Option<&Path>,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "--newline".into(),
        "--progress".into(),
        "--progress-template".into(),
        "download:GETTUBE_PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s".into(),
        "--print".into(),
        "after_move:GETTUBE_FILE|%(extractor_key)s|%(filepath)s".into(),
        "--continue".into(),
        "--ignore-errors".into(),
        "--retries".into(),
        "3".into(),
        "--fragment-retries".into(),
        "3".into(),
        "--retry-sleep".into(),
        "1".into(),
        "--socket-timeout".into(),
        "30".into(),
        "--no-mtime".into(),
    ];

    if is_single_video {
        args.push("--no-playlist".into());
    }

    #[cfg(target_os = "windows")]
    args.push("--windows-filenames".into());

    if let Some(dir) = ffmpeg_dir {
        args.push("--ffmpeg-location".into());
        args.push(dir.to_string_lossy().to_string());
    }

    if cfg.connections > 1 {
        args.push("--concurrent-fragments".into());
        args.push(cfg.connections.clamp(1, 16).to_string());
    }

    // Format / Audio
    if cfg.audio_only {
        let afmt = cfg.audio_format.to_ascii_lowercase();
        let br = if afmt == "flac" || afmt == "wav" {
            "0"
        } else {
            cfg.audio_bitrate.as_str()
        };
        args.extend([
            "-x".into(),
            "--audio-format".into(),
            afmt,
            "--audio-quality".into(),
            br.to_string(),
        ]);
    } else {
        let fmt = build_format_selector(&cfg.quality, false, &cfg.container);
        args.extend(["-f".into(), fmt]);
        let c = cfg.container.to_ascii_lowercase();
        if matches!(c.as_str(), "mp4" | "mkv" | "webm") {
            args.extend(["--merge-output-format".into(), c]);
        }
    }

    // Subtitles
    if cfg.subtitles {
        args.push("--write-subs".into());
        if cfg.auto_subs {
            args.push("--write-auto-subs".into());
        }
        let langs = cfg.sub_langs.trim();
        args.extend([
            "--sub-langs".into(),
            if langs.is_empty() {
                "en".into()
            } else {
                langs.to_string()
            },
            "--sub-format".into(),
            "srt/vtt/best".into(),
        ]);
        if cfg.embed_subs && !cfg.audio_only {
            args.push("--embed-subs".into());
        } else {
            args.extend(["--convert-subs".into(), "srt".into()]);
        }
    }

    // Metadata, Chapters, Cover
    if cfg.embed_metadata || cfg.audio_only {
        args.push("--embed-metadata".into());
    }
    if cfg.embed_chapters {
        args.push("--embed-chapters".into());
    }
    if cfg.split_chapters {
        args.push("--split-chapters".into());
    }
    let skip_cover = (cfg.audio_only && cfg.audio_format.eq_ignore_ascii_case("wav"))
        || (!cfg.audio_only && cfg.container.eq_ignore_ascii_case("webm"));
    if cfg.embed_cover && !skip_cover {
        args.push("--embed-thumbnail".into());
    }
    if cfg.save_desc {
        args.push("--write-description".into());
    }

    // SponsorBlock
    match cfg.sponsorblock.to_ascii_lowercase().as_str() {
        "mark" => {
            args.extend([
                "--sponsorblock-mark".into(),
                "sponsor,selfpromo,interaction".into(),
            ]);
        }
        "remove" => {
            args.extend([
                "--sponsorblock-remove".into(),
                "sponsor,selfpromo,interaction".into(),
            ]);
        }
        _ => {}
    }

    // Date filters
    let after: String = cfg.date_after.chars().filter(|c| c.is_ascii_digit()).collect();
    if after.len() == 8 {
        args.extend(["--dateafter".into(), after]);
    }
    let before: String = cfg.date_before.chars().filter(|c| c.is_ascii_digit()).collect();
    if before.len() == 8 {
        args.extend(["--datebefore".into(), before]);
    }

    // Proxy & Speed limit
    let proxy = cfg.proxy.trim();
    if !proxy.is_empty() {
        args.extend(["--proxy".into(), proxy.to_string()]);
    }
    if cfg.speed_limit_kbps > 0 {
        args.extend(["--limit-rate".into(), format!("{}K", cfg.speed_limit_kbps)]);
    }

    // Cookies
    if cfg.cookies_browser == "cookies.txt" {
        let path = cfg.cookies_file.trim();
        if !path.is_empty() && Path::new(path).is_file() {
            args.extend(["--cookies".into(), path.to_string()]);
        }
    } else if cfg.cookies_browser != "None" && !cfg.cookies_browser.is_empty() {
        args.extend(["--cookies-from-browser".into(), cfg.cookies_browser.clone()]);
    }

    // aria2c external downloader
    if use_aria2 {
        let dl_bin = aria2_path
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|| "aria2c".to_string());
        let conns = cfg.connections.clamp(1, 16);
        let mut a_args = format!(
            "aria2c:-c -x {conns} -s {conns} -k 1M --file-allocation=none --summary-interval=1"
        );
        if cfg.speed_limit_kbps > 0 {
            a_args.push_str(&format!(
                " --max-overall-download-limit={}K",
                cfg.speed_limit_kbps
            ));
        }
        if !proxy.is_empty() {
            a_args.push_str(&format!(" --all-proxy={proxy}"));
        }
        args.extend([
            "--downloader".into(),
            dl_bin,
            "--downloader-args".into(),
            a_args,
        ]);
    }

    args.extend(["-o".into(), out_tmpl.to_string(), item_url.to_string()]);
    args
}

/// Append clip-range flags (`--download-sections *START-END --force-keyframes-at-cuts`) before `-o`.
pub fn apply_clip_range_arg(args: &mut Vec<String>, clip_range: &str) {
    if let Some((start, end)) = parse_clip_range(clip_range) {
        let insert_at = args
            .iter()
            .position(|a| a == "-o")
            .unwrap_or(args.len());
        args.insert(insert_at, "--force-keyframes-at-cuts".into());
        args.insert(insert_at, format!("*{start:.0}-{end:.0}"));
        args.insert(insert_at, "--download-sections".into());
    }
}

// ── Unit Tests ───────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_and_batch_urls() {
        assert_eq!(
            normalize_url("www.youtube.com/watch?v=abc"),
            "https://www.youtube.com/watch?v=abc"
        );
        assert_eq!(normalize_url("youtu.be/xyz"), "https://youtu.be/xyz");
        assert_eq!(normalize_url("vimeo.com/42"), "https://vimeo.com/42");
        assert_eq!(normalize_url("   "), "");

        let parsed = parse_batch_urls(
            "# ignore\nwww.youtube.com/watch?v=1\nhttps://www.youtube.com/watch?v=1\nnot-a-url\nyoutu.be/2\n",
        );
        assert_eq!(
            parsed,
            vec![
                "https://www.youtube.com/watch?v=1",
                "https://youtu.be/2"
            ]
        );
    }

    #[test]
    fn test_channel_url_stripping() {
        assert_eq!(
            base_channel_url("https://www.youtube.com/@Demo/videos"),
            "https://www.youtube.com/@Demo"
        );
        assert_eq!(
            base_channel_url("https://www.youtube.com/@Demo/streams?view=0"),
            "https://www.youtube.com/@Demo"
        );
        assert_eq!(
            base_channel_url("https://www.youtube.com/@Demo/podcasts"),
            "https://www.youtube.com/@Demo"
        );
        assert!(has_embedded_playlist(
            "https://www.youtube.com/watch?v=a&list=PL1"
        ));
        assert!(!has_embedded_playlist(
            "https://www.youtube.com/playlist?list=PL1"
        ));
    }

    #[test]
    fn test_sanitize_arabic_and_windows_reserved() {
        assert_eq!(sanitize_name("درس عربي: 1/2\u{200F}*.", 80, "Untitled"), "درس عربي_ 1_2_");
        assert_eq!(sanitize_name("CON", 80, "Untitled"), "_CON");
        assert_eq!(sanitize_name("aux.mp4", 80, "Untitled"), "_aux.mp4");
        assert_eq!(sanitize_name("   ", 80, "Fallback"), "Fallback");
    }

    #[test]
    fn test_filename_template() {
        assert_eq!(
            build_ytdlp_out_template("{index} - {title}", 5, 3, true, 80, false),
            "005 - %(title).80s.%(ext)s"
        );
        assert_eq!(
            build_ytdlp_out_template("{index} - {title}", 5, 2, false, 60, false),
            "%(title).60s.%(ext)s"
        );
        assert!(build_ytdlp_out_template("{date} - {uploader} - {title}", 1, 2, true, 80, false)
            .contains("upload_date>%Y-%m-%d"));
    }

    #[test]
    fn test_progress_parsers() {
        let (p1, s1, eta1, _) = parse_progress_line("GETTUBE_PROG|500|1000|0|1024|12").unwrap();
        assert!((p1 - 0.5).abs() < 0.01);
        assert_eq!(s1, "1.0 KiB/s");
        assert_eq!(eta1.as_deref(), Some("12s"));

        let (p2, s2, eta2, _) =
            parse_progress_line("[#1a2b3c 15MiB/100MiB(15%) CN:4 DL:4.2MiB ETA:20s]").unwrap();
        assert!((p2 - 0.15).abs() < 0.01);
        assert_eq!(s2, "4.2MiB/s");
        assert_eq!(eta2.as_deref(), Some("20s"));

        let (p3, s3, eta3, _) =
            parse_progress_line("[download]  42.5% of ~50.00MiB at 3.21MiB/s ETA 00:08").unwrap();
        assert!((p3 - 0.425).abs() < 0.01);
        assert_eq!(s3, "3.21MiB/s");
        assert_eq!(eta3.as_deref(), Some("00:08"));
    }

    #[test]
    fn test_clip_ranges_and_index_ranges() {
        assert_eq!(parse_clip_range("00:30-02:15"), Some((30.0, 135.0)));
        assert_eq!(parse_clip_range("02:15-00:30"), None);
        assert_eq!(parse_timestamp("1:02:03"), Some(3723.0));
        assert_eq!(format_index_ranges(&[1, 2, 3, 5, 7, 8]), "1-3,5,7-8");
        assert_eq!(parse_index_ranges("1-3,5").len(), 4);
    }

    #[test]
    fn test_errors_backoff_and_formats() {
        assert!(is_permanent_error("ERROR: Private video"));
        assert!(!is_permanent_error("Connection reset by peer"));
        assert_eq!(retry_backoff_secs(1), 2);
        assert_eq!(retry_backoff_secs(2), 4);
        assert_eq!(retry_backoff_secs(3), 8);
        assert_eq!(retry_backoff_secs(10), 30);

        let mp3_128 = estimate_bytes(60.0, "best", true, "mp3", "128");
        let mp3_320 = estimate_bytes(60.0, "best", true, "mp3", "320");
        let flac = estimate_bytes(60.0, "best", true, "flac", "0");
        assert!(mp3_128 < mp3_320 && mp3_320 < flac);
    }

    #[test]
    fn test_settings_and_archive_roundtrip() {
        let dir = std::env::temp_dir().join(format!("gettube_rs_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let sp = dir.join("settings.json");
        let mut cfg = AppSettings::default();
        cfg.container = "mkv".into();
        cfg.sponsorblock = "remove".into();
        cfg.speed_limit_kbps = 2048;
        assert!(save_settings_to(&cfg, &sp));
        let loaded = load_settings_from(&sp);
        assert_eq!(loaded.container, "mkv");
        assert_eq!(loaded.sponsorblock, "remove");
        assert_eq!(loaded.speed_limit_kbps, 2048);

        let media = dir.join("sample.mp4");
        fs::write(&media, b"12345").unwrap();
        let af = dir.join(".gettube_archive.txt");
        let mut known = HashSet::new();
        assert!(mark_as_archived(&af, "Youtube", "abc", Some(&media), &mut known));
        assert!(!mark_as_archived(&af, "Youtube", "abc", Some(&media), &mut known));
        assert_eq!(fs::read_to_string(&af).unwrap().trim(), "youtube abc");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_ytdlp_args_skips_cover_for_webm_and_wav() {
        let mut cfg = AppSettings::default();
        cfg.container = "webm".into();
        cfg.embed_cover = true;
        cfg.subtitles = true;
        cfg.embed_subs = true;
        cfg.sponsorblock = "remove".into();
        cfg.speed_limit_kbps = 1500;
        let mut args = build_ytdlp_download_args(&cfg, "out.%(ext)s", "https://youtu.be/x", true, false, None, None);
        apply_clip_range_arg(&mut args, "00:10-00:30");
        assert!(!args.contains(&"--embed-thumbnail".to_string()));
        assert!(args.contains(&"--embed-subs".to_string()));
        assert!(args.contains(&"--sponsorblock-remove".to_string()));
        assert!(args.contains(&"--download-sections".to_string()));
        assert!(args.contains(&"1500K".to_string()));

        cfg.audio_only = true;
        cfg.audio_format = "wav".into();
        let wav_args = build_ytdlp_download_args(&cfg, "out.%(ext)s", "https://youtu.be/x", true, false, None, None);
        assert!(!wav_args.contains(&"--embed-thumbnail".to_string()));
        assert!(wav_args.contains(&"--convert-subs".to_string()));
    }
}
