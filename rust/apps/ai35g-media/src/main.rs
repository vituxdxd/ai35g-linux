//! MPV Media Player front-end for the AI35G watch (AsteroidOS, 412x502 AMOLED).
//!
//! Browses media files under /mnt/sdcard/media/0 (fallback /sdcard/media/0) and
//! hands playback to the system mpv binary with arguments suitable for the
//! Mali-T820/Panfrost Wayland session.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, UNIX_EPOCH};

use eframe::egui::scroll_area::{DragScroll, ScrollSource};
use eframe::egui::text::{Galley, LayoutJob, TextWrapping};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Stroke, Vec2, pos2, vec2,
};

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

const BG: Color32 = Color32::from_rgb(0x05, 0x07, 0x0C);
const CARD: Color32 = Color32::from_rgb(0x10, 0x14, 0x1F);
const CARD_ALT: Color32 = Color32::from_rgb(0x16, 0x1D, 0x2D);
const RIM: Color32 = Color32::from_rgb(0x25, 0x30, 0x48);
const TEXT: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
const MUTED: Color32 = Color32::from_rgb(0x93, 0xA1, 0xB5);
const INDIGO: Color32 = Color32::from_rgb(0x63, 0x66, 0xF1);
const CYAN: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
const EMERALD: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
const CORAL: Color32 = Color32::from_rgb(0xF4, 0x3F, 0x5E);

// Safe margins for the 68 px rounded AMOLED corners (412x502).
const MARGIN_X: i8 = 24;
const MARGIN_TOP: i8 = 20;
const MARGIN_BOTTOM: i8 = 24;

// ---------------------------------------------------------------------------
// Media catalog
// ---------------------------------------------------------------------------

const SOCKET_PATH: &str = "/tmp/ai35g-media.sock";
const MAX_ITEMS: usize = 500;
const MAX_DEPTH: usize = 4;
const MAX_VISITED: usize = 60_000;
const ROW_H: f32 = 60.0_f32;
const ROW_GAP: f32 = 8.0_f32;

const AUDIO_EXTS: &[&str] = &["mp3", "wav", "ogg", "flac", "m4a", "aac", "opus", "m4b"];
const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "webm", "3gp", "avi", "mov"];
const COMMON_DIRS: &[&str] = &[
    "music",
    "movies",
    "download",
    "notifications",
    "podcasts",
    "ringtones",
    "recordings",
    "telegram",
];
const SKIP_DIRS: &[&str] = &["android", "twrp", "app", "ankidroid", "snapchat", "snaptube"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MediaKind {
    Audio,
    Video,
}

#[derive(Clone)]
struct MediaItem {
    path: PathBuf,
    name: String,
    lower_name: String,
    folder: String,
    lower_folder: String,
    kind: MediaKind,
    size: u64,
    modified: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Audio,
    Video,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortMode {
    Recent,
    Name,
    Folder,
}

impl SortMode {
    fn next(self) -> Self {
        match self {
            Self::Recent => Self::Name,
            Self::Name => Self::Folder,
            Self::Folder => Self::Recent,
        }
    }

    fn label(self, lang: Lang) -> &'static str {
        match self {
            Self::Recent => lang.t("Recentes", "Recent"),
            Self::Name => lang.t("Nome", "Name"),
            Self::Folder => lang.t("Pasta", "Folder"),
        }
    }
}

fn classify_ext(ext: &str) -> Option<MediaKind> {
    if AUDIO_EXTS.contains(&ext) {
        Some(MediaKind::Audio)
    } else if VIDEO_EXTS.contains(&ext) {
        Some(MediaKind::Video)
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Lang {
    pt: bool,
}

impl Lang {
    fn detect() -> Self {
        let val = ["LC_ALL", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        let pt = val
            .map(|v| v.to_ascii_lowercase().starts_with("pt"))
            .unwrap_or(false);
        Self { pt }
    }

    fn t(self, pt: &'static str, en: &'static str) -> &'static str {
        if self.pt {
            pt
        } else {
            en
        }
    }
}

// ---------------------------------------------------------------------------
// Background scanner
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ScanState {
    items: Vec<MediaItem>,
    scanning: bool,
    scanned: bool,
    truncated: bool,
    any_root: bool,
    found: usize,
    version: u64,
}

struct ScanOutcome {
    items: Vec<MediaItem>,
    truncated: bool,
    any_root: bool,
}

fn media_roots() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut keys: Vec<PathBuf> = Vec::new();
    for cand in ["/mnt/sdcard/media/0", "/sdcard/media/0"] {
        let p = PathBuf::from(cand);
        if !p.is_dir() {
            continue;
        }
        let key = fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
        if keys.iter().any(|k| k == &key) {
            continue;
        }
        keys.push(key);
        roots.push(p);
    }
    roots
}

struct Walk<'a> {
    shared: &'a Arc<Mutex<ScanState>>,
    items: Vec<MediaItem>,
    truncated: bool,
    visited: usize,
    stop: bool,
}

impl Walk<'_> {
    fn walk(&mut self, dir: &Path, rel: &str, depth: usize, root_level: bool) {
        if self.stop {
            return;
        }
        let rd = match fs::read_dir(dir) {
            Ok(r) => r,
            Err(_) => return,
        };
        let mut entries: Vec<fs::DirEntry> = rd.filter_map(|e| e.ok()).collect();
        entries.sort_by_key(|e| e.file_name());

        for entry in entries {
            if self.stop {
                return;
            }
            self.visited += 1;
            if self.visited > MAX_VISITED {
                self.truncated = true;
                self.stop = true;
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let ft = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_dir() {
                if name.starts_with('.') {
                    continue;
                }
                let lower = name.to_lowercase();
                if SKIP_DIRS.contains(&lower.as_str()) {
                    continue;
                }
                if root_level {
                    if !COMMON_DIRS.contains(&lower.as_str()) {
                        continue;
                    }
                    self.walk(&entry.path(), &name, 1, false);
                } else {
                    if depth >= MAX_DEPTH {
                        continue;
                    }
                    let child_rel = if rel.is_empty() {
                        name.clone()
                    } else {
                        format!("{}/{}", rel, name)
                    };
                    self.walk(&entry.path(), &child_rel, depth + 1, false);
                }
            } else if ft.is_file() {
                if name.starts_with('.') {
                    continue;
                }
                let ext = match Path::new(&name).extension().and_then(|e| e.to_str()) {
                    Some(e) => e.to_ascii_lowercase(),
                    None => continue,
                };
                let kind = match classify_ext(&ext) {
                    Some(k) => k,
                    None => continue,
                };
                if self.items.len() >= MAX_ITEMS {
                    self.truncated = true;
                    self.stop = true;
                    return;
                }
                let md = entry.metadata().ok();
                let size = md.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified = md
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let lower_name = name.to_lowercase();
                let lower_folder = rel.to_lowercase();
                self.items.push(MediaItem {
                    path: entry.path(),
                    name,
                    lower_name,
                    folder: rel.to_string(),
                    lower_folder,
                    kind,
                    size,
                    modified,
                });
                if self.items.len() % 25 == 0 {
                    if let Ok(mut g) = self.shared.lock() {
                        g.found = self.items.len();
                    }
                }
            }
        }
    }
}

fn scan_media(shared: &Arc<Mutex<ScanState>>) -> ScanOutcome {
    let roots = media_roots();
    let any_root = !roots.is_empty();
    let mut walker = Walk {
        shared,
        items: Vec::new(),
        truncated: false,
        visited: 0,
        stop: false,
    };
    for root in &roots {
        walker.walk(root, "", 0, true);
        if walker.stop {
            break;
        }
    }
    ScanOutcome {
        items: walker.items,
        truncated: walker.truncated,
        any_root,
    }
}

fn begin_scan(shared: &Arc<Mutex<ScanState>>, ctx: egui::Context) {
    {
        let Ok(mut g) = shared.lock() else {
            return;
        };
        if g.scanning {
            return;
        }
        g.scanning = true;
        g.found = 0;
    }
    let shared2 = Arc::clone(shared);
    std::thread::spawn(move || {
        let outcome = scan_media(&shared2);
        if let Ok(mut g) = shared2.lock() {
            g.items = outcome.items;
            g.truncated = outcome.truncated;
            g.any_root = outcome.any_root;
            g.found = g.items.len();
            g.scanning = false;
            g.scanned = true;
            g.version = g.version.wrapping_add(1);
        }
        ctx.request_repaint();
    });
}

// ---------------------------------------------------------------------------
// Playback state, mpv spawning and monitor thread
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum Notice {
    SpawnError { message: String, not_found: bool },
    MpvExit(Option<i32>),
}

#[derive(Default)]
struct PlayState {
    child: Option<Child>,
    kind: Option<MediaKind>,
    name: String,
    notice: Option<Notice>,
}

#[derive(Default)]
struct PlaySnapshot {
    playing: bool,
    kind: Option<MediaKind>,
    name: String,
    notice: Option<Notice>,
}

fn resolve_mpv() -> PathBuf {
    let std_path = Path::new("/usr/bin/mpv");
    if std_path.is_file() {
        return std_path.to_path_buf();
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("mpv");
            if cand.is_file() {
                return cand;
            }
        }
    }
    PathBuf::from("/usr/bin/mpv")
}

fn send_ipc_quit() -> std::io::Result<()> {
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(SOCKET_PATH)?;
    stream.set_write_timeout(Some(Duration::from_millis(120)))?;
    stream.write_all(b"{\"command\":[\"quit\"]}\n")?;
    stream.flush()
}

fn stop_playback(shared: &Arc<Mutex<PlayState>>) {
    let taken = match shared.lock() {
        Ok(mut g) => {
            g.notice = None;
            g.child.take().map(|c| (c, g.kind.take()))
        }
        Err(_) => None,
    };
    if let Some((mut child, kind)) = taken {
        if kind == Some(MediaKind::Audio) {
            let _ = send_ipc_quit();
            let mut exited = false;
            for _ in 0..12 {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(12)),
                    Err(_) => break,
                }
            }
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
            }
        } else {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    let _ = fs::remove_file(SOCKET_PATH);
}

fn start_playback(shared: &Arc<Mutex<PlayState>>, item: &MediaItem) {
    // Only one player at a time: kill/wait any previous child first.
    stop_playback(shared);
    let _ = fs::remove_file(SOCKET_PATH);

    let mpv = resolve_mpv();
    let mut cmd = Command::new(&mpv);
    cmd.arg("--no-config");
    match item.kind {
        MediaKind::Audio => {
            cmd.arg("--no-video")
                .arg("--audio-display=no")
                .arg("--really-quiet")
                .arg(format!("--input-ipc-server={}", SOCKET_PATH));
        }
        MediaKind::Video => {
            cmd.arg("--really-quiet")
                .arg("--vo=gpu-next")
                .arg("--gpu-context=wayland")
                .arg("--hwdec=v4l2m2m-copy")
                .arg("--fullscreen=yes")
                .arg("--osc=no")
                .arg("--osd-level=0")
                .arg("--input-terminal=no");
        }
    }
    cmd.arg(&item.path);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    match cmd.spawn() {
        Ok(child) => {
            if let Ok(mut g) = shared.lock() {
                g.child = Some(child);
                g.kind = Some(item.kind);
                g.name = item.name.clone();
                g.notice = None;
            }
        }
        Err(e) => {
            if let Ok(mut g) = shared.lock() {
                g.child = None;
                g.kind = None;
                g.name.clear();
                g.notice = Some(Notice::SpawnError {
                    message: e.to_string(),
                    not_found: e.kind() == std::io::ErrorKind::NotFound,
                });
            }
        }
    }
}

fn monitor_loop(weak: Weak<Mutex<PlayState>>, ctx: egui::Context) {
    loop {
        std::thread::sleep(Duration::from_millis(120));
        let Some(shared) = weak.upgrade() else {
            break;
        };
        let mut changed = false;
        if let Ok(mut g) = shared.lock() {
            let exited = match g.child.as_mut() {
                Some(child) => match child.try_wait() {
                    Ok(Some(status)) => Some(status.code()),
                    Ok(None) => None,
                    Err(_) => Some(None),
                },
                None => None,
            };
            if let Some(code) = exited {
                let kind = g.kind.take();
                g.child = None;
                g.name.clear();
                if kind == Some(MediaKind::Audio) {
                    let _ = fs::remove_file(SOCKET_PATH);
                }
                if code != Some(0) {
                    g.notice = Some(Notice::MpvExit(code));
                }
                changed = true;
            }
        }
        if changed {
            ctx.request_repaint();
        }
    }
}

// ---------------------------------------------------------------------------
// App
// ---------------------------------------------------------------------------

struct MediaApp {
    lang: Lang,
    scan: Arc<Mutex<ScanState>>,
    play: Arc<Mutex<PlayState>>,
    seen_version: u64,
    items: Vec<MediaItem>,
    visible: Vec<usize>,
    scan_scanning: bool,
    scan_scanned: bool,
    scan_any_root: bool,
    scan_truncated: bool,
    scan_found: usize,
    filter: Filter,
    sort_mode: SortMode,
}

impl MediaApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = BG;
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.inactive.bg_fill = CARD_ALT;
        visuals.widgets.hovered.bg_fill = CARD_ALT;
        visuals.widgets.active.bg_fill = INDIGO;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        cc.egui_ctx.set_visuals(visuals);
        cc.egui_ctx.options_mut(|opts| {
            opts.input_options.max_click_dist = 24.0_f32;
        });

        // Noto Sans on top of egui 0.38's skrifa renderer (same as Muse Watch):
        // crisp stems and full PT-BR accents on the Mali-T820.
        for path in [
            "/usr/share/fonts/NotoSans-Regular.ttf",
            "/usr/share/fonts/OpenSans-Regular.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        ] {
            if let Ok(bytes) = fs::read(path) {
                let mut fonts = egui::FontDefinitions::default();
                fonts.font_data.insert(
                    "ai35g_sans".to_owned(),
                    Arc::new(egui::FontData::from_owned(bytes)),
                );
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .insert(0, "ai35g_sans".to_owned());
                cc.egui_ctx.set_fonts(fonts);
                break;
            }
        }

        let scan = Arc::new(Mutex::new(ScanState::default()));
        let play = Arc::new(Mutex::new(PlayState::default()));
        let _ = fs::remove_file(SOCKET_PATH);

        let weak = Arc::downgrade(&play);
        let mctx = cc.egui_ctx.clone();
        std::thread::spawn(move || monitor_loop(weak, mctx));

        begin_scan(&scan, cc.egui_ctx.clone());

        let mut app = Self {
            lang: Lang::detect(),
            scan,
            play,
            seen_version: 0,
            items: Vec::new(),
            visible: Vec::new(),
            scan_scanning: false,
            scan_scanned: false,
            scan_any_root: false,
            scan_truncated: false,
            scan_found: 0,
            filter: Filter::All,
            sort_mode: SortMode::Recent,
        };
        app.sync_scan();
        app
    }

    fn sync_scan(&mut self) {
        let (scanning, scanned, any_root, truncated, found, new_items) = {
            let Ok(g) = self.scan.lock() else {
                return;
            };
            let new_items = if g.version != self.seen_version {
                self.seen_version = g.version;
                Some(g.items.clone())
            } else {
                None
            };
            (
                g.scanning,
                g.scanned,
                g.any_root,
                g.truncated,
                g.found,
                new_items,
            )
        };
        self.scan_scanning = scanning;
        self.scan_scanned = scanned;
        self.scan_any_root = any_root;
        self.scan_truncated = truncated;
        self.scan_found = found;
        if let Some(items) = new_items {
            self.items = items;
            self.rebuild_visible();
        }
    }

    fn rebuild_visible(&mut self) {
        let items = &self.items;
        let mut idxs: Vec<usize> = items
            .iter()
            .enumerate()
            .filter_map(|(i, it)| match self.filter {
                Filter::All => Some(i),
                Filter::Audio => (it.kind == MediaKind::Audio).then_some(i),
                Filter::Video => (it.kind == MediaKind::Video).then_some(i),
            })
            .collect();
        match self.sort_mode {
            SortMode::Recent => idxs.sort_by(|&a, &b| {
                let ia = &items[a];
                let ib = &items[b];
                ib.modified
                    .cmp(&ia.modified)
                    .then_with(|| ia.lower_name.cmp(&ib.lower_name))
            }),
            SortMode::Name => idxs.sort_by(|&a, &b| {
                let ia = &items[a];
                let ib = &items[b];
                ia.lower_name
                    .cmp(&ib.lower_name)
                    .then_with(|| ia.lower_folder.cmp(&ib.lower_folder))
            }),
            SortMode::Folder => idxs.sort_by(|&a, &b| {
                let ia = &items[a];
                let ib = &items[b];
                ia.lower_folder
                    .cmp(&ib.lower_folder)
                    .then_with(|| ia.lower_name.cmp(&ib.lower_name))
            }),
        }
        self.visible = idxs;
    }

    fn play_snapshot(&self) -> PlaySnapshot {
        match self.play.lock() {
            Ok(g) => PlaySnapshot {
                playing: g.child.is_some(),
                kind: g.kind,
                name: g.name.clone(),
                notice: g.notice.clone(),
            },
            Err(_) => PlaySnapshot::default(),
        }
    }
}

impl eframe::App for MediaApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.sync_scan();
        if self.scan_scanning {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            let playing = self.play.lock().map(|g| g.child.is_some()).unwrap_or(false);
            if playing {
                stop_playback(&self.play);
                ctx.request_repaint();
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let lang = self.lang;
        let play_snap = self.play_snapshot();

        let mut stop_clicked = false;
        if play_snap.playing {
            egui::Panel::bottom("media-now-playing")
                .show_separator_line(false)
                .frame(Frame::new().fill(BG).inner_margin(Margin {
                    left: MARGIN_X,
                    right: MARGIN_X,
                    top: 4,
                    bottom: 20,
                }))
                .show(ui, |ui| {
                    stop_clicked = now_playing_bar(ui, lang, &play_snap);
                });
        }

        let mut refresh = false;
        let mut new_filter: Option<Filter> = None;
        let mut new_sort: Option<SortMode> = None;
        let mut clicked_idx: Option<usize> = None;

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin {
                left: MARGIN_X,
                right: MARGIN_X,
                top: MARGIN_TOP,
                bottom: MARGIN_BOTTOM,
            }))
            .show(ui, |ui| {
                refresh = header_row(ui, lang, self.scan_scanning);
                ui.add_space(10.0);
                if let Some(f) = filter_row(ui, lang, self.filter) {
                    new_filter = Some(f);
                }
                ui.add_space(10.0);
                if meta_row(
                    ui,
                    lang,
                    self.scan_scanning,
                    self.scan_found,
                    self.scan_scanned,
                    self.scan_truncated,
                    self.visible.len(),
                    self.sort_mode,
                ) {
                    new_sort = Some(self.sort_mode.next());
                }
                ui.add_space(6.0);

                if let Some(notice) = &play_snap.notice {
                    notice_banner(ui, lang, notice);
                    ui.add_space(8.0);
                }

                let list_h = ui.available_height().max(100.0);
                egui::ScrollArea::vertical()
                    .id_salt("media-list")
                    .max_height(list_h)
                    .auto_shrink([false, false])
                    .scroll_source(ScrollSource {
                        drag: DragScroll::Always,
                        ..Default::default()
                    })
                    .show(ui, |ui| {
                        if self.visible.is_empty() {
                            empty_state(
                                ui,
                                lang,
                                self.scan_scanning,
                                self.scan_scanned,
                                self.scan_any_root,
                                self.filter,
                                self.items.len(),
                            );
                        } else {
                            for &idx in &self.visible {
                                if let Some(item) = self.items.get(idx) {
                                    if media_row(ui, lang, item) {
                                        clicked_idx = Some(idx);
                                    }
                                    ui.add_space(ROW_GAP);
                                }
                            }
                            ui.add_space(4.0);
                        }
                    });
            });

        let filter_changed = new_filter.is_some();
        let sort_changed = new_sort.is_some();
        if let Some(f) = new_filter {
            self.filter = f;
            self.rebuild_visible();
        }
        if let Some(s) = new_sort {
            self.sort_mode = s;
            self.rebuild_visible();
        }
        if refresh && !self.scan_scanning {
            begin_scan(&self.scan, ui.ctx().clone());
        }
        if stop_clicked {
            stop_playback(&self.play);
        }
        if let Some(idx) = clicked_idx {
            if let Some(item) = self.items.get(idx).cloned() {
                start_playback(&self.play, &item);
            }
        }
        // State changes applied after painting need one more pass to show up.
        if stop_clicked
            || clicked_idx.is_some()
            || refresh
            || filter_changed
            || sort_changed
        {
            ui.ctx().request_repaint();
        }
    }
}

impl Drop for MediaApp {
    fn drop(&mut self) {
        // Never leave an orphan mpv child (or IPC socket) behind.
        stop_playback(&self.play);
    }
}

// ---------------------------------------------------------------------------
// Widgets (custom painted for the 412 px watch screen)
// ---------------------------------------------------------------------------

fn layout_elided(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, max_width);
    job.wrap = TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        return format!("{} B", bytes);
    }
    if b < KB * KB {
        return format!("{:.0} KB", b / KB);
    }
    if b < KB * KB * KB {
        return format!("{:.1} MB", b / (KB * KB));
    }
    format!("{:.2} GB", b / (KB * KB * KB))
}

fn count_label(lang: Lang, n: usize) -> String {
    if n == 1 {
        format!("1 {}", lang.t("arquivo", "file"))
    } else {
        format!("{} {}", n, lang.t("arquivos", "files"))
    }
}

fn paint_refresh(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32, angle: f32) {
    let start = angle;
    let end = angle + 4.7_f32;
    let n = 20;
    let mut pts: Vec<egui::Pos2> = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = start + (end - start) * (i as f32) / (n as f32);
        pts.push(c + vec2(a.cos() * r, a.sin() * r));
    }
    p.add(egui::Shape::line(pts, Stroke::new(1.8_f32, col)));

    let tip = c + vec2(end.cos() * r, end.sin() * r);
    let tangent = vec2(-end.sin(), end.cos());
    let normal = vec2(end.cos(), end.sin());
    let back = tip - tangent * 5.0_f32;
    p.line_segment([tip, back + normal * 4.0_f32], Stroke::new(1.8_f32, col));
    p.line_segment([tip, back - normal * 4.0_f32], Stroke::new(1.8_f32, col));
}

fn paint_note(p: &egui::Painter, c: egui::Pos2, col: Color32, scale: f32) {
    let s = scale;
    let head = pos2(c.x - 3.5_f32 * s, c.y + 5.5_f32 * s);
    p.circle_filled(head, 3.3_f32 * s, col);
    let stem_x = head.x + 3.1_f32 * s;
    p.line_segment(
        [
            pos2(stem_x, head.y - 0.5_f32 * s),
            pos2(stem_x, c.y - 8.0_f32 * s),
        ],
        Stroke::new(1.9_f32 * s, col),
    );
    p.line_segment(
        [
            pos2(stem_x, c.y - 8.0_f32 * s),
            pos2(stem_x + 6.0_f32 * s, c.y - 5.2_f32 * s),
        ],
        Stroke::new(1.9_f32 * s, col),
    );
}

fn paint_play(p: &egui::Painter, c: egui::Pos2, col: Color32) {
    let pts = vec![
        pos2(c.x - 4.5_f32, c.y - 6.5_f32),
        pos2(c.x + 7.0_f32, c.y),
        pos2(c.x - 4.5_f32, c.y + 6.5_f32),
    ];
    p.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
}

fn paint_kind_badge(
    p: &egui::Painter,
    center: egui::Pos2,
    size: f32,
    kind: MediaKind,
    accent: Color32,
    dim: bool,
) {
    let rect = Rect::from_center_size(center, vec2(size, size));
    let radius = CornerRadius::same((size * 0.3_f32) as u8);
    p.rect_filled(
        rect,
        radius,
        accent.gamma_multiply(if dim { 0.32_f32 } else { 0.22_f32 }),
    );
    match kind {
        MediaKind::Audio => paint_note(p, center, accent, 1.0_f32),
        MediaKind::Video => paint_play(p, center, accent),
    }
}

fn header_row(ui: &mut egui::Ui, lang: Lang, scanning: bool) -> bool {
    let w = ui.available_width();
    let h = 42.0_f32;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());

    let p = ui.painter();
    let title_g = p.layout_no_wrap("MPV".to_owned(), FontId::proportional(23.0_f32), TEXT);
    let title_w = title_g.size().x;
    p.galley(
        pos2(rect.left(), rect.center().y - title_g.size().y * 0.5_f32),
        title_g,
        TEXT,
    );
    p.text(
        pos2(rect.left() + title_w + 7.0_f32, rect.center().y + 1.0_f32),
        Align2::LEFT_CENTER,
        "Player",
        FontId::proportional(13.0_f32),
        MUTED,
    );

    let bw = 112.0_f32;
    let bh = 40.0_f32;
    let btn_rect = Rect::from_min_size(
        pos2(rect.right() - bw, rect.center().y - bh * 0.5_f32),
        vec2(bw, bh),
    );
    let resp = ui.interact(
        btn_rect,
        ui.scope_id().with("refresh-btn"),
        if scanning {
            egui::Sense::hover()
        } else {
            egui::Sense::click()
        },
    );
    let pressed = !scanning && resp.is_pointer_button_down_on();
    let p = ui.painter();
    let fill = if pressed { CARD_ALT } else { CARD };
    p.rect_filled(btn_rect, CornerRadius::same(20), fill);
    p.rect_stroke(
        btn_rect,
        CornerRadius::same(20),
        Stroke::new(1.0_f32, RIM),
        egui::StrokeKind::Inside,
    );
    let icon_col = if scanning { MUTED } else { CYAN };
    let label_col = if scanning { MUTED } else { TEXT };
    let icon_c = pos2(btn_rect.left() + 22.0_f32, btn_rect.center().y);
    let spin = if scanning {
        (ui.ctx().input(|i| i.time) as f32 * 4.0_f32) % std::f32::consts::TAU
    } else {
        0.0_f32
    };
    paint_refresh(p, icon_c, 6.0_f32, icon_col, spin);
    p.text(
        pos2(icon_c.x + 14.0_f32, btn_rect.center().y),
        Align2::LEFT_CENTER,
        lang.t("Atualizar", "Refresh"),
        FontId::proportional(13.5_f32),
        label_col,
    );
    !scanning && resp.clicked()
}

fn filter_row(ui: &mut egui::Ui, lang: Lang, current: Filter) -> Option<Filter> {
    let w = ui.available_width();
    let gap = 8.0_f32;
    let h = 40.0_f32;
    let cw = ((w - gap * 2.0_f32) / 3.0_f32).floor();
    let items = [
        (Filter::All, lang.t("Todos", "All")),
        (Filter::Audio, lang.t("Música", "Music")),
        (Filter::Video, lang.t("Vídeo", "Video")),
    ];
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (f, label) in items {
            let (rect, resp) = ui.allocate_exact_size(vec2(cw, h), egui::Sense::click());
            let active = f == current;
            let pressed = resp.is_pointer_button_down_on();
            let p = ui.painter();
            let fill = if active {
                if pressed {
                    INDIGO.gamma_multiply(0.82_f32)
                } else {
                    INDIGO
                }
            } else if pressed {
                CARD_ALT
            } else {
                CARD
            };
            p.rect_filled(rect, CornerRadius::same(14), fill);
            if !active {
                p.rect_stroke(
                    rect,
                    CornerRadius::same(14),
                    Stroke::new(1.0_f32, RIM),
                    egui::StrokeKind::Inside,
                );
            }
            p.text(
                rect.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(14.0_f32),
                if active { Color32::WHITE } else { TEXT },
            );
            if resp.clicked() && !active {
                clicked = Some(f);
            }
        }
    });
    clicked
}

#[allow(clippy::too_many_arguments)]
fn meta_row(
    ui: &mut egui::Ui,
    lang: Lang,
    scanning: bool,
    found: usize,
    scanned: bool,
    truncated: bool,
    visible_count: usize,
    sort_mode: SortMode,
) -> bool {
    let w = ui.available_width();
    let h = 32.0_f32;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());

    let sort_text = format!("{}: {}", lang.t("Ordem", "Sort"), sort_mode.label(lang));
    let sort_g = ui
        .painter()
        .layout_no_wrap(sort_text, FontId::proportional(12.5_f32), TEXT);
    let chip_w = (sort_g.size().x + 24.0_f32).max(72.0_f32);
    let chip_h = 32.0_f32;
    let chip_rect = Rect::from_min_max(
        pos2(rect.right() - chip_w, rect.center().y - chip_h * 0.5_f32),
        pos2(rect.right(), rect.center().y + chip_h * 0.5_f32),
    );
    let chip_resp = ui.interact(chip_rect, ui.scope_id().with("sort-chip"), egui::Sense::click());
    let pressed = chip_resp.is_pointer_button_down_on();
    let sorted_w = chip_resp.clicked();

    let left_text;
    let left_col;
    if scanning {
        left_text = format!("{} {}", lang.t("Procurando...", "Scanning..."), found);
        left_col = CYAN;
    } else if !scanned {
        left_text = String::new();
        left_col = MUTED;
    } else {
        let mut s = count_label(lang, visible_count);
        if truncated {
            s.push_str(" · ");
            s.push_str(lang.t("limite atingido", "limit reached"));
        }
        left_text = s;
        left_col = MUTED;
    }
    let avail_left = (chip_rect.left() - 10.0_f32 - rect.left()).max(20.0_f32);
    let left_g = layout_elided(
        ui,
        &left_text,
        FontId::proportional(12.5_f32),
        left_col,
        avail_left,
    );
    let p = ui.painter();
    p.galley(
        pos2(
            rect.left(),
            rect.center().y - left_g.size().y * 0.5_f32,
        ),
        left_g,
        left_col,
    );

    let p = ui.painter();
    p.rect_filled(
        chip_rect,
        CornerRadius::same(16),
        if pressed { CARD_ALT } else { CARD },
    );
    p.rect_stroke(
        chip_rect,
        CornerRadius::same(16),
        Stroke::new(1.0_f32, RIM),
        egui::StrokeKind::Inside,
    );
    p.galley(
        pos2(
            chip_rect.center().x - sort_g.size().x * 0.5_f32,
            chip_rect.center().y - sort_g.size().y * 0.5_f32,
        ),
        sort_g,
        TEXT,
    );
    sorted_w
}

fn notice_banner(ui: &mut egui::Ui, lang: Lang, notice: &Notice) {
    let text = match notice {
        Notice::SpawnError {
            not_found: true, ..
        } => format!(
            "{} (/usr/bin/mpv)",
            lang.t("mpv não encontrado", "mpv not found")
        ),
        Notice::SpawnError {
            message,
            not_found: false,
        } => format!(
            "{}: {}",
            lang.t("Falha ao iniciar o mpv", "Failed to start mpv"),
            message
        ),
        Notice::MpvExit(Some(code)) => format!(
            "{} ({})",
            lang.t("O mpv terminou com erro", "mpv exited with error"),
            if lang.pt {
                format!("código {}", code)
            } else {
                format!("code {}", code)
            }
        ),
        Notice::MpvExit(None) => lang
            .t(
                "O mpv foi encerrado inesperadamente",
                "mpv was closed unexpectedly",
            )
            .to_string(),
    };
    Frame::new()
        .fill(CORAL.gamma_multiply(0.18_f32))
        .stroke(Stroke::new(1.0_f32, CORAL.gamma_multiply(0.55_f32)))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(egui::RichText::new(text).size(12.5_f32).color(TEXT)).wrap(),
            );
        });
}

fn empty_state(
    ui: &mut egui::Ui,
    lang: Lang,
    scanning: bool,
    scanned: bool,
    any_root: bool,
    filter: Filter,
    total_items: usize,
) {
    ui.add_space(34.0_f32);
    ui.vertical_centered(|ui| {
        let (icon_rect, _) = ui.allocate_exact_size(vec2(58.0_f32, 58.0_f32), egui::Sense::hover());
        let p = ui.painter();
        p.circle_filled(icon_rect.center(), 29.0_f32, CARD);
        p.circle_stroke(icon_rect.center(), 29.0_f32, Stroke::new(1.0_f32, RIM));
        paint_note(p, icon_rect.center(), MUTED, 1.6_f32);

        ui.add_space(14.0_f32);
        let (title, hint) = if scanning && total_items == 0 {
            (
                lang.t("Procurando mídia...", "Scanning media..."),
                lang.t(
                    "Lendo Music, Movies, Download e outras pastas.",
                    "Reading Music, Movies, Download and other folders.",
                ),
            )
        } else if !any_root && scanned {
            (
                lang.t("Armazenamento não encontrado", "Storage not found"),
                lang.t(
                    "Não encontrei /mnt/sdcard/media/0 nem /sdcard/media/0.",
                    "Could not find /mnt/sdcard/media/0 or /sdcard/media/0.",
                ),
            )
        } else if filter != Filter::All && total_items > 0 {
            (
                lang.t("Nada nesta categoria", "Nothing in this category"),
                lang.t(
                    "Toque em Todos para ver os outros arquivos.",
                    "Tap All to see the other files.",
                ),
            )
        } else {
            (
                lang.t("Nenhuma mídia encontrada", "No media found"),
                lang.t(
                    "Coloque músicas ou vídeos em Music, Movies ou Download.",
                    "Put music or videos in Music, Movies or Download.",
                ),
            )
        };
        ui.add(
            egui::Label::new(
                egui::RichText::new(title)
                    .size(15.5_f32)
                    .color(TEXT),
            )
            .wrap(),
        );
        ui.add_space(4.0_f32);
        ui.add(
            egui::Label::new(egui::RichText::new(hint).size(12.5_f32).color(MUTED)).wrap(),
        );
    });
}

fn media_row(ui: &mut egui::Ui, lang: Lang, item: &MediaItem) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), egui::Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let hovered = resp.hovered();
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same(16),
        if pressed { CARD_ALT } else { CARD },
    );
    p.rect_stroke(
        rect,
        CornerRadius::same(16),
        Stroke::new(
            1.0_f32,
            if hovered && !pressed {
                RIM
            } else {
                RIM.gamma_multiply(0.82_f32)
            },
        ),
        egui::StrokeKind::Inside,
    );

    let accent = if item.kind == MediaKind::Audio {
        EMERALD
    } else {
        CYAN
    };
    let badge_center = pos2(rect.left() + 29.0_f32, rect.center().y);
    paint_kind_badge(p, badge_center, 38.0_f32, item.kind, accent, pressed);

    let text_left = rect.left() + 56.0_f32;
    let text_w = (rect.right() - 12.0_f32 - text_left).max(24.0_f32);
    let name_g = layout_elided(
        ui,
        &item.name,
        FontId::proportional(15.5_f32),
        TEXT,
        text_w,
    );
    let folder_lbl = if item.folder.is_empty() {
        lang.t("Raiz", "Root")
    } else {
        item.folder.as_str()
    };
    let meta = format!("{} · {}", folder_lbl, format_size(item.size));
    let meta_g = layout_elided(
        ui,
        &meta,
        FontId::proportional(12.5_f32),
        MUTED,
        text_w,
    );
    let p = ui.painter();
    p.galley(pos2(text_left, rect.top() + 10.0_f32), name_g, TEXT);
    p.galley(pos2(text_left, rect.top() + 33.0_f32), meta_g, MUTED);
    resp.clicked()
}

fn now_playing_bar(ui: &mut egui::Ui, lang: Lang, play: &PlaySnapshot) -> bool {
    let w = ui.available_width();
    let h = 64.0_f32;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let kind = play.kind.unwrap_or(MediaKind::Audio);
    let accent = if kind == MediaKind::Audio {
        EMERALD
    } else {
        CYAN
    };

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(18), CARD_ALT);
    p.rect_stroke(
        rect,
        CornerRadius::same(18),
        Stroke::new(1.2_f32, accent.gamma_multiply(0.45_f32)),
        egui::StrokeKind::Inside,
    );
    let badge_center = pos2(rect.left() + 31.0_f32, rect.center().y);
    paint_kind_badge(p, badge_center, 40.0_f32, kind, accent, false);

    let btn_w = 82.0_f32;
    let btn_h = 44.0_f32;
    let btn_rect = Rect::from_min_size(
        pos2(
            rect.right() - 10.0_f32 - btn_w,
            rect.center().y - btn_h * 0.5_f32,
        ),
        vec2(btn_w, btn_h),
    );
    let btn_resp = ui.interact(btn_rect, ui.scope_id().with("np-stop"), egui::Sense::click());
    let pressed = btn_resp.is_pointer_button_down_on();
    let p = ui.painter();
    p.rect_filled(
        btn_rect,
        CornerRadius::same(22),
        if pressed {
            CORAL.gamma_multiply(0.8_f32)
        } else {
            CORAL
        },
    );
    p.text(
        btn_rect.center(),
        Align2::CENTER_CENTER,
        lang.t("Parar", "Stop"),
        FontId::proportional(15.0_f32),
        Color32::WHITE,
    );

    let text_left = rect.left() + 62.0_f32;
    let text_w = (btn_rect.left() - 10.0_f32 - text_left).max(24.0_f32);
    let status = if kind == MediaKind::Audio {
        lang.t("Reproduzindo áudio", "Playing audio")
    } else {
        lang.t("Reproduzindo vídeo...", "Playing video...")
    };
    let status_g = layout_elided(
        ui,
        status,
        FontId::proportional(11.5_f32),
        accent,
        text_w,
    );
    let name_g = layout_elided(
        ui,
        &play.name,
        FontId::proportional(14.0_f32),
        TEXT,
        text_w,
    );
    let p = ui.painter();
    p.galley(pos2(text_left, rect.top() + 12.0_f32), status_g, accent);
    p.galley(pos2(text_left, rect.top() + 31.0_f32), name_g, TEXT);
    btn_resp.clicked()
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

fn main() -> eframe::Result<()> {
    // Mali-T820/Panfrost: avoid AFBC unless the launcher already chose a value.
    if std::env::var_os("PAN_MESA_DEBUG").is_none() {
        std::env::set_var("PAN_MESA_DEBUG", "noafbc");
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("MPV Media Player")
            .with_app_id("ai35g-media")
            .with_inner_size(Vec2::new(412.0, 502.0))
            .with_min_inner_size(Vec2::new(320.0, 320.0))
            .with_decorations(false),
        ..Default::default()
    };

    eframe::run_native(
        "MPV Media Player",
        options,
        Box::new(|cc| Ok(Box::new(MediaApp::new(cc)))),
    )
}
