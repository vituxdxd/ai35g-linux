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
    self, pos2, vec2, Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

mod asteroid_ui;

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

const PALETA: asteroid_ui::Palette = asteroid_ui::MEDIA;

// Safe margins for the 68 px rounded AMOLED corners (412x502). The bottom 30 px
// also stay clear of the compositor Recents handle (x=66..346, y=476..502).
const MARGIN_X: i8 = 24;
const MARGIN_BOTTOM: i8 = 30;
// Gap between the list and the now-playing bottom dock (the dock itself keeps
// its own 30 px bottom margin).
const MARGIN_BOTTOM_DOCK: i8 = 8;

// Transparent pill border (white ~35%), used on filter tabs, sort chip and the
// stop button. Active states use a brighter outline.
const PILL_BORDER_ALPHA: u8 = 89;
const PILL_BORDER_ACTIVE_ALPHA: u8 = 140;

// ---------------------------------------------------------------------------
// Media catalog
// ---------------------------------------------------------------------------

fn socket_path() -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    runtime.join(format!("ai35g-media-{}.sock", std::process::id()))
}

const MAX_ITEMS: usize = 500;
const MAX_DEPTH: usize = 4;
const MAX_VISITED: usize = 60_000;
const ROW_H: f32 = 60.0_f32;

const AUDIO_EXTS: &[&str] = &["mp3", "wav", "ogg", "flac", "m4a", "aac", "opus", "m4b"];
const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "webm", "3gp", "avi", "mov"];
const COMMON_DIRS: &[&str] = &[
    "music",
    "movies",
    "dcim",
    "pictures",
    "camera",
    "download",
    "notifications",
    "podcasts",
    "ringtones",
    "recordings",
    "telegram",
];
const SKIP_DIRS: &[&str] = &[
    "android",
    "twrp",
    "app",
    "ankidroid",
    "snapchat",
    "snaptube",
];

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

fn locale_from_conf() -> Option<String> {
    let raw = fs::read_to_string("/etc/locale.conf").ok()?;
    for line in raw.lines() {
        let line = line.trim();
        if let Some(val) = line.strip_prefix("LANG=") {
            let clean = val.trim().trim_matches('"').trim_matches('\'');
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Lang {
    pt: bool,
}

impl Lang {
    fn detect() -> Self {
        let val = ["LC_ALL", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()))
            .or_else(locale_from_conf);
        let pt = val
            .map(|v| v.trim().to_ascii_lowercase().starts_with("pt"))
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

fn clear_notice(play: &Arc<Mutex<PlayState>>) {
    if let Ok(mut g) = play.lock() {
        g.notice = None;
    }
}

fn begin_scan(shared: &Arc<Mutex<ScanState>>, play: &Arc<Mutex<PlayState>>, ctx: egui::Context) {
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
    clear_notice(play);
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
    let mut stream = UnixStream::connect(socket_path())?;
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
    let _ = fs::remove_file(socket_path());
}

fn start_playback(shared: &Arc<Mutex<PlayState>>, item: &MediaItem) {
    // Only one player at a time: kill/wait any previous child first.
    stop_playback(shared);

    let mpv = resolve_mpv();
    let mut cmd = Command::new(&mpv);
    cmd.arg("--no-config");
    match item.kind {
        MediaKind::Audio => {
            cmd.arg("--no-video")
                .arg("--audio-display=no")
                .arg("--really-quiet")
                .arg(format!("--input-ipc-server={}", socket_path().display()));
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

    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;
        extern "C" {
            fn prctl(option: i32, arg2: usize, arg3: usize, arg4: usize, arg5: usize) -> i32;
            fn getpid() -> i32;
            fn getppid() -> i32;
            fn raise(sig: i32) -> i32;
        }
        const PR_SET_PDEATHSIG: i32 = 1;
        const SIGTERM: i32 = 15;
        let parent_pid = unsafe { getpid() };
        unsafe {
            cmd.pre_exec(move || {
                prctl(PR_SET_PDEATHSIG, SIGTERM as usize, 0, 0, 0);
                if getppid() != parent_pid {
                    raise(SIGTERM);
                }
                Ok(())
            });
        }
    }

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
                    let _ = fs::remove_file(socket_path());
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
        // AsteroidOS-native fonts (Noto Sans + SemiCondensed Light/Bold),
        // transparent panels and touch-friendly click handling.
        asteroid_ui::setup(&cc.egui_ctx);

        let scan = Arc::new(Mutex::new(ScanState::default()));
        let play = Arc::new(Mutex::new(PlayState::default()));
        let _ = fs::remove_file(socket_path());

        let weak = Arc::downgrade(&play);
        let mctx = cc.egui_ctx.clone();
        std::thread::spawn(move || monitor_loop(weak, mctx));

        begin_scan(&scan, &play, cc.egui_ctx.clone());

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
        asteroid_ui::clear_color(PALETA)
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
        // Static FlatMesh background, painted before any panel or widget.
        asteroid_ui::paint_background(ui.ctx(), PALETA);

        let lang = self.lang;
        let play_snap = self.play_snapshot();

        let mut stop_clicked = false;
        if play_snap.playing {
            egui::Panel::bottom("media-now-playing")
                .show_separator_line(false)
                .frame(Frame::new().inner_margin(Margin {
                    left: MARGIN_X,
                    right: MARGIN_X,
                    top: 6,
                    bottom: MARGIN_BOTTOM,
                }))
                .show(ui, |ui| {
                    stop_clicked = now_playing_bar(ui, lang, &play_snap);
                });
        }

        let mut refresh = false;
        let mut new_filter: Option<Filter> = None;
        let mut new_sort: Option<SortMode> = None;
        let mut clicked_idx: Option<usize> = None;
        let bottom_margin = if play_snap.playing {
            MARGIN_BOTTOM_DOCK
        } else {
            MARGIN_BOTTOM
        };

        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin {
                left: MARGIN_X,
                right: MARGIN_X,
                top: 0,
                bottom: bottom_margin,
            }))
            .show(ui, |ui| {
                let _ = asteroid_ui::paint_header(ui, "MPV Player");
                ui.add_space(6.0);
                let (filter_clicked, refresh_clicked) =
                    controls_row(ui, lang, self.filter, self.scan_scanning);
                if filter_clicked.is_some() {
                    new_filter = filter_clicked;
                }
                refresh = refresh_clicked;
                ui.add_space(8.0);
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
                ui.add_space(4.0);

                if let Some(notice) = &play_snap.notice {
                    notice_banner(ui, lang, notice);
                    ui.add_space(8.0);
                }

                let list_h = ui.available_height().max(0.0);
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
                                }
                            }
                            ui.add_space(8.0);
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
        if filter_changed || sort_changed {
            clear_notice(&self.play);
        }
        if refresh && !self.scan_scanning {
            begin_scan(&self.scan, &self.play, ui.ctx().clone());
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
        if stop_clicked || clicked_idx.is_some() || refresh || filter_changed || sort_changed {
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

const CONTROL_ROW_H: f32 = 44.0_f32;
const TAB_H: f32 = 42.0_f32;
const TAB_GAP: f32 = 8.0_f32;
const REFRESH_SIZE: f32 = 44.0_f32;
const META_H: f32 = 40.0_f32;
const SORT_CHIP_H: f32 = 36.0_f32;
const DISC_SIZE: f32 = 40.0_f32;
const EMPTY_DISC_SIZE: f32 = 84.0_f32;

fn layout_wrapped(
    ui: &egui::Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
    max_rows: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_owned(), font, color, max_width);
    job.wrap = TextWrapping {
        max_width,
        max_rows,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

fn paint_refresh(p: &egui::Painter, c: egui::Pos2, r: f32, col: Color32, angle: f32) {
    let start = angle;
    let end = angle + 4.7_f32;
    let n = 24;
    let stroke = Stroke::new(2.0_f32, col);
    let mut pts: Vec<egui::Pos2> = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = start + (end - start) * (i as f32) / (n as f32);
        pts.push(c + vec2(a.cos() * r, a.sin() * r));
    }
    p.add(egui::Shape::line(pts, stroke));

    let tip = c + vec2(end.cos() * r, end.sin() * r);
    let tangent = vec2(-end.sin(), end.cos());
    let normal = vec2(end.cos(), end.sin());
    let back = tip - tangent * (r * 0.85_f32);
    let wing = r * 0.62_f32;
    p.line_segment([tip, back + normal * wing], stroke);
    p.line_segment([tip, back - normal * wing], stroke);
}

fn paint_note(p: &egui::Painter, c: egui::Pos2, size: f32, col: Color32) {
    let s = (size / 20.0_f32).max(0.6_f32);
    let head = pos2(c.x - 3.5_f32 * s, c.y + 5.5_f32 * s);
    p.circle_filled(head, 3.3_f32 * s, col);
    let stem_x = head.x + 3.1_f32 * s;
    let stroke = Stroke::new((1.9_f32 * s).max(1.4_f32), col);
    p.line_segment(
        [
            pos2(stem_x, head.y - 0.5_f32 * s),
            pos2(stem_x, c.y - 8.0_f32 * s),
        ],
        stroke,
    );
    p.line_segment(
        [
            pos2(stem_x, c.y - 8.0_f32 * s),
            pos2(stem_x + 6.0_f32 * s, c.y - 5.2_f32 * s),
        ],
        stroke,
    );
}

fn paint_kind_glyph(
    p: &egui::Painter,
    center: egui::Pos2,
    kind: MediaKind,
    size: f32,
    col: Color32,
) {
    match kind {
        MediaKind::Audio => paint_note(p, center, size, col),
        MediaKind::Video => asteroid_ui::paint_icon(p, center, size, asteroid_ui::Icon::Play, col),
    }
}

fn controls_layout(row: Rect) -> (Rect, [Rect; 3]) {
    let refresh = Rect::from_center_size(
        pos2(row.right() - REFRESH_SIZE * 0.5, row.center().y),
        vec2(REFRESH_SIZE, REFRESH_SIZE),
    );
    let tabs_right = refresh.left() - TAB_GAP;
    let tab_w = ((tabs_right - row.left() - TAB_GAP * 2.0) / 3.0).max(1.0);
    let tabs = std::array::from_fn(|i| {
        let x = row.left() + i as f32 * (tab_w + TAB_GAP);
        Rect::from_center_size(pos2(x + tab_w * 0.5, row.center().y), vec2(tab_w, TAB_H))
    });
    (refresh, tabs)
}

fn controls_row(
    ui: &mut Ui,
    lang: Lang,
    current: Filter,
    scanning: bool,
) -> (Option<Filter>, bool) {
    let w = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(w, CONTROL_ROW_H), Sense::hover());
    let (refresh_rect, tab_rects) = controls_layout(row);
    let items = [
        (Filter::All, lang.t("Todos", "All")),
        (Filter::Audio, lang.t("Música", "Music")),
        (Filter::Video, lang.t("Vídeo", "Video")),
    ];
    let mut clicked = None;
    for (i, (filter, label)) in items.into_iter().enumerate() {
        let rect = tab_rects[i];
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("media-filter", i)),
            Sense::click(),
        );
        let active = filter == current;
        let pressed = resp.is_pointer_button_down_on();
        let fill = if active || pressed {
            asteroid_ui::disc_fill_active()
        } else {
            asteroid_ui::disc_fill()
        };
        let border_alpha = if active {
            PILL_BORDER_ACTIVE_ALPHA
        } else {
            PILL_BORDER_ALPHA
        };
        let p = ui.painter();
        p.rect(
            rect,
            CornerRadius::same((rect.height() * 0.5) as u8),
            fill,
            Stroke::new(1.0_f32, Color32::from_white_alpha(border_alpha)),
            StrokeKind::Inside,
        );
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            asteroid_ui::font_regular(15.0),
            if active {
                asteroid_ui::WHITE
            } else {
                asteroid_ui::text_muted()
            },
        );
        if resp.clicked() && !active {
            clicked = Some(filter);
        }
    }

    let refresh_resp = ui.interact(
        refresh_rect,
        ui.scope_id().with("media-refresh"),
        if scanning {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    let pressed = !scanning && refresh_resp.is_pointer_button_down_on();
    let disc_alpha = if scanning {
        0.10_f32
    } else if pressed {
        0.32_f32
    } else {
        0.16_f32
    };
    let center = refresh_rect.center();
    let scanning_angle = (ui.ctx().input(|i| i.time) as f32 * 3.2_f32) % std::f32::consts::TAU;
    let p = ui.painter();
    asteroid_ui::paint_circle_disc(
        p,
        center,
        refresh_rect.width() * 0.5,
        asteroid_ui::WHITE,
        disc_alpha,
    );
    if scanning {
        paint_refresh(
            p,
            center,
            9.5_f32,
            asteroid_ui::text_muted(),
            scanning_angle,
        );
    } else {
        asteroid_ui::paint_icon(
            p,
            center,
            21.0_f32,
            asteroid_ui::Icon::Refresh,
            asteroid_ui::WHITE,
        );
    }
    let refresh_clicked = !scanning && refresh_resp.clicked();
    (clicked, refresh_clicked)
}

#[allow(clippy::too_many_arguments)]
fn meta_row(
    ui: &mut Ui,
    lang: Lang,
    scanning: bool,
    found: usize,
    scanned: bool,
    truncated: bool,
    visible_count: usize,
    sort_mode: SortMode,
) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, META_H), Sense::hover());

    let sort_text = format!("{}: {}", lang.t("Ordem", "Sort"), sort_mode.label(lang));
    let sort_g = ui.painter().layout_no_wrap(
        sort_text,
        asteroid_ui::font_regular(12.5),
        asteroid_ui::WHITE,
    );
    let chip_w = (sort_g.size().x + 24.0_f32).max(80.0_f32);
    let chip_rect = Rect::from_min_size(
        pos2(rect.right() - chip_w, rect.center().y - SORT_CHIP_H * 0.5),
        vec2(chip_w, SORT_CHIP_H),
    );
    let chip_resp = ui.interact(chip_rect, ui.scope_id().with("media-sort"), Sense::click());
    let pressed = chip_resp.is_pointer_button_down_on();
    let sorted_w = chip_resp.clicked();

    let left_text;
    let left_col;
    if scanning {
        left_text = format!("{} {}", lang.t("Procurando...", "Scanning..."), found);
        left_col = asteroid_ui::WHITE;
    } else if !scanned {
        left_text = String::new();
        left_col = asteroid_ui::text_muted();
    } else {
        let mut s = count_label(lang, visible_count);
        if truncated {
            s.push_str(" · ");
            s.push_str(lang.t("limite atingido", "limit reached"));
        }
        left_text = s;
        left_col = asteroid_ui::text_muted();
    }
    let avail_left = (chip_rect.left() - 10.0_f32 - rect.left()).max(20.0_f32);
    let left_g = layout_elided(
        ui,
        &left_text,
        asteroid_ui::font_regular(12.5),
        left_col,
        avail_left,
    );
    let p = ui.painter();
    if !left_text.is_empty() {
        p.galley(
            pos2(rect.left(), rect.center().y - left_g.size().y * 0.5),
            left_g,
            left_col,
        );
    }

    let fill = if pressed {
        asteroid_ui::disc_fill_active()
    } else {
        asteroid_ui::disc_fill()
    };
    p.rect(
        chip_rect,
        CornerRadius::same((SORT_CHIP_H * 0.5) as u8),
        fill,
        Stroke::new(1.0_f32, Color32::from_white_alpha(PILL_BORDER_ALPHA)),
        StrokeKind::Inside,
    );
    p.galley(
        pos2(
            chip_rect.center().x - sort_g.size().x * 0.5,
            chip_rect.center().y - sort_g.size().y * 0.5,
        ),
        sort_g,
        asteroid_ui::WHITE,
    );
    sorted_w
}

fn notice_banner(ui: &mut Ui, lang: Lang, notice: &Notice) {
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
    let w = ui.available_width();
    let text_left = 42.0_f32;
    let g = layout_wrapped(
        ui,
        &text,
        asteroid_ui::font_regular(12.5),
        asteroid_ui::WHITE,
        (w - text_left).max(80.0_f32),
        3,
    );
    let h = g.size().y.max(32.0_f32);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    let c = pos2(rect.left() + 15.0_f32, rect.center().y);
    asteroid_ui::paint_circle_disc(p, c, 15.0_f32, asteroid_ui::WHITE, 0.16_f32);
    asteroid_ui::paint_icon(
        p,
        c,
        13.0_f32,
        asteroid_ui::Icon::Warning,
        asteroid_ui::warning(),
    );
    p.galley(
        pos2(rect.left() + text_left, rect.center().y - g.size().y * 0.5),
        g,
        asteroid_ui::WHITE,
    );
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum EmptyGlyph {
    Spinner,
    Warning,
    Play,
    Note,
}

fn empty_state_glyph(
    scanning: bool,
    scanned: bool,
    any_root: bool,
    filter: Filter,
    total_items: usize,
) -> EmptyGlyph {
    if scanning && total_items == 0 {
        EmptyGlyph::Spinner
    } else if !any_root && scanned {
        EmptyGlyph::Warning
    } else if filter == Filter::Video {
        EmptyGlyph::Play
    } else {
        EmptyGlyph::Note
    }
}

#[allow(clippy::too_many_arguments)]
fn empty_state(
    ui: &mut Ui,
    lang: Lang,
    scanning: bool,
    scanned: bool,
    any_root: bool,
    filter: Filter,
    total_items: usize,
) {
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

    let avail = ui.available_height();
    let top = ((avail - 176.0_f32) * 0.35_f32).clamp(8.0_f32, 32.0_f32);
    ui.add_space(top);
    let scanning_angle = (ui.ctx().input(|i| i.time) as f32 * 3.2_f32) % std::f32::consts::TAU;
    ui.vertical_centered(|ui| {
        let (rect, _) =
            ui.allocate_exact_size(vec2(EMPTY_DISC_SIZE, EMPTY_DISC_SIZE), Sense::hover());
        {
            let c = rect.center();
            let p = ui.painter();
            asteroid_ui::paint_circle_disc(
                p,
                c,
                EMPTY_DISC_SIZE * 0.5,
                asteroid_ui::WHITE,
                0.16_f32,
            );
            match empty_state_glyph(scanning, scanned, any_root, filter, total_items) {
                EmptyGlyph::Spinner => {
                    paint_refresh(p, c, 16.0_f32, asteroid_ui::WHITE, scanning_angle);
                }
                EmptyGlyph::Warning => {
                    asteroid_ui::paint_icon(
                        p,
                        c,
                        32.0_f32,
                        asteroid_ui::Icon::Warning,
                        asteroid_ui::warning(),
                    );
                }
                EmptyGlyph::Play => {
                    asteroid_ui::paint_icon(
                        p,
                        c,
                        36.0_f32,
                        asteroid_ui::Icon::Play,
                        asteroid_ui::WHITE,
                    );
                }
                EmptyGlyph::Note => paint_note(p, c, 36.0_f32, asteroid_ui::WHITE),
            }
        }
        ui.add_space(12.0_f32);
        ui.add(
            egui::Label::new(
                egui::RichText::new(title)
                    .font(asteroid_ui::font_light(20.0))
                    .color(asteroid_ui::WHITE),
            )
            .wrap(),
        );
        ui.add_space(4.0_f32);
        ui.add(
            egui::Label::new(
                egui::RichText::new(hint)
                    .font(asteroid_ui::font_regular(12.5))
                    .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
        ui.add_space(10.0_f32);
    });
}

fn media_row(ui: &mut Ui, lang: Lang, item: &MediaItem) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ROW_H), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let p = ui.painter();
    if pressed {
        p.rect_filled(rect, CornerRadius::ZERO, asteroid_ui::disc_fill_active());
    }
    let line = Rect::from_min_max(
        pos2(rect.left(), rect.bottom() - 1.0_f32),
        pos2(rect.right(), rect.bottom()),
    );
    asteroid_ui::paint_hairline(p, line, asteroid_ui::hairline());

    let badge_c = pos2(rect.left() + DISC_SIZE * 0.5, rect.center().y);
    let disc_alpha = if pressed { 0.28_f32 } else { 0.16_f32 };
    asteroid_ui::paint_circle_disc(p, badge_c, DISC_SIZE * 0.5, asteroid_ui::WHITE, disc_alpha);
    paint_kind_glyph(p, badge_c, item.kind, 20.0_f32, asteroid_ui::WHITE);

    let text_left = rect.left() + 52.0_f32;
    let text_w = (rect.right() - 8.0_f32 - text_left).max(24.0_f32);
    let name_g = layout_elided(
        ui,
        &item.name,
        asteroid_ui::font_regular(16.0),
        asteroid_ui::WHITE,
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
        asteroid_ui::font_regular(12.5),
        asteroid_ui::text_muted(),
        text_w,
    );
    let p = ui.painter();
    p.galley(
        pos2(text_left, rect.top() + 9.0_f32),
        name_g,
        asteroid_ui::WHITE,
    );
    p.galley(
        pos2(text_left, rect.top() + 33.0_f32),
        meta_g,
        asteroid_ui::text_muted(),
    );
    resp.clicked()
}

fn now_playing_bar(ui: &mut Ui, lang: Lang, play: &PlaySnapshot) -> bool {
    let w = ui.available_width();
    let h = 56.0_f32;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let kind = play.kind.unwrap_or(MediaKind::Audio);

    let p = ui.painter();
    let line = Rect::from_min_max(
        pos2(rect.left(), rect.top()),
        pos2(rect.right(), rect.top() + 1.0_f32),
    );
    asteroid_ui::paint_hairline(p, line, asteroid_ui::hairline());
    let badge_c = pos2(rect.left() + DISC_SIZE * 0.5, rect.center().y);
    asteroid_ui::paint_circle_disc(p, badge_c, DISC_SIZE * 0.5, asteroid_ui::WHITE, 0.16_f32);
    paint_kind_glyph(p, badge_c, kind, 20.0_f32, asteroid_ui::WHITE);

    let btn_w = 88.0_f32;
    let btn_h = 40.0_f32;
    let btn_rect = Rect::from_min_size(
        pos2(rect.right() - btn_w, rect.center().y - btn_h * 0.5),
        vec2(btn_w, btn_h),
    );
    let btn_resp = ui.interact(btn_rect, ui.scope_id().with("media-stop"), Sense::click());
    let pressed = btn_resp.is_pointer_button_down_on();
    let fill = if pressed {
        asteroid_ui::disc_fill_active()
    } else {
        asteroid_ui::disc_fill()
    };
    let p = ui.painter();
    p.rect(
        btn_rect,
        CornerRadius::same((btn_h * 0.5) as u8),
        fill,
        Stroke::new(1.0_f32, Color32::from_white_alpha(PILL_BORDER_ALPHA)),
        StrokeKind::Inside,
    );
    p.text(
        btn_rect.center(),
        Align2::CENTER_CENTER,
        lang.t("Parar", "Stop"),
        asteroid_ui::font_regular(14.5),
        asteroid_ui::WHITE,
    );

    let text_left = rect.left() + 52.0_f32;
    let text_w = (btn_rect.left() - 10.0_f32 - text_left).max(24.0_f32);
    let status = if kind == MediaKind::Audio {
        lang.t("Reproduzindo áudio", "Playing audio")
    } else {
        lang.t("Reproduzindo vídeo...", "Playing video...")
    };
    let status_g = layout_elided(
        ui,
        status,
        asteroid_ui::font_regular(11.5),
        asteroid_ui::text_muted(),
        text_w,
    );
    let name_g = layout_elided(
        ui,
        &play.name,
        asteroid_ui::font_regular(14.5),
        asteroid_ui::WHITE,
        text_w,
    );
    let status_h = status_g.size().y;
    let name_h = name_g.size().y;
    let block_h = status_h + 2.0_f32 + name_h;
    let y0 = rect.center().y - block_h * 0.5_f32;
    let p = ui.painter();
    p.galley(pos2(text_left, y0), status_g, asteroid_ui::text_muted());
    p.galley(
        pos2(text_left, y0 + status_h + 2.0_f32),
        name_g,
        asteroid_ui::WHITE,
    );
    btn_resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_palette_is_the_synced_one() {
        assert_eq!(PALETA.center, Color32::from_rgb(0x29, 0x75, 0xB5));
        assert_eq!(PALETA.outer, Color32::from_rgb(0x00, 0x04, 0x19));
    }

    #[test]
    fn controls_fit_inside_safe_width() {
        let row = Rect::from_min_size(
            pos2(MARGIN_X as f32, 94.0),
            vec2(412.0 - 2.0 * MARGIN_X as f32, CONTROL_ROW_H),
        );
        let (refresh, tabs) = controls_layout(row);
        assert!(refresh.right() <= row.right() + 0.01);
        assert!(refresh.left() >= row.right() - REFRESH_SIZE - 0.01);
        for (i, tab) in tabs.iter().enumerate() {
            assert!(tab.left() >= row.left() - 0.01);
            assert!(tab.right() <= refresh.left() - TAB_GAP + 0.01);
            assert!(tab.width() >= 60.0);
            if i > 0 {
                assert!(tab.left() >= tabs[i - 1].right() + TAB_GAP - 0.02);
            }
        }
        assert!(tabs[2].right() <= refresh.left() - TAB_GAP + 0.01);
    }

    #[test]
    fn vertical_layout_keeps_rows_and_bottom_safe() {
        let chrome = asteroid_ui::HEADER_H + 6.0 + CONTROL_ROW_H + 8.0 + META_H + 4.0;
        let list_h = 502.0 - chrome - MARGIN_BOTTOM as f32;
        assert!(list_h >= 4.0 * ROW_H - 1.0);
        let dock_h = 6.0 + 56.0 + MARGIN_BOTTOM as f32;
        let list_h_dock = 502.0 - dock_h - MARGIN_BOTTOM_DOCK as f32 - chrome;
        assert!(list_h_dock >= 3.0 * ROW_H - 1.0);
        assert!(502.0 - MARGIN_BOTTOM as f32 <= 472.0);
        assert!(MARGIN_BOTTOM >= 30);
    }

    #[test]
    fn empty_state_uses_play_glyph_only_for_video_filter() {
        assert_eq!(
            empty_state_glyph(false, true, true, Filter::Video, 0),
            EmptyGlyph::Play
        );
        assert_eq!(
            empty_state_glyph(false, true, true, Filter::Video, 3),
            EmptyGlyph::Play
        );
        assert_eq!(
            empty_state_glyph(false, true, true, Filter::All, 0),
            EmptyGlyph::Note
        );
        assert_eq!(
            empty_state_glyph(false, true, true, Filter::Audio, 0),
            EmptyGlyph::Note
        );
        assert_eq!(
            empty_state_glyph(true, false, true, Filter::Video, 0),
            EmptyGlyph::Spinner
        );
        assert_eq!(
            empty_state_glyph(false, true, false, Filter::Video, 0),
            EmptyGlyph::Warning
        );
    }

    #[test]
    fn clearing_notice_removes_error() {
        let play = Arc::new(Mutex::new(PlayState::default()));
        play.lock().unwrap().notice = Some(Notice::MpvExit(Some(1)));
        clear_notice(&play);
        assert!(play.lock().unwrap().notice.is_none());
    }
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
