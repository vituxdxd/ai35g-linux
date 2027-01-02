//! ai35g-top: touch-friendly task manager and system monitor for the AI35G
//! smartwatch (Microwear ULTRA Ai 3 5G, AsteroidOS, 412x502 AMOLED, aarch64,
//! Wayland, eframe/egui 0.38).
//!
//! Sampling runs on dedicated background threads (poller + kill worker); the
//! UI thread only paints from an Arc-swapped snapshot and never blocks on I/O.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::scroll_area::ScrollSource;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Painter, Pos2, Rect,
    Sense, Stroke, Vec2, pos2, vec2,
};

// ---------------------------------------------------------------------------
// Palette (AMOLED black + indigo/cyan accents, shared with Muse Watch)
// ---------------------------------------------------------------------------
const BG: Color32 = Color32::from_rgb(0x06, 0x08, 0x0F);
const NAV_BG: Color32 = Color32::from_rgb(0x0A, 0x0E, 0x17);
const CARD: Color32 = Color32::from_rgb(0x10, 0x15, 0x22);
const CARD_ALT: Color32 = Color32::from_rgb(0x16, 0x1E, 0x30);
const RIM: Color32 = Color32::from_rgb(0x26, 0x32, 0x4A);
const TEXT: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
const MUTED: Color32 = Color32::from_rgb(0x94, 0xA3, 0xB8);
const INDIGO: Color32 = Color32::from_rgb(0x63, 0x66, 0xF1);
const CYAN: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
const EMERALD: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
const AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
const CORAL: Color32 = Color32::from_rgb(0xF4, 0x3F, 0x5E);

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------
const PAGE_SIZE: u64 = 4096;
const SIGKILL: i32 = 9;
const SIGTERM: i32 = 15;
const PF_KTHREAD: u64 = 0x0020_0000;
const FEEDBACK_TTL: Duration = Duration::from_secs(6);
const GRACEFUL_WAIT: Duration = Duration::from_millis(2000);
const PENDING_GRACEFUL_TTL: Duration = Duration::from_millis(2600);

// Window is 412x502. Bottom nav panel: 5 + 46 + 18 = 69 px. Central panel is
// 433 px tall; inner margins 18 top + 6 bottom leave 409 px of usable height.
const SAFE_LEFT: i8 = 24;
const SAFE_RIGHT: i8 = 24;
const SAFE_TOP: i8 = 18;
const SAFE_BOTTOM: i8 = 6;

extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

// ---------------------------------------------------------------------------
// Language
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lang {
    Pt,
    En,
}

impl Lang {
    fn detect() -> Self {
        let locale = ["LC_ALL", "LANG"]
            .iter()
            .filter_map(|k| std::env::var(k).ok())
            .find(|v| !v.trim().is_empty());
        match locale {
            Some(v) if v.trim().to_ascii_lowercase().starts_with("pt") => Lang::Pt,
            _ => Lang::En,
        }
    }

    fn t(self, pt: &'static str, en: &'static str) -> &'static str {
        match self {
            Lang::Pt => pt,
            Lang::En => en,
        }
    }

    fn msg_permission(self, pid: i32) -> String {
        match self {
            Lang::Pt => format!("Sem permissão: PID {pid} é de outro usuário."),
            Lang::En => format!("Permission denied: PID {pid} belongs to another user."),
        }
    }

    fn msg_gone(self, pid: i32) -> String {
        match self {
            Lang::Pt => format!("PID {pid} já não existe."),
            Lang::En => format!("PID {pid} no longer exists."),
        }
    }

    fn msg_term_sent(self, pid: i32) -> String {
        match self {
            Lang::Pt => format!("SIGTERM enviado ao PID {pid}; aguardando 2 s..."),
            Lang::En => format!("SIGTERM sent to PID {pid}; waiting 2 s..."),
        }
    }

    fn msg_terminated(self, pid: i32) -> String {
        match self {
            Lang::Pt => format!("PID {pid} encerrado."),
            Lang::En => format!("PID {pid} terminated."),
        }
    }

    fn msg_kill_fallback(self, pid: i32) -> String {
        match self {
            Lang::Pt => format!("PID {pid} ignorou o SIGTERM; SIGKILL enviado."),
            Lang::En => format!("PID {pid} ignored SIGTERM; SIGKILL sent."),
        }
    }

    fn msg_kill_sent(self, pid: i32) -> String {
        match self {
            Lang::Pt => format!("SIGKILL enviado ao PID {pid}."),
            Lang::En => format!("SIGKILL sent to PID {pid}."),
        }
    }

    fn msg_failed(self, pid: i32, err: &io::Error) -> String {
        match self {
            Lang::Pt => format!("Falha ao encerrar PID {pid}: {err}"),
            Lang::En => format!("Failed to end PID {pid}: {err}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Data model
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum BatteryState {
    #[default]
    Unknown,
    Charging,
    Discharging,
    Full,
    NotCharging,
}

#[derive(Clone, Copy, Debug, Default)]
struct BatteryInfo {
    capacity: u8,
    state: BatteryState,
    charging: bool,
}

#[derive(Clone, Debug, Default)]
struct ZramInfo {
    used_kb: u64,
    total_kb: u64,
    orig_kb: u64,
    compr_kb: u64,
}

#[derive(Clone, Debug, Default)]
struct ProcInfo {
    pid: i32,
    ppid: i32,
    name: String,
    cmdline: String,
    user: String,
    state: char,
    cpu_pct: f32,
    rss_kb: u64,
    starttime: u64,
    is_kernel: bool,
    is_self: bool,
}

#[derive(Clone, Debug, Default)]
struct Snapshot {
    ready: bool,
    uptime_secs: u64,
    battery: Option<BatteryInfo>,
    temp_c: Option<f32>,
    mem_total_kb: u64,
    mem_used_kb: u64,
    swap_total_kb: u64,
    swap_used_kb: u64,
    cpu_pct: f32,
    cores: Vec<f32>,
    load: [f32; 3],
    zram: Option<ZramInfo>,
    processes: Vec<ProcInfo>,
    self_pid: i32,
    ncpu: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FeedbackKind {
    Info,
    Ok,
    Warn,
    Err,
}

impl FeedbackKind {
    fn color(self) -> Color32 {
        match self {
            FeedbackKind::Info => CYAN,
            FeedbackKind::Ok => EMERALD,
            FeedbackKind::Warn => AMBER,
            FeedbackKind::Err => CORAL,
        }
    }
}

#[derive(Clone, Debug)]
struct Feedback {
    pid: i32,
    kind: FeedbackKind,
    text: String,
    created: Instant,
}

struct Shared {
    snapshot: Mutex<Arc<Snapshot>>,
    feedback: Mutex<Option<Feedback>>,
}

impl Shared {
    fn new() -> Self {
        Self {
            snapshot: Mutex::new(Arc::new(Snapshot::default())),
            feedback: Mutex::new(None),
        }
    }

    fn snapshot(&self) -> Arc<Snapshot> {
        lock(&self.snapshot).clone()
    }

    fn feedback(&self) -> Option<Feedback> {
        lock(&self.feedback).clone()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn post_feedback(shared: &Shared, ctx: &egui::Context, fb: Feedback) {
    *lock(&shared.feedback) = Some(fb);
    ctx.request_repaint();
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum KillMode {
    Graceful,
    Force,
}

struct KillRequest {
    pid: i32,
    starttime: u64,
    mode: KillMode,
}

// ---------------------------------------------------------------------------
// Low-level /proc and /sys parsing
// ---------------------------------------------------------------------------
fn read_lossy(path: &str) -> Option<String> {
    fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn read_trim(path: &str) -> Option<String> {
    read_lossy(path).map(|s| s.trim().to_string())
}

fn load_passwd() -> HashMap<u32, String> {
    let mut map = HashMap::new();
    if let Some(txt) = read_lossy("/etc/passwd") {
        for line in txt.lines() {
            let mut parts = line.split(':');
            let name = parts.next().unwrap_or("");
            let _pw = parts.next();
            let uid = parts.next().and_then(|s| s.parse::<u32>().ok());
            if let Some(uid) = uid {
                if !name.is_empty() {
                    map.entry(uid).or_insert_with(|| name.to_string());
                }
            }
        }
    }
    map
}

#[derive(Clone, Copy, Default, Debug)]
struct CpuTick {
    total: u64,
    idle: u64,
}

#[derive(Clone, Default, Debug)]
struct CpuTimes {
    overall: CpuTick,
    cores: Vec<CpuTick>,
}

fn read_cpu_times() -> CpuTimes {
    let mut out = CpuTimes::default();
    let Some(txt) = read_lossy("/proc/stat") else {
        return out;
    };
    for line in txt.lines() {
        let Some(rest) = line.strip_prefix("cpu") else {
            continue;
        };
        let (idx, nums) = if let Some(nums) = rest.strip_prefix(' ') {
            (None, nums)
        } else {
            let mut split = rest.splitn(2, ' ');
            let id = split.next().unwrap_or("");
            let nums = split.next().unwrap_or("");
            if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            match id.parse::<usize>() {
                Ok(i) if i < 256 => (Some(i), nums),
                _ => continue,
            }
        };
        let vals: Vec<u64> = nums
            .split_whitespace()
            .take(8)
            .filter_map(|v| v.parse::<u64>().ok())
            .collect();
        if vals.len() < 4 {
            continue;
        }
        let total: u64 = vals.iter().sum();
        let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
        let tick = CpuTick { total, idle };
        if let Some(i) = idx {
            if out.cores.len() <= i {
                out.cores.resize(i + 1, CpuTick::default());
            }
            out.cores[i] = tick;
        } else {
            out.overall = tick;
        }
    }
    out
}

fn cpu_pct_delta(prev: CpuTick, cur: CpuTick) -> f32 {
    if cur.total > prev.total {
        let dt = (cur.total - prev.total) as f64;
        let busy_prev = prev.total.saturating_sub(prev.idle);
        let busy_cur = cur.total.saturating_sub(cur.idle);
        let db = busy_cur.saturating_sub(busy_prev) as f64;
        ((db / dt) * 100.0).clamp(0.0, 100.0) as f32
    } else {
        0.0
    }
}

#[derive(Clone, Copy, Default, Debug)]
struct StatInfo {
    state: char,
    ppid: i32,
    flags: u64,
    utime: u64,
    stime: u64,
    starttime: u64,
    rss_pages: u64,
}

impl StatInfo {
    fn ticks(&self) -> u64 {
        self.utime + self.stime
    }

    fn is_kernel(&self) -> bool {
        self.flags & PF_KTHREAD != 0
    }
}

fn parse_stat(text: &str) -> Option<StatInfo> {
    // Field 2 (comm) is wrapped in parentheses and may itself contain spaces
    // and parentheses, so anchor on the first '(' and the last ')'.
    let lp = text.find('(')?;
    let rp = text.rfind(')')?;
    if rp <= lp {
        return None;
    }
    let rest = &text[rp + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    if f.len() < 22 {
        return None;
    }
    Some(StatInfo {
        state: f[0].chars().next().unwrap_or('?'),
        ppid: f[1].parse().unwrap_or(0),
        flags: f[6].parse().unwrap_or(0),
        utime: f[11].parse().unwrap_or(0),
        stime: f[12].parse().unwrap_or(0),
        starttime: f[19].parse().unwrap_or(0),
        rss_pages: f[21].parse().unwrap_or(0),
    })
}

fn read_stat(pid: i32) -> Option<StatInfo> {
    read_lossy(&format!("/proc/{pid}/stat")).and_then(|t| parse_stat(&t))
}

fn read_rss_kb(base: &str) -> Option<u64> {
    let txt = read_lossy(&format!("{base}/statm"))?;
    let resident: u64 = txt.split_whitespace().nth(1)?.parse().ok()?;
    Some(resident * PAGE_SIZE / 1024)
}

fn basename_of(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    match trimmed.rsplit('/').next() {
        Some(x) if !x.is_empty() => x.to_string(),
        _ => trimmed.to_string(),
    }
}

// Returns (joined cmdline, argv[0]).
fn read_cmdline(path: &str) -> (String, String) {
    let Ok(bytes) = fs::read(path) else {
        return (String::new(), String::new());
    };
    let bytes = &bytes[..bytes.len().min(2048)];
    let mut args: Vec<String> = Vec::new();
    let mut argv0 = String::new();
    for part in bytes.split(|b| *b == 0) {
        if part.is_empty() {
            continue;
        }
        let s = String::from_utf8_lossy(part).into_owned();
        if argv0.is_empty() {
            argv0 = s.clone();
        }
        args.push(s);
        if args.len() >= 64 {
            break;
        }
    }
    (args.join(" ").trim().to_string(), argv0)
}

fn read_meminfo() -> (u64, u64, u64, u64) {
    let txt = read_lossy("/proc/meminfo").unwrap_or_default();
    let mut total = 0u64;
    let mut available = 0u64;
    let mut free = 0u64;
    let mut buffers = 0u64;
    let mut cached = 0u64;
    let mut sreclaim = 0u64;
    let mut swap_total = 0u64;
    let mut swap_free = 0u64;
    for line in txt.lines() {
        let Some((key, val)) = line.split_once(':') else {
            continue;
        };
        let n = val
            .split_whitespace()
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        match key {
            "MemTotal" => total = n,
            "MemAvailable" => available = n,
            "MemFree" => free = n,
            "Buffers" => buffers = n,
            "Cached" => cached = n,
            "SReclaimable" => sreclaim = n,
            "SwapTotal" => swap_total = n,
            "SwapFree" => swap_free = n,
            _ => {}
        }
    }
    if available == 0 {
        available = free + buffers + cached + sreclaim;
    }
    let used = total.saturating_sub(available.min(total));
    let swap_used = swap_total.saturating_sub(swap_free);
    (total, used, swap_total, swap_used)
}

fn parse_battery_state(status: &str) -> BatteryState {
    let s = status.trim().to_ascii_lowercase();
    if s.starts_with("charging") {
        BatteryState::Charging
    } else if s == "full" {
        BatteryState::Full
    } else if s.starts_with("discharging") {
        BatteryState::Discharging
    } else if s == "not charging" {
        BatteryState::NotCharging
    } else {
        BatteryState::Unknown
    }
}

fn battery_state_label(state: BatteryState, lang: Lang) -> &'static str {
    match state {
        BatteryState::Charging => lang.t("Carregando", "Charging"),
        BatteryState::Discharging => lang.t("Descarregando", "Discharging"),
        BatteryState::Full => lang.t("Cheia", "Full"),
        BatteryState::NotCharging => lang.t("Não carregando", "Not charging"),
        BatteryState::Unknown => "—",
    }
}

fn read_battery() -> Option<BatteryInfo> {
    let rd = fs::read_dir("/sys/class/power_supply").ok()?;
    let mut fallback: Option<BatteryInfo> = None;
    for entry in rd.flatten() {
        let base = entry.path();
        let ty = fs::read_to_string(base.join("type"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if !ty.contains("battery") {
            continue;
        }
        let status = fs::read_to_string(base.join("status")).unwrap_or_default();
        let state = parse_battery_state(&status);
        let mut cap: Option<u8> = fs::read_to_string(base.join("capacity"))
            .ok()
            .and_then(|s| s.trim().parse::<i32>().ok())
            .map(|v| v.clamp(0, 100) as u8);
        if cap.is_none() {
            let now = read_i64(base.join("charge_now")).or_else(|| read_i64(base.join("energy_now")));
            let full = read_i64(base.join("charge_full")).or_else(|| read_i64(base.join("energy_full")));
            if let (Some(n), Some(f)) = (now, full) {
                if f > 0 {
                    cap = Some(((n as f64 / f as f64) * 100.0).round().clamp(0.0, 100.0) as u8);
                }
            }
        }
        let Some(capacity) = cap else {
            continue;
        };
        let info = BatteryInfo {
            capacity,
            state,
            charging: state == BatteryState::Charging,
        };
        if state != BatteryState::Unknown {
            return Some(info);
        }
        if fallback.is_none() {
            fallback = Some(info);
        }
    }
    fallback
}

fn read_i64(path: std::path::PathBuf) -> Option<i64> {
    fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn read_temp() -> Option<f32> {
    let rd = fs::read_dir("/sys/class/thermal").ok()?;
    let mut cpu_best: Option<f32> = None;
    let mut any_best: Option<f32> = None;
    for entry in rd.flatten() {
        let file_name = entry.file_name();
        let name = file_name.to_string_lossy();
        if !name.starts_with("thermal_zone") {
            continue;
        }
        let base = entry.path();
        let Ok(raw_txt) = fs::read_to_string(base.join("temp")) else {
            continue;
        };
        let Ok(raw) = raw_txt.trim().parse::<i64>() else {
            continue;
        };
        if raw <= 0 || raw > 150_000 {
            continue;
        }
        let c = raw as f32 / 1000.0;
        let ty = fs::read_to_string(base.join("type"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        let is_cpu = ["cpu", "soc", "tsens", "cluster", "core", "ap"]
            .iter()
            .any(|k| ty.contains(k));
        any_best = Some(any_best.map_or(c, |b: f32| b.max(c)));
        if is_cpu {
            cpu_best = Some(cpu_best.map_or(c, |b: f32| b.max(c)));
        }
    }
    cpu_best.or(any_best)
}

fn read_uptime() -> u64 {
    read_lossy("/proc/uptime")
        .and_then(|s| {
            s.split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok())
        })
        .map(|v| v.max(0.0) as u64)
        .unwrap_or(0)
}

fn read_loadavg() -> [f32; 3] {
    let txt = read_lossy("/proc/loadavg").unwrap_or_default();
    let mut out = [0.0f32; 3];
    for (i, part) in txt.split_whitespace().take(3).enumerate() {
        out[i] = part.parse::<f32>().unwrap_or(0.0);
    }
    out
}

fn read_zram() -> Option<ZramInfo> {
    let mut total_kb = 0u64;
    let mut used_kb = 0u64;
    let mut zram_name: Option<String> = None;
    if let Some(txt) = read_lossy("/proc/swaps") {
        for line in txt.lines().skip(1) {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() < 4 {
                continue;
            }
            let path = cols[0];
            if !path.contains("zram") {
                continue;
            }
            total_kb += cols[2].parse::<u64>().unwrap_or(0);
            used_kb += cols[3].parse::<u64>().unwrap_or(0);
            if zram_name.is_none() {
                zram_name = Some(basename_of(path));
            }
        }
    }
    let mut orig_kb = 0u64;
    let mut compr_kb = 0u64;
    if let Some(name) = zram_name.as_deref() {
        if let Some(txt) = read_lossy(&format!("/sys/block/{name}/mm_stat")) {
            let f: Vec<u64> = txt
                .split_whitespace()
                .filter_map(|v| v.parse::<u64>().ok())
                .collect();
            if f.len() >= 3 {
                orig_kb = f[0] / 1024;
                compr_kb = f[1] / 1024;
            }
        }
    }
    if total_kb == 0 {
        // zram device present but not registered as swap
        if let Some(disksize) = read_lossy("/sys/block/zram0/disksize")
            .and_then(|s| s.trim().parse::<u64>().ok())
        {
            if disksize > 0 {
                total_kb = disksize / 1024;
                if let Some(txt) = read_lossy("/sys/block/zram0/mm_stat") {
                    let f: Vec<u64> = txt
                        .split_whitespace()
                        .filter_map(|v| v.parse::<u64>().ok())
                        .collect();
                    if f.len() >= 3 {
                        orig_kb = f[0] / 1024;
                        compr_kb = f[1] / 1024;
                        used_kb = f[2] / 1024;
                    }
                }
            }
        }
    }
    if total_kb == 0 {
        return None;
    }
    Some(ZramInfo {
        used_kb,
        total_kb,
        orig_kb,
        compr_kb,
    })
}

// ---------------------------------------------------------------------------
// Background sampler
// ---------------------------------------------------------------------------
struct Collector {
    passwd: HashMap<u32, String>,
    self_pid: i32,
    prev_cpu: CpuTimes,
    prev_ticks: HashMap<i32, (u64, u64)>,
}

impl Collector {
    fn new() -> Self {
        Self {
            passwd: load_passwd(),
            self_pid: std::process::id() as i32,
            prev_cpu: CpuTimes::default(),
            prev_ticks: HashMap::new(),
        }
    }

    fn take(&mut self) -> Snapshot {
        let cur_cpu = read_cpu_times();
        let have_cur = cur_cpu.overall.total > 0;
        let have_prev = self.prev_cpu.overall.total > 0;
        let overall = if have_cur && have_prev {
            cpu_pct_delta(self.prev_cpu.overall, cur_cpu.overall)
        } else {
            0.0
        };
        let cores: Vec<f32> = if have_cur {
            cur_cpu
                .cores
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    if have_prev {
                        self.prev_cpu
                            .cores
                            .get(i)
                            .map(|p| cpu_pct_delta(*p, *c))
                            .unwrap_or(overall)
                    } else {
                        0.0
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let ncpu = if cores.is_empty() {
            thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
        } else {
            cores.len()
        };
        let delta_total = if have_cur && have_prev {
            cur_cpu.overall.total.saturating_sub(self.prev_cpu.overall.total)
        } else {
            0
        };

        let (mem_total_kb, mem_used_kb, swap_total_kb, swap_used_kb) = read_meminfo();
        let battery = read_battery();
        let temp_c = read_temp();
        let uptime_secs = read_uptime();
        let load = read_loadavg();
        let zram = read_zram();

        let mut processes = Vec::new();
        let mut new_ticks: HashMap<i32, (u64, u64)> =
            HashMap::with_capacity(self.prev_ticks.len() + 16);
        if let Ok(rd) = fs::read_dir("/proc") {
            for entry in rd.flatten() {
                let fname = entry.file_name();
                let Some(pid) = fname.to_str().and_then(|s| s.parse::<i32>().ok()) else {
                    continue;
                };
                if pid <= 0 {
                    continue;
                }
                let base = format!("/proc/{pid}");
                let Some(st) = read_lossy(&format!("{base}/stat")).and_then(|t| parse_stat(&t)) else {
                    continue;
                };
                let ticks = st.ticks();
                new_ticks.insert(pid, (st.starttime, ticks));
                let cpu_pct = if delta_total > 0 {
                    match self.prev_ticks.get(&pid) {
                        Some(&(prev_start, prev_tick)) if prev_start == st.starttime => {
                            let d = ticks.saturating_sub(prev_tick);
                            ((d as f64 / delta_total as f64) * (ncpu as f64) * 100.0).max(0.0)
                                as f32
                        }
                        _ => 0.0,
                    }
                } else {
                    0.0
                };

                let comm_raw = read_trim(&format!("{base}/comm")).unwrap_or_default();
                let comm: String = comm_raw.chars().take(64).collect();
                let (cmdline, argv0) = read_cmdline(&format!("{base}/cmdline"));
                let argv0_base = if argv0.is_empty() {
                    String::new()
                } else {
                    basename_of(&argv0)
                };
                let name = if comm.is_empty() {
                    if argv0_base.is_empty() {
                        format!("pid {pid}")
                    } else {
                        argv0_base
                    }
                } else if !argv0_base.is_empty()
                    && !argv0_base.contains(char::is_whitespace)
                    && argv0_base.chars().count() > comm.chars().count()
                {
                    argv0_base
                } else {
                    comm
                };

                let rss_kb = read_rss_kb(&base)
                    .or_else(|| {
                        if st.rss_pages > 0 {
                            Some(st.rss_pages * PAGE_SIZE / 1024)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                let uid = entry.metadata().map(|m| m.uid()).unwrap_or(0);
                let user = self
                    .passwd
                    .get(&uid)
                    .cloned()
                    .unwrap_or_else(|| uid.to_string());
                let is_kernel = st.is_kernel() || (cmdline.is_empty() && st.ppid == 2);
                processes.push(ProcInfo {
                    pid,
                    ppid: st.ppid,
                    name,
                    cmdline,
                    user,
                    state: st.state,
                    cpu_pct,
                    rss_kb,
                    starttime: st.starttime,
                    is_kernel,
                    is_self: pid == self.self_pid,
                });
            }
        }
        if have_cur {
            self.prev_cpu = cur_cpu;
        }
        self.prev_ticks = new_ticks;

        Snapshot {
            ready: true,
            uptime_secs,
            battery,
            temp_c,
            mem_total_kb,
            mem_used_kb,
            swap_total_kb,
            swap_used_kb,
            cpu_pct: overall,
            cores,
            load,
            zram,
            processes,
            self_pid: self.self_pid,
            ncpu,
        }
    }
}

fn spawn_poller(ctx: egui::Context, shared: Arc<Shared>) {
    let _ = thread::Builder::new()
        .name("ai35g-top-poll".into())
        .spawn(move || {
            let mut collector = Collector::new();
            let first = collector.take();
            *lock(&shared.snapshot) = Arc::new(first);
            ctx.request_repaint();
            loop {
                thread::sleep(Duration::from_millis(1000));
                let snap = collector.take();
                *lock(&shared.snapshot) = Arc::new(snap);
                ctx.request_repaint();
            }
        });
}

// ---------------------------------------------------------------------------
// Kill worker (SIGTERM -> wait 2 s -> SIGKILL, or immediate SIGKILL)
// ---------------------------------------------------------------------------
fn send_signal(pid: i32, sig: i32) -> io::Result<()> {
    let rc = unsafe { kill(pid, sig) };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

fn is_alive(pid: i32, starttime: u64) -> bool {
    match read_stat(pid) {
        Some(st) => {
            st.starttime == starttime && st.state != 'Z' && st.state != 'X' && st.state != 'x'
        }
        None => false,
    }
}

fn spawn_killer(ctx: egui::Context, shared: Arc<Shared>, lang: Lang) -> Sender<KillRequest> {
    let (tx, rx) = mpsc::channel::<KillRequest>();
    let _ = thread::Builder::new()
        .name("ai35g-top-kill".into())
        .spawn(move || {
            while let Ok(req) = rx.recv() {
                handle_kill(req, &shared, &ctx, lang);
            }
        });
    tx
}

fn handle_kill(req: KillRequest, shared: &Shared, ctx: &egui::Context, lang: Lang) {
    let pid = req.pid;
    let post = |kind: FeedbackKind, text: String| {
        post_feedback(
            shared,
            ctx,
            Feedback {
                pid,
                kind,
                text,
                created: Instant::now(),
            },
        );
    };
    if pid <= 2 {
        post(
            FeedbackKind::Err,
            lang.t(
                "Protegido: este processo não pode ser encerrado.",
                "Protected: this process cannot be terminated.",
            )
            .to_string(),
        );
        return;
    }
    if pid == std::process::id() as i32 {
        post(
            FeedbackKind::Err,
            lang.t("Este é o próprio aplicativo.", "This is the app itself.")
                .to_string(),
        );
        return;
    }
    let Some(st) = read_stat(pid) else {
        post(FeedbackKind::Info, lang.msg_gone(pid));
        return;
    };
    if st.is_kernel() {
        post(
            FeedbackKind::Err,
            lang.t(
                "Protegido: este processo não pode ser encerrado.",
                "Protected: this process cannot be terminated.",
            )
            .to_string(),
        );
        return;
    }
    if st.starttime != req.starttime || st.state == 'Z' || st.state == 'X' || st.state == 'x' {
        post(FeedbackKind::Info, lang.msg_gone(pid));
        return;
    }

    let post_err = |e: io::Error| {
        if e.kind() == io::ErrorKind::PermissionDenied {
            post(FeedbackKind::Err, lang.msg_permission(pid));
        } else if e.raw_os_error() == Some(3) {
            post(FeedbackKind::Info, lang.msg_gone(pid));
        } else {
            post(FeedbackKind::Err, lang.msg_failed(pid, &e));
        }
    };

    match req.mode {
        KillMode::Force => match send_signal(pid, SIGKILL) {
            Ok(()) => post(FeedbackKind::Ok, lang.msg_kill_sent(pid)),
            Err(e) => post_err(e),
        },
        KillMode::Graceful => {
            if let Err(e) = send_signal(pid, SIGTERM) {
                post_err(e);
                return;
            }
            post(FeedbackKind::Info, lang.msg_term_sent(pid));
            let deadline = Instant::now() + GRACEFUL_WAIT;
            let mut alive = true;
            while Instant::now() < deadline {
                thread::sleep(Duration::from_millis(100));
                if !is_alive(pid, st.starttime) {
                    alive = false;
                    break;
                }
            }
            if !alive {
                post(FeedbackKind::Ok, lang.msg_terminated(pid));
            } else {
                match send_signal(pid, SIGKILL) {
                    Ok(()) => post(FeedbackKind::Warn, lang.msg_kill_fallback(pid)),
                    Err(e) => post_err(e),
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Formatting helpers
// ---------------------------------------------------------------------------
fn dec_str(lang: Lang, v: f64, decimals: usize) -> String {
    let s = format!("{:.*}", decimals, v);
    if lang == Lang::Pt {
        s.replace('.', ",")
    } else {
        s
    }
}

fn fmt_kb_short(kb: u64) -> String {
    if kb >= 1024 * 1024 {
        format!("{:.1}G", kb as f64 / (1024.0 * 1024.0))
    } else if kb >= 1024 {
        format!("{:.1}M", kb as f64 / 1024.0)
    } else {
        format!("{kb}K")
    }
}

fn fmt_mem(lang: Lang, kb: u64) -> String {
    if kb >= 1024 * 1024 {
        format!("{} GB", dec_str(lang, kb as f64 / (1024.0 * 1024.0), 2))
    } else if kb >= 1024 {
        format!("{} MB", dec_str(lang, kb as f64 / 1024.0, 0))
    } else {
        format!("{kb} KB")
    }
}

fn fmt_mem_detail(lang: Lang, kb: u64) -> String {
    if kb >= 1024 * 1024 {
        format!("{} GB", dec_str(lang, kb as f64 / (1024.0 * 1024.0), 2))
    } else if kb >= 1024 {
        format!("{} MB", dec_str(lang, kb as f64 / 1024.0, 1))
    } else {
        format!("{kb} KB")
    }
}

fn fmt_uptime_short(s: u64) -> String {
    let d = s / 86400;
    let h = (s % 86400) / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {sec:02}s")
    } else {
        format!("{sec}s")
    }
}

fn fmt_uptime_long(s: u64) -> String {
    let d = s / 86400;
    let h = (s % 86400) / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {sec}s")
    } else {
        format!("{sec}s")
    }
}

fn pct_u64(used: u64, total: u64) -> f64 {
    if total == 0 {
        0.0
    } else {
        ((used as f64 / total as f64) * 100.0).clamp(0.0, 100.0)
    }
}

fn cpu_color(pct: f32) -> Color32 {
    if pct >= 85.0 {
        CORAL
    } else if pct >= 60.0 {
        AMBER
    } else {
        CYAN
    }
}

fn temp_color(temp: Option<f32>) -> Color32 {
    match temp {
        Some(t) if t >= 70.0 => CORAL,
        Some(t) if t >= 55.0 => AMBER,
        Some(_) => TEXT,
        None => MUTED,
    }
}

fn state_label(lang: Lang, state: char) -> &'static str {
    match state {
        'R' => lang.t("Executando", "Running"),
        'S' => lang.t("Dormindo", "Sleeping"),
        'D' => lang.t("Espera de E/S", "Disk sleep"),
        'I' => lang.t("Ocioso", "Idle"),
        'T' => lang.t("Parado", "Stopped"),
        't' => lang.t("Rastreando", "Tracing"),
        'Z' => lang.t("Zumbi", "Zombie"),
        'X' | 'x' => lang.t("Morto", "Dead"),
        'W' => lang.t("Paginando", "Paging"),
        'P' => lang.t("Estacionado", "Parked"),
        'K' => lang.t("Wakekill", "Wakekill"),
        _ => lang.t("Desconhecido", "Unknown"),
    }
}

fn state_color(state: char) -> Color32 {
    match state {
        'R' => EMERALD,
        'S' => CYAN,
        'D' => AMBER,
        'T' | 't' => INDIGO,
        'Z' => CORAL,
        'I' => MUTED,
        _ => MUTED,
    }
}

fn elide_to_width(ui: &egui::Ui, text: &str, font: FontId, max_w: f32) -> String {
    if max_w <= 8.0 {
        return String::new();
    }
    let p = ui.painter();
    let plain = p.layout_no_wrap(text.to_owned(), font.clone(), Color32::WHITE);
    if plain.size().x <= max_w {
        return text.to_owned();
    }
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, Color32::WHITE, max_w);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    p.layout_job(job).text().to_owned()
}

// ---------------------------------------------------------------------------
// Status / guard logic
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum BlockReason {
    Protected,
    SelfApp,
}

fn blocked_reason(p: &ProcInfo, self_pid: i32) -> Option<BlockReason> {
    if p.pid <= 2 || p.is_kernel {
        Some(BlockReason::Protected)
    } else if p.pid == self_pid {
        Some(BlockReason::SelfApp)
    } else {
        None
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Processes,
    System,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SortMode {
    Cpu,
    Memory,
    Name,
}

impl SortMode {
    fn next(self) -> Self {
        match self {
            SortMode::Cpu => SortMode::Memory,
            SortMode::Memory => SortMode::Name,
            SortMode::Name => SortMode::Cpu,
        }
    }

    fn label(self) -> &'static str {
        match self {
            SortMode::Cpu => "CPU",
            SortMode::Memory => "RAM",
            SortMode::Name => "A-Z",
        }
    }
}

fn sort_processes<'a>(procs: &'a [ProcInfo], mode: SortMode) -> Vec<&'a ProcInfo> {
    let mut v: Vec<&ProcInfo> = procs.iter().collect();
    match mode {
        SortMode::Cpu => v.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.rss_kb.cmp(&a.rss_kb))
                .then_with(|| a.pid.cmp(&b.pid))
        }),
        SortMode::Memory => v.sort_by(|a, b| {
            b.rss_kb
                .cmp(&a.rss_kb)
                .then_with(|| {
                    b.cpu_pct
                        .partial_cmp(&a.cpu_pct)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .then_with(|| a.pid.cmp(&b.pid))
        }),
        SortMode::Name => v.sort_by_cached_key(|p| (p.name.to_ascii_lowercase(), p.pid)),
    }
    v
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------
struct Selected {
    pid: i32,
    last: ProcInfo,
    alive: bool,
}

struct TopApp {
    shared: Arc<Shared>,
    kill_tx: Sender<KillRequest>,
    lang: Lang,
    tab: Tab,
    sort: SortMode,
    selected: Option<Selected>,
    pending_graceful: Option<(i32, Instant)>,
}

impl TopApp {
    fn new(cc: &eframe::CreationContext<'_>, lang: Lang) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = BG;
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, RIM);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2E, 0x3B, 0x54);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x3D, 0x4F, 0x6F);
        visuals.widgets.active.bg_fill = INDIGO;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        cc.egui_ctx.set_visuals(visuals);
        cc.egui_ctx.options_mut(|opts| {
            opts.input_options.max_click_dist = 24.0_f32;
        });
        cc.egui_ctx.all_styles_mut(|style| {
            // Solid, thin, always-visible scrollbar (touchscreens have no hover).
            let mut scroll = egui::style::ScrollStyle::solid();
            scroll.bar_width = 4.0;
            scroll.handle_min_length = 20.0;
            scroll.bar_inner_margin = 2.0;
            scroll.bar_outer_margin = 0.0;
            style.spacing.scroll = scroll;
        });

        // Prefer Noto Sans (crisp stems + full PT-BR accents) on top of egui
        // 0.38's skrifa renderer, same as Muse Watch.
        if let Ok(bytes) = fs::read("/usr/share/fonts/NotoSans-Regular.ttf")
            .or_else(|_| fs::read("/usr/share/fonts/OpenSans-Regular.ttf"))
        {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "watch_sans".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "watch_sans".to_owned());
            cc.egui_ctx.set_fonts(fonts);
        }

        let shared = Arc::new(Shared::new());
        spawn_poller(cc.egui_ctx.clone(), shared.clone());
        let kill_tx = spawn_killer(cc.egui_ctx.clone(), shared.clone(), lang);
        Self {
            shared,
            kill_tx,
            lang,
            tab: Tab::Processes,
            sort: SortMode::Cpu,
            selected: None,
            pending_graceful: None,
        }
    }
}

impl eframe::App for TopApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Poller wakes us every second; this keeps clocks fresh even if a
        // sample is slow and makes sure feedback expiry is repainted.
        ctx.request_repaint_after(Duration::from_millis(1000));
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.selected.is_some() {
                self.selected = None;
                self.pending_graceful = None;
            } else if self.tab == Tab::System {
                self.tab = Tab::Processes;
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl TopApp {
    fn draw(&mut self, ui: &mut egui::Ui) {
        let snap = self.shared.snapshot();
        let feedback = self.shared.feedback();
        let lang = self.lang;

        let mut tab_clicked = false;
        {
            let tab = &mut self.tab;
            egui::Panel::bottom("ai35g-top-nav")
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(NAV_BG)
                        .inner_margin(Margin {
                            left: SAFE_LEFT,
                            right: SAFE_RIGHT,
                            top: 5,
                            bottom: 18,
                        }),
                )
                .show(ui, |ui| {
                    let top_y = ui.max_rect().top() - 5.0_f32;
                    ui.painter().hline(
                        egui::Rangef::new(0.0, 412.0),
                        top_y,
                        Stroke::new(1.0_f32, RIM.gamma_multiply(0.7_f32)),
                    );
                    if draw_nav_bar(ui, tab, lang) {
                        tab_clicked = true;
                    }
                });
        }
        if tab_clicked {
            self.selected = None;
            self.pending_graceful = None;
        }

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin {
                left: SAFE_LEFT,
                right: SAFE_RIGHT,
                top: SAFE_TOP,
                bottom: SAFE_BOTTOM,
            }))
            .show(ui, |ui| {
                self.show_central(ui, &snap, feedback.as_ref());
            });
    }

    fn show_central(&mut self, ui: &mut egui::Ui, snap: &Snapshot, feedback: Option<&Feedback>) {
        let lang = self.lang;
        // Explicit add_space() calls govern vertical rhythm; no implicit gaps.
        ui.spacing_mut().item_spacing.y = 0.0;
        // Title row: app title on the left, battery pill on the right.
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 26.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.label(
                    RichText::new(lang.t("Gerenciador de tarefas", "Monitor"))
                        .size(17.0)
                        .color(TEXT)
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    battery_pill(ui, snap.battery.as_ref());
                });
            },
        );
        ui.add_space(5.0);

        if self.selected.is_some() {
            self.show_detail(ui, snap, feedback);
        } else {
            match self.tab {
                Tab::Processes => self.show_processes(ui, snap),
                Tab::System => Self::show_system(ui, snap, lang),
            }
        }
    }

    fn show_processes(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let lang = self.lang;
        if metrics_strip(ui, snap, self.sort, lang) {
            self.sort = self.sort.next();
        }
        ui.add_space(5.0);

        let list_h = ui.available_height();
        let selected_pid = self.selected.as_ref().map(|s| s.pid);
        let rows = sort_processes(&snap.processes, self.sort);
        let mut clicked: Option<i32> = None;

        if rows.is_empty() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), list_h), Sense::hover());
            let msg = if snap.ready {
                lang.t("Nenhum processo encontrado", "No processes found")
            } else {
                lang.t("Carregando...", "Loading...")
            };
            ui.painter()
                .text(rect.center(), Align2::CENTER_CENTER, msg, FontId::proportional(13.0), MUTED);
            return;
        }

        ui.spacing_mut().item_spacing.y = 1.5;
        egui::ScrollArea::vertical()
            .id_salt("proc-scroll")
            .max_height(list_h)
            .auto_shrink([false, false])
            .scroll_source(ScrollSource::ALL)
            .show_rows(ui, 32.0, rows.len(), |ui, range| {
                for i in range {
                    let p = rows[i];
                    if process_row(ui, p, selected_pid == Some(p.pid), lang) {
                        clicked = Some(p.pid);
                    }
                }
            });

        if let Some(pid) = clicked {
            if let Some(p) = snap.processes.iter().find(|p| p.pid == pid) {
                self.selected = Some(Selected {
                    pid,
                    last: p.clone(),
                    alive: !matches!(p.state, 'Z' | 'X' | 'x'),
                });
                self.pending_graceful = None;
            }
        }
    }

    fn show_detail(&mut self, ui: &mut egui::Ui, snap: &Snapshot, feedback: Option<&Feedback>) {
        let lang = self.lang;
        if let Some((_, t)) = self.pending_graceful {
            if t.elapsed() > PENDING_GRACEFUL_TTL {
                self.pending_graceful = None;
            }
        }
        let pending_pid = self.pending_graceful.map(|(pid, _)| pid);
        let Some(sel_pid) = self.selected.as_ref().map(|s| s.pid) else {
            return;
        };
        if let Some(sel) = self.selected.as_mut() {
            if let Some(p) = snap.processes.iter().find(|p| p.pid == sel_pid) {
                sel.last = p.clone();
                sel.alive = !matches!(p.state, 'Z' | 'X' | 'x');
            } else {
                sel.alive = false;
            }
        }
        let Some(sel) = self.selected.as_ref() else {
            return;
        };
        let p = sel.last.clone();
        let alive = sel.alive;
        let blocked = blocked_reason(&p, snap.self_pid);
        let can_act = alive && blocked.is_none();
        let pending = alive && pending_pid == Some(p.pid);

        let mut back_clicked = false;
        let mut end_clicked = false;
        let mut force_clicked = false;

        // Top row: back button + process name.
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal(|ui| {
                back_clicked = back_button(ui, 84.0, 36.0, lang);
                ui.add_space(8.0);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
                let nf = FontId::proportional(16.0);
                let name = elide_to_width(ui, &p.name, nf.clone(), rect.width());
                let col = if p.is_self { CYAN } else { TEXT };
                ui.painter()
                    .text(pos2(rect.left(), rect.center().y), Align2::LEFT_CENTER, name, nf, col);
            });
        });
        ui.add_space(8.0);

        // Info grid: PID / PPID / user, state / memory / CPU.
        let state_val = if alive {
            format!("{} ({})", state_label(lang, p.state), p.state)
        } else {
            lang.t("Encerrado", "Exited").to_string()
        };
        let state_col = if alive { state_color(p.state) } else { MUTED };
        let rss_val = fmt_mem_detail(lang, p.rss_kb);
        let cpu_val = if alive {
            format!("{}%", dec_str(lang, p.cpu_pct as f64, 1))
        } else {
            "—".to_string()
        };
        let user_val = if p.user.is_empty() {
            "—".to_string()
        } else {
            p.user.clone()
        };
        let pid_s = p.pid.to_string();
        let ppid_s = p.ppid.to_string();
        let gap = 8.0_f32;
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            let cw = ((ui.available_width() - 2.0 * gap) / 3.0).floor();
            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
            ui.horizontal(|ui| {
                info_cell(ui, cw, 32.0, "PID", &pid_s, TEXT, lang);
                info_cell(ui, cw, 32.0, "PPID", &ppid_s, TEXT, lang);
                info_cell(ui, cw, 32.0, lang.t("USUÁRIO", "USER"), &user_val, TEXT, lang);
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                info_cell(ui, cw, 32.0, lang.t("ESTADO", "STATE"), &state_val, state_col, lang);
                info_cell(ui, cw, 32.0, lang.t("MEMÓRIA", "MEMORY"), &rss_val, TEXT, lang);
                info_cell(ui, cw, 32.0, "CPU", &cpu_val, if alive { cpu_color(p.cpu_pct) } else { MUTED }, lang);
            });
        });
        ui.add_space(8.0);

        // Command card takes the remaining height so buttons stay anchored.
        let feedback_h = 36.0_f32;
        let buttons_h = 52.0_f32;
        let bottom_h = feedback_h + 8.0 + buttons_h;
        let cmd_h = (ui.available_height() - 9.0 - bottom_h).max(64.0);
        let cmd_text = if p.cmdline.is_empty() {
            format!("[{}]", p.name)
        } else {
            p.cmdline.clone()
        };
        Frame::new()
            .fill(CARD)
            .stroke(Stroke::new(1.0_f32, RIM))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height((cmd_h - 20.0).max(40.0));
                ui.label(
                    RichText::new(lang.t("COMANDO", "COMMAND"))
                        .size(9.2)
                        .color(MUTED),
                );
                ui.add_space(3.0);
                let text_h = (cmd_h - 46.0).max(20.0);
                egui::ScrollArea::vertical()
                    .id_salt("cmd-scroll")
                    .max_height(text_h)
                    .auto_shrink([false, false])
                    .scroll_source(ScrollSource::ALL)
                    .show(ui, |ui| {
                        let mut job = egui::text::LayoutJob::simple(
                            cmd_text.clone(),
                            FontId::proportional(11.5),
                            TEXT,
                            (ui.available_width() - 8.0).max(40.0),
                        );
                        job.wrap.break_anywhere = true;
                        ui.add(egui::Label::new(job));
                    });
            });
        ui.add_space(8.0);

        // Feedback / guard message line (fixed height, no layout jump).
        let fresh = feedback.filter(|f| f.pid == p.pid && f.created.elapsed() < FEEDBACK_TTL);
        let msg: Option<(String, Color32)> = if let Some(f) = fresh {
            Some((f.text.clone(), f.kind.color()))
        } else if let Some(block) = blocked {
            let text = match block {
                BlockReason::Protected => lang.t(
                    "Protegido: este processo não pode ser encerrado.",
                    "Protected: this process cannot be terminated.",
                ),
                BlockReason::SelfApp => lang.t("Este é o próprio aplicativo.", "This is the app itself."),
            };
            Some((text.to_string(), AMBER))
        } else if !alive {
            Some((
                lang.t(
                    "Este processo não está mais em execução.",
                    "This process is no longer running.",
                )
                .to_string(),
                MUTED,
            ))
        } else {
            None
        };
        let (frect, _) = ui.allocate_exact_size(vec2(ui.available_width(), feedback_h), Sense::hover());
        if let Some((text, color)) = msg {
            paint_message_pill(ui, frect, &text, color);
        }
        ui.add_space(8.0);

        // Action buttons.
        let btn_w = ((ui.available_width() - 10.0) / 2.0).floor();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.horizontal(|ui| {
                if action_button(
                    ui,
                    btn_w,
                    buttons_h,
                    lang.t("Encerrar", "End"),
                    "SIGTERM",
                    false,
                    can_act && !pending,
                ) {
                    end_clicked = true;
                }
                if action_button(
                    ui,
                    btn_w,
                    buttons_h,
                    lang.t("Forçar", "Force"),
                    "SIGKILL",
                    true,
                    can_act,
                ) {
                    force_clicked = true;
                }
            });
        });

        if back_clicked {
            self.selected = None;
            self.pending_graceful = None;
        } else if force_clicked {
            let _ = self.kill_tx.send(KillRequest {
                pid: p.pid,
                starttime: p.starttime,
                mode: KillMode::Force,
            });
            self.pending_graceful = None;
        } else if end_clicked {
            let _ = self.kill_tx.send(KillRequest {
                pid: p.pid,
                starttime: p.starttime,
                mode: KillMode::Graceful,
            });
            self.pending_graceful = Some((p.pid, Instant::now()));
        }
    }

    fn show_system(ui: &mut egui::Ui, snap: &Snapshot, lang: Lang) {
        let h = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt("sys-scroll")
            .max_height(h)
            .auto_shrink([false, false])
            .scroll_source(ScrollSource::ALL)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                // CPU card: overall + per-core bars.
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("CPU").size(13.0).color(TEXT).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{:.0}%", snap.cpu_pct))
                                    .size(16.0)
                                    .color(cpu_color(snap.cpu_pct))
                                    .strong(),
                            );
                            let core_txt = match lang {
                                Lang::Pt => format!("{} núcleos", snap.ncpu),
                                Lang::En => format!("{} cores", snap.ncpu),
                            };
                            ui.label(RichText::new(core_txt).size(10.0).color(MUTED));
                        });
                    });
                    ui.add_space(4.0);
                    if snap.cores.is_empty() {
                        core_row(ui, "CPU", snap.cpu_pct);
                    } else {
                        for (i, &pct) in snap.cores.iter().enumerate() {
                            core_row(ui, &format!("CPU {i}"), pct);
                        }
                    }
                });
                ui.add_space(7.0);

                // Memory card: RAM, swap, ZRAM.
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(lang.t("Memória", "Memory")).size(13.0).color(TEXT).strong());
                    ui.add_space(5.0);

                    let ram_pct = pct_u64(snap.mem_used_kb, snap.mem_total_kb);
                    let ram_val = format!(
                        "{} / {} · {:.0}%",
                        fmt_mem(lang, snap.mem_used_kb),
                        fmt_mem(lang, snap.mem_total_kb),
                        ram_pct
                    );
                    let ram_col = if ram_pct >= 85.0 {
                        CORAL
                    } else if ram_pct >= 70.0 {
                        AMBER
                    } else {
                        INDIGO
                    };
                    metric_row(ui, "RAM", &ram_val, ram_pct, ram_col);
                    ui.add_space(5.0);

                    let swap_pct = pct_u64(snap.swap_used_kb, snap.swap_total_kb);
                    let swap_val = if snap.swap_total_kb > 0 {
                        format!(
                            "{} / {} · {:.0}%",
                            fmt_mem(lang, snap.swap_used_kb),
                            fmt_mem(lang, snap.swap_total_kb),
                            swap_pct
                        )
                    } else {
                        lang.t("sem swap", "no swap").to_string()
                    };
                    metric_row(ui, "Swap", &swap_val, swap_pct, AMBER);
                    if let Some(z) = &snap.zram {
                        ui.add_space(5.0);
                        let zp = pct_u64(z.used_kb, z.total_kb);
                        let zval = format!(
                            "{} / {} · {:.0}%",
                            fmt_mem(lang, z.used_kb),
                            fmt_mem(lang, z.total_kb),
                            zp
                        );
                        metric_row(ui, "ZRAM", &zval, zp, EMERALD);
                        if z.orig_kb > 0 && z.compr_kb > 0 {
                            ui.add_space(2.0);
                            let ratio = z.orig_kb as f64 / z.compr_kb.max(1) as f64;
                            let line = match lang {
                                Lang::Pt => format!(
                                    "{} comprimidos em {} ({})",
                                    fmt_mem(lang, z.orig_kb),
                                    fmt_mem(lang, z.compr_kb),
                                    format!("{}x", dec_str(lang, ratio, 1))
                                ),
                                Lang::En => format!(
                                    "{} compressed to {} ({})",
                                    fmt_mem(lang, z.orig_kb),
                                    fmt_mem(lang, z.compr_kb),
                                    format!("{}x", dec_str(lang, ratio, 1))
                                ),
                            };
                            ui.add(
                                egui::Label::new(RichText::new(line).size(10.0).color(MUTED)).wrap(),
                            );
                        }
                    }
                });
                ui.add_space(7.0);

                // Battery / temperature / load average / uptime card.
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let gap = 8.0_f32;
                    let cw = ((ui.available_width() - gap) / 2.0).floor();
                    ui.spacing_mut().item_spacing = vec2(gap, 0.0);

                    let (batt_val, batt_col) = match &snap.battery {
                        Some(b) => {
                            let col = if b.charging {
                                EMERALD
                            } else if b.capacity <= 15 {
                                CORAL
                            } else if b.capacity <= 30 {
                                AMBER
                            } else {
                                TEXT
                            };
                            (
                                format!("{}% · {}", b.capacity, battery_state_label(b.state, lang)),
                                col,
                            )
                        }
                        None => ("—".to_string(), MUTED),
                    };
                    let temp_val = match snap.temp_c {
                        Some(t) => format!("{}°C", dec_str(lang, t as f64, 1)),
                        None => "—".to_string(),
                    };
                    let load_val = format!(
                        "{:.2} · {:.2} · {:.2}",
                        snap.load[0], snap.load[1], snap.load[2]
                    );
                    let up_val = if snap.uptime_secs > 0 {
                        fmt_uptime_long(snap.uptime_secs)
                    } else {
                        "—".to_string()
                    };

                    ui.horizontal(|ui| {
                        info_cell(ui, cw, 32.0, lang.t("BATERIA", "BATTERY"), &batt_val, batt_col, lang);
                        info_cell(
                            ui,
                            cw,
                            32.0,
                            lang.t("TEMPERATURA", "TEMPERATURE"),
                            &temp_val,
                            temp_color(snap.temp_c),
                            lang,
                        );
                    });
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        info_cell(
                            ui,
                            cw,
                            32.0,
                            lang.t("CARGA (1/5/15 min)", "LOAD (1/5/15 min)"),
                            &load_val,
                            TEXT,
                            lang,
                        );
                        info_cell(ui, cw, 32.0, lang.t("ATIVO HÁ", "UPTIME"), &up_val, TEXT, lang);
                    });
                });
                ui.add_space(3.0);
            });
    }
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------
use eframe::egui::RichText;

fn card_frame() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, RIM))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(10))
}

fn paint_bar(p: &Painter, rect: Rect, frac: f32, color: Color32) {
    let radius = CornerRadius::same((rect.height() * 0.5_f32).clamp(1.0, 5.0) as u8);
    p.rect_filled(rect, radius, BG);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.005 && rect.width() > 2.0 {
        let min_w = rect.height().min(rect.width());
        let w = (rect.width() * f).max(min_w);
        let fill = Rect::from_min_size(rect.min, vec2(w, rect.height()));
        p.rect_filled(fill, radius, color);
    }
}

fn paint_message_pill(ui: &egui::Ui, rect: Rect, text: &str, color: Color32) {
    let p = ui.painter();
    let radius = CornerRadius::same(10);
    p.rect_filled(rect, radius, CARD);
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0_f32, color.gamma_multiply(0.55_f32)),
        egui::StrokeKind::Inside,
    );
    p.circle_filled(pos2(rect.left() + 14.0, rect.center().y), 3.5_f32, color);
    let font = FontId::proportional(10.5);
    let max_w = (rect.width() - 34.0).max(20.0);
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, max_w);
    job.wrap.max_rows = 2;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    let galley = p.layout_job(job);
    let pos = pos2(
        rect.left() + 26.0,
        rect.center().y - galley.size().y * 0.5_f32,
    );
    p.galley(pos, galley, color);
}

fn battery_pill(ui: &mut egui::Ui, battery: Option<&BatteryInfo>) {
    let (rect, _) = ui.allocate_exact_size(vec2(86.0, 26.0), Sense::hover());
    let radius = CornerRadius::same(13);
    let (cap, accent, charging, exists) = match battery {
        Some(b) => {
            let col = if b.charging {
                EMERALD
            } else if b.capacity <= 15 {
                CORAL
            } else if b.capacity <= 30 {
                AMBER
            } else {
                TEXT
            };
            (b.capacity, col, b.charging, true)
        }
        None => (0u8, MUTED, false, false),
    };
    let p = ui.painter();
    p.rect_filled(rect, radius, CARD);
    p.rect_stroke(rect, radius, Stroke::new(1.0_f32, RIM), egui::StrokeKind::Inside);
    let cy = rect.center().y;
    let icon_col = if exists {
        accent
    } else {
        MUTED.gamma_multiply(0.7_f32)
    };
    let body = Rect::from_min_size(pos2(rect.left() + 10.0, cy - 5.5), vec2(19.0, 11.0));
    p.rect_stroke(
        body,
        CornerRadius::same(2),
        Stroke::new(1.3_f32, icon_col),
        egui::StrokeKind::Inside,
    );
    p.rect_filled(
        Rect::from_min_size(pos2(body.right() + 1.0, cy - 2.5), vec2(2.0, 5.0)),
        CornerRadius::same(1),
        icon_col,
    );
    if exists && cap > 0 {
        let inner_w = (body.width() - 4.0).max(0.0);
        let w = inner_w * (cap as f32 / 100.0).clamp(0.0, 1.0);
        if w > 0.5 {
            p.rect_filled(
                Rect::from_min_size(pos2(body.left() + 2.0, body.top() + 2.0), vec2(w, body.height() - 4.0)),
                CornerRadius::same(1),
                accent,
            );
        }
    }
    let text = if exists {
        format!("{cap}%")
    } else {
        "--%".to_string()
    };
    p.text(
        pos2(rect.left() + 36.0, cy),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.5),
        if exists { accent } else { MUTED },
    );
    if charging {
        let bx = rect.right() - 14.0;
        let top = vec![
            pos2(bx + 1.8, cy - 6.0),
            pos2(bx - 2.6, cy + 0.8),
            pos2(bx + 0.2, cy + 0.8),
        ];
        let bot = vec![
            pos2(bx - 1.8, cy + 6.0),
            pos2(bx + 2.6, cy - 0.8),
            pos2(bx - 0.2, cy - 0.8),
        ];
        p.add(egui::Shape::convex_polygon(top, accent, Stroke::NONE));
        p.add(egui::Shape::convex_polygon(bot, accent, Stroke::NONE));
    }
}

fn metrics_strip(ui: &mut egui::Ui, snap: &Snapshot, sort: SortMode, lang: Lang) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
    let cell_w = w / 5.0_f32;
    let sort_rect = Rect::from_min_size(
        pos2(rect.left() + 4.0 * cell_w, rect.top()),
        vec2(cell_w, rect.height()),
    );
    let sort_resp = ui.interact(sort_rect, egui::Id::unique("ai35g-top-sort-cell"), Sense::click());
    let p = ui.painter();

    let radius = CornerRadius::same(12);
    p.rect_filled(rect, radius, CARD);
    p.rect_stroke(rect, radius, Stroke::new(1.0_f32, RIM), egui::StrokeKind::Inside);

    let ram_pct = pct_u64(snap.mem_used_kb, snap.mem_total_kb);
    let ram_col = if ram_pct >= 85.0 {
        CORAL
    } else if ram_pct >= 70.0 {
        AMBER
    } else {
        TEXT
    };
    let temp_txt = match snap.temp_c {
        Some(t) => format!("{}°C", dec_str(lang, t as f64, 1)),
        None => "—".to_string(),
    };
    let up_txt = if snap.uptime_secs > 0 {
        fmt_uptime_short(snap.uptime_secs)
    } else {
        "—".to_string()
    };
    let vals: [(&str, String, Color32); 4] = [
        ("CPU", format!("{:.0}%", snap.cpu_pct), cpu_color(snap.cpu_pct)),
        ("RAM", format!("{:.0}%", ram_pct), ram_col),
        ("TEMP", temp_txt, temp_color(snap.temp_c)),
        (lang.t("ATIVO", "UP"), up_txt, TEXT),
    ];
    let label_font = FontId::proportional(9.2);
    let value_font = FontId::proportional(12.5);
    for (i, (label, value, col)) in vals.iter().enumerate() {
        let x = rect.left() + i as f32 * cell_w;
        p.text(
            pos2(x + 10.0, rect.top() + 4.5),
            Align2::LEFT_TOP,
            *label,
            label_font.clone(),
            MUTED,
        );
        let v = elide_to_width(ui, value, value_font.clone(), cell_w - 14.0);
        p.text(
            pos2(x + 10.0, rect.top() + 17.0),
            Align2::LEFT_TOP,
            v,
            value_font.clone(),
            *col,
        );
    }
    for i in 1..5 {
        let x = rect.left() + i as f32 * cell_w;
        p.line_segment(
            [pos2(x, rect.top() + 8.0), pos2(x, rect.bottom() - 8.0)],
            Stroke::new(1.0_f32, RIM.gamma_multiply(0.75_f32)),
        );
    }

    // Sort cell (5th): tap cycles CPU -> RAM -> A-Z.
    if sort_resp.is_pointer_button_down_on() {
        p.rect_filled(sort_rect.shrink(3.0), CornerRadius::same(9), CARD_ALT);
    }
    let sx = sort_rect.left() + 9.0;
    p.text(
        pos2(sx, rect.top() + 4.5),
        Align2::LEFT_TOP,
        lang.t("ORDEM", "SORT"),
        label_font,
        MUTED,
    );
    let iy = rect.top() + 24.0;
    for (k, bw) in [8.0_f32, 5.5_f32, 3.0_f32].iter().enumerate() {
        let y = iy - 4.0 + k as f32 * 3.6;
        p.line_segment([pos2(sx, y), pos2(sx + bw, y)], Stroke::new(1.6_f32, CYAN));
    }
    let sv = elide_to_width(ui, sort.label(), value_font.clone(), cell_w - 36.0);
    p.text(
        pos2(sx + 13.0, rect.top() + 17.0),
        Align2::LEFT_TOP,
        sv,
        value_font,
        CYAN,
    );
    sort_resp.clicked()
}

fn process_row(ui: &mut egui::Ui, p: &ProcInfo, selected: bool, lang: Lang) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let fill = if selected {
        INDIGO.gamma_multiply(0.30_f32)
    } else if pressed {
        CARD_ALT
    } else {
        CARD
    };
    let radius = CornerRadius::same(9);
    {
        let pnt = ui.painter();
        pnt.rect_filled(rect, radius, fill);
        if selected {
            pnt.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0_f32, INDIGO.gamma_multiply(0.85_f32)),
                egui::StrokeKind::Inside,
            );
            let bar = Rect::from_min_size(
                pos2(rect.left() + 1.0, rect.top() + 7.0),
                vec2(3.0, rect.height() - 14.0),
            );
            pnt.rect_filled(bar, CornerRadius::same(2), INDIGO);
        }
    }
    let cy = rect.center().y;
    // Two compact lines on the left: name on top, pid/user/state below.
    let name_y = rect.top() + 10.0;
    let sub_y = rect.top() + 23.2;
    let ram_w = 54.0_f32;
    let cpu_w = 52.0_f32;
    let pad_r = 10.0_f32;
    let ram_right = rect.right() - pad_r;
    let cpu_right = ram_right - ram_w - 4.0;
    let name_left = rect.left() + 25.0;
    let name_max = (cpu_right - cpu_w - 8.0 - name_left).max(20.0);
    let name_font = FontId::proportional(12.6);
    let name_col = if p.is_self { CYAN } else { TEXT };
    let name_txt = elide_to_width(ui, &p.name, name_font.clone(), name_max);
    let sub_font = FontId::proportional(9.3);
    let sub_raw = format!("{} · {} · {}", p.pid, p.user, state_label(lang, p.state));
    let sub_txt = elide_to_width(ui, &sub_raw, sub_font.clone(), name_max);
    let cpu_font = FontId::proportional(12.0);
    let cpu_txt = format!("{}%", dec_str(lang, p.cpu_pct as f64, 1));
    let cpu_col = if p.cpu_pct >= 50.0 {
        AMBER
    } else if p.cpu_pct >= 1.0 {
        CYAN
    } else {
        MUTED
    };
    let ram_txt = fmt_kb_short(p.rss_kb);
    {
        let pnt = ui.painter();
        pnt.circle_filled(pos2(rect.left() + 15.0, name_y), 3.0_f32, state_color(p.state));
        pnt.text(pos2(name_left, name_y), Align2::LEFT_CENTER, name_txt, name_font, name_col);
        pnt.text(pos2(name_left, sub_y), Align2::LEFT_CENTER, sub_txt, sub_font, MUTED);
        pnt.text(
            pos2(cpu_right, cy),
            Align2::RIGHT_CENTER,
            cpu_txt,
            cpu_font.clone(),
            cpu_col,
        );
        pnt.text(
            pos2(ram_right, cy),
            Align2::RIGHT_CENTER,
            ram_txt,
            cpu_font,
            MUTED,
        );
    }
    resp.clicked()
}

fn core_row(ui: &mut egui::Ui, label: &str, pct: f32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 19.0), Sense::hover());
    let p = ui.painter();
    let cy = rect.center().y;
    let label_w = 42.0_f32;
    let pct_w = 44.0_f32;
    p.text(
        pos2(rect.left(), cy),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(10.5),
        MUTED,
    );
    let bar = Rect::from_min_max(
        pos2(rect.left() + label_w, cy - 3.5),
        pos2(rect.right() - pct_w - 6.0, cy + 3.5),
    );
    paint_bar(p, bar, pct / 100.0, cpu_color(pct));
    p.text(
        pos2(rect.right(), cy),
        Align2::RIGHT_CENTER,
        format!("{pct:.0}%"),
        FontId::proportional(11.5),
        TEXT,
    );
}

fn metric_row(ui: &mut egui::Ui, label: &str, value: &str, pct: f64, color: Color32) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 15.0), Sense::hover());
    {
        let p = ui.painter();
        p.text(
            pos2(rect.left(), rect.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.0),
            MUTED,
        );
        let vf = FontId::proportional(11.0);
        let v = elide_to_width(ui, value, vf.clone(), w * 0.72);
        p.text(pos2(rect.right(), rect.center().y), Align2::RIGHT_CENTER, v, vf, TEXT);
    }
    ui.add_space(3.0);
    let (brect, _) = ui.allocate_exact_size(vec2(w, 8.0), Sense::hover());
    paint_bar(ui.painter(), brect, (pct / 100.0) as f32, color);
}

fn info_cell(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    label: &str,
    value: &str,
    value_col: Color32,
    _lang: Lang,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let value_font = FontId::proportional(12.5);
    let v_txt = elide_to_width(ui, value, value_font.clone(), rect.width());
    let p = ui.painter();
    p.text(
        pos2(rect.left(), rect.top() + 1.0),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(9.2),
        MUTED,
    );
    p.text(
        pos2(rect.left(), rect.bottom() - 2.0),
        Align2::LEFT_BOTTOM,
        v_txt,
        value_font,
        value_col,
    );
}

fn back_button(ui: &mut egui::Ui, w: f32, h: f32, lang: Lang) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let pressed = resp.is_pointer_button_down_on();
    let radius = CornerRadius::same(12);
    let p = ui.painter();
    p.rect_filled(rect, radius, if pressed { CARD_ALT } else { CARD });
    p.rect_stroke(rect, radius, Stroke::new(1.0_f32, RIM), egui::StrokeKind::Inside);
    let cy = rect.center().y;
    let cx = rect.left() + 17.0;
    let st = Stroke::new(1.8_f32, CYAN);
    p.line_segment([pos2(cx + 3.0, cy - 5.0), pos2(cx - 2.0, cy)], st);
    p.line_segment([pos2(cx - 2.0, cy), pos2(cx + 3.0, cy + 5.0)], st);
    p.text(
        pos2(rect.left() + 28.0, cy),
        Align2::LEFT_CENTER,
        lang.t("Voltar", "Back"),
        FontId::proportional(13.0),
        TEXT,
    );
    resp.clicked()
}

fn action_button(
    ui: &mut egui::Ui,
    w: f32,
    h: f32,
    title: &str,
    sub: &str,
    danger: bool,
    enabled: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let radius = CornerRadius::same(14);
    let (bg0, border, title_col, sub_col) = if !enabled {
        (CARD, RIM, MUTED.gamma_multiply(0.7_f32), MUTED.gamma_multiply(0.45_f32))
    } else if danger {
        (
            CORAL.gamma_multiply(0.88_f32),
            CORAL,
            Color32::from_rgb(0xFF, 0xFF, 0xFF),
            TEXT.gamma_multiply(0.75_f32),
        )
    } else {
        (CARD_ALT, AMBER.gamma_multiply(0.65_f32), AMBER, MUTED)
    };
    let pressed = enabled && resp.is_pointer_button_down_on();
    let bg = if pressed { bg0.gamma_multiply(0.78_f32) } else { bg0 };
    let p = ui.painter();
    p.rect_filled(rect, radius, bg);
    p.rect_stroke(rect, radius, Stroke::new(1.2_f32, border), egui::StrokeKind::Inside);
    let cy = rect.center().y;
    p.text(
        pos2(rect.center().x, cy - 7.0),
        Align2::CENTER_CENTER,
        title,
        FontId::proportional(14.0),
        title_col,
    );
    p.text(
        pos2(rect.center().x, cy + 10.0),
        Align2::CENTER_CENTER,
        sub,
        FontId::proportional(9.0),
        sub_col,
    );
    enabled && resp.clicked()
}

fn draw_nav_bar(ui: &mut egui::Ui, tab: &mut Tab, lang: Lang) -> bool {
    let items: &[(Tab, &str)] = &[
        (Tab::Processes, lang.t("Processos", "Processes")),
        (Tab::System, lang.t("Sistema", "System")),
    ];
    let total_w = ui.available_width();
    let cell_w = total_w / items.len() as f32;
    let mut clicked = false;
    ui.spacing_mut().item_spacing.x = 0.0;
    ui.horizontal(|ui| {
        for &(id, lbl) in items {
            let active = *tab == id;
            let (rect, resp) = ui.allocate_exact_size(vec2(cell_w, 46.0), Sense::click());
            let plate =
                Rect::from_center_size(pos2(rect.center().x, rect.top() + 17.0), vec2(44.0, 28.0));
            if active {
                ui.painter().rect_filled(
                    plate,
                    CornerRadius::same(14),
                    INDIGO.gamma_multiply(0.32_f32),
                );
            }
            let ic = if active { CYAN } else { MUTED };
            paint_nav_icon(ui, id, plate.center(), ic);
            ui.painter().text(
                pos2(rect.center().x, rect.bottom() - 7.0),
                Align2::CENTER_CENTER,
                lbl,
                FontId::proportional(10.0),
                if active { TEXT } else { MUTED },
            );
            if resp.clicked() {
                *tab = id;
                clicked = true;
            }
        }
    });
    clicked
}

fn paint_nav_icon(ui: &egui::Ui, tab: Tab, c: Pos2, col: Color32) {
    let p = ui.painter();
    let st = Stroke::new(1.8_f32, col);
    match tab {
        Tab::Processes => {
            for dy in [-4.5_f32, 0.0_f32, 4.5_f32] {
                p.circle_filled(pos2(c.x - 6.0, c.y + dy), 1.5_f32, col);
                p.line_segment([pos2(c.x - 2.0, c.y + dy), pos2(c.x + 7.0, c.y + dy)], st);
            }
        }
        Tab::System => {
            let base_y = c.y + 5.5_f32;
            for (dx, h) in [(-5.0_f32, 5.0_f32), (-0.5_f32, 9.0_f32), (4.0_f32, 7.0_f32)] {
                let x = c.x + dx;
                p.line_segment([pos2(x, base_y), pos2(x, base_y - h)], Stroke::new(2.4_f32, col));
            }
            p.line_segment(
                [pos2(c.x - 8.5, base_y + 1.0), pos2(c.x + 8.5, base_y + 1.0)],
                Stroke::new(1.2_f32, col.gamma_multiply(0.7_f32)),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------
fn main() -> eframe::Result<()> {
    let lang = Lang::detect();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(lang.t("Gerenciador de tarefas", "Monitor"))
            .with_app_id("ai35g-top")
            .with_inner_size(Vec2::new(412.0, 502.0))
            .with_min_inner_size(Vec2::new(320.0, 320.0))
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "ai35g-top",
        options,
        Box::new(move |cc| Ok(Box::new(TopApp::new(cc, lang)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_handles_spaces_and_parens_in_comm() {
        let line = "1234 (my (weird) proc name) S 1 1234 1234 0 -1 4194304 100 0 0 0 12 34 0 0 20 0 1 0 999 123456 789 18446744073709551615 0 0 0 0 0 0 0 0 0 0 0 0 17 0 0 0 0 0 0 0 0 0 0 0 0 0 0";
        let st = parse_stat(line).expect("parse");
        assert_eq!(st.state, 'S');
        assert_eq!(st.ppid, 1);
        assert_eq!(st.flags, 4194304);
        assert_eq!(st.utime, 12);
        assert_eq!(st.stime, 34);
        assert_eq!(st.starttime, 999);
        assert_eq!(st.rss_pages, 789);
        assert!(!st.is_kernel());
    }

    #[test]
    fn kernel_thread_flag_detected() {
        let line = "2 (kthreadd) S 0 0 0 0 -1 2129984 0 0 0 0 0 0 0 0 20 0 1 0 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0";
        let st = parse_stat(line).expect("parse");
        assert!(st.is_kernel());
    }

    #[test]
    fn cpu_delta_math() {
        let prev = CpuTick { total: 1000, idle: 800 };
        let cur = CpuTick { total: 1200, idle: 900 };
        let pct = cpu_pct_delta(prev, cur);
        assert!((pct - 50.0).abs() < 0.01, "pct = {pct}");
        assert_eq!(cpu_pct_delta(cur, cur), 0.0);
    }

    #[test]
    fn formatting_helpers() {
        assert_eq!(fmt_uptime_short(0), "0s");
        assert_eq!(fmt_uptime_short(125), "2m 05s");
        assert_eq!(fmt_uptime_short(3 * 3600 + 7 * 60), "3h 07m");
        assert_eq!(fmt_uptime_short(2 * 86400 + 5 * 3600), "2d 5h");
        assert_eq!(fmt_uptime_long(3 * 3600 + 7 * 60 + 9), "3h 7m");
        assert_eq!(fmt_kb_short(512), "512K");
        assert_eq!(fmt_kb_short(24 * 1024 + 307), "24.3M");
        assert_eq!(fmt_mem(Lang::En, 1024 * 1024 + 800 * 1024), "1.78 GB");
        assert_eq!(fmt_mem(Lang::Pt, 1024 * 1024 + 800 * 1024), "1,78 GB");
        assert_eq!(dec_str(Lang::Pt, 38.56, 1), "38,6");
    }

    #[test]
    fn battery_state_parsing() {
        assert_eq!(parse_battery_state("Charging\n"), BatteryState::Charging);
        assert_eq!(parse_battery_state("Discharging"), BatteryState::Discharging);
        assert_eq!(parse_battery_state("Full"), BatteryState::Full);
        assert_eq!(parse_battery_state("Not charging"), BatteryState::NotCharging);
        assert_eq!(parse_battery_state("Unknown"), BatteryState::Unknown);
    }

    #[test]
    fn guards_protect_init_kernel_and_self() {
        let mk = |pid, is_kernel| ProcInfo {
            pid,
            is_kernel,
            ..Default::default()
        };
        assert_eq!(blocked_reason(&mk(1, false), 500), Some(BlockReason::Protected));
        assert_eq!(blocked_reason(&mk(2, true), 500), Some(BlockReason::Protected));
        assert_eq!(blocked_reason(&mk(77, true), 500), Some(BlockReason::Protected));
        assert_eq!(blocked_reason(&mk(500, false), 500), Some(BlockReason::SelfApp));
        assert_eq!(blocked_reason(&mk(501, false), 500), None);
    }

    fn sample_snapshot() -> Snapshot {
        Snapshot {
            ready: true,
            uptime_secs: 3 * 3600 + 7 * 60 + 9,
            battery: Some(BatteryInfo {
                capacity: 82,
                state: BatteryState::Charging,
                charging: true,
            }),
            temp_c: Some(38.5),
            mem_total_kb: 1866 * 1024,
            mem_used_kb: 1180 * 1024,
            swap_total_kb: 512 * 1024,
            swap_used_kb: 96 * 1024,
            cpu_pct: 23.0,
            cores: vec![12.0, 45.0, 5.0, 30.0],
            load: [1.24, 0.98, 0.72],
            zram: Some(ZramInfo {
                used_kb: 96 * 1024,
                total_kb: 512 * 1024,
                orig_kb: 250 * 1024,
                compr_kb: 94 * 1024,
            }),
            processes: vec![
                ProcInfo {
                    pid: 1,
                    ppid: 0,
                    name: "init".into(),
                    cmdline: "/sbin/init".into(),
                    user: "root".into(),
                    state: 'S',
                    cpu_pct: 0.1,
                    rss_kb: 2048,
                    starttime: 1,
                    is_kernel: false,
                    is_self: false,
                },
                ProcInfo {
                    pid: 2,
                    ppid: 0,
                    name: "kthreadd".into(),
                    cmdline: String::new(),
                    user: "root".into(),
                    state: 'S',
                    cpu_pct: 0.0,
                    rss_kb: 0,
                    starttime: 2,
                    is_kernel: true,
                    is_self: false,
                },
                ProcInfo {
                    pid: 77,
                    ppid: 2,
                    name: "kworker/0:1-events".into(),
                    cmdline: String::new(),
                    user: "root".into(),
                    state: 'I',
                    cpu_pct: 0.0,
                    rss_kb: 0,
                    starttime: 3,
                    is_kernel: true,
                    is_self: false,
                },
                ProcInfo {
                    pid: 512,
                    ppid: 1,
                    name: "lipstick".into(),
                    cmdline: "/usr/bin/lipstick -plugin qt".into(),
                    user: "ceres".into(),
                    state: 'R',
                    cpu_pct: 42.5,
                    rss_kb: 140 * 1024,
                    starttime: 100,
                    is_kernel: false,
                    is_self: false,
                },
                ProcInfo {
                    pid: 900,
                    ppid: 1,
                    name: "ai35g-top-very-long-process-name-that-needs-elision".into(),
                    cmdline: "/usr/bin/ai35g-top --a-very-long-command-line-that-should-wrap-inside-the-command-card-without-breaking-the-layout 0123456789abcdefghijklmnopqrstuvwxyz0123456789abcdefghijklmnopqrstuvwxyz".into(),
                    user: "root".into(),
                    state: 'R',
                    cpu_pct: 12.3,
                    rss_kb: 29 * 1024,
                    starttime: 200,
                    is_kernel: false,
                    is_self: true,
                },
                ProcInfo {
                    pid: 901,
                    ppid: 1,
                    name: "zombie".into(),
                    cmdline: "zombie".into(),
                    user: "1000".into(),
                    state: 'Z',
                    cpu_pct: 0.0,
                    rss_kb: 0,
                    starttime: 201,
                    is_kernel: false,
                    is_self: false,
                },
            ],
            self_pid: 900,
            ncpu: 4,
        }
    }

    fn sample_proc(pid: i32) -> ProcInfo {
        ProcInfo {
            pid,
            ppid: 1,
            name: "ghost".into(),
            cmdline: "ghost --flag".into(),
            user: "root".into(),
            state: 'S',
            cpu_pct: 0.0,
            rss_kb: 4096,
            starttime: 4242,
            is_kernel: false,
            is_self: false,
        }
    }

    fn headless_app(lang: Lang, snap: Snapshot) -> TopApp {
        let shared = Arc::new(Shared::new());
        *lock(&shared.snapshot) = Arc::new(snap);
        let (tx, _rx) = mpsc::channel();
        TopApp {
            shared,
            kill_tx: tx,
            lang,
            tab: Tab::Processes,
            sort: SortMode::Cpu,
            selected: None,
            pending_graceful: None,
        }
    }

    fn run_frame(ctx: &egui::Context, app: &mut TopApp) -> egui::FullOutput {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(412.0, 502.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            app.draw(ui);
        });
        // Headless test: no renderer consumes the texture deltas.
        out.textures_delta.clear();
        out
    }

    #[test]
    fn renders_all_views_without_panicking() {
        for lang in [Lang::Pt, Lang::En] {
            let ctx = egui::Context::default();
            let mut app = headless_app(lang, sample_snapshot());
            for _ in 0..3 {
                let out = run_frame(&ctx, &mut app);
                assert!(!out.shapes.is_empty());
            }
            for _ in 0..3 {
                app.sort = app.sort.next();
                let out = run_frame(&ctx, &mut app);
                assert!(!out.shapes.is_empty());
            }
            app.tab = Tab::System;
            for _ in 0..2 {
                let out = run_frame(&ctx, &mut app);
                assert!(!out.shapes.is_empty());
            }
            app.tab = Tab::Processes;
            for pid in [512, 1, 2, 77, 900, 901, 424242] {
                let p = app
                    .shared
                    .snapshot()
                    .processes
                    .iter()
                    .find(|p| p.pid == pid)
                    .cloned()
                    .unwrap_or_else(|| sample_proc(pid));
                let alive = !matches!(p.state, 'Z' | 'X' | 'x');
                app.selected = Some(Selected {
                    pid,
                    last: p,
                    alive,
                });
                let out = run_frame(&ctx, &mut app);
                assert!(!out.shapes.is_empty());
            }
            let live = app
                .shared
                .snapshot()
                .processes
                .iter()
                .find(|p| p.pid == 512)
                .cloned()
                .unwrap();
            app.selected = Some(Selected {
                pid: 512,
                last: live,
                alive: true,
            });
            for kind in [
                FeedbackKind::Info,
                FeedbackKind::Ok,
                FeedbackKind::Warn,
                FeedbackKind::Err,
            ] {
                *lock(&app.shared.feedback) = Some(Feedback {
                    pid: 512,
                    kind,
                    text: lang.msg_kill_fallback(512),
                    created: Instant::now(),
                });
                let out = run_frame(&ctx, &mut app);
                assert!(!out.shapes.is_empty());
            }
        }
    }


    fn frame_events(ctx: &egui::Context, app: &mut TopApp, events: Vec<egui::Event>) -> usize {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(412.0, 502.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            app.draw(ui);
        });
        let n = out.shapes.len();
        out.textures_delta.clear();
        n
    }

    fn click_at(ctx: &egui::Context, app: &mut TopApp, pos: Pos2) {
        let modifiers = egui::Modifiers::NONE;
        let _ = frame_events(ctx, app, vec![egui::Event::PointerMoved(pos)]);
        let _ = frame_events(
            ctx,
            app,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                },
            ],
        );
        let _ = frame_events(
            ctx,
            app,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers,
            }],
        );
    }

    #[test]
    fn touch_flow_sort_select_detail_tabs() {
        let ctx = egui::Context::default();
        let mut app = headless_app(Lang::Pt, sample_snapshot());
        for _ in 0..2 {
            let _ = run_frame(&ctx, &mut app);
        }
        // Metrics strip sort cell at (351.6, 67): cycles CPU -> RAM -> A-Z -> CPU.
        let sort_pos = pos2(352.0, 67.0);
        assert_eq!(app.sort, SortMode::Cpu);
        click_at(&ctx, &mut app, sort_pos);
        assert_eq!(app.sort, SortMode::Memory);
        click_at(&ctx, &mut app, sort_pos);
        assert_eq!(app.sort, SortMode::Name);
        click_at(&ctx, &mut app, sort_pos);
        assert_eq!(app.sort, SortMode::Cpu);

        // First row (highest CPU = lipstick, pid 512) opens the detail view.
        let row_pos = pos2(206.0, 106.0);
        click_at(&ctx, &mut app, row_pos);
        assert_eq!(app.selected.as_ref().map(|s| s.pid), Some(512));

        // Back button at top-left of the detail view returns to the list.
        click_at(&ctx, &mut app, pos2(66.0, 67.0));
        assert!(app.selected.is_none());

        // Select again, then switch to the System tab: selection resets.
        click_at(&ctx, &mut app, row_pos);
        assert_eq!(app.selected.as_ref().map(|s| s.pid), Some(512));
        click_at(&ctx, &mut app, pos2(297.0, 461.0));
        assert_eq!(app.tab, Tab::System);
        assert!(app.selected.is_none());

        // Back to Processes.
        click_at(&ctx, &mut app, pos2(115.0, 461.0));
        assert_eq!(app.tab, Tab::Processes);
    }

    #[test]
    fn kill_worker_guards_permissions_and_signals() {
        let ctx = egui::Context::default();
        let shared = Arc::new(Shared::new());

        // Protected pid 1.
        handle_kill(
            KillRequest {
                pid: 1,
                starttime: 1,
                mode: KillMode::Force,
            },
            &shared,
            &ctx,
            Lang::En,
        );
        let fb = shared.feedback().unwrap();
        assert_eq!(fb.kind, FeedbackKind::Err);
        assert!(fb.text.contains("Protected"));

        // The app itself.
        let me = std::process::id() as i32;
        handle_kill(
            KillRequest {
                pid: me,
                starttime: 0,
                mode: KillMode::Graceful,
            },
            &shared,
            &ctx,
            Lang::En,
        );
        assert_eq!(shared.feedback().unwrap().kind, FeedbackKind::Err);

        // Non-existent pid.
        *lock(&shared.feedback) = None;
        handle_kill(
            KillRequest {
                pid: 4_000_000,
                starttime: 0,
                mode: KillMode::Force,
            },
            &shared,
            &ctx,
            Lang::En,
        );
        assert_eq!(shared.feedback().unwrap().kind, FeedbackKind::Info);

        // Stale starttime must not touch a reused pid.
        *lock(&shared.feedback) = None;
        let mut sleeper = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let pid = sleeper.id() as i32;
        let st = read_stat(pid).expect("stat");
        handle_kill(
            KillRequest {
                pid,
                starttime: st.starttime.wrapping_add(1),
                mode: KillMode::Force,
            },
            &shared,
            &ctx,
            Lang::En,
        );
        assert_eq!(shared.feedback().unwrap().kind, FeedbackKind::Info);
        assert!(read_stat(pid).is_some(), "mismatched starttime must not kill");
        let _ = sleeper.kill();
        let _ = sleeper.wait();

        // SIGTERM-responsive process ends gracefully before the 2 s deadline.
        let mut sleeper2 = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep2");
        let pid2 = sleeper2.id() as i32;
        thread::sleep(Duration::from_millis(100));
        let st2 = read_stat(pid2).expect("stat2");
        *lock(&shared.feedback) = None;
        let t0 = Instant::now();
        handle_kill(
            KillRequest {
                pid: pid2,
                starttime: st2.starttime,
                mode: KillMode::Graceful,
            },
            &shared,
            &ctx,
            Lang::En,
        );
        let fb2 = shared.feedback().unwrap();
        assert_eq!(fb2.kind, FeedbackKind::Ok, "got {fb2:?}");
        assert!(t0.elapsed() < Duration::from_millis(1800));
        let _ = sleeper2.wait();

        // Process that ignores SIGTERM is SIGKILLed after the 2 s wait.
        let mut stubborn = std::process::Command::new("/bin/sh")
            .args(["-c", "trap '' TERM; while true; do sleep 1; done"])
            .spawn()
            .expect("spawn sh");
        let pid3 = stubborn.id() as i32;
        thread::sleep(Duration::from_millis(200));
        let st3 = read_stat(pid3).expect("stat3");
        *lock(&shared.feedback) = None;
        handle_kill(
            KillRequest {
                pid: pid3,
                starttime: st3.starttime,
                mode: KillMode::Graceful,
            },
            &shared,
            &ctx,
            Lang::En,
        );
        let fb3 = shared.feedback().unwrap();
        assert_eq!(fb3.kind, FeedbackKind::Warn, "got {fb3:?}");
        let mut reaped = false;
        for _ in 0..40 {
            if let Ok(Some(_)) = stubborn.try_wait() {
                reaped = true;
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert!(reaped, "stubborn child should have been killed");

        // Forcar: immediate SIGKILL.
        let mut sleeper4 = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep4");
        let pid4 = sleeper4.id() as i32;
        thread::sleep(Duration::from_millis(100));
        let st4 = read_stat(pid4).expect("stat4");
        *lock(&shared.feedback) = None;
        let t1 = Instant::now();
        handle_kill(
            KillRequest {
                pid: pid4,
                starttime: st4.starttime,
                mode: KillMode::Force,
            },
            &shared,
            &ctx,
            Lang::En,
        );
        let fb4 = shared.feedback().unwrap();
        assert_eq!(fb4.kind, FeedbackKind::Ok, "got {fb4:?}");
        assert!(t1.elapsed() < Duration::from_millis(1000));
        let _ = sleeper4.wait();
    }

    #[test]
    fn collector_reads_real_system() {
        let mut c = Collector::new();
        let s1 = c.take();
        assert!(s1.ready);
        assert!(!s1.processes.is_empty());
        assert!(s1.processes.iter().any(|p| p.pid == std::process::id() as i32 && p.is_self));
        assert!(s1.processes.iter().any(|p| p.pid == 1));
        assert!(s1.mem_total_kb > 0);
        assert!(s1.mem_used_kb <= s1.mem_total_kb);
        assert!(s1.swap_used_kb <= s1.swap_total_kb);
        assert!(!s1.cores.is_empty());
        assert!(!s1.load[0].is_nan());
        let me = s1.processes.iter().find(|p| p.is_self).unwrap();
        assert!(!me.name.is_empty());
        assert!(!me.user.is_empty());
        thread::sleep(Duration::from_millis(1100));
        let s2 = c.take();
        assert!((0.0..=100.0).contains(&s2.cpu_pct));
        for &pct in &s2.cores {
            assert!((0.0..=100.0).contains(&pct));
        }
        for p in &s2.processes {
            assert!(p.cpu_pct.is_finite() && p.cpu_pct >= 0.0);
            assert!(p.rss_kb <= s1.mem_total_kb + 1024 * 1024);
        }
        assert!(s2.processes.iter().any(|p| p.is_self));
    }
}


