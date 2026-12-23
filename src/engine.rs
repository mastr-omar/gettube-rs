use crate::bidi::format_display_text;
use crate::core::{
    apply_clip_range_arg, base_channel_url, build_ytdlp_download_args, build_ytdlp_out_template,
    bundled_ffmpeg_dir, estimate_bytes, extract_video_id, fmt_bytes, fmt_duration, fmt_eta,
    fmt_speed, is_channel_url, is_permanent_error, is_playlist_url, is_yt_music,
    load_archive_ids, mark_as_archived, normalize_url, parse_progress_line, resolve_tool,
    retry_backoff_secs, sanitize_folder_name, should_use_aria2, AppSettings,
};
use eframe::egui;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

const MAX_LOG_LINES: usize = 2000;

#[derive(Clone)]
pub struct DownloadRow {
    pub index: usize,
    pub selected: bool,
    pub id: String,
    pub title: String,
    pub display_title: String,
    pub url: String,
    pub duration: f64,
    pub dur_str: String,
    pub est_bytes: u64,
    pub est_size: String,
    pub progress: f32,
    pub speed: String,
    pub speed_bps: f64,
    pub eta: String,
    pub status: String,
    pub is_archived: bool,
}

#[derive(Clone)]
pub struct PlaylistGroup {
    pub index: usize,
    pub selected: bool,
    pub title: String,
    pub display_title: String,
    pub url: String,
    pub is_short: bool,
    pub expanded: bool,
    pub loading: bool,
    pub loaded: bool,
    pub est_bytes: u64,
    pub duration: f64,
    pub progress: f32,
    pub speed: String,
    pub status: String,
    pub videos: Vec<DownloadRow>,
}

#[derive(Clone)]
pub enum JobTarget {
    FlatRow(usize),
    PlaylistVideo(usize, usize),
    WholePlaylist(usize),
}

#[derive(Clone, Default)]
pub struct ToolStatus {
    pub ytdlp_ok: bool,
    pub ytdlp_ver: String,
    pub ytdlp_bundled: bool,
    pub ffmpeg_ok: bool,
    pub ffmpeg_bundled: bool,
    pub aria2_ok: bool,
    pub aria2_bundled: bool,
    pub updating_ytdlp: bool,
}

#[derive(Default)]
pub struct SharedState {
    pub status: String,
    pub channel_badge: String,
    pub display_channel_badge: String,
    pub hint_banner: String,
    pub logs: Vec<String>,
    pub rows: Vec<DownloadRow>,
    pub playlists: Vec<PlaylistGroup>,
    pub downloading: bool,
    pub paused: bool,
    pub overall_progress: f32,
    pub overall_summary: String,
    pub active_children: HashMap<usize, Child>,
    pub fonts_dirty: bool,
    pub tools: ToolStatus,
}

impl SharedState {
    pub fn push_log(&mut self, msg: impl Into<String>) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let h = (secs / 3600) % 24;
        let m = (secs / 60) % 60;
        let s = secs % 60;
        if self.logs.len() >= MAX_LOG_LINES {
            let drop_n = self.logs.len() - MAX_LOG_LINES + 1;
            self.logs.drain(0..drop_n);
        }
        self.logs.push(format!("[{h:02}:{m:02}:{s:02}] {}", msg.into()));
    }

    pub fn total_selected_bytes(&self) -> u64 {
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

    pub fn total_selected_duration(&self) -> f64 {
        if !self.playlists.is_empty() {
            self.playlists
                .iter()
                .filter(|pl| pl.loaded)
                .flat_map(|pl| pl.videos.iter())
                .filter(|v| v.selected)
                .map(|v| v.duration)
                .sum()
        } else {
            self.rows
                .iter()
                .filter(|r| r.selected)
                .map(|r| r.duration)
                .sum()
        }
    }

    pub fn selected_count(&self) -> usize {
        if !self.playlists.is_empty() {
            self.playlists
                .iter()
                .filter(|pl| pl.loaded)
                .flat_map(|pl| pl.videos.iter())
                .filter(|v| v.selected)
                .count()
        } else {
            self.rows.iter().filter(|r| r.selected).count()
        }
    }

    pub fn failed_count(&self) -> usize {
        if !self.playlists.is_empty() {
            self.playlists
                .iter()
                .map(|pl| {
                    if pl.loaded {
                        pl.videos
                            .iter()
                            .filter(|v| v.status == "Failed" || v.status == "Unavailable")
                            .count()
                    } else if pl.status == "Failed" || pl.status == "Unavailable" {
                        1
                    } else {
                        0
                    }
                })
                .sum()
        } else {
            self.rows
                .iter()
                .filter(|r| r.status == "Failed" || r.status == "Unavailable")
                .count()
        }
    }

    pub fn are_all_selected(&self) -> bool {
        if !self.playlists.is_empty() {
            self.playlists.iter().all(|pl| {
                if pl.loaded && !pl.videos.is_empty() {
                    pl.videos.iter().all(|v| v.selected)
                } else {
                    pl.selected
                }
            })
        } else if !self.rows.is_empty() {
            self.rows.iter().all(|r| r.selected)
        } else {
            false
        }
    }

    pub fn set_all_selected(&mut self, sel: bool) {
        for pl in &mut self.playlists {
            pl.selected = sel;
            for v in &mut pl.videos {
                v.selected = sel;
            }
        }
        for r in &mut self.rows {
            r.selected = sel;
        }
    }

    pub fn select_unarchived(&mut self) {
        for pl in &mut self.playlists {
            if pl.loaded && !pl.videos.is_empty() {
                for v in &mut pl.videos {
                    v.selected = !v.is_archived;
                }
                pl.selected = pl.videos.iter().all(|v| v.selected);
            }
        }
        for r in &mut self.rows {
            r.selected = !r.is_archived;
        }
    }

    pub fn invert_selection(&mut self) {
        for pl in &mut self.playlists {
            if pl.loaded && !pl.videos.is_empty() {
                for v in &mut pl.videos {
                    v.selected = !v.selected;
                }
                pl.selected = pl.videos.iter().all(|v| v.selected);
            } else {
                pl.selected = !pl.selected;
            }
        }
        for r in &mut self.rows {
            r.selected = !r.selected;
        }
    }

    pub fn refresh_archive_badges(&mut self, save_dir: &str, use_archive: bool) {
        let ids = if use_archive {
            load_archive_ids(&PathBuf::from(save_dir.trim()).join(".gettube_archive.txt"))
        } else {
            HashSet::new()
        };
        let apply_row = |r: &mut DownloadRow| {
            let is_arch = use_archive && !r.id.is_empty() && ids.contains(&r.id);
            r.is_archived = is_arch;
            if is_arch && (r.status == "Ready" || r.status == "Archived") {
                r.status = "Archived".to_string();
                r.progress = 1.0;
            } else if !is_arch && r.status == "Archived" {
                r.status = "Ready".to_string();
                r.progress = 0.0;
            }
        };
        for r in &mut self.rows {
            apply_row(r);
        }
        for pl in &mut self.playlists {
            for v in &mut pl.videos {
                apply_row(v);
            }
        }
    }
}

// ── Cross-Platform Process & Shell Helpers ───────────────────────────────────

pub fn build_command(program: &str) -> Command {
    let resolved = resolve_tool(program);
    #[allow(unused_mut)]
    let mut cmd = Command::new(resolved);
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Kill child process (and its full process tree on Windows so ffmpeg/aria2c don't linger).
pub fn kill_child_tree(child: &mut Child) {
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let pid = child.id().to_string();
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
}

pub fn open_folder(path: &str) {
    let _ = fs::create_dir_all(path);
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("explorer").arg(path).spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}

pub fn open_url(url: &str) {
    if url.trim().is_empty() {
        return;
    }
    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        let _ = Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

pub fn apply_cookies_arg(cmd: &mut Command, cookies_browser: &str, cookies_file: &str) {
    if cookies_browser == "cookies.txt" {
        let path = cookies_file.trim();
        if !path.is_empty() && Path::new(path).is_file() {
            cmd.args(["--cookies", path]);
        }
    } else if cookies_browser != "None" && !cookies_browser.is_empty() {
        cmd.args(["--cookies-from-browser", cookies_browser]);
    }
}

pub fn probe_tool_version(name: &str, flag: &str) -> (bool, String, bool) {
    let resolved = resolve_tool(name);
    let bundled = resolved.is_file();
    match build_command(name).arg(flag).output() {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout);
            let first = text.lines().next().unwrap_or("ok").trim().to_string();
            (true, first, bundled)
        }
        _ => (false, String::new(), bundled),
    }
}

pub fn probe_tools_async(state: Arc<Mutex<SharedState>>, ctx: egui::Context) {
    thread::spawn(move || {
        let (yt_ok, yt_ver, yt_b) = probe_tool_version("yt-dlp", "--version");
        let (ff_ok, _ff_ver, ff_b) = probe_tool_version("ffmpeg", "-version");
        let (ar_ok, _ar_ver, ar_b) = probe_tool_version("aria2c", "--version");

        let mut s = state.lock().unwrap();
        s.tools = ToolStatus {
            ytdlp_ok: yt_ok,
            ytdlp_ver: yt_ver.clone(),
            ytdlp_bundled: yt_b,
            ffmpeg_ok: ff_ok,
            ffmpeg_bundled: ff_b,
            aria2_ok: ar_ok,
            aria2_bundled: ar_b,
            updating_ytdlp: false,
        };
        let mode_str = |ok: bool, bundled: bool| -> &'static str {
            if !ok {
                "MISSING"
            } else if bundled {
                "bundled"
            } else {
                "system"
            }
        };
        s.push_log(format!(
            "Tools ready | yt-dlp: {} ({}) | ffmpeg: {} | aria2c: {}",
            if yt_ok { yt_ver.as_str() } else { "MISSING" },
            mode_str(yt_ok, yt_b),
            mode_str(ff_ok, ff_b),
            mode_str(ar_ok, ar_b),
        ));
        if !yt_ok {
            s.push_log("[Error] yt-dlp not found! Place yt-dlp(.exe) beside this app or install it in PATH.");
        }
        if !ff_ok {
            s.push_log("[Warn] ffmpeg not found — merging HD video, audio conversion, and metadata/subs embedding will fail.");
        }
        ctx.request_repaint();
    });
}

pub fn update_ytdlp_async(state: Arc<Mutex<SharedState>>, ctx: egui::Context) {
    {
        let mut s = state.lock().unwrap();
        if s.tools.updating_ytdlp {
            return;
        }
        s.tools.updating_ytdlp = true;
        s.push_log("[Update] Running yt-dlp -U ...");
    }
    ctx.request_repaint();

    thread::spawn(move || {
        let res = build_command("yt-dlp").arg("-U").output();
        let mut s = state.lock().unwrap();
        s.tools.updating_ytdlp = false;
        match res {
            Ok(out) => {
                let msg = format!(
                    "{}\n{}",
                    String::from_utf8_lossy(&out.stdout).trim(),
                    String::from_utf8_lossy(&out.stderr).trim()
                );
                for line in msg.lines().filter(|l| !l.trim().is_empty()) {
                    s.push_log(format!("[Update] {line}"));
                }
                if out.status.success() {
                    if let Ok(vout) = build_command("yt-dlp").arg("--version").output() {
                        s.tools.ytdlp_ver =
                            String::from_utf8_lossy(&vout.stdout).trim().to_string();
                        s.tools.ytdlp_ok = true;
                    }
                    s.status = "yt-dlp updated ✔".to_string();
                } else {
                    s.status = "yt-dlp update failed (see Events)".to_string();
                }
            }
            Err(e) => {
                s.push_log(format!("[Update Error] {e}"));
                s.status = "yt-dlp update failed".to_string();
            }
        }
        ctx.request_repaint();
    });
}

// ── Streaming Line Reader (splits on BOTH \n and \r for real-time aria2c!) ───

fn read_lines_cr_lf<R: Read, F: FnMut(String)>(reader: R, mut on_line: F) {
    let mut buf_reader = BufReader::new(reader);
    let mut cur = Vec::with_capacity(256);
    let mut chunk = [0u8; 4096];
    loop {
        match buf_reader.read(&mut chunk) {
            Ok(0) => {
                if !cur.is_empty() {
                    on_line(String::from_utf8_lossy(&cur).into_owned());
                }
                break;
            }
            Ok(n) => {
                for &b in &chunk[..n] {
                    if b == b'\n' || b == b'\r' {
                        if !cur.is_empty() {
                            on_line(String::from_utf8_lossy(&cur).into_owned());
                            cur.clear();
                        }
                    } else if cur.len() < 16_384 {
                        cur.push(b);
                    }
                }
            }
            Err(_) => break,
        }
    }
}

// ── Preview Fetching ─────────────────────────────────────────────────────────

pub fn fetch_single_playlist_entries(
    pl_url: &str,
    pl_selected: bool,
    cfg: &AppSettings,
    archived_ids: &HashSet<String>,
) -> Result<(String, Vec<DownloadRow>), String> {
    let mut cmd = build_command("yt-dlp");
    cmd.args([
        "--flat-playlist",
        "--dump-single-json",
        "--skip-download",
        "--ignore-errors",
        "--no-warnings",
    ]);
    if !cfg.proxy.trim().is_empty() {
        cmd.args(["--proxy", cfg.proxy.trim()]);
    }
    apply_cookies_arg(&mut cmd, &cfg.cookies_browser, &cfg.cookies_file);
    cmd.arg(pl_url);

    let out = cmd
        .output()
        .map_err(|e| format!("Could not run yt-dlp: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let json = serde_json::from_str::<serde_json::Value>(stdout.trim())
        .map_err(|_| String::from_utf8_lossy(&out.stderr).trim().to_string())?;

    let pl_title = json["title"].as_str().unwrap_or("Playlist").to_string();
    let host = if is_yt_music(pl_url) {
        "https://music.youtube.com"
    } else {
        "https://www.youtube.com"
    };
    let mut loaded_videos = Vec::new();
    if let Some(entries) = json["entries"].as_array() {
        for e in entries {
            if e.is_null() {
                continue;
            }
            let idx = e["playlist_index"]
                .as_u64()
                .map(|v| v as usize)
                .unwrap_or(loaded_videos.len() + 1);
            let title = e["title"].as_str().unwrap_or("Untitled").to_string();
            let display_title = format_display_text(&title);
            let id = e["id"].as_str().unwrap_or("").to_string();
            let mut item_url = e["url"]
                .as_str()
                .or(e["webpage_url"].as_str())
                .unwrap_or("")
                .to_string();
            if !item_url.starts_with("http") && !id.is_empty() {
                item_url = format!("{host}/watch?v={id}");
            }
            let final_id = if id.is_empty() {
                extract_video_id(&item_url)
            } else {
                id
            };
            let dur = e["duration"].as_f64().unwrap_or(0.0);
            let est_bytes = estimate_bytes(
                dur,
                &cfg.quality,
                cfg.audio_only,
                &cfg.audio_format,
                &cfg.audio_bitrate,
            );
            let is_archived = cfg.use_archive && !final_id.is_empty() && archived_ids.contains(&final_id);
            loaded_videos.push(DownloadRow {
                index: idx,
                selected: pl_selected,
                id: final_id,
                title,
                display_title,
                url: item_url,
                duration: dur,
                dur_str: fmt_duration(dur),
                est_bytes,
                est_size: fmt_bytes(est_bytes),
                progress: if is_archived { 1.0 } else { 0.0 },
                speed: "-".to_string(),
                speed_bps: 0.0,
                eta: String::new(),
                status: if is_archived {
                    "Archived".to_string()
                } else {
                    "Ready".to_string()
                },
                is_archived,
            });
        }
    }
    Ok((pl_title, loaded_videos))
}

pub fn fetch_playlist_videos_async(
    state: Arc<Mutex<SharedState>>,
    preview_gen: Arc<AtomicU64>,
    cfg: AppSettings,
    ctx: egui::Context,
    pl_idx: usize,
) {
    let my_gen = preview_gen.load(Ordering::SeqCst);
    let (pl_url, pl_selected) = {
        let mut s = state.lock().unwrap();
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

    thread::spawn(move || {
        let archived_ids = if cfg.use_archive {
            load_archive_ids(&PathBuf::from(cfg.save_dir.trim()).join(".gettube_archive.txt"))
        } else {
            HashSet::new()
        };
        let res = fetch_single_playlist_entries(&pl_url, pl_selected, &cfg, &archived_ids);
        if preview_gen.load(Ordering::SeqCst) != my_gen {
            return;
        }

        let mut s = state.lock().unwrap();
        match res {
            Ok((_title, videos)) => {
                let sum_b: u64 = videos.iter().map(|v| v.est_bytes).sum();
                let sum_d: f64 = videos.iter().map(|v| v.duration).sum();
                if let Some(pl) = s.playlists.get_mut(pl_idx) {
                    pl.loading = false;
                    pl.loaded = true;
                    pl.est_bytes = sum_b;
                    pl.duration = sum_d;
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
                    s.push_log(format!("[Playlist Error] {err_msg}"));
                }
            }
        }
        ctx.request_repaint();
    });
}

pub fn fetch_preview_async(
    state: Arc<Mutex<SharedState>>,
    preview_gen: Arc<AtomicU64>,
    raw_url: String,
    cfg: AppSettings,
    ctx: egui::Context,
) {
    let url = normalize_url(&raw_url);
    if url.is_empty() {
        return;
    }
    let my_gen = preview_gen.fetch_add(1, Ordering::SeqCst) + 1;

    {
        let mut s = state.lock().unwrap();
        s.status = "Fetching preview...".to_string();
        s.push_log(format!("[Preview] Fetching: {url}"));
    }

    thread::spawn(move || {
        let archived_ids = if cfg.use_archive {
            load_archive_ids(&PathBuf::from(cfg.save_dir.trim()).join(".gettube_archive.txt"))
        } else {
            HashSet::new()
        };
        let is_ch = cfg.mode == "channel" || is_channel_url(&url);
        let is_pl = !is_ch && (cfg.mode == "playlist" || is_playlist_url(&url));

        if is_pl {
            let res = fetch_single_playlist_entries(&url, true, &cfg, &archived_ids);
            if preview_gen.load(Ordering::SeqCst) != my_gen {
                return;
            }
            let mut s = state.lock().unwrap();
            match res {
                Ok((pl_title, videos)) if !videos.is_empty() => {
                    let count = videos.len();
                    let sum_b: u64 = videos.iter().map(|v| v.est_bytes).sum();
                    let sum_d: f64 = videos.iter().map(|v| v.duration).sum();
                    let arch_cnt = videos.iter().filter(|v| v.is_archived).count();
                    let display_title = format_display_text(&pl_title);
                    s.rows.clear();
                    s.playlists = vec![PlaylistGroup {
                        index: 1,
                        selected: true,
                        title: pl_title,
                        display_title,
                        url: url.clone(),
                        is_short: false,
                        expanded: true,
                        loading: false,
                        loaded: true,
                        est_bytes: sum_b,
                        duration: sum_d,
                        progress: 0.0,
                        speed: "-".to_string(),
                        status: "Ready".to_string(),
                        videos,
                    }];
                    s.channel_badge.clear();
                    s.display_channel_badge.clear();
                    s.fonts_dirty = true;
                    s.status = if arch_cnt > 0 {
                        format!("Preview ready ({count} videos, {arch_cnt} archived)")
                    } else {
                        format!("Preview ready ({count} video(s))")
                    };
                    s.push_log(format!("[Preview] Loaded playlist with {count} video(s)."));
                }
                Ok(_) => {
                    s.status = "No videos found in playlist".to_string();
                    s.push_log("[Error] Playlist returned no videos.");
                }
                Err(err_msg) => {
                    s.status = "Preview failed (check Events)".to_string();
                    s.push_log(format!("[Error] {err_msg}"));
                }
            }
            ctx.request_repaint();
            return;
        }

        // Channel mode: playlists or all creates expandable groups
        if is_ch && (cfg.ch_type == "playlists" || cfg.ch_type == "all") {
            let base = base_channel_url(&url);
            let pl_tab_url = format!("{base}/playlists");

            let mut cmd = build_command("yt-dlp");
            cmd.args([
                "--flat-playlist",
                "--dump-single-json",
                "--skip-download",
                "--ignore-errors",
                "--no-warnings",
            ]);
            if !cfg.proxy.trim().is_empty() {
                cmd.args(["--proxy", cfg.proxy.trim()]);
            }
            apply_cookies_arg(&mut cmd, &cfg.cookies_browser, &cfg.cookies_file);
            cmd.arg(&pl_tab_url);

            let mut collected_pl: Vec<PlaylistGroup> = Vec::new();
            let mut badge = String::new();
            let mut last_err = String::new();

            match cmd.output() {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    if let Ok(json) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
                        if let Some(ch) = json["channel"].as_str().or(json["uploader"].as_str()) {
                            badge = format!("Channel: {ch}");
                        }
                        if let Some(entries) = json["entries"].as_array() {
                            for e in entries {
                                if e.is_null() {
                                    continue;
                                }
                                let idx = collected_pl.len() + 1;
                                let title = e["title"].as_str().unwrap_or("Playlist").to_string();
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
                                    is_short: false,
                                    expanded: false,
                                    loading: false,
                                    loaded: false,
                                    est_bytes: 0,
                                    duration: 0.0,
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

            if cfg.ch_type == "all" {
                for (title, path, is_short) in [
                    ("General Videos", "videos", false),
                    ("Shorts", "shorts", true),
                    ("Live / Streams", "streams", false),
                ] {
                    let idx = collected_pl.len() + 1;
                    collected_pl.push(PlaylistGroup {
                        index: idx,
                        selected: true,
                        title: title.to_string(),
                        display_title: title.to_string(),
                        url: format!("{base}/{path}"),
                        is_short,
                        expanded: false,
                        loading: false,
                        loaded: false,
                        est_bytes: 0,
                        duration: 0.0,
                        progress: 0.0,
                        speed: "-".to_string(),
                        status: "Ready".to_string(),
                        videos: Vec::new(),
                    });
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
                    s.status = format!("Preview ready ({pl_count} section(s))");
                    s.push_log(format!("[Preview] Found {pl_count} channel section(s)."));
                } else {
                    s.status = "No playlists found (check Events)".to_string();
                    if !last_err.is_empty() {
                        s.push_log(format!("[Error] {last_err}"));
                    } else {
                        s.push_log("[Info] Channel has no public playlists.");
                    }
                }
            }
            ctx.request_repaint();

            // Background load sections sequentially (respecting user-clicked expand priority)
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

                let res = fetch_single_playlist_entries(&pl_url, pl_selected, &cfg, &archived_ids);
                if preview_gen.load(Ordering::SeqCst) != my_gen {
                    break;
                }

                let mut s = state.lock().unwrap();
                match res {
                    Ok((_t, mut videos)) => {
                        let sum_b: u64 = videos.iter().map(|v| v.est_bytes).sum();
                        let sum_d: f64 = videos.iter().map(|v| v.duration).sum();
                        if let Some(pl) = s.playlists.get_mut(pi) {
                            let cur_sel = pl.selected;
                            for v in &mut videos {
                                v.selected = cur_sel;
                            }
                            pl.loading = false;
                            pl.loaded = true;
                            pl.est_bytes = sum_b;
                            pl.duration = sum_d;
                            pl.videos = videos;
                        }
                        s.fonts_dirty = true;
                    }
                    Err(err_msg) => {
                        if let Some(pl) = s.playlists.get_mut(pi) {
                            pl.loading = false;
                            pl.loaded = true;
                        }
                        if !err_msg.is_empty() {
                            s.push_log(format!("[Section Error] {err_msg}"));
                        }
                    }
                }
                ctx.request_repaint();
            }
            return;
        }

        // Flat channel tab (videos / shorts / streams) or single video
        let target_url = if is_ch {
            let base = base_channel_url(&url);
            match cfg.ch_type.as_str() {
                "shorts" => format!("{base}/shorts"),
                "streams" => format!("{base}/streams"),
                _ => format!("{base}/videos"),
            }
        } else {
            url.clone()
        };

        let mut cmd = build_command("yt-dlp");
        cmd.args([
            "--flat-playlist",
            "--dump-single-json",
            "--skip-download",
            "--ignore-errors",
            "--no-warnings",
        ]);
        if cfg.mode == "video" && !is_channel_url(&target_url) && !is_playlist_url(&target_url) {
            cmd.arg("--no-playlist");
        }
        if !cfg.proxy.trim().is_empty() {
            cmd.args(["--proxy", cfg.proxy.trim()]);
        }
        apply_cookies_arg(&mut cmd, &cfg.cookies_browser, &cfg.cookies_file);
        cmd.arg(&target_url);

        let mut collected = Vec::new();
        let mut badge = String::new();
        let mut last_err = String::new();

        match cmd.output() {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if let Ok(json) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
                    if is_ch {
                        if let Some(ch) = json["channel"].as_str().or(json["uploader"].as_str()) {
                            badge = format!("Channel: {ch}");
                        }
                    }
                    if let Some(entries) = json["entries"].as_array() {
                        for e in entries {
                            if e.is_null() {
                                continue;
                            }
                            let idx = collected.len() + 1;
                            let title = e["title"].as_str().unwrap_or("Untitled").to_string();
                            let display_title = format_display_text(&title);
                            let id = e["id"].as_str().unwrap_or("").to_string();
                            let mut item_url = e["url"]
                                .as_str()
                                .or(e["webpage_url"].as_str())
                                .unwrap_or("")
                                .to_string();
                            if !item_url.starts_with("http") && !id.is_empty() {
                                item_url = format!("https://www.youtube.com/watch?v={id}");
                            }
                            let final_id = if id.is_empty() {
                                extract_video_id(&item_url)
                            } else {
                                id
                            };
                            let dur = e["duration"].as_f64().unwrap_or(0.0);
                            let est_bytes = estimate_bytes(
                                dur,
                                &cfg.quality,
                                cfg.audio_only,
                                &cfg.audio_format,
                                &cfg.audio_bitrate,
                            );
                            let is_archived = cfg.use_archive
                                && !final_id.is_empty()
                                && archived_ids.contains(&final_id);
                            collected.push(DownloadRow {
                                index: idx,
                                selected: true,
                                id: final_id,
                                title,
                                display_title,
                                url: item_url,
                                duration: dur,
                                dur_str: fmt_duration(dur),
                                est_bytes,
                                est_size: fmt_bytes(est_bytes),
                                progress: if is_archived { 1.0 } else { 0.0 },
                                speed: "-".to_string(),
                                speed_bps: 0.0,
                                eta: String::new(),
                                status: if is_archived {
                                    "Archived".to_string()
                                } else {
                                    "Ready".to_string()
                                },
                                is_archived,
                            });
                        }
                    } else {
                        let title = json["title"].as_str().unwrap_or("Video").to_string();
                        let display_title = format_display_text(&title);
                        let id = json["id"]
                            .as_str()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| extract_video_id(&url));
                        let dur = json["duration"].as_f64().unwrap_or(0.0);
                        let exact = json["filesize"]
                            .as_u64()
                            .or(json["filesize_approx"].as_u64())
                            .unwrap_or_else(|| {
                                estimate_bytes(
                                    dur,
                                    &cfg.quality,
                                    cfg.audio_only,
                                    &cfg.audio_format,
                                    &cfg.audio_bitrate,
                                )
                            });
                        let is_archived =
                            cfg.use_archive && !id.is_empty() && archived_ids.contains(&id);
                        collected.push(DownloadRow {
                            index: 1,
                            selected: true,
                            id,
                            title,
                            display_title,
                            url: url.clone(),
                            duration: dur,
                            dur_str: fmt_duration(dur),
                            est_bytes: exact,
                            est_size: fmt_bytes(exact),
                            progress: if is_archived { 1.0 } else { 0.0 },
                            speed: "-".to_string(),
                            speed_bps: 0.0,
                            eta: String::new(),
                            status: if is_archived {
                                "Archived".to_string()
                            } else {
                                "Ready".to_string()
                            },
                            is_archived,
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
            s.push_log(format!("[Preview] Loaded {count} item(s)."));
        } else {
            s.status = "Preview failed (check Events)".to_string();
            if !last_err.is_empty() {
                s.push_log(format!("[Error] {last_err}"));
            } else {
                s.push_log("[Error] No items returned by yt-dlp.");
            }
        }
        ctx.request_repaint();
    });
}

// ── Unified Download Engine ──────────────────────────────────────────────────

fn update_parent_playlist_stats(s: &mut SharedState, pi: usize) {
    if let Some(pl) = s.playlists.get_mut(pi) {
        let sel_videos: Vec<&DownloadRow> = pl.videos.iter().filter(|v| v.selected).collect();
        if sel_videos.is_empty() {
            return;
        }
        let sum_prog: f32 = sel_videos.iter().map(|v| v.progress).sum();
        pl.progress = (sum_prog / sel_videos.len() as f32).clamp(0.0, 1.0);
        let done_cnt = sel_videos
            .iter()
            .filter(|v| matches!(v.status.as_str(), "Done" | "Skipped" | "Archived"))
            .count();
        let fail_cnt = sel_videos
            .iter()
            .filter(|v| matches!(v.status.as_str(), "Failed" | "Unavailable"))
            .count();
        let dl_cnt = sel_videos
            .iter()
            .filter(|v| v.status == "Downloading" || v.status.starts_with("Retry"))
            .count();
        let total_bps: f64 = sel_videos
            .iter()
            .filter(|v| v.status == "Downloading")
            .map(|v| v.speed_bps)
            .sum();
        if dl_cnt > 0 {
            pl.status = format!("Downloading ({}/{})", done_cnt + dl_cnt, sel_videos.len());
            pl.speed = if total_bps > 0.0 {
                fmt_speed(total_bps)
            } else {
                "-".to_string()
            };
        } else if done_cnt == sel_videos.len() {
            pl.status = "Done".to_string();
            pl.speed = "-".to_string();
        } else if fail_cnt > 0 && done_cnt + fail_cnt == sel_videos.len() {
            pl.status = format!("{done_cnt}/{} ({fail_cnt} failed)", sel_videos.len());
            pl.speed = "-".to_string();
        } else {
            pl.speed = "-".to_string();
        }
    }
}

fn update_overall_stats(
    s: &mut SharedState,
    started: Instant,
    total_jobs: usize,
    done_jobs: usize,
    failed_jobs: usize,
) {
    let active_frac: f32 = if !s.playlists.is_empty() {
        s.playlists
            .iter()
            .filter(|p| p.loaded)
            .flat_map(|p| p.videos.iter())
            .filter(|v| v.status == "Downloading")
            .map(|v| v.progress)
            .sum()
    } else {
        s.rows
            .iter()
            .filter(|r| r.status == "Downloading")
            .map(|r| r.progress)
            .sum()
    };
    let live_bps: f64 = if !s.playlists.is_empty() {
        s.playlists
            .iter()
            .filter(|p| p.loaded)
            .flat_map(|p| p.videos.iter())
            .filter(|v| v.status == "Downloading")
            .map(|v| v.speed_bps)
            .sum()
    } else {
        s.rows
            .iter()
            .filter(|r| r.status == "Downloading")
            .map(|r| r.speed_bps)
            .sum()
    };

    let denom = total_jobs.max(1) as f32;
    let completed = done_jobs + failed_jobs;
    s.overall_progress = ((completed as f32 + active_frac) / denom).clamp(0.0, 1.0);

    let mut parts = vec![format!("{done_jobs}/{total_jobs}")];
    if failed_jobs > 0 {
        parts.push(format!("{failed_jobs} failed"));
    }
    if live_bps > 0.0 {
        parts.push(fmt_speed(live_bps));
    }
    let remaining = total_jobs.saturating_sub(completed);
    if completed > 0 && remaining > 0 {
        let elapsed = started.elapsed().as_secs_f64();
        let eta_s = (elapsed / completed as f64) * remaining as f64;
        parts.push(format!("ETA {}", fmt_eta(eta_s)));
    }
    s.overall_summary = parts.join(" | ");
}

fn interruptible_sleep(secs: u64, cancel: &AtomicBool, pause: &AtomicBool) -> bool {
    let ticks = secs * 10;
    for _ in 0..ticks {
        if cancel.load(Ordering::SeqCst) || pause.load(Ordering::SeqCst) {
            return false;
        }
        thread::sleep(Duration::from_millis(100));
    }
    true
}

#[allow(clippy::too_many_arguments)]
pub fn start_download_worker(
    state: Arc<Mutex<SharedState>>,
    cancel_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    cfg: AppSettings,
    raw_url: String,
    clip_range: String,
    only_failed: bool,
    ctx: egui::Context,
) {
    cancel_flag.store(false, Ordering::SeqCst);
    pause_flag.store(false, Ordering::SeqCst);

    let save_dir = crate::core::strip_bidi_controls(cfg.save_dir.trim());
    let jobs_list: Vec<(JobTarget, String, String, String, usize, usize, bool)> = {
        let mut s = state.lock().unwrap();
        s.downloading = true;
        s.paused = false;
        s.status = if only_failed {
            "Retrying failed...".to_string()
        } else {
            "Downloading...".to_string()
        };

        if cfg.cookies_browser == "cookies.txt"
            && (cfg.cookies_file.trim().is_empty()
                || !Path::new(cfg.cookies_file.trim()).is_file())
        {
            s.push_log("[Warn] cookies.txt not found or empty — continuing without cookies.");
        }

        let is_eligible = |status: &str| -> bool {
            if only_failed {
                matches!(status, "Failed" | "Unavailable" | "Cancelled")
            } else {
                !matches!(status, "Done" | "Skipped")
            }
        };

        if !s.playlists.is_empty() {
            let mut list = Vec::new();
            for (pi, pl) in s.playlists.iter().enumerate() {
                let pl_folder = sanitize_folder_name(&pl.title);
                if pl.loaded {
                    let max_idx = pl.videos.iter().map(|v| v.index).max().unwrap_or(1);
                    let pad = max_idx.to_string().len().max(2);
                    for (vi, v) in pl.videos.iter().enumerate() {
                        if (only_failed || v.selected) && is_eligible(&v.status) {
                            list.push((
                                JobTarget::PlaylistVideo(pi, vi),
                                v.url.clone(),
                                v.id.clone(),
                                pl_folder.clone(),
                                v.index,
                                pad,
                                true,
                            ));
                        }
                    }
                } else if (only_failed || pl.selected) && is_eligible(&pl.status) {
                    list.push((
                        JobTarget::WholePlaylist(pi),
                        pl.url.clone(),
                        String::new(),
                        pl_folder,
                        pl.index,
                        2,
                        false,
                    ));
                }
            }
            list
        } else {
            if s.rows.is_empty() && !raw_url.trim().is_empty() && !only_failed {
                let norm = normalize_url(&raw_url);
                s.rows.push(DownloadRow {
                    index: 1,
                    selected: true,
                    id: extract_video_id(&norm),
                    title: norm.clone(),
                    display_title: norm.clone(),
                    url: norm,
                    duration: 0.0,
                    dur_str: "—".to_string(),
                    est_bytes: 0,
                    est_size: "—".to_string(),
                    progress: 0.0,
                    speed: "-".to_string(),
                    speed_bps: 0.0,
                    eta: String::new(),
                    status: "Queued".to_string(),
                    is_archived: false,
                });
            }
            let max_idx = s.rows.iter().map(|r| r.index).max().unwrap_or(1);
            let pad = max_idx.to_string().len().max(2);
            s.rows
                .iter()
                .enumerate()
                .filter(|(_, r)| (only_failed || r.selected) && is_eligible(&r.status))
                .map(|(i, r)| {
                    let is_single = cfg.mode == "video" && !is_playlist_url(&r.url) && !is_channel_url(&r.url);
                    (
                        JobTarget::FlatRow(i),
                        r.url.clone(),
                        r.id.clone(),
                        String::new(),
                        r.index,
                        pad,
                        is_single,
                    )
                })
                .collect()
        }
    };

    if jobs_list.is_empty() {
        let mut s = state.lock().unwrap();
        s.downloading = false;
        s.status = "Nothing to download".to_string();
        ctx.request_repaint();
        return;
    }

    let total_jobs = jobs_list.len();

    thread::spawn(move || {
        let started = Instant::now();
        let base_save_path = PathBuf::from(&save_dir);
        let _ = fs::create_dir_all(&base_save_path);
        let archive_path = base_save_path.join(".gettube_archive.txt");
        let archived_ids = Arc::new(Mutex::new(if cfg.use_archive {
            load_archive_ids(&archive_path)
        } else {
            HashSet::new()
        }));

        let aria2_resolved = resolve_tool("aria2c");
        let aria2_available = cfg.connections > 1 && probe_tool_version("aria2c", "--version").0;
        let ffmpeg_dir = bundled_ffmpeg_dir();

        let done_counter = Arc::new(AtomicUsize::new(0));
        let fail_counter = Arc::new(AtomicUsize::new(0));
        let worker_count = cfg.parallel.max(1).min(total_jobs);
        let queue = Arc::new(Mutex::new(VecDeque::from(jobs_list)));

        let mut handles = Vec::with_capacity(worker_count);
        for worker_id in 0..worker_count {
            let queue = Arc::clone(&queue);
            let state = Arc::clone(&state);
            let cancel_flag = Arc::clone(&cancel_flag);
            let pause_flag = Arc::clone(&pause_flag);
            let archived_ids = Arc::clone(&archived_ids);
            let done_counter = Arc::clone(&done_counter);
            let fail_counter = Arc::clone(&fail_counter);
            let ctx = ctx.clone();
            let base_save_path = base_save_path.clone();
            let archive_path = archive_path.clone();
            let cfg = cfg.clone();
            let clip_range = clip_range.clone();
            let aria2_resolved = aria2_resolved.clone();
            let ffmpeg_dir = ffmpeg_dir.clone();

            handles.push(thread::spawn(move || {
                let set_status = |s: &mut SharedState,
                                  target: &JobTarget,
                                  st: &str,
                                  prog: Option<f32>,
                                  spd: Option<String>,
                                  spd_bps: Option<f64>,
                                  eta: Option<String>| {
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
                                if let Some(b) = spd_bps {
                                    r.speed_bps = b;
                                }
                                if let Some(e) = eta {
                                    r.eta = e;
                                }
                            }
                        }
                        JobTarget::PlaylistVideo(pi, vi) => {
                            if let Some(v) =
                                s.playlists.get_mut(pi).and_then(|p| p.videos.get_mut(vi))
                            {
                                v.status = st.to_string();
                                if let Some(p) = prog {
                                    v.progress = p;
                                }
                                if let Some(sp) = spd {
                                    v.speed = sp;
                                }
                                if let Some(b) = spd_bps {
                                    v.speed_bps = b;
                                }
                                if let Some(e) = eta {
                                    v.eta = e;
                                }
                            }
                            update_parent_playlist_stats(s, pi);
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
                    update_overall_stats(
                        s,
                        started,
                        total_jobs,
                        done_counter.load(Ordering::SeqCst),
                        fail_counter.load(Ordering::SeqCst),
                    );
                };

                loop {
                    if cancel_flag.load(Ordering::SeqCst) || pause_flag.load(Ordering::SeqCst) {
                        break;
                    }
                    let next_job = queue.lock().unwrap().pop_front();
                    let Some((target, item_url, video_id, pl_folder, item_num, pad, is_single)) =
                        next_job
                    else {
                        break;
                    };

                    let vid_id = if video_id.is_empty() {
                        extract_video_id(&item_url)
                    } else {
                        video_id
                    };

                    // Skip archived items (unless retrying explicitly failed ones)
                    if !only_failed
                        && cfg.use_archive
                        && !vid_id.is_empty()
                        && archived_ids.lock().unwrap().contains(&vid_id)
                    {
                        done_counter.fetch_add(1, Ordering::SeqCst);
                        let mut s = state.lock().unwrap();
                        set_status(
                            &mut s,
                            &target,
                            "Skipped",
                            Some(1.0),
                            Some("-".to_string()),
                            Some(0.0),
                            Some(String::new()),
                        );
                        s.push_log(format!("[Archive] Skipped already downloaded: {vid_id}"));
                        ctx.request_repaint();
                        continue;
                    }

                    {
                        let mut s = state.lock().unwrap();
                        set_status(
                            &mut s,
                            &target,
                            "Downloading",
                            Some(0.0),
                            Some("-".to_string()),
                            Some(0.0),
                            Some(String::new()),
                        );
                    }
                    ctx.request_repaint();

                    let target_dir = if cfg.create_subfolders && !pl_folder.is_empty() {
                        let p = base_save_path.join(&pl_folder);
                        let _ = fs::create_dir_all(&p);
                        p
                    } else {
                        base_save_path.clone()
                    };

                    let dir_str = target_dir.to_string_lossy();
                    let subdir =
                        if cfg.create_subfolders && pl_folder.is_empty() && !is_single {
                            "%(playlist_title,channel|Downloads)s/"
                        } else {
                            ""
                        };
                    let is_whole_pl = matches!(target, JobTarget::WholePlaylist(_));
                    let file_tmpl = build_ytdlp_out_template(
                        &cfg.filename_template,
                        item_num,
                        pad,
                        cfg.number_files,
                        cfg.max_filename_len,
                        is_whole_pl,
                    );
                    let sep = if cfg!(windows) { "\\" } else { "/" };
                    let out_tmpl = format!("{dir_str}{sep}{subdir}{file_tmpl}");

                    let use_aria2 = should_use_aria2(
                        &cfg.engine,
                        cfg.audio_only,
                        cfg.connections,
                        if is_single { &clip_range } else { "" },
                        aria2_available,
                        dir_str.is_ascii(),
                    );

                    let mut attempt: u32 = 0;
                    let mut exit_ok = false;
                    let mut permanent = false;
                    let mut final_filepath: Option<PathBuf> = None;
                    let mut final_extractor = "youtube".to_string();

                    loop {
                        if cancel_flag.load(Ordering::SeqCst) || pause_flag.load(Ordering::SeqCst) {
                            break;
                        }

                        let mut cmd = build_command("yt-dlp");
                        let mut args = build_ytdlp_download_args(
                            &cfg,
                            &out_tmpl,
                            &item_url,
                            is_single,
                            use_aria2,
                            Some(&aria2_resolved),
                            ffmpeg_dir.as_deref(),
                        );
                        if is_single && !clip_range.trim().is_empty() {
                            apply_clip_range_arg(&mut args, &clip_range);
                        }
                        cmd.args(&args).stdout(Stdio::piped()).stderr(Stdio::piped());

                        final_filepath = None;
                        let last_err_text = Arc::new(Mutex::new(String::new()));
                        let last_emit = Arc::new(Mutex::new(Instant::now() - Duration::from_secs(1)));

                        let attempt_ok = match cmd.spawn() {
                            Ok(mut child) => {
                                let stdout = child.stdout.take();
                                let stderr = child.stderr.take();
                                {
                                    let mut s = state.lock().unwrap();
                                    s.active_children.insert(worker_id, child);
                                }

                                let err_handle = stderr.map(|err_pipe| {
                                    let err_state = Arc::clone(&state);
                                    let err_ctx = ctx.clone();
                                    let last_err = Arc::clone(&last_err_text);
                                    thread::spawn(move || {
                                        read_lines_cr_lf(err_pipe, |line| {
                                            let t = line.trim();
                                            if !t.is_empty() {
                                                *last_err.lock().unwrap() = t.to_string();
                                                err_state.lock().unwrap().push_log(t.to_string());
                                                err_ctx.request_repaint();
                                            }
                                        });
                                    })
                                });

                                if let Some(out) = stdout {
                                    read_lines_cr_lf(out, |line| {
                                        if let Some(rest) = line.strip_prefix("GETTUBE_FILE|") {
                                            let mut parts = rest.splitn(2, '|');
                                            if let Some(ext) = parts.next() {
                                                let e = ext.trim();
                                                if !e.is_empty() {
                                                    final_extractor = e.to_string();
                                                }
                                            }
                                            if let Some(fp) = parts.next() {
                                                let trimmed = fp.trim();
                                                if !trimmed.is_empty() {
                                                    final_filepath = Some(PathBuf::from(trimmed));
                                                }
                                            }
                                        } else if let Some((pct, spd, eta_opt, spd_bps)) =
                                            parse_progress_line(&line)
                                        {
                                            let should_emit = {
                                                let mut le = last_emit.lock().unwrap();
                                                if pct >= 0.999
                                                    || le.elapsed() >= Duration::from_millis(90)
                                                {
                                                    *le = Instant::now();
                                                    true
                                                } else {
                                                    false
                                                }
                                            };
                                            if should_emit {
                                                let mut s = state.lock().unwrap();
                                                set_status(
                                                    &mut s,
                                                    &target,
                                                    "Downloading",
                                                    Some(pct),
                                                    Some(spd),
                                                    spd_bps,
                                                    eta_opt,
                                                );
                                                ctx.request_repaint();
                                            }
                                        } else {
                                            let t = line.trim();
                                            if !t.is_empty() {
                                                state.lock().unwrap().push_log(t.to_string());
                                                ctx.request_repaint();
                                            }
                                        }
                                    });
                                }

                                if let Some(eh) = err_handle {
                                    let _ = eh.join();
                                }

                                let mut s = state.lock().unwrap();
                                if let Some(mut c) = s.active_children.remove(&worker_id) {
                                    c.wait().map(|st| st.success()).unwrap_or(false)
                                } else {
                                    false
                                }
                            }
                            Err(e) => {
                                state.lock().unwrap().push_log(format!("[Error] {e}"));
                                false
                            }
                        };

                        if attempt_ok
                            || cancel_flag.load(Ordering::SeqCst)
                            || pause_flag.load(Ordering::SeqCst)
                        {
                            exit_ok = attempt_ok;
                            break;
                        }

                        let err_snapshot = last_err_text.lock().unwrap().clone();
                        if is_permanent_error(&err_snapshot) {
                            permanent = true;
                            state
                                .lock()
                                .unwrap()
                                .push_log(format!("[Skip] Permanent error — not retrying: {err_snapshot}"));
                            break;
                        }

                        if cfg.force_download || attempt < cfg.max_retries {
                            attempt += 1;
                            let wait_s = retry_backoff_secs(attempt);
                            {
                                let mut s = state.lock().unwrap();
                                let msg = if cfg.force_download {
                                    format!("Retry #{attempt} ({wait_s}s ∞)")
                                } else {
                                    format!("Retry #{attempt} ({wait_s}s)")
                                };
                                set_status(
                                    &mut s,
                                    &target,
                                    &msg,
                                    None,
                                    Some("-".to_string()),
                                    Some(0.0),
                                    Some(String::new()),
                                );
                                s.push_log(format!("[Retry #{attempt}] Waiting {wait_s}s before retrying..."));
                            }
                            ctx.request_repaint();
                            if !interruptible_sleep(wait_s, &cancel_flag, &pause_flag) {
                                break;
                            }
                        } else {
                            break;
                        }
                    }

                    if pause_flag.load(Ordering::SeqCst) {
                        let mut s = state.lock().unwrap();
                        set_status(
                            &mut s,
                            &target,
                            "Paused",
                            None,
                            Some("-".to_string()),
                            Some(0.0),
                            Some(String::new()),
                        );
                    } else if cancel_flag.load(Ordering::SeqCst) {
                        let mut s = state.lock().unwrap();
                        set_status(
                            &mut s,
                            &target,
                            "Cancelled",
                            None,
                            Some("-".to_string()),
                            Some(0.0),
                            Some(String::new()),
                        );
                    } else if exit_ok {
                        done_counter.fetch_add(1, Ordering::SeqCst);
                        if cfg.use_archive && !vid_id.is_empty() {
                            let mut known = archived_ids.lock().unwrap();
                            mark_as_archived(
                                &archive_path,
                                &final_extractor,
                                &vid_id,
                                final_filepath.as_deref(),
                                &mut known,
                            );
                        }
                        let mut s = state.lock().unwrap();
                        set_status(
                            &mut s,
                            &target,
                            "Done",
                            Some(1.0),
                            Some("-".to_string()),
                            Some(0.0),
                            Some(String::new()),
                        );
                    } else {
                        fail_counter.fetch_add(1, Ordering::SeqCst);
                        let label = if permanent { "Unavailable" } else { "Failed" };
                        let mut s = state.lock().unwrap();
                        set_status(
                            &mut s,
                            &target,
                            label,
                            None,
                            Some("-".to_string()),
                            Some(0.0),
                            Some(String::new()),
                        );
                    }
                    ctx.request_repaint();
                }
            }));
        }

        for h in handles {
            let _ = h.join();
        }

        let fail_count = fail_counter.load(Ordering::SeqCst);
        let done_count = done_counter.load(Ordering::SeqCst);
        let mut s = state.lock().unwrap();
        s.downloading = false;
        update_overall_stats(&mut s, started, total_jobs, done_count, fail_count);
        if pause_flag.load(Ordering::SeqCst) {
            s.status = "Paused".to_string();
        } else if cancel_flag.load(Ordering::SeqCst) {
            s.status = "Cancelled".to_string();
        } else if fail_count == 0 {
            s.status = "Completed ✔".to_string();
            s.push_log(format!("All {done_count} download(s) completed."));
        } else {
            s.status = format!("Done ({fail_count} failed)");
            s.push_log(format!("Finished with {fail_count} failed item(s). Click 'Retry Failed' to re-run."));
        }
        ctx.request_repaint();
    });
}
