#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use unicode_bidi::BidiInfo;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[derive(Clone)]
struct DownloadRow {
    index: usize,
    selected: bool,
    title: String,
    display_title: String,
    url: String,
    duration: f64,
    est_bytes: u64,
    est_size: String,
    progress: f32,
    speed: String,
    status: String,
}

#[derive(Clone)]
struct PlaylistGroup {
    index: usize,
    selected: bool,
    title: String,
    display_title: String,
    url: String,
    expanded: bool,
    loading: bool,
    loaded: bool,
    est_bytes: u64,
    progress: f32,
    speed: String,
    status: String,
    videos: Vec<DownloadRow>,
}

#[derive(Clone)]
enum JobTarget {
    FlatRow(usize),
    PlaylistVideo(usize, usize),
    WholePlaylist(usize),
}

#[derive(Default)]
struct LoadedScripts {
    arabic: bool,
    cjk: bool,
}

#[derive(Default)]
struct SharedState {
    status: String,
    channel_badge: String,
    display_channel_badge: String,
    logs: Vec<String>,
    rows: Vec<DownloadRow>,
    playlists: Vec<PlaylistGroup>,
    downloading: bool,
    paused: bool,
    active_child: Option<Child>,
    fonts_dirty: bool,
}

impl SharedState {
    fn total_selected_bytes(&self) -> u64 {
        if !self.playlists.is_empty() {
            self.playlists
                .iter()
                .filter(|pl| pl.loaded)
                .flat_map(|pl| pl.videos.iter())
                .filter(|v| v.selected)
                .map(|v| v.est_bytes)
                .sum()
        } else {
            self.rows
                .iter()
                .filter(|r| r.selected)
                .map(|r| r.est_bytes)
                .sum()
        }
    }
}

struct GetTubeApp {
    url: String,
    mode: String,
    ch_type: String,
    quality: String,
    save_dir: String,
    parallel: usize,
    connections: usize,
    items_range: String,
    cookies_browser: String,
    audio_only: bool,
    number_files: bool,
    save_desc: bool,
    embed_cover: bool,
    use_archive: bool,
    create_subfolders: bool,
    show_events: bool,
    fonts: egui::FontDefinitions,
    loaded_scripts: LoadedScripts,
    state: Arc<Mutex<SharedState>>,
    cancel_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    preview_gen: Arc<AtomicU64>,
}

impl GetTubeApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let fonts = init_base_fonts(&cc.egui_ctx);
        Self {
            url: String::new(),
            mode: "video".to_string(),
            ch_type: "playlists".to_string(),
            quality: "best".to_string(),
            save_dir: default_videos_dir(),
            parallel: 2,
            connections: 4,
            items_range: String::new(),
            cookies_browser: "None".to_string(),
            audio_only: false,
            number_files: true,
            save_desc: false,
            embed_cover: true,
            use_archive: true,
            create_subfolders: true,
            show_events: false,
            fonts,
            loaded_scripts: LoadedScripts::default(),
            state: Arc::new(Mutex::new(SharedState {
                status: "Ready".to_string(),
                ..Default::default()
            })),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
            preview_gen: Arc::new(AtomicU64::new(0)),
        }
    }
}

fn default_videos_dir() -> String {
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return PathBuf::from(home).join("Videos").to_string_lossy().to_string();
    }
    ".".to_string()
}

fn build_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn has_binary(name: &str) -> bool {
    build_command(name)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn open_folder(path: &str) {
    let _ = std::fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}

fn is_channel_url(url: &str) -> bool {
    let u = url.to_lowercase();
    u.contains("youtube.com/@")
        || u.contains("youtube.com/channel/")
        || u.contains("youtube.com/c/")
        || u.contains("youtube.com/user/")
}

fn is_playlist_url(url: &str) -> bool {
    let u = url.to_lowercase();
    u.contains("list=") && u.contains("/playlist")
}

fn parse_index_ranges(spec: &str) -> HashSet<usize> {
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

fn fmt_bytes(bytes: u64) -> String {
    if bytes == 0 {
        return "—".to_string();
    }
    let mut b = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if b < 1024.0 || unit == "TiB" {
            return format!("~{b:.1} {unit}");
        }
        b /= 1024.0;
    }
    "—".to_string()
}

fn estimate_bytes(duration_sec: f64, quality: &str, audio_only: bool) -> u64 {
    if duration_sec <= 0.0 {
        return 0;
    }
    let kbps: f64 = if audio_only {
        192.0
    } else {
        match quality {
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

fn parse_progress_line(line: &str) -> Option<(f32, String)> {
    // Example: [download]  45.2% of ~120.50MiB at  3.25MiB/s ETA 00:15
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
    Some((pct.clamp(0.0, 1.0), speed))
}

fn sanitize_folder_name(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn fetch_single_playlist_entries(
    pl_url: &str,
    pl_selected: bool,
    quality: &str,
    audio_only: bool,
    cookies: &str,
) -> Result<Vec<DownloadRow>, String> {
    let mut cmd = build_command("yt-dlp");
    cmd.args([
        "--flat-playlist",
        "--dump-single-json",
        "--skip-download",
        "--ignore-errors",
        "--no-warnings",
    ]);
    if cookies != "None" {
        cmd.args(["--cookies-from-browser", cookies]);
    }
    cmd.arg(pl_url);

    let out = cmd
        .output()
        .map_err(|e| format!("Could not run yt-dlp: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let json = serde_json::from_str::<serde_json::Value>(stdout.trim())
        .map_err(|_| String::from_utf8_lossy(&out.stderr).trim().to_string())?;

    let mut loaded_videos = Vec::new();
    if let Some(entries) = json["entries"].as_array() {
        for e in entries {
            if e.is_null() {
                continue;
            }
            let idx = loaded_videos.len() + 1;
            let title = e["title"].as_str().unwrap_or("Untitled").to_string();
            let display_title = format_display_text(&title);
            let id = e["id"].as_str().unwrap_or("");
            let mut item_url = e["url"]
                .as_str()
                .or(e["webpage_url"].as_str())
                .unwrap_or("")
                .to_string();
            if !item_url.starts_with("http") && !id.is_empty() {
                item_url = format!("https://www.youtube.com/watch?v={id}");
            }
            let dur = e["duration"].as_f64().unwrap_or(0.0);
            let est_bytes = estimate_bytes(dur, quality, audio_only);
            loaded_videos.push(DownloadRow {
                index: idx,
                selected: pl_selected,
                title,
                display_title,
                url: item_url,
                duration: dur,
                est_bytes,
                est_size: fmt_bytes(est_bytes),
                progress: 0.0,
                speed: "-".to_string(),
                status: "Ready".to_string(),
            });
        }
    }
    Ok(loaded_videos)
}

// ── Arabic Shaping, BiDi & On-Demand Font Loading ────────────────────────────

fn is_arabic_char(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{08A0}'..='\u{08FF}')
}

fn is_arabic_diacritic(c: char) -> bool {
    matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}')
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c,
        '\u{4E00}'..='\u{9FFF}'
            | '\u{3040}'..='\u{30FF}'
            | '\u{AC00}'..='\u{D7AF}'
    )
}

// Returns (isolated, final, initial, medial). '\0' indicates the form does not exist.
fn arabic_forms(c: char) -> Option<(char, char, char, char)> {
    match c {
        '\u{0621}' => Some(('\u{FE80}', '\0', '\0', '\0')),
        '\u{0622}' => Some(('\u{FE81}', '\u{FE82}', '\0', '\0')),
        '\u{0623}' => Some(('\u{FE83}', '\u{FE84}', '\0', '\0')),
        '\u{0624}' => Some(('\u{FE85}', '\u{FE86}', '\0', '\0')),
        '\u{0625}' => Some(('\u{FE87}', '\u{FE88}', '\0', '\0')),
        '\u{0626}' => Some(('\u{FE89}', '\u{FE8A}', '\u{FE8B}', '\u{FE8C}')),
        '\u{0627}' => Some(('\u{FE8D}', '\u{FE8E}', '\0', '\0')),
        '\u{0628}' => Some(('\u{FE8F}', '\u{FE90}', '\u{FE91}', '\u{FE92}')),
        '\u{0629}' => Some(('\u{FE93}', '\u{FE94}', '\0', '\0')),
        '\u{062A}' => Some(('\u{FE95}', '\u{FE96}', '\u{FE97}', '\u{FE98}')),
        '\u{062B}' => Some(('\u{FE99}', '\u{FE9A}', '\u{FE9B}', '\u{FE9C}')),
        '\u{062C}' => Some(('\u{FE9D}', '\u{FE9E}', '\u{FE9F}', '\u{FEA0}')),
        '\u{062D}' => Some(('\u{FEA1}', '\u{FEA2}', '\u{FEA3}', '\u{FEA4}')),
        '\u{062E}' => Some(('\u{FEA5}', '\u{FEA6}', '\u{FEA7}', '\u{FEA8}')),
        '\u{062F}' => Some(('\u{FEA9}', '\u{FEAA}', '\0', '\0')),
        '\u{0630}' => Some(('\u{FEAB}', '\u{FEAC}', '\0', '\0')),
        '\u{0631}' => Some(('\u{FEAD}', '\u{FEAE}', '\0', '\0')),
        '\u{0632}' => Some(('\u{FEAF}', '\u{FEB0}', '\0', '\0')),
        '\u{0633}' => Some(('\u{FEB1}', '\u{FEB2}', '\u{FEB3}', '\u{FEB4}')),
        '\u{0634}' => Some(('\u{FEB5}', '\u{FEB6}', '\u{FEB7}', '\u{FEB8}')),
        '\u{0635}' => Some(('\u{FEB9}', '\u{FEBA}', '\u{FEBB}', '\u{FEBC}')),
        '\u{0636}' => Some(('\u{FEBD}', '\u{FEBE}', '\u{FEBF}', '\u{FEC0}')),
        '\u{0637}' => Some(('\u{FEC1}', '\u{FEC2}', '\u{FEC3}', '\u{FEC4}')),
        '\u{0638}' => Some(('\u{FEC5}', '\u{FEC6}', '\u{FEC7}', '\u{FEC8}')),
        '\u{0639}' => Some(('\u{FEC9}', '\u{FECA}', '\u{FECB}', '\u{FECC}')),
        '\u{063A}' => Some(('\u{FECD}', '\u{FECE}', '\u{FECF}', '\u{FED0}')),
        '\u{0641}' => Some(('\u{FED1}', '\u{FED2}', '\u{FED3}', '\u{FED4}')),
        '\u{0642}' => Some(('\u{FED5}', '\u{FED6}', '\u{FED7}', '\u{FED8}')),
        '\u{0643}' => Some(('\u{FED9}', '\u{FEDA}', '\u{FEDB}', '\u{FEDC}')),
        '\u{0644}' => Some(('\u{FEDD}', '\u{FEDE}', '\u{FEDF}', '\u{FEE0}')),
        '\u{0645}' => Some(('\u{FEE1}', '\u{FEE2}', '\u{FEE3}', '\u{FEE4}')),
        '\u{0646}' => Some(('\u{FEE5}', '\u{FEE6}', '\u{FEE7}', '\u{FEE8}')),
        '\u{0647}' => Some(('\u{FEE9}', '\u{FEEA}', '\u{FEEB}', '\u{FEEC}')),
        '\u{0648}' => Some(('\u{FEED}', '\u{FEEE}', '\0', '\0')),
        '\u{0649}' => Some(('\u{FEEF}', '\u{FEF0}', '\0', '\0')),
        '\u{064A}' => Some(('\u{FEF1}', '\u{FEF2}', '\u{FEF3}', '\u{FEF4}')),
        _ => None,
    }
}

fn connects_left(c: char) -> bool {
    if c == '\u{0640}' {
        return true;
    }
    arabic_forms(c).map(|f| f.2 != '\0').unwrap_or(false)
}

fn connects_right(c: char) -> bool {
    if c == '\u{0640}' {
        return true;
    }
    arabic_forms(c).map(|f| f.1 != '\0').unwrap_or(false)
}

fn reshape_arabic(input: &str) -> String {
    let chars: Vec<char> = input.chars().filter(|&c| !is_arabic_diacritic(c)).collect();
    let len = chars.len();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;

    while i < len {
        let cur = chars[i];
        let prev_connects = i > 0 && connects_left(chars[i - 1]);

        if cur == '\u{0644}' && i + 1 < len {
            let lig = match chars[i + 1] {
                '\u{0622}' => Some(('\u{FEF5}', '\u{FEF6}')),
                '\u{0623}' => Some(('\u{FEF7}', '\u{FEF8}')),
                '\u{0625}' => Some(('\u{FEF9}', '\u{FEFA}')),
                '\u{0627}' => Some(('\u{FEFB}', '\u{FEFC}')),
                _ => None,
            };
            if let Some((iso, fin)) = lig {
                out.push(if prev_connects { fin } else { iso });
                i += 2;
                continue;
            }
        }

        if let Some((iso, fin, ini, med)) = arabic_forms(cur) {
            let next_connects = i + 1 < len && connects_right(chars[i + 1]);
            let shaped = match (prev_connects && fin != '\0', next_connects && ini != '\0') {
                (true, true) if med != '\0' => med,
                (true, _) => fin,
                (false, true) => ini,
                (false, false) => iso,
            };
            out.push(shaped);
        } else {
            out.push(cur);
        }
        i += 1;
    }
    out
}

fn format_display_text(text: &str) -> String {
    if !text.chars().any(is_arabic_char) {
        return text.to_string();
    }
    let reshaped = reshape_arabic(text);
    let bidi = BidiInfo::new(&reshaped, None);
    let mut out = String::with_capacity(reshaped.len());
    for (i, para) in bidi.paragraphs.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let line = para.range.clone();
        out.push_str(&bidi.reorder_line(para, line));
    }
    out
}

fn init_base_fonts(ctx: &egui::Context) -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    let base_candidates = [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
    ];

    for path in base_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("os_base".to_owned(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("os_base".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("os_base".to_owned());
            ctx.set_fonts(fonts.clone());
            break;
        }
    }
    fonts
}

fn ensure_fonts_for_text(
    ctx: &egui::Context,
    fonts: &mut egui::FontDefinitions,
    loaded: &mut LoadedScripts,
    text: &str,
) {
    let mut changed = false;

    if !loaded.arabic && text.chars().any(is_arabic_char) {
        let candidates = [
            "C:\\Windows\\Fonts\\arial.ttf",
            "C:\\Windows\\Fonts\\segoeui.ttf",
            "/usr/share/fonts/noto/NotoSansArabic-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ];
        for path in candidates {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert("lazy_arabic".to_owned(), egui::FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("lazy_arabic".to_owned());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push("lazy_arabic".to_owned());
                changed = true;
                break;
            }
        }
        loaded.arabic = true;
    }

    if !loaded.cjk && text.chars().any(is_cjk_char) {
        let candidates = [
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\msgothic.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        ];
        for path in candidates {
            if let Ok(bytes) = std::fs::read(path) {
                fonts
                    .font_data
                    .insert("lazy_cjk".to_owned(), egui::FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("lazy_cjk".to_owned());
                changed = true;
                break;
            }
        }
        loaded.cjk = true;
    }

    if changed {
        ctx.set_fonts(fonts.clone());
    }
}

// ── Core Application Logic ───────────────────────────────────────────────────

impl GetTubeApp {
    fn auto_detect_mode(&mut self) {
        let u = self.url.trim();
        if is_channel_url(u) {
            self.mode = "channel".to_string();
        } else if is_playlist_url(u) {
            self.mode = "playlist".to_string();
        }
    }

    fn recalc_sizes(&self) {
        let mut s = self.state.lock().unwrap();
        for row in &mut s.rows {
            let b = estimate_bytes(row.duration, &self.quality, self.audio_only);
            row.est_bytes = b;
            row.est_size = fmt_bytes(b);
        }
        for pl in &mut s.playlists {
            let mut sum = 0u64;
            for row in &mut pl.videos {
                let b = estimate_bytes(row.duration, &self.quality, self.audio_only);
                row.est_bytes = b;
                row.est_size = fmt_bytes(b);
                sum += b;
            }
            pl.est_bytes = sum;
        }
    }

    fn apply_items_range(&self) {
        let spec = self.items_range.trim();
        let selected_set = parse_index_ranges(spec);
        let mut s = self.state.lock().unwrap();
        for row in &mut s.rows {
            row.selected = spec.is_empty() || selected_set.contains(&row.index);
        }
        for pl in &mut s.playlists {
            let sel = spec.is_empty() || selected_set.contains(&pl.index);
            pl.selected = sel;
            for v in &mut pl.videos {
                v.selected = sel;
            }
        }
    }

    fn fetch_playlist_videos(&self, ctx: egui::Context, pl_idx: usize) {
        let my_gen = self.preview_gen.load(Ordering::SeqCst);
        let (pl_url, pl_selected) = {
            let mut s = self.state.lock().unwrap();
            let Some(pl) = s.playlists.get_mut(pl_idx) else {
                return;
            };
            if pl.loading || pl.loaded {
                return;
            }
            pl.loading = true;
            pl.expanded = true;
            (pl.url.clone(), pl.selected)
        };

        let quality = self.quality.clone();
        let audio_only = self.audio_only;
        let cookies = self.cookies_browser.clone();
        let state = Arc::clone(&self.state);
        let preview_gen = Arc::clone(&self.preview_gen);

        thread::spawn(move || {
            let res =
                fetch_single_playlist_entries(&pl_url, pl_selected, &quality, audio_only, &cookies);

            if preview_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }

            let mut s = state.lock().unwrap();
            match res {
                Ok(videos) => {
                    let sum: u64 = videos.iter().map(|v| v.est_bytes).sum();
                    if let Some(pl) = s.playlists.get_mut(pl_idx) {
                        pl.loading = false;
                        pl.loaded = true;
                        pl.est_bytes = sum;
                        pl.videos = videos;
                    }
                    s.fonts_dirty = true;
                }
                Err(err_msg) => {
                    if let Some(pl) = s.playlists.get_mut(pl_idx) {
                        pl.loading = false;
                        pl.loaded = true;
                    }
                    if !err_msg.is_empty() {
                        s.logs.push(format!("[Playlist Error] {err_msg}"));
                    }
                }
            }
            ctx.request_repaint();
        });
    }

    fn fetch_preview(&self, ctx: egui::Context) {
        let raw_url = self.url.trim().to_string();
        if raw_url.is_empty() {
            return;
        }
        let my_gen = self.preview_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let mode = self.mode.clone();
        let ch_type = self.ch_type.clone();
        let quality = self.quality.clone();
        let audio_only = self.audio_only;
        let cookies = self.cookies_browser.clone();
        let state = Arc::clone(&self.state);
        let preview_gen = Arc::clone(&self.preview_gen);

        {
            let mut s = state.lock().unwrap();
            s.status = "Fetching preview...".to_string();
            s.logs.push(format!("[Preview] Fetching: {raw_url}"));
        }

        thread::spawn(move || {
            let is_ch = mode == "channel" || is_channel_url(&raw_url);

            // Channel playlists view: fetch playlists first, then auto-fetch each playlist's details in background
            if is_ch && ch_type == "playlists" {
                let base = raw_url.trim_end_matches('/');
                let pl_tab_url = format!("{base}/playlists");

                let mut cmd = build_command("yt-dlp");
                cmd.args([
                    "--flat-playlist",
                    "--dump-single-json",
                    "--skip-download",
                    "--ignore-errors",
                    "--no-warnings",
                ]);
                if cookies != "None" {
                    cmd.args(["--cookies-from-browser", &cookies]);
                }
                cmd.arg(&pl_tab_url);

                let mut collected_pl: Vec<PlaylistGroup> = Vec::new();
                let mut badge = String::new();
                let mut last_err = String::new();

                match cmd.output() {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
                            if let Some(ch) =
                                json["channel"].as_str().or(json["uploader"].as_str())
                            {
                                badge = format!("Channel: {ch}");
                            }
                            if let Some(entries) = json["entries"].as_array() {
                                for e in entries {
                                    if e.is_null() {
                                        continue;
                                    }
                                    let idx = collected_pl.len() + 1;
                                    let title =
                                        e["title"].as_str().unwrap_or("Playlist").to_string();
                                    let display_title = format_display_text(&title);
                                    let id = e["id"].as_str().unwrap_or("");
                                    let mut item_url = e["url"]
                                        .as_str()
                                        .or(e["webpage_url"].as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    if !item_url.starts_with("http") && !id.is_empty() {
                                        item_url =
                                            format!("https://www.youtube.com/playlist?list={id}");
                                    }
                                    collected_pl.push(PlaylistGroup {
                                        index: idx,
                                        selected: true,
                                        title,
                                        display_title,
                                        url: item_url,
                                        expanded: false,
                                        loading: false,
                                        loaded: false,
                                        est_bytes: 0,
                                        progress: 0.0,
                                        speed: "-".to_string(),
                                        status: "Ready".to_string(),
                                        videos: Vec::new(),
                                    });
                                }
                            }
                        } else {
                            last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        }
                    }
                    Err(e) => {
                        last_err = format!("Could not run yt-dlp: {e}");
                    }
                }

                if preview_gen.load(Ordering::SeqCst) != my_gen {
                    return;
                }

                let pl_count = collected_pl.len();
                {
                    let mut s = state.lock().unwrap();
                    if pl_count > 0 {
                        s.rows.clear();
                        s.playlists = collected_pl;
                        s.display_channel_badge = format_display_text(&badge);
                        s.channel_badge = badge;
                        s.fonts_dirty = true;
                        s.status = format!("Preview ready ({pl_count} playlist(s))");
                        s.logs
                            .push(format!("[Preview] Loaded {pl_count} playlist(s)."));
                    } else {
                        s.status = "No playlists found (check Events)".to_string();
                        if !last_err.is_empty() {
                            s.logs.push(format!("[Error] {last_err}"));
                        } else {
                            s.logs
                                .push("[Info] Channel has no public playlists.".to_string());
                        }
                    }
                }
                ctx.request_repaint();

                // Background auto-fetch of video counts & estimated sizes for every playlist
                for pi in 0..pl_count {
                    if preview_gen.load(Ordering::SeqCst) != my_gen {
                        break;
                    }

                    let (pl_url, pl_selected) = {
                        let mut s = state.lock().unwrap();
                        let Some(pl) = s.playlists.get_mut(pi) else {
                            break;
                        };
                        if pl.loaded || pl.loading {
                            continue;
                        }
                        pl.loading = true;
                        (pl.url.clone(), pl.selected)
                    };
                    ctx.request_repaint();

                    let res = fetch_single_playlist_entries(
                        &pl_url,
                        pl_selected,
                        &quality,
                        audio_only,
                        &cookies,
                    );

                    if preview_gen.load(Ordering::SeqCst) != my_gen {
                        break;
                    }

                    let mut s = state.lock().unwrap();
                    match res {
                        Ok(videos) => {
                            let sum: u64 = videos.iter().map(|v| v.est_bytes).sum();
                            if let Some(pl) = s.playlists.get_mut(pi) {
                                // Respect any selection toggle made while loading
                                let current_sel = pl.selected;
                                let mut vids = videos;
                                for v in &mut vids {
                                    v.selected = current_sel;
                                }
                                pl.loading = false;
                                pl.loaded = true;
                                pl.est_bytes = sum;
                                pl.videos = vids;
                            }
                            s.fonts_dirty = true;
                        }
                        Err(err_msg) => {
                            if let Some(pl) = s.playlists.get_mut(pi) {
                                pl.loading = false;
                                pl.loaded = true;
                            }
                            if !err_msg.is_empty() {
                                s.logs.push(format!("[Playlist Error] {err_msg}"));
                            }
                        }
                    }
                    ctx.request_repaint();
                }
                return;
            }

            // Standard flat view (video, single playlist, or channel videos/shorts/all)
            let mut target_urls: Vec<String> = Vec::new();
            if is_ch {
                let base = raw_url.trim_end_matches('/').to_string();
                match ch_type.as_str() {
                    "shorts" => target_urls.push(format!("{base}/shorts")),
                    "all" => {
                        target_urls.push(format!("{base}/videos"));
                        target_urls.push(format!("{base}/shorts"));
                    }
                    _ => target_urls.push(format!("{base}/videos")),
                }
            } else {
                target_urls.push(raw_url.clone());
            }

            let mut collected: Vec<DownloadRow> = Vec::new();
            let mut badge = String::new();
            let mut last_err = String::new();

            for turl in target_urls {
                if preview_gen.load(Ordering::SeqCst) != my_gen {
                    return;
                }
                let mut cmd = build_command("yt-dlp");
                cmd.args([
                    "--flat-playlist",
                    "--dump-single-json",
                    "--skip-download",
                    "--ignore-errors",
                    "--no-warnings",
                ]);
                if mode == "video" && !is_channel_url(&turl) && !is_playlist_url(&turl) {
                    cmd.arg("--no-playlist");
                }
                if cookies != "None" {
                    cmd.args(["--cookies-from-browser", &cookies]);
                }
                cmd.arg(&turl);

                match cmd.output() {
                    Ok(out) => {
                        let stdout = String::from_utf8_lossy(&out.stdout);
                        if let Ok(json) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
                            if badge.is_empty() && is_ch {
                                if let Some(ch) =
                                    json["channel"].as_str().or(json["uploader"].as_str())
                                {
                                    badge = format!("Channel: {ch}");
                                }
                            }
                            if let Some(entries) = json["entries"].as_array() {
                                for e in entries {
                                    if e.is_null() {
                                        continue;
                                    }
                                    let idx = collected.len() + 1;
                                    let title =
                                        e["title"].as_str().unwrap_or("Untitled").to_string();
                                    let display_title = format_display_text(&title);
                                    let id = e["id"].as_str().unwrap_or("");
                                    let mut item_url = e["url"]
                                        .as_str()
                                        .or(e["webpage_url"].as_str())
                                        .unwrap_or("")
                                        .to_string();
                                    if !item_url.starts_with("http") && !id.is_empty() {
                                        item_url = format!("https://www.youtube.com/watch?v={id}");
                                    }
                                    let dur = e["duration"].as_f64().unwrap_or(0.0);
                                    let est_bytes = estimate_bytes(dur, &quality, audio_only);
                                    collected.push(DownloadRow {
                                        index: idx,
                                        selected: true,
                                        title,
                                        display_title,
                                        url: item_url,
                                        duration: dur,
                                        est_bytes,
                                        est_size: fmt_bytes(est_bytes),
                                        progress: 0.0,
                                        speed: "-".to_string(),
                                        status: "Ready".to_string(),
                                    });
                                }
                            } else {
                                let title = json["title"].as_str().unwrap_or("Video").to_string();
                                let display_title = format_display_text(&title);
                                let dur = json["duration"].as_f64().unwrap_or(0.0);
                                let exact = json["filesize"]
                                    .as_u64()
                                    .or(json["filesize_approx"].as_u64())
                                    .unwrap_or_else(|| estimate_bytes(dur, &quality, audio_only));
                                collected.push(DownloadRow {
                                    index: 1,
                                    selected: true,
                                    title,
                                    display_title,
                                    url: raw_url.clone(),
                                    duration: dur,
                                    est_bytes: exact,
                                    est_size: fmt_bytes(exact),
                                    progress: 0.0,
                                    speed: "-".to_string(),
                                    status: "Ready".to_string(),
                                });
                            }
                        } else {
                            last_err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                        }
                    }
                    Err(e) => {
                        last_err = format!("Could not run yt-dlp: {e}");
                    }
                }
            }

            if preview_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }

            let mut s = state.lock().unwrap();
            if !collected.is_empty() {
                let count = collected.len();
                s.playlists.clear();
                s.rows = collected;
                s.display_channel_badge = format_display_text(&badge);
                s.channel_badge = badge;
                s.fonts_dirty = true;
                s.status = format!("Preview ready ({count} item(s))");
                s.logs.push(format!("[Preview] Loaded {count} item(s)."));
            } else {
                s.status = "Preview failed (check Events)".to_string();
                if !last_err.is_empty() {
                    s.logs.push(format!("[Error] {last_err}"));
                } else {
                    s.logs.push("[Error] No items returned by yt-dlp.".to_string());
                }
            }
            ctx.request_repaint();
        });
    }

    fn stop_active(&self, is_pause: bool) {
        if is_pause {
            self.pause_flag.store(true, Ordering::SeqCst);
        } else {
            self.cancel_flag.store(true, Ordering::SeqCst);
        }
        let mut s = self.state.lock().unwrap();
        if let Some(ref mut child) = s.active_child {
            let _ = child.kill();
        }
        s.paused = is_pause;
        s.status = if is_pause {
            "Paused".to_string()
        } else {
            "Cancelled".to_string()
        };
    }

    fn start_download(&self, ctx: egui::Context) {
        let raw_url = self.url.trim().to_string();
        if raw_url.is_empty() {
            return;
        }

        self.cancel_flag.store(false, Ordering::SeqCst);
        self.pause_flag.store(false, Ordering::SeqCst);

        let save_dir = self.save_dir.clone();
        let quality = self.quality.clone();
        let audio_only = self.audio_only;
        let number_files = self.number_files;
        let save_desc = self.save_desc;
        let embed_cover = self.embed_cover;
        let use_archive = self.use_archive;
        let create_subfolders = self.create_subfolders;
        let connections = self.connections;
        let cookies = self.cookies_browser.clone();
        let mode = self.mode.clone();

        let state = Arc::clone(&self.state);
        let cancel_flag = Arc::clone(&self.cancel_flag);
        let pause_flag = Arc::clone(&self.pause_flag);

        let jobs_list: Vec<(JobTarget, String, String, usize)> = {
            let mut s = state.lock().unwrap();
            s.downloading = true;
            s.paused = false;
            s.status = "Downloading...".to_string();

            if !s.playlists.is_empty() {
                let mut list = Vec::new();
                for (pi, pl) in s.playlists.iter().enumerate() {
                    let pl_folder = sanitize_folder_name(&pl.title);
                    if pl.loaded {
                        for (vi, v) in pl.videos.iter().enumerate() {
                            if v.selected && v.status != "Done" {
                                list.push((
                                    JobTarget::PlaylistVideo(pi, vi),
                                    v.url.clone(),
                                    pl_folder.clone(),
                                    v.index,
                                ));
                            }
                        }
                    } else if pl.selected && pl.status != "Done" {
                        list.push((
                            JobTarget::WholePlaylist(pi),
                            pl.url.clone(),
                            pl_folder,
                            pl.index,
                        ));
                    }
                }
                list
            } else {
                if s.rows.is_empty() {
                    s.rows.push(DownloadRow {
                        index: 1,
                        selected: true,
                        title: raw_url.clone(),
                        display_title: raw_url.clone(),
                        url: raw_url.clone(),
                        duration: 0.0,
                        est_bytes: 0,
                        est_size: "—".to_string(),
                        progress: 0.0,
                        speed: "-".to_string(),
                        status: "Queued".to_string(),
                    });
                }
                s.rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.selected && r.status != "Done")
                    .map(|(i, r)| (JobTarget::FlatRow(i), r.url.clone(), String::new(), r.index))
                    .collect()
            }
        };

        thread::spawn(move || {
            let _ = std::fs::create_dir_all(&save_dir);
            let use_aria2 = connections > 1 && has_binary("aria2c");
            let mut failures = 0usize;

            let set_status = |s: &mut SharedState,
                              target: &JobTarget,
                              st: &str,
                              prog: Option<f32>,
                              spd: Option<String>| {
                match *target {
                    JobTarget::FlatRow(i) => {
                        if let Some(r) = s.rows.get_mut(i) {
                            r.status = st.to_string();
                            if let Some(p) = prog {
                                r.progress = p;
                            }
                            if let Some(sp) = spd {
                                r.speed = sp;
                            }
                        }
                    }
                    JobTarget::PlaylistVideo(pi, vi) => {
                        if let Some(v) = s.playlists.get_mut(pi).and_then(|p| p.videos.get_mut(vi))
                        {
                            v.status = st.to_string();
                            if let Some(p) = prog {
                                v.progress = p;
                            }
                            if let Some(sp) = spd {
                                v.speed = sp;
                            }
                        }
                    }
                    JobTarget::WholePlaylist(pi) => {
                        if let Some(p) = s.playlists.get_mut(pi) {
                            p.status = st.to_string();
                            if let Some(pr) = prog {
                                p.progress = pr;
                            }
                            if let Some(sp) = spd {
                                p.speed = sp;
                            }
                        }
                    }
                }
            };

            for (target, item_url, pl_folder, item_num) in jobs_list {
                if cancel_flag.load(Ordering::SeqCst) || pause_flag.load(Ordering::SeqCst) {
                    break;
                }

                {
                    let mut s = state.lock().unwrap();
                    set_status(&mut s, &target, "Downloading", None, None);
                }
                ctx.request_repaint();

                let mut cmd = build_command("yt-dlp");
                cmd.args(["--newline", "--continue", "--ignore-errors"]);
                cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

                if audio_only {
                    cmd.args(["-x", "--audio-format", "mp3", "--audio-quality", "0"]);
                } else {
                    let fmt = match quality.as_str() {
                        "best" => "bestvideo+bestaudio/best".to_string(),
                        "worst" => "worstvideo+worstaudio/worst".to_string(),
                        q => format!("bestvideo[height<={q}]+bestaudio/best[height<={q}]/best"),
                    };
                    cmd.args(["-f", &fmt, "--merge-output-format", "mp4"]);
                }

                if embed_cover {
                    cmd.arg("--embed-thumbnail");
                }
                if save_desc {
                    cmd.arg("--write-description");
                }
                if use_archive {
                    let arch = PathBuf::from(&save_dir).join(".gettube_archive.txt");
                    cmd.args(["--download-archive", &arch.to_string_lossy()]);
                }
                if cookies != "None" {
                    cmd.args(["--cookies-from-browser", &cookies]);
                }
                if use_aria2 {
                    cmd.args([
                        "--downloader",
                        "aria2c",
                        "--downloader-args",
                        &format!("aria2c:-c -x {connections} -s {connections} -k 1M"),
                    ]);
                }

                let subdir = if create_subfolders {
                    if !pl_folder.is_empty() {
                        format!("{pl_folder}/")
                    } else if mode != "video" {
                        "%(playlist_title,channel|Downloads)s/".to_string()
                    } else {
                        String::new()
                    }
                } else {
                    String::new()
                };

                let out_tmpl = match target {
                    JobTarget::WholePlaylist(_) => {
                        if number_files {
                            format!(
                                "{save_dir}/{subdir}%(playlist_index&{{:02d}} - |)s%(title)s.%(ext)s"
                            )
                        } else {
                            format!("{save_dir}/{subdir}%(title)s.%(ext)s")
                        }
                    }
                    _ => {
                        let prefix = if number_files {
                            format!("{:02} - ", item_num)
                        } else {
                            String::new()
                        };
                        format!("{save_dir}/{subdir}{prefix}%(title)s.%(ext)s")
                    }
                };
                cmd.args(["-o", &out_tmpl, &item_url]);

                match cmd.spawn() {
                    Ok(mut child) => {
                        let stdout = child.stdout.take();
                        {
                            let mut s = state.lock().unwrap();
                            s.active_child = Some(child);
                        }

                        if let Some(out) = stdout {
                            for line in BufReader::new(out).lines().flatten() {
                                if let Some((pct, spd)) = parse_progress_line(&line) {
                                    let mut s = state.lock().unwrap();
                                    set_status(
                                        &mut s,
                                        &target,
                                        "Downloading",
                                        Some(pct),
                                        Some(spd),
                                    );
                                } else {
                                    let mut s = state.lock().unwrap();
                                    s.logs.push(line);
                                }
                                ctx.request_repaint();
                            }
                        }

                        let exit_ok = {
                            let mut s = state.lock().unwrap();
                            if let Some(mut c) = s.active_child.take() {
                                c.wait().map(|st| st.success()).unwrap_or(false)
                            } else {
                                false
                            }
                        };

                        let mut s = state.lock().unwrap();
                        if pause_flag.load(Ordering::SeqCst) {
                            set_status(&mut s, &target, "Paused", None, None);
                        } else if cancel_flag.load(Ordering::SeqCst) {
                            set_status(&mut s, &target, "Cancelled", None, None);
                        } else if exit_ok {
                            set_status(&mut s, &target, "Done", Some(1.0), None);
                        } else {
                            failures += 1;
                            set_status(&mut s, &target, "Failed", None, None);
                        }
                    }
                    Err(e) => {
                        failures += 1;
                        let mut s = state.lock().unwrap();
                        s.logs.push(format!("[Error] {e}"));
                        set_status(&mut s, &target, "Failed", None, None);
                    }
                }
                ctx.request_repaint();
            }

            let mut s = state.lock().unwrap();
            s.downloading = false;
            if pause_flag.load(Ordering::SeqCst) {
                s.status = "Paused".to_string();
            } else if cancel_flag.load(Ordering::SeqCst) {
                s.status = "Cancelled".to_string();
            } else if failures == 0 {
                s.status = "Completed ✔".to_string();
            } else {
                s.status = format!("Done ({failures} failed)");
            }
            ctx.request_repaint();
        });
    }
}

// ── UI Rendering ─────────────────────────────────────────────────────────────

impl eframe::App for GetTubeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Trigger lazy font loading only when new titles arrive
        let pending_text = {
            let mut s = self.state.lock().unwrap();
            if s.fonts_dirty {
                s.fonts_dirty = false;
                let mut combined = s.channel_badge.clone();
                for r in &s.rows {
                    combined.push(' ');
                    combined.push_str(&r.title);
                }
                for pl in &s.playlists {
                    combined.push(' ');
                    combined.push_str(&pl.title);
                    for v in &pl.videos {
                        combined.push(' ');
                        combined.push_str(&v.title);
                    }
                }
                Some(combined)
            } else {
                None
            }
        };
        if let Some(text) = pending_text {
            ensure_fonts_for_text(ctx, &mut self.fonts, &mut self.loaded_scripts, &text);
        }

        let mut playlist_to_load: Option<usize> = None;

        egui::CentralPanel::default().show(ctx, |ui| {
            // Target URL section
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    egui::RichText::new(
                        "Target URL (Video, Playlist, YouTube Music, or Channel)",
                    )
                        .strong(),
                );
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 135.0).max(200.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.url)
                            .desired_width(input_w)
                            .hint_text("Paste a YouTube URL here..."),
                    );
                    if resp.changed() {
                        self.auto_detect_mode();
                    }
                    if ui.button("Paste").clicked() {
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            if let Ok(text) = cb.get_text() {
                                self.url = text.trim().to_string();
                                self.auto_detect_mode();
                                self.fetch_preview(ctx.clone());
                            }
                        }
                    }
                    if ui.button("Preview").clicked() {
                        self.auto_detect_mode();
                        self.fetch_preview(ctx.clone());
                    }
                });

                let badge = self.state.lock().unwrap().display_channel_badge.clone();
                if !badge.is_empty() {
                    ui.label(
                        egui::RichText::new(badge)
                            .strong()
                            .color(egui::Color32::from_rgb(21, 101, 192)),
                    );
                }
            });

            ui.add_space(6.0);

            // Download settings section
            let mut quality_changed = false;
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                ui.label(egui::RichText::new("Download Settings").strong());

                ui.horizontal(|ui| {
                    ui.label("Save To:");
                    let dir_w = (ui.available_width() - 185.0).max(180.0);
                    ui.add(egui::TextEdit::singleline(&mut self.save_dir).desired_width(dir_w));
                    if ui.button("Browse...").clicked() {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            self.save_dir = folder.to_string_lossy().to_string();
                        }
                    }
                    if ui.button("Open Folder").clicked() {
                        open_folder(&self.save_dir);
                    }
                });

                ui.add_space(4.0);

                egui::Grid::new("settings_grid")
                    .num_columns(8)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Mode:");
                        egui::ComboBox::from_id_salt("mode_cb")
                            .selected_text(&self.mode)
                            .show_ui(ui, |ui| {
                                for m in ["video", "playlist", "channel"] {
                                    ui.selectable_value(&mut self.mode, m.to_string(), m);
                                }
                            });

                        ui.label("Channel Type:");
                        ui.add_enabled_ui(self.mode == "channel", |ui| {
                            egui::ComboBox::from_id_salt("ch_type_cb")
                                .selected_text(&self.ch_type)
                                .show_ui(ui, |ui| {
                                    for t in ["playlists", "videos", "shorts", "all"] {
                                        ui.selectable_value(&mut self.ch_type, t.to_string(), t);
                                    }
                                });
                        });

                        ui.label("Quality:");
                        let prev_q = self.quality.clone();
                        egui::ComboBox::from_id_salt("quality_cb")
                            .selected_text(&self.quality)
                            .show_ui(ui, |ui| {
                                for q in [
                                    "best", "2160", "1440", "1080", "720", "480", "360", "worst",
                                ] {
                                    ui.selectable_value(&mut self.quality, q.to_string(), q);
                                }
                            });
                        if self.quality != prev_q {
                            quality_changed = true;
                        }

                        ui.label("Cookies:");
                        egui::ComboBox::from_id_salt("cookies_cb")
                            .selected_text(&self.cookies_browser)
                            .show_ui(ui, |ui| {
                                for c in ["None", "firefox", "chrome", "brave", "edge"] {
                                    ui.selectable_value(
                                        &mut self.cookies_browser,
                                        c.to_string(),
                                        c,
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label("Parallel:");
                        ui.add(egui::DragValue::new(&mut self.parallel).range(1..=10));

                        ui.label("Connections:");
                        ui.add(egui::DragValue::new(&mut self.connections).range(1..=16));

                        ui.label("Items:");
                        let items_resp = ui.add(
                            egui::TextEdit::singleline(&mut self.items_range)
                                .desired_width(120.0)
                                .hint_text("e.g. 1-5,8"),
                        );
                        if items_resp.changed() {
                            self.apply_items_range();
                        }

                        ui.label("");
                        ui.label("");
                        ui.end_row();
                    });

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.checkbox(&mut self.audio_only, "Audio Only (MP3)").changed() {
                        quality_changed = true;
                    }
                    ui.checkbox(&mut self.number_files, "Numbering");
                    ui.checkbox(&mut self.save_desc, "Descriptions (.txt)");
                    ui.checkbox(&mut self.embed_cover, "Embed Cover");
                    ui.checkbox(&mut self.use_archive, "Use Archive");
                    ui.checkbox(&mut self.create_subfolders, "Create Subfolders");
                });
            });

            if quality_changed {
                self.recalc_sizes();
            }

            ui.add_space(6.0);

            // Action bar with live total selected size
            let (status_text, is_dl, is_paused, total_selected_bytes) = {
                let s = self.state.lock().unwrap();
                (
                    s.status.clone(),
                    s.downloading,
                    s.paused,
                    s.total_selected_bytes(),
                )
            };

            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!is_dl, egui::Button::new("Start Download"))
                    .clicked()
                {
                    self.start_download(ctx.clone());
                }
                let pause_lbl = if is_paused && !is_dl {
                    "Resume"
                } else {
                    "Pause"
                };
                if ui
                    .add_enabled(is_dl || is_paused, egui::Button::new(pause_lbl))
                    .clicked()
                {
                    if is_dl {
                        self.stop_active(true);
                    } else {
                        self.start_download(ctx.clone());
                    }
                }
                if ui
                    .add_enabled(is_dl, egui::Button::new("Cancel"))
                    .clicked()
                {
                    self.stop_active(false);
                }
                if ui
                    .add_enabled(!is_dl, egui::Button::new("Clear List"))
                    .clicked()
                {
                    self.preview_gen.fetch_add(1, Ordering::SeqCst);
                    let mut s = self.state.lock().unwrap();
                    s.rows.clear();
                    s.playlists.clear();
                    s.channel_badge.clear();
                    s.display_channel_badge.clear();
                    s.status = "Ready".to_string();
                }

                ui.add_space(12.0);
                let status_display = if total_selected_bytes > 0 {
                    format!("{status_text} — Selected: {}", fmt_bytes(total_selected_bytes))
                } else {
                    status_text
                };
                ui.label(egui::RichText::new(status_display).strong());

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let lbl = if self.show_events {
                        "Events ▲"
                    } else {
                        "Events ▼"
                    };
                    if ui.button(lbl).clicked() {
                        self.show_events = !self.show_events;
                    }
                });
            });

            ui.add_space(6.0);

            // Downloads table (supports expandable Channel Playlists and flat Video rows)
            let table_h = if self.show_events {
                (ui.available_height() - 165.0).max(120.0)
            } else {
                (ui.available_height() - 10.0).max(120.0)
            };

            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                let title_w = (ui.available_width() - 520.0).max(200.0);

                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .max_height(table_h)
                    .show(ui, |ui| {
                        egui::Grid::new("downloads_table")
                            .num_columns(6)
                            .striped(true)
                            .min_col_width(55.0)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                ui.strong("✓ #");
                                ui.strong("Title");
                                ui.strong("Info / Size");
                                ui.strong("Progress");
                                ui.strong("Speed");
                                ui.strong("Status");
                                ui.end_row();

                                let mut s = self.state.lock().unwrap();
                                if !s.playlists.is_empty() {
                                    for (pi, pl) in s.playlists.iter_mut().enumerate() {
                                        // Parent playlist row
                                        ui.horizontal(|ui| {
                                            let arrow = if pl.expanded { "▼" } else { "▶" };
                                            if ui.small_button(arrow).clicked() {
                                                pl.expanded = !pl.expanded;
                                                if pl.expanded && !pl.loaded && !pl.loading {
                                                    playlist_to_load = Some(pi);
                                                }
                                            }
                                            if ui
                                                .checkbox(
                                                    &mut pl.selected,
                                                    format!("P{:02}", pl.index),
                                                )
                                                .changed()
                                            {
                                                let sel = pl.selected;
                                                for v in &mut pl.videos {
                                                    v.selected = sel;
                                                }
                                            }
                                        });

                                        ui.add_sized(
                                            [title_w, 20.0],
                                            egui::Label::new(
                                                egui::RichText::new(&pl.display_title).strong(),
                                            )
                                                .truncate(),
                                        );

                                        let info = if pl.loading {
                                            "Loading...".to_string()
                                        } else if pl.loaded {
                                            format!(
                                                "{} video(s) • {}",
                                                pl.videos.len(),
                                                fmt_bytes(pl.est_bytes)
                                            )
                                        } else {
                                            "Queued...".to_string()
                                        };
                                        ui.label(info);

                                        ui.add(
                                            egui::ProgressBar::new(pl.progress)
                                                .desired_width(120.0)
                                                .show_percentage(),
                                        );
                                        ui.label(&pl.speed);
                                        ui.label(&pl.status);
                                        ui.end_row();

                                        // Expanded child video rows
                                        if pl.expanded {
                                            if pl.loading {
                                                ui.label("");
                                                ui.label(
                                                    egui::RichText::new(
                                                        "   Loading playlist videos...",
                                                    )
                                                        .italics(),
                                                );
                                                ui.label("");
                                                ui.label("");
                                                ui.label("");
                                                ui.label("");
                                                ui.end_row();
                                            } else {
                                                for row in &mut pl.videos {
                                                    ui.horizontal(|ui| {
                                                        ui.add_space(18.0);
                                                        ui.checkbox(
                                                            &mut row.selected,
                                                            format!("#{:02}", row.index),
                                                        );
                                                    });
                                                    ui.add_sized(
                                                        [title_w, 20.0],
                                                        egui::Label::new(&row.display_title)
                                                            .truncate(),
                                                    );
                                                    ui.label(&row.est_size);
                                                    ui.add(
                                                        egui::ProgressBar::new(row.progress)
                                                            .desired_width(120.0)
                                                            .show_percentage(),
                                                    );
                                                    ui.label(&row.speed);
                                                    ui.label(&row.status);
                                                    ui.end_row();
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    for row in &mut s.rows {
                                        ui.checkbox(
                                            &mut row.selected,
                                            format!("#{:02}", row.index),
                                        );
                                        ui.add_sized(
                                            [title_w, 20.0],
                                            egui::Label::new(&row.display_title).truncate(),
                                        );
                                        ui.label(&row.est_size);
                                        ui.add(
                                            egui::ProgressBar::new(row.progress)
                                                .desired_width(120.0)
                                                .show_percentage(),
                                        );
                                        ui.label(&row.speed);
                                        ui.label(&row.status);
                                        ui.end_row();
                                    }
                                }
                            });
                    });
            });

            // Collapsible events panel
            if self.show_events {
                ui.add_space(4.0);
                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    let logs = self.state.lock().unwrap().logs.clone();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .max_height(135.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &logs {
                                ui.monospace(line);
                            }
                        });
                });
            }
        });

        // Spawn on-demand playlist fetch if user expanded one before background worker reached it
        if let Some(pi) = playlist_to_load {
            self.fetch_playlist_videos(ctx.clone(), pi);
        }
    }
}

fn main() -> eframe::Result<()> {
    let icon = egui::IconData {
        rgba: include_bytes!("../icon.rgba").to_vec(),
        width: 64,
        height: 64,
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1020.0, 640.0])
            .with_min_inner_size([820.0, 500.0])
            .with_resizable(true)
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    eframe::run_native(
        "gettube",
        options,
        Box::new(|cc| Ok(Box::new(GetTubeApp::new(cc)))),
    )
}
