#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bidi;
mod core;
mod engine;

use bidi::{ensure_fonts_for_text, format_display_text, init_base_fonts, LoadedScripts};
use core::{
    config_path, estimate_bytes, extract_video_id, fmt_bytes, fmt_duration, has_embedded_playlist,
    is_channel_url, is_playlist_url, load_settings_from, normalize_url, parse_batch_urls,
    parse_index_ranges, save_settings_to, AppSettings, AUDIO_BITRATES, AUDIO_FORMATS,
    CHANNEL_TYPES, COOKIE_BROWSERS, ENGINES, FILENAME_PRESETS, SPONSORBLOCK_MODES, THEMES,
    VIDEO_CONTAINERS,
};
use eframe::egui;
use engine::{
    fetch_playlist_videos_async, fetch_preview_async, kill_child_tree, open_folder, open_url,
    probe_tools_async, start_download_worker, update_ytdlp_async, DownloadRow, SharedState,
};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

struct GetTubeApp {
    url: String,
    clip_range: String,
    items_range: String,
    filter_text: String,
    cfg: AppSettings,
    cfg_path: PathBuf,
    show_events: bool,
    show_queue_window: bool,
    queue_urls: Vec<String>,
    queue_input: String,
    queue_selected_idx: Option<usize>,
    applied_theme: String,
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
        let cfg_path = config_path();
        let cfg = load_settings_from(&cfg_path);
        apply_theme(&cc.egui_ctx, &cfg.theme);

        let state = Arc::new(Mutex::new(SharedState {
            status: "Ready".to_string(),
            overall_summary: "Overall: —".to_string(),
            ..Default::default()
        }));
        {
            let mut s = state.lock().unwrap();
            s.push_log(format!(
                "gettube-rs v{} ready | config: {}",
                core::APP_VERSION,
                cfg_path.display()
            ));
        }
        probe_tools_async(Arc::clone(&state), cc.egui_ctx.clone());

        let applied_theme = cfg.theme.clone();
        Self {
            url: String::new(),
            clip_range: String::new(),
            items_range: String::new(),
            filter_text: String::new(),
            cfg,
            cfg_path,
            show_events: false,
            show_queue_window: false,
            queue_urls: Vec::new(),
            queue_input: String::new(),
            queue_selected_idx: None,
            applied_theme,
            fonts,
            loaded_scripts: LoadedScripts::default(),
            state,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            pause_flag: Arc::new(AtomicBool::new(false)),
            preview_gen: Arc::new(AtomicU64::new(0)),
        }
    }

    fn persist_settings(&self) {
        let _ = save_settings_to(&self.cfg, &self.cfg_path);
    }

    fn auto_detect_mode(&mut self) {
        let norm = normalize_url(&self.url);
        if norm != self.url.trim() && !norm.is_empty() && norm.starts_with("http") {
            self.url = norm.clone();
        }
        if norm.is_empty() {
            self.state.lock().unwrap().hint_banner.clear();
            return;
        }
        if is_channel_url(&norm) {
            self.cfg.mode = "channel".to_string();
            self.state.lock().unwrap().hint_banner.clear();
        } else if is_playlist_url(&norm) {
            self.cfg.mode = "playlist".to_string();
            self.state.lock().unwrap().hint_banner.clear();
        } else if has_embedded_playlist(&norm) && self.cfg.mode == "video" {
            self.state.lock().unwrap().hint_banner =
                "Hint: URL contains a playlist (list=) — switch Mode to 'playlist' to download all items."
                    .to_string();
        } else {
            self.state.lock().unwrap().hint_banner.clear();
        }
    }

    fn recalc_sizes(&self) {
        let mut s = self.state.lock().unwrap();
        for row in &mut s.rows {
            let b = estimate_bytes(
                row.duration,
                &self.cfg.quality,
                self.cfg.audio_only,
                &self.cfg.audio_format,
                &self.cfg.audio_bitrate,
            );
            row.est_bytes = b;
            row.est_size = fmt_bytes(b);
        }
        for pl in &mut s.playlists {
            let mut sum = 0u64;
            for row in &mut pl.videos {
                let b = estimate_bytes(
                    row.duration,
                    &self.cfg.quality,
                    self.cfg.audio_only,
                    &self.cfg.audio_format,
                    &self.cfg.audio_bitrate,
                );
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
        if s.playlists.len() == 1 && s.playlists[0].loaded {
            let pl = &mut s.playlists[0];
            for v in &mut pl.videos {
                v.selected = spec.is_empty() || selected_set.contains(&v.index);
            }
            pl.selected = pl.videos.iter().all(|v| v.selected);
        } else {
            for pl in &mut s.playlists {
                let sel = spec.is_empty() || selected_set.contains(&pl.index);
                pl.selected = sel;
                for v in &mut pl.videos {
                    v.selected = sel;
                }
            }
        }
    }

    fn render_queue_into_rows(&self) {
        let mut s = self.state.lock().unwrap();
        s.playlists.clear();
        s.rows.clear();
        for (i, u) in self.queue_urls.iter().enumerate() {
            s.rows.push(DownloadRow {
                index: i + 1,
                selected: true,
                id: extract_video_id(u),
                title: u.clone(),
                display_title: format_display_text(u),
                url: u.clone(),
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
        s.channel_badge.clear();
        s.display_channel_badge.clear();
        s.status = format!("Queue ready ({} URL(s))", self.queue_urls.len());
    }

    fn add_url_to_queue(&mut self, raw: &str) {
        let url = normalize_url(raw);
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return;
        }
        if !self.queue_urls.contains(&url) {
            self.queue_urls.push(url.clone());
            self.state
                .lock()
                .unwrap()
                .push_log(format!("[Queue] Added: {url}"));
        } else {
            self.state
                .lock()
                .unwrap()
                .push_log(format!("[Queue] Already queued: {url}"));
        }
    }

    fn stop_active(&self, is_pause: bool) {
        if is_pause {
            self.pause_flag.store(true, Ordering::SeqCst);
        } else {
            self.cancel_flag.store(true, Ordering::SeqCst);
        }
        let mut s = self.state.lock().unwrap();
        for child in s.active_children.values_mut() {
            kill_child_tree(child);
        }
        s.paused = is_pause;
        s.status = if is_pause {
            "Paused".to_string()
        } else {
            "Cancelled".to_string()
        };
    }

    fn trigger_preview(&mut self, ctx: &egui::Context) {
        if self.cfg.mode == "queue" {
            self.render_queue_into_rows();
            return;
        }
        self.auto_detect_mode();
        fetch_preview_async(
            Arc::clone(&self.state),
            Arc::clone(&self.preview_gen),
            self.url.clone(),
            self.cfg.clone(),
            ctx.clone(),
        );
    }

    fn trigger_download(&mut self, ctx: &egui::Context, only_failed: bool) {
        if !only_failed && self.cfg.mode == "queue" {
            if self.queue_urls.is_empty() {
                self.state
                    .lock()
                    .unwrap()
                    .push_log("[Warn] Batch Queue is empty. Add URLs first.");
                return;
            }
            if self.state.lock().unwrap().rows.is_empty() {
                self.render_queue_into_rows();
            }
        } else if !only_failed && self.url.trim().is_empty() {
            let empty_rows = self.state.lock().unwrap().rows.is_empty()
                && self.state.lock().unwrap().playlists.is_empty();
            if empty_rows {
                return;
            }
        }
        self.persist_settings();
        start_download_worker(
            Arc::clone(&self.state),
            Arc::clone(&self.cancel_flag),
            Arc::clone(&self.pause_flag),
            self.cfg.clone(),
            self.url.clone(),
            self.clip_range.clone(),
            only_failed,
            ctx.clone(),
        );
    }

    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let mut imported = 0usize;
        for f in dropped {
            if let Some(path) = f.path {
                if path.is_dir() {
                    self.cfg.save_dir = path.to_string_lossy().to_string();
                    self.state
                        .lock()
                        .unwrap()
                        .refresh_archive_badges(&self.cfg.save_dir, self.cfg.use_archive);
                } else if path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("txt"))
                    .unwrap_or(false)
                {
                    if let Ok(content) = fs::read_to_string(&path) {
                        for u in parse_batch_urls(&content) {
                            if !self.queue_urls.contains(&u) {
                                self.queue_urls.push(u);
                                imported += 1;
                            }
                        }
                    }
                }
            }
        }
        if imported > 0 {
            self.cfg.mode = "queue".to_string();
            self.render_queue_into_rows();
            self.state
                .lock()
                .unwrap()
                .push_log(format!("[Queue] Imported {imported} URL(s) from dropped file."));
        }
    }

    fn show_batch_queue_window(&mut self, ctx: &egui::Context) {
        if !self.show_queue_window {
            return;
        }
        let mut open = self.show_queue_window;
        let mut apply_to_table = false;

        egui::Window::new("Batch URL Queue")
            .open(&mut open)
            .resizable(true)
            .default_size([620.0, 420.0])
            .show(ctx, |ui| {
                ui.label("Paste URLs (one per line, # comments ignored) or import/export a .txt list:");
                ui.add_space(4.0);

                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, u) in self.queue_urls.iter().enumerate() {
                            let selected = self.queue_selected_idx == Some(i);
                            if ui
                                .selectable_label(selected, format!("{:02}  {u}", i + 1))
                                .clicked()
                            {
                                self.queue_selected_idx = Some(i);
                            }
                        }
                    });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("▲ Up").clicked() {
                        if let Some(i) = self.queue_selected_idx {
                            if i > 0 && i < self.queue_urls.len() {
                                self.queue_urls.swap(i, i - 1);
                                self.queue_selected_idx = Some(i - 1);
                            }
                        }
                    }
                    if ui.button("▼ Down").clicked() {
                        if let Some(i) = self.queue_selected_idx {
                            if i + 1 < self.queue_urls.len() {
                                self.queue_urls.swap(i, i + 1);
                                self.queue_selected_idx = Some(i + 1);
                            }
                        }
                    }
                    if ui.button("Remove Selected").clicked() {
                        if let Some(i) = self.queue_selected_idx {
                            if i < self.queue_urls.len() {
                                self.queue_urls.remove(i);
                                self.queue_selected_idx = None;
                            }
                        }
                    }
                    if ui.button("Clear Queue").clicked() {
                        self.queue_urls.clear();
                        self.queue_selected_idx = None;
                    }
                    if ui.button("Import .txt").clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .add_filter("URL List", &["txt"])
                            .pick_file()
                        {
                            if let Ok(content) = fs::read_to_string(&file) {
                                for u in parse_batch_urls(&content) {
                                    if !self.queue_urls.contains(&u) {
                                        self.queue_urls.push(u);
                                    }
                                }
                            }
                        }
                    }
                    if ui.button("Export .txt").clicked() {
                        if let Some(file) = rfd::FileDialog::new()
                            .set_file_name("gettube_queue.txt")
                            .add_filter("URL List", &["txt"])
                            .save_file()
                        {
                            let mut data = self.queue_urls.join("\n");
                            if !data.is_empty() {
                                data.push('\n');
                            }
                            let _ = fs::write(file, data);
                        }
                    }
                });

                ui.add_space(6.0);
                ui.add(
                    egui::TextEdit::multiline(&mut self.queue_input)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text("https://www.youtube.com/watch?v=...\nhttps://www.youtube.com/playlist?list=..."),
                );

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Add Lines").clicked() {
                        for u in parse_batch_urls(&self.queue_input) {
                            if !self.queue_urls.contains(&u) {
                                self.queue_urls.push(u);
                            }
                        }
                        self.queue_input.clear();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Load Into Table").clicked() {
                            for u in parse_batch_urls(&self.queue_input) {
                                if !self.queue_urls.contains(&u) {
                                    self.queue_urls.push(u);
                                }
                            }
                            self.queue_input.clear();
                            apply_to_table = true;
                        }
                    });
                });
            });

        self.show_queue_window = open;
        if apply_to_table {
            self.show_queue_window = false;
            self.cfg.mode = "queue".to_string();
            self.render_queue_into_rows();
        }
    }
}

fn apply_theme(ctx: &egui::Context, theme: &str) {
    match theme {
        "dark" => ctx.set_visuals(egui::Visuals::dark()),
        "light" => ctx.set_visuals(egui::Visuals::light()),
        _ => ctx.set_visuals(egui::Visuals::default()),
    }
}

fn status_color(ctx: &egui::Context, status: &str) -> egui::Color32 {
    let dark = ctx.style().visuals.dark_mode;
    if status == "Done" || status == "Skipped" || status.starts_with("Completed") {
        if dark {
            egui::Color32::from_rgb(74, 222, 128)
        } else {
            egui::Color32::from_rgb(21, 128, 61)
        }
    } else if status == "Failed" || status == "Unavailable" || status == "Cancelled" || status.contains("failed)") {
        if dark {
            egui::Color32::from_rgb(248, 113, 113)
        } else {
            egui::Color32::from_rgb(220, 38, 38)
        }
    } else if status == "Paused" || status.starts_with("Retry") {
        if dark {
            egui::Color32::from_rgb(250, 204, 21)
        } else {
            egui::Color32::from_rgb(180, 83, 9)
        }
    } else if status == "Archived" {
        if dark {
            egui::Color32::from_rgb(148, 163, 184)
        } else {
            egui::Color32::from_rgb(100, 116, 139)
        }
    } else if status == "Downloading" {
        if dark {
            egui::Color32::from_rgb(96, 165, 250)
        } else {
            egui::Color32::from_rgb(29, 78, 216)
        }
    } else {
        ctx.style().visuals.text_color()
    }
}

fn text_context_menu(resp: &egui::Response, text: &mut String) -> bool {
    let mut modified = false;
    resp.context_menu(|ui| {
        if ui.button("Paste").clicked() {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(clip) = cb.get_text() {
                    *text = clip.trim().to_string();
                    modified = true;
                }
            }
            ui.close_menu();
        }
        if ui
            .add_enabled(!text.is_empty(), egui::Button::new("Copy"))
            .clicked()
        {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_text(text.clone());
            }
            ui.close_menu();
        }
        if ui
            .add_enabled(!text.is_empty(), egui::Button::new("Cut"))
            .clicked()
        {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_text(text.clone());
            }
            text.clear();
            modified = true;
            ui.close_menu();
        }
        ui.separator();
        if ui
            .add_enabled(!text.is_empty(), egui::Button::new("Clear"))
            .clicked()
        {
            text.clear();
            modified = true;
            ui.close_menu();
        }
    });
    modified
}

fn row_context_menu(
    resp: &egui::Response,
    url: &str,
    title: &str,
    selected: &mut bool,
    save_dir: &str,
) {
    resp.context_menu(|ui| {
        if !url.is_empty() {
            if ui.button("Open in Browser").clicked() {
                open_url(url);
                ui.close_menu();
            }
            if ui.button("Copy URL").clicked() {
                if let Ok(mut cb) = arboard::Clipboard::new() {
                    let _ = cb.set_text(url.to_string());
                }
                ui.close_menu();
            }
        }
        if ui.button("Copy Title").clicked() {
            if let Ok(mut cb) = arboard::Clipboard::new() {
                let _ = cb.set_text(title.to_string());
            }
            ui.close_menu();
        }
        if ui.button("Toggle Check").clicked() {
            *selected = !*selected;
            ui.close_menu();
        }
        ui.separator();
        if ui.button("Open Download Folder").clicked() {
            open_folder(save_dir);
            ui.close_menu();
        }
    });
}

fn matches_filter(needle: &str, title: &str, status: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    title.to_lowercase().contains(needle) || status.to_lowercase().contains(needle)
}

// ── UI Rendering ─────────────────────────────────────────────────────────────

impl eframe::App for GetTubeApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist_settings();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.cfg.theme != self.applied_theme {
            apply_theme(ctx, &self.cfg.theme);
            self.applied_theme = self.cfg.theme.clone();
        }

        // Handle drag-and-drop (.txt URL list or folder)
        self.handle_dropped_files(ctx);

        // Keyboard shortcuts
        let (sc_start, sc_preview, sc_log) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::F5),
                i.modifiers.command && i.key_pressed(egui::Key::L),
            )
        });
        if sc_preview {
            self.trigger_preview(ctx);
        }
        if sc_log {
            self.show_events = !self.show_events;
        }
        if sc_start && !self.state.lock().unwrap().downloading {
            self.trigger_download(ctx, false);
        }

        // Lazy OS font loading for Arabic/CJK titles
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
            // ── Target URL Section ──
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    egui::RichText::new(
                        "Target URL (Video, Playlist, YouTube Music, Channel, or yt-dlp site)",
                    )
                    .strong(),
                );
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 280.0).max(180.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.url)
                            .desired_width(input_w)
                            .hint_text("Paste a URL here (https:// or www.)..."),
                    );
                    if resp.changed() || text_context_menu(&resp, &mut self.url) {
                        self.auto_detect_mode();
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.trigger_preview(ctx);
                    }
                    if ui.button("Paste").clicked() {
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            if let Ok(text) = cb.get_text() {
                                self.url = normalize_url(&text);
                                self.auto_detect_mode();
                                self.trigger_preview(ctx);
                            }
                        }
                    }
                    if ui.button("Preview").clicked() {
                        self.trigger_preview(ctx);
                    }
                    if ui
                        .button("+ Queue")
                        .on_hover_text("Add current URL to Batch Queue")
                        .clicked()
                    {
                        let u = self.url.clone();
                        self.add_url_to_queue(&u);
                    }
                    if ui.button("Batch...").clicked() {
                        self.show_queue_window = true;
                    }
                });

                let (badge, hint) = {
                    let s = self.state.lock().unwrap();
                    (s.display_channel_badge.clone(), s.hint_banner.clone())
                };
                if !badge.is_empty() {
                    ui.label(
                        egui::RichText::new(badge)
                            .strong()
                            .color(egui::Color32::from_rgb(59, 130, 246)),
                    );
                } else if !hint.is_empty() {
                    ui.label(
                        egui::RichText::new(hint)
                            .small()
                            .color(egui::Color32::from_rgb(245, 158, 11)),
                    );
                }
            });

            ui.add_space(5.0);

            // ── Collapsible Tabbed Download Settings ──
            let mut quality_changed = false;
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());

                // Top Quick Row
                ui.horizontal(|ui| {
                    ui.strong("Download Settings");
                    ui.separator();

                    ui.label("Mode:");
                    egui::ComboBox::from_id_salt("mode_cb")
                        .width(86.0)
                        .selected_text(&self.cfg.mode)
                        .show_ui(ui, |ui| {
                            for m in ["video", "playlist", "channel", "queue"] {
                                if ui
                                    .selectable_value(&mut self.cfg.mode, m.to_string(), m)
                                    .clicked()
                                    && m == "queue"
                                {
                                    self.render_queue_into_rows();
                                }
                            }
                        });

                    ui.label("Section:");
                    ui.add_enabled_ui(self.cfg.mode == "channel", |ui| {
                        egui::ComboBox::from_id_salt("ch_type_cb")
                            .width(86.0)
                            .selected_text(&self.cfg.ch_type)
                            .show_ui(ui, |ui| {
                                for t in CHANNEL_TYPES {
                                    ui.selectable_value(
                                        &mut self.cfg.ch_type,
                                        (*t).to_string(),
                                        *t,
                                    );
                                }
                            });
                    });

                    ui.label("Quality:");
                    let prev_q = self.cfg.quality.clone();
                    ui.add_enabled_ui(!self.cfg.audio_only, |ui| {
                        egui::ComboBox::from_id_salt("quality_cb")
                            .width(72.0)
                            .selected_text(&self.cfg.quality)
                            .show_ui(ui, |ui| {
                                for q in [
                                    "best", "2160", "1440", "1080", "720", "480", "360", "worst",
                                ] {
                                    ui.selectable_value(
                                        &mut self.cfg.quality,
                                        q.to_string(),
                                        q,
                                    );
                                }
                            });
                    });
                    if self.cfg.quality != prev_q {
                        quality_changed = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let arrow = if self.cfg.settings_minimized {
                            "▼"
                        } else {
                            "▲"
                        };
                        if ui
                            .small_button(arrow)
                            .on_hover_text("Collapse / expand settings")
                            .clicked()
                        {
                            self.cfg.settings_minimized = !self.cfg.settings_minimized;
                        }
                        egui::ComboBox::from_id_salt("theme_cb")
                            .width(72.0)
                            .selected_text(&self.cfg.theme)
                            .show_ui(ui, |ui| {
                                for th in THEMES {
                                    ui.selectable_value(
                                        &mut self.cfg.theme,
                                        (*th).to_string(),
                                        *th,
                                    );
                                }
                            });
                    });
                });

                if !self.cfg.settings_minimized {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        for (idx, lbl) in ["Basic", "Media & Subs", "Network & Retry"]
                            .iter()
                            .enumerate()
                        {
                            if ui
                                .selectable_label(self.cfg.active_settings_tab == idx, *lbl)
                                .clicked()
                            {
                                self.cfg.active_settings_tab = idx;
                            }
                        }
                    });
                    ui.separator();

                    match self.cfg.active_settings_tab {
                        // Tab 0: Basic
                        0 => {
                            ui.horizontal(|ui| {
                                ui.label("Save To:");
                                let dir_w = (ui.available_width() - 185.0).max(160.0);
                                let dir_resp = ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.save_dir)
                                        .desired_width(dir_w),
                                );
                                if dir_resp.changed()
                                    || text_context_menu(&dir_resp, &mut self.cfg.save_dir)
                                {
                                    self.state.lock().unwrap().refresh_archive_badges(
                                        &self.cfg.save_dir,
                                        self.cfg.use_archive,
                                    );
                                }
                                if ui.button("Browse...").clicked() {
                                    if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                                        self.cfg.save_dir = folder.to_string_lossy().to_string();
                                        self.state.lock().unwrap().refresh_archive_badges(
                                            &self.cfg.save_dir,
                                            self.cfg.use_archive,
                                        );
                                    }
                                }
                                if ui.button("Open Folder").clicked() {
                                    open_folder(&self.cfg.save_dir);
                                }
                            });

                            ui.add_space(4.0);
                            egui::Grid::new("basic_grid")
                                .num_columns(6)
                                .spacing([12.0, 5.0])
                                .show(ui, |ui| {
                                    ui.label("Parallel:");
                                    ui.add(egui::DragValue::new(&mut self.cfg.parallel).range(1..=12));
                                    ui.label("Connections:");
                                    ui.add(
                                        egui::DragValue::new(&mut self.cfg.connections)
                                            .range(1..=16),
                                    );
                                    ui.label("Items:");
                                    let items_resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.items_range)
                                            .desired_width(120.0)
                                            .hint_text("e.g. 1-5,8"),
                                    );
                                    if items_resp.changed()
                                        || text_context_menu(&items_resp, &mut self.items_range)
                                    {
                                        self.apply_items_range();
                                    }
                                    ui.end_row();

                                    ui.label("Engine:");
                                    egui::ComboBox::from_id_salt("engine_cb")
                                        .width(86.0)
                                        .selected_text(&self.cfg.engine)
                                        .show_ui(ui, |ui| {
                                            for eng in ENGINES {
                                                ui.selectable_value(
                                                    &mut self.cfg.engine,
                                                    (*eng).to_string(),
                                                    *eng,
                                                );
                                            }
                                        });

                                    ui.label("Container:");
                                    ui.add_enabled_ui(!self.cfg.audio_only, |ui| {
                                        egui::ComboBox::from_id_salt("container_cb")
                                            .width(76.0)
                                            .selected_text(&self.cfg.container)
                                            .show_ui(ui, |ui| {
                                                for c in VIDEO_CONTAINERS {
                                                    ui.selectable_value(
                                                        &mut self.cfg.container,
                                                        (*c).to_string(),
                                                        *c,
                                                    );
                                                }
                                            });
                                    });

                                    ui.label("Audio:");
                                    ui.horizontal(|ui| {
                                        ui.add_enabled_ui(self.cfg.audio_only, |ui| {
                                            let prev_af = self.cfg.audio_format.clone();
                                            egui::ComboBox::from_id_salt("afmt_cb")
                                                .width(64.0)
                                                .selected_text(&self.cfg.audio_format)
                                                .show_ui(ui, |ui| {
                                                    for f in AUDIO_FORMATS {
                                                        ui.selectable_value(
                                                            &mut self.cfg.audio_format,
                                                            (*f).to_string(),
                                                            *f,
                                                        );
                                                    }
                                                });
                                            let prev_br = self.cfg.audio_bitrate.clone();
                                            let lossy = self.cfg.audio_format != "flac"
                                                && self.cfg.audio_format != "wav";
                                            ui.add_enabled_ui(lossy, |ui| {
                                                egui::ComboBox::from_id_salt("abr_cb")
                                                    .width(56.0)
                                                    .selected_text(&self.cfg.audio_bitrate)
                                                    .show_ui(ui, |ui| {
                                                        for br in AUDIO_BITRATES {
                                                            ui.selectable_value(
                                                                &mut self.cfg.audio_bitrate,
                                                                (*br).to_string(),
                                                                if *br == "0" {
                                                                    "best"
                                                                } else {
                                                                    *br
                                                                },
                                                            );
                                                        }
                                                    });
                                            });
                                            if self.cfg.audio_format != prev_af
                                                || self.cfg.audio_bitrate != prev_br
                                            {
                                                quality_changed = true;
                                            }
                                        });
                                    });
                                    ui.end_row();
                                });

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .checkbox(&mut self.cfg.audio_only, "Audio Only")
                                    .changed()
                                {
                                    quality_changed = true;
                                }
                                ui.checkbox(&mut self.cfg.number_files, "Numbering");
                                ui.checkbox(&mut self.cfg.create_subfolders, "Subfolders");
                                if ui
                                    .checkbox(&mut self.cfg.use_archive, "Use Archive")
                                    .changed()
                                {
                                    self.state.lock().unwrap().refresh_archive_badges(
                                        &self.cfg.save_dir,
                                        self.cfg.use_archive,
                                    );
                                }
                                ui.checkbox(&mut self.cfg.embed_cover, "Embed Cover");
                                ui.checkbox(&mut self.cfg.save_desc, "Descriptions (.txt)");
                            });
                        }

                        // Tab 1: Media & Subs
                        1 => {
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(&mut self.cfg.subtitles, "Subtitles");
                                ui.checkbox(&mut self.cfg.auto_subs, "Auto-Subs");
                                ui.checkbox(&mut self.cfg.embed_subs, "Embed Subs");
                                ui.label("Langs:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.sub_langs)
                                        .desired_width(120.0)
                                        .hint_text("e.g. en,ar,fr or all"),
                                );
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.checkbox(&mut self.cfg.embed_metadata, "Embed Metadata");
                                ui.checkbox(&mut self.cfg.embed_chapters, "Embed Chapters");
                                ui.checkbox(&mut self.cfg.split_chapters, "Split Chapters");
                                ui.label("SponsorBlock:");
                                egui::ComboBox::from_id_salt("sb_cb")
                                    .width(86.0)
                                    .selected_text(&self.cfg.sponsorblock)
                                    .show_ui(ui, |ui| {
                                        for m in SPONSORBLOCK_MODES {
                                            ui.selectable_value(
                                                &mut self.cfg.sponsorblock,
                                                (*m).to_string(),
                                                *m,
                                            );
                                        }
                                    });
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label("Filename:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.filename_template)
                                        .desired_width(210.0)
                                        .hint_text("{index} - {title}"),
                                );
                                egui::ComboBox::from_id_salt("tpl_preset")
                                    .width(90.0)
                                    .selected_text("Presets")
                                    .show_ui(ui, |ui| {
                                        for p in FILENAME_PRESETS {
                                            if ui.selectable_label(false, *p).clicked() {
                                                self.cfg.filename_template = (*p).to_string();
                                            }
                                        }
                                    });
                                ui.label("Max Len:");
                                ui.add(
                                    egui::DragValue::new(&mut self.cfg.max_filename_len)
                                        .range(20..=180),
                                );
                            });
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label("Clip Range:");
                                ui.add_enabled_ui(self.cfg.mode == "video", |ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.clip_range)
                                            .desired_width(170.0)
                                            .hint_text("e.g. 00:30-02:15"),
                                    );
                                });
                                ui.label(
                                    egui::RichText::new(
                                        "Tokens: {index} {title} {date} {uploader} {id}",
                                    )
                                    .small()
                                    .color(egui::Color32::GRAY),
                                );
                            });
                        }

                        // Tab 2: Network & Retry
                        _ => {
                            ui.horizontal(|ui| {
                                ui.label("Cookies:");
                                egui::ComboBox::from_id_salt("cookies_cb")
                                    .width(96.0)
                                    .selected_text(&self.cfg.cookies_browser)
                                    .show_ui(ui, |ui| {
                                        for c in COOKIE_BROWSERS {
                                            ui.selectable_value(
                                                &mut self.cfg.cookies_browser,
                                                (*c).to_string(),
                                                *c,
                                            );
                                        }
                                    });
                                if self.cfg.cookies_browser == "cookies.txt" {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.cfg.cookies_file)
                                            .desired_width(210.0)
                                            .hint_text("Path to Netscape cookies.txt"),
                                    );
                                    if ui.button("Browse...").clicked() {
                                        if let Some(file) = rfd::FileDialog::new()
                                            .add_filter("Cookies", &["txt"])
                                            .pick_file()
                                        {
                                            self.cfg.cookies_file =
                                                file.to_string_lossy().to_string();
                                        }
                                    }
                                }
                                ui.label("Proxy:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.proxy)
                                        .desired_width(200.0)
                                        .hint_text("socks5://127.0.0.1:1080"),
                                );
                            });

                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Speed Limit (KiB/s):");
                                ui.add(
                                    egui::DragValue::new(&mut self.cfg.speed_limit_kbps)
                                        .range(0..=500_000)
                                        .speed(100.0),
                                )
                                .on_hover_text("0 = unlimited");

                                ui.label("Max Retries:");
                                ui.add(
                                    egui::DragValue::new(&mut self.cfg.max_retries).range(0..=20),
                                );
                                ui.checkbox(&mut self.cfg.force_download, "Force (∞ Retry)")
                                    .on_hover_text(
                                        "Keep retrying transient errors with exponential backoff (skips permanent errors)",
                                    );

                                ui.label("After:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.date_after)
                                        .desired_width(82.0)
                                        .hint_text("YYYYMMDD"),
                                );
                                ui.label("Before:");
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cfg.date_before)
                                        .desired_width(82.0)
                                        .hint_text("YYYYMMDD"),
                                );
                            });

                            ui.add_space(4.0);
                            let tools = self.state.lock().unwrap().tools.clone();
                            ui.horizontal_wrapped(|ui| {
                                if ui
                                    .add_enabled(
                                        !tools.updating_ytdlp,
                                        egui::Button::new(if tools.updating_ytdlp {
                                            "Updating yt-dlp..."
                                        } else {
                                            "Update yt-dlp"
                                        }),
                                    )
                                    .clicked()
                                {
                                    update_ytdlp_async(Arc::clone(&self.state), ctx.clone());
                                }
                                if ui.button("Open Archive").clicked() {
                                    let p = PathBuf::from(self.cfg.save_dir.trim())
                                        .join(".gettube_archive.txt");
                                    if p.is_file() {
                                        open_url(&p.to_string_lossy());
                                    } else {
                                        self.state
                                            .lock()
                                            .unwrap()
                                            .push_log("[Info] No .gettube_archive.txt file yet.");
                                    }
                                }
                                if ui.button("Reset Settings").clicked() {
                                    self.cfg = AppSettings::default();
                                    self.persist_settings();
                                }
                                ui.separator();
                                let yt_col = if tools.ytdlp_ok {
                                    egui::Color32::from_rgb(74, 222, 128)
                                } else {
                                    egui::Color32::from_rgb(248, 113, 113)
                                };
                                let ff_col = if tools.ffmpeg_ok {
                                    egui::Color32::from_rgb(74, 222, 128)
                                } else {
                                    egui::Color32::from_rgb(248, 113, 113)
                                };
                                ui.label(
                                    egui::RichText::new(format!(
                                        "yt-dlp: {}",
                                        if tools.ytdlp_ok {
                                            tools.ytdlp_ver.as_str()
                                        } else {
                                            "MISSING"
                                        }
                                    ))
                                    .small()
                                    .color(yt_col),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "ffmpeg: {}",
                                        if tools.ffmpeg_ok { "OK" } else { "MISSING" }
                                    ))
                                    .small()
                                    .color(ff_col),
                                );
                                ui.label(
                                    egui::RichText::new(format!(
                                        "aria2c: {}",
                                        if tools.aria2_ok { "OK" } else { "no" }
                                    ))
                                    .small()
                                    .color(egui::Color32::GRAY),
                                );
                            });
                        }
                    }
                }
            });

            if quality_changed {
                self.recalc_sizes();
            }

            ui.add_space(5.0);

            // ── Action Bar ──
            let (status_text, is_dl, is_paused, failed_cnt, overall_p, overall_txt) = {
                let s = self.state.lock().unwrap();
                (
                    s.status.clone(),
                    s.downloading,
                    s.paused,
                    s.failed_count(),
                    s.overall_progress,
                    s.overall_summary.clone(),
                )
            };

            ui.horizontal(|ui| {
                let start_btn = egui::Button::new(
                    egui::RichText::new("Start Download")
                        .strong()
                        .color(egui::Color32::WHITE),
                )
                .fill(egui::Color32::from_rgb(220, 38, 38));
                if ui.add_enabled(!is_dl, start_btn).clicked() {
                    self.trigger_download(ctx, false);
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
                        self.trigger_download(ctx, false);
                    }
                }

                if ui
                    .add_enabled(is_dl, egui::Button::new("Cancel"))
                    .clicked()
                {
                    self.stop_active(false);
                }

                let retry_lbl = format!("Retry Failed ({failed_cnt})");
                if ui
                    .add_enabled(!is_dl && failed_cnt > 0, egui::Button::new(retry_lbl))
                    .clicked()
                {
                    self.trigger_download(ctx, true);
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
                    s.hint_banner.clear();
                    s.overall_progress = 0.0;
                    s.overall_summary = "Overall: —".to_string();
                    s.status = "Ready".to_string();
                }

                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(&status_text)
                        .strong()
                        .color(status_color(ctx, &status_text)),
                );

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

            // ── Global Progress Bar ──
            ui.horizontal(|ui| {
                let bar_w = (ui.available_width() - 230.0).max(180.0);
                ui.add(
                    egui::ProgressBar::new(overall_p)
                        .desired_width(bar_w)
                        .show_percentage(),
                );
                ui.label(egui::RichText::new(overall_txt).small());
            });

            ui.add_space(4.0);

            // ── Downloads Tree + Filter Toolbar ──
            let table_h = if self.show_events {
                (ui.available_height() - 180.0).max(110.0)
            } else {
                (ui.available_height() - 10.0).max(120.0)
            };

            let needle = self.filter_text.trim().to_lowercase();
            let save_dir_copy = self.cfg.save_dir.clone();

            ui.group(|ui| {
                ui.set_min_width(ui.available_width());

                // Filter & quick-action bar
                ui.horizontal(|ui| {
                    let fw = (ui.available_width() - 410.0).max(120.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter_text)
                            .desired_width(fw)
                            .hint_text("Filter list by title or status..."),
                    );
                    if ui.button("New Only").clicked() {
                        self.state.lock().unwrap().select_unarchived();
                    }
                    if ui.button("Invert").clicked() {
                        self.state.lock().unwrap().invert_selection();
                    }
                    if ui.button("Expand All").clicked() {
                        let mut s = self.state.lock().unwrap();
                        for pl in &mut s.playlists {
                            pl.expanded = true;
                        }
                    }
                    if ui.button("Collapse All").clicked() {
                        let mut s = self.state.lock().unwrap();
                        for pl in &mut s.playlists {
                            pl.expanded = false;
                        }
                    }
                    let qbtn = format!("Queue ({})", self.queue_urls.len());
                    if ui.button(qbtn).clicked() {
                        self.show_queue_window = true;
                    }
                });

                // Live selected summary header
                let (sel_cnt, sel_dur, sel_bytes) = {
                    let s = self.state.lock().unwrap();
                    (
                        s.selected_count(),
                        s.total_selected_duration(),
                        s.total_selected_bytes(),
                    )
                };
                if sel_cnt > 0 {
                    let dur_part = if sel_dur > 0.0 {
                        format!(" | {}", fmt_duration(sel_dur))
                    } else {
                        String::new()
                    };
                    let size_part = if sel_bytes > 0 {
                        format!(" | ~{}", fmt_bytes(sel_bytes))
                    } else {
                        String::new()
                    };
                    ui.label(
                        egui::RichText::new(format!("Selected: {sel_cnt} item(s){dur_part}{size_part}"))
                            .small()
                            .color(egui::Color32::GRAY),
                    );
                }

                let title_w = (ui.available_width() - 565.0).max(160.0);

                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .max_height((table_h - 46.0).max(90.0))
                    .show(ui, |ui| {
                        let mut s = self.state.lock().unwrap();
                        egui::Grid::new("downloads_table")
                            .num_columns(7)
                            .striped(true)
                            .min_col_width(50.0)
                            .spacing([10.0, 4.0])
                            .show(ui, |ui| {
                                ui.strong("#");
                                let all_sel = s.are_all_selected();
                                let hdr = if all_sel {
                                    "✓  Title / Playlist"
                                } else {
                                    "☐  Title / Playlist"
                                };
                                if ui
                                    .add(
                                        egui::Button::new(egui::RichText::new(hdr).strong())
                                            .frame(false),
                                    )
                                    .clicked()
                                {
                                    s.set_all_selected(!all_sel);
                                }
                                ui.strong("Duration");
                                ui.strong("Est. Size");
                                ui.strong("Progress");
                                ui.strong("Speed");
                                ui.strong("Status");
                                ui.end_row();

                                if !s.playlists.is_empty() {
                                    for (pi, pl) in s.playlists.iter_mut().enumerate() {
                                        let parent_matches =
                                            matches_filter(&needle, &pl.title, &pl.status);
                                        let any_child_matches = pl
                                            .videos
                                            .iter()
                                            .any(|v| matches_filter(&needle, &v.title, &v.status));
                                        if !needle.is_empty()
                                            && !parent_matches
                                            && !any_child_matches
                                        {
                                            continue;
                                        }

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

                                        let pl_label = if pl.loaded {
                                            let arch_c =
                                                pl.videos.iter().filter(|v| v.is_archived).count();
                                            if arch_c > 0 {
                                                format!(
                                                    "{} ({}, {} archived)",
                                                    pl.display_title,
                                                    pl.videos.len(),
                                                    arch_c
                                                )
                                            } else {
                                                format!(
                                                    "{} ({})",
                                                    pl.display_title,
                                                    pl.videos.len()
                                                )
                                            }
                                        } else {
                                            pl.display_title.clone()
                                        };
                                        let lresp = ui.add_sized(
                                            [title_w, 20.0],
                                            egui::Label::new(
                                                egui::RichText::new(pl_label).strong(),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        );
                                        row_context_menu(
                                            &lresp,
                                            &pl.url,
                                            &pl.title,
                                            &mut pl.selected,
                                            &save_dir_copy,
                                        );

                                        ui.label(if pl.loaded {
                                            fmt_duration(pl.duration)
                                        } else {
                                            "—".to_string()
                                        });
                                        let info = if pl.loading {
                                            "Loading...".to_string()
                                        } else if pl.loaded {
                                            if pl.est_bytes > 0 {
                                                format!("~{}", fmt_bytes(pl.est_bytes))
                                            } else {
                                                "—".to_string()
                                            }
                                        } else {
                                            "Queued...".to_string()
                                        };
                                        ui.label(info);
                                        ui.add(
                                            egui::ProgressBar::new(pl.progress)
                                                .desired_width(115.0)
                                                .show_percentage(),
                                        );
                                        ui.label(&pl.speed);
                                        ui.label(
                                            egui::RichText::new(&pl.status)
                                                .color(status_color(ctx, &pl.status)),
                                        );
                                        ui.end_row();

                                        if pl.expanded || (!needle.is_empty() && any_child_matches)
                                        {
                                            if pl.loading {
                                                ui.label("");
                                                ui.label(
                                                    egui::RichText::new(
                                                        "   Loading playlist videos...",
                                                    )
                                                    .italics(),
                                                );
                                                for _ in 0..5 {
                                                    ui.label("");
                                                }
                                                ui.end_row();
                                            } else {
                                                let mut any_changed = false;
                                                for row in &mut pl.videos {
                                                    if !needle.is_empty()
                                                        && !parent_matches
                                                        && !matches_filter(
                                                            &needle,
                                                            &row.title,
                                                            &row.status,
                                                        )
                                                    {
                                                        continue;
                                                    }
                                                    ui.horizontal(|ui| {
                                                        ui.add_space(18.0);
                                                        if ui
                                                            .checkbox(
                                                                &mut row.selected,
                                                                format!("#{:02}", row.index),
                                                            )
                                                            .changed()
                                                        {
                                                            any_changed = true;
                                                        }
                                                    });
                                                    let rresp = ui.add_sized(
                                                        [title_w, 20.0],
                                                        egui::Label::new(&row.display_title)
                                                            .truncate()
                                                            .sense(egui::Sense::click()),
                                                    );
                                                    row_context_menu(
                                                        &rresp,
                                                        &row.url,
                                                        &row.title,
                                                        &mut row.selected,
                                                        &save_dir_copy,
                                                    );
                                                    ui.label(&row.dur_str);
                                                    ui.label(if row.est_bytes > 0 {
                                                        format!("~{}", row.est_size)
                                                    } else {
                                                        "—".to_string()
                                                    });
                                                    let bar = egui::ProgressBar::new(row.progress)
                                                        .desired_width(115.0)
                                                        .show_percentage();
                                                    let bresp = ui.add(bar);
                                                    if !row.eta.is_empty() {
                                                        bresp.on_hover_text(format!(
                                                            "ETA: {}",
                                                            row.eta
                                                        ));
                                                    }
                                                    ui.label(&row.speed);
                                                    ui.label(
                                                        egui::RichText::new(&row.status)
                                                            .color(status_color(ctx, &row.status)),
                                                    );
                                                    ui.end_row();
                                                }
                                                if any_changed {
                                                    pl.selected =
                                                        pl.videos.iter().all(|v| v.selected);
                                                }
                                            }
                                        }
                                    }
                                } else {
                                    for row in &mut s.rows {
                                        if !matches_filter(&needle, &row.title, &row.status) {
                                            continue;
                                        }
                                        ui.checkbox(
                                            &mut row.selected,
                                            format!("#{:02}", row.index),
                                        );
                                        let rresp = ui.add_sized(
                                            [title_w, 20.0],
                                            egui::Label::new(&row.display_title)
                                                .truncate()
                                                .sense(egui::Sense::click()),
                                        );
                                        row_context_menu(
                                            &rresp,
                                            &row.url,
                                            &row.title,
                                            &mut row.selected,
                                            &save_dir_copy,
                                        );
                                        ui.label(&row.dur_str);
                                        ui.label(if row.est_bytes > 0 {
                                            format!("~{}", row.est_size)
                                        } else {
                                            "—".to_string()
                                        });
                                        let bar = egui::ProgressBar::new(row.progress)
                                            .desired_width(115.0)
                                            .show_percentage();
                                        let bresp = ui.add(bar);
                                        if !row.eta.is_empty() {
                                            bresp.on_hover_text(format!("ETA: {}", row.eta));
                                        }
                                        ui.label(&row.speed);
                                        ui.label(
                                            egui::RichText::new(&row.status)
                                                .color(status_color(ctx, &row.status)),
                                        );
                                        ui.end_row();
                                    }
                                }
                            });
                    });
            });

            // ── Collapsible Events Drawer ──
            if self.show_events {
                ui.add_space(4.0);
                ui.group(|ui| {
                    ui.set_min_width(ui.available_width());
                    let logs = self.state.lock().unwrap().logs.clone();
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .max_height(120.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            for line in &logs {
                                ui.monospace(line);
                            }
                        });
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Clear Log").clicked() {
                                self.state.lock().unwrap().logs.clear();
                            }
                            if ui.small_button("Save Log...").clicked() {
                                if let Some(file) = rfd::FileDialog::new()
                                    .set_file_name("gettube_log.txt")
                                    .add_filter("Text", &["txt"])
                                    .save_file()
                                {
                                    let _ = fs::write(file, logs.join("\n"));
                                }
                            }
                        });
                    });
                });
            }
        });

        self.show_batch_queue_window(ctx);

        if let Some(pi) = playlist_to_load {
            fetch_playlist_videos_async(
                Arc::clone(&self.state),
                Arc::clone(&self.preview_gen),
                self.cfg.clone(),
                ctx.clone(),
                pi,
            );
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
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([860.0, 560.0])
            .with_resizable(true)
            .with_icon(Arc::new(icon)),
        ..Default::default()
    };
    eframe::run_native(
        "gettube-rs",
        options,
        Box::new(|cc| Ok(Box::new(GetTubeApp::new(cc)))),
    )
}
