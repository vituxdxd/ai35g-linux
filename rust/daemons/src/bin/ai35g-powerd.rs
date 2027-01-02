use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc, Condvar, Mutex,
};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const PM_SYS_PART: &str = "/dev/block/platform/soc/soc:ap-ahb/20600000.sdio/by-name/pm_sys";
const PM_SYS_ALT: &str = "/dev/mmcblk0p31";
const PM_SYS_MAX_LEN: usize = 0xe400; // Exact DTB reg = <0x0 0xe400> (58,368 bytes)
const PMIC_STOP: &str = "/proc/pmic/stop";
const PMIC_LOAD: &str = "/proc/pmic/pm_sys";
const PMIC_START: &str = "/proc/pmic/start";
const PMIC_STATUS: &str = "/proc/pmic/status";
const CPTL_STOP: &str = "/proc/cptl/stop";
const BACKLIGHT_BRIGHTNESS: &str = "/sys/class/backlight/co5300-oled/brightness";
const VIBRATOR_ENABLE: &str = "/sys/class/timed_output/vibrator/enable";
const CPUFREQ_MAX: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq";
const CPUFREQ_MIN: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_min_freq";
const CPUFREQ_GOV: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor";
const CERES_DCONF_DIR: &str = "/home/ceres/.config/dconf";
const CERES_DCONF_DB: &str = "/home/ceres/.config/dconf/user";
const GPU_DEVFREQ: &str = "/sys/class/devfreq/60000000.gpu";
static POWER_PROFILE: AtomicU8 = AtomicU8::new(0);

// Display states reported by MCE display_status_ind
const DISP_UNKNOWN: u8 = 0;
const DISP_ON: u8 = 1;
const DISP_DIM: u8 = 2;
const DISP_OFF: u8 = 3;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct InputEvent {
    tv_sec: i64,
    tv_usec: i64,
    ev_type: u16,
    code: u16,
    value: i32,
}

#[repr(C)]
struct UinputUserDev {
    name: [u8; 80],
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
    ff_effects_max: u32,
    absmax: [i32; 64],
    absmin: [i32; 64],
    absfuzz: [i32; 64],
    absflat: [i32; 64],
}

#[repr(C)]
struct UinputFfUpload {
    request_id: u32,
    retval: i32,
    effect: [u8; 48],
    old: [u8; 48],
}

#[repr(C)]
struct UinputFfErase {
    request_id: u32,
    retval: i32,
    effect_id: u32,
}

#[repr(C)]
struct Tm {
    tm_sec: i32,
    tm_min: i32,
    tm_hour: i32,
    tm_mday: i32,
    tm_mon: i32,
    tm_year: i32,
    tm_wday: i32,
    tm_yday: i32,
    tm_isdst: i32,
    tm_gmtoff: i64,
    tm_zone: *const i8,
}

impl Default for Tm {
    fn default() -> Self {
        Self {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: std::ptr::null(),
        }
    }
}

const EV_FF: u16 = 0x15;
const EV_UINPUT: u16 = 0x0101;
const UI_FF_UPLOAD: u16 = 1;
const UI_FF_ERASE: u16 = 2;

const FF_RUMBLE: u64 = 0x50;
const FF_PERIODIC: u64 = 0x51;
const FF_CONSTANT: u64 = 0x52;
const FF_SQUARE: u64 = 0x58;
const FF_TRIANGLE: u64 = 0x59;
const FF_SINE: u64 = 0x5a;
const FF_GAIN: u64 = 0x60;

const UI_DEV_CREATE: u64 = 0x5501;
const UI_SET_EVBIT: u64 = 0x40045564;
const UI_SET_FFBIT: u64 = 0x4004556b;
const UI_BEGIN_FF_UPLOAD: u64 = 0xc06855c8;
const UI_END_FF_UPLOAD: u64 = 0x406855c9;
const UI_BEGIN_FF_ERASE: u64 = 0xc00c55ca;
const UI_END_FF_ERASE: u64 = 0x400c55cb;

#[repr(C)]
struct PollFd {
    fd: i32,
    events: i16,
    revents: i16,
}

const IN_CLOEXEC: i32 = 0x80000;
const IN_CLOSE_WRITE: u32 = 0x0000_0008;
const IN_MOVED_TO: u32 = 0x0000_0080;
const IN_CREATE: u32 = 0x0000_0100;
const POLLIN: i16 = 0x0001;

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
    fn time(tloc: *mut i64) -> i64;
    fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
    fn tzset();
    fn inotify_init1(flags: i32) -> i32;
    fn inotify_add_watch(fd: i32, pathname: *const u8, mask: u32) -> i32;
    fn poll(fds: *mut PollFd, nfds: u64, timeout: i32) -> i32;
    fn read(fd: i32, buf: *mut std::ffi::c_void, count: usize) -> isize;
}

fn write_sysfs(path: &str, val: &str) {
    if let Ok(mut f) = OpenOptions::new().write(true).open(path) {
        let _ = f.write_all(val.as_bytes());
    }
}

fn read_trim(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn local_time_parts() -> (u32, u32) {
    unsafe {
        tzset();
        let now = time(std::ptr::null_mut());
        let mut tm = Tm::default();
        if !localtime_r(&now, &mut tm).is_null() {
            let h = tm.tm_hour.clamp(0, 23) as u32;
            let m = tm.tm_min.clamp(0, 59) as u32;
            let s = tm.tm_sec.clamp(0, 59) as u32;
            return (h * 60 + m, h * 3600 + m * 60 + s);
        }
    }
    (0, 0)
}

fn secs_until_schedule_boundary(now_sec: u32, start_min: u32, end_min: u32) -> i32 {
    if start_min == end_min {
        return -1;
    }
    let delta = |target_min: u32| -> u32 {
        let target_sec = (target_min % 1440) * 60;
        if target_sec > now_sec {
            target_sec - now_sec
        } else {
            86_400 - now_sec + target_sec
        }
    };
    let next_sec = delta(start_min).min(delta(end_min)).clamp(1, 300);
    (next_sec * 1000) as i32
}

fn parse_hhmm(raw: &str, default_min: u32) -> u32 {
    let s = raw.trim().trim_matches('\'').trim_matches('"');
    if s.is_empty() {
        return default_min;
    }
    if let Some((h_str, m_str)) = s.split_once(':') {
        if let (Ok(h), Ok(m)) = (h_str.trim().parse::<u32>(), m_str.trim().parse::<u32>()) {
            return (h % 24) * 60 + (m % 60);
        }
    }
    if let Ok(h) = s.parse::<u32>() {
        return (h % 24) * 60;
    }
    default_min
}

fn is_in_schedule_window(now_min: u32, start_min: u32, end_min: u32) -> bool {
    if start_min == end_min {
        return true;
    }
    if start_min < end_min {
        now_min >= start_min && now_min < end_min
    } else {
        // Overnight wrap, e.g. 20:00 -> 05:00
        now_min >= start_min || now_min < end_min
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AodConfig {
    aod_enabled: bool,
    sched_enabled: bool,
    start_min: u32,
    end_min: u32,
    auto_screen_off: bool,
    screen_timeout: u32,
    power_profile: u8,
}

impl Default for AodConfig {
    fn default() -> Self {
        Self {
            aod_enabled: true,
            sched_enabled: false,
            start_min: 20 * 60,
            end_min: 5 * 60,
            auto_screen_off: true,
            screen_timeout: 15,
            power_profile: 0,
        }
    }
}

fn parse_timeout_secs(raw: &str, default_secs: u32) -> u32 {
    let s = raw
        .trim()
        .trim_start_matches("int32 ")
        .trim_start_matches("uint32 ")
        .trim_start_matches("double ")
        .trim_matches('\'')
        .trim_matches('"')
        .trim();
    if let Ok(v) = s.parse::<f64>() {
        if v.is_finite() && v >= 5.0 {
            return (v.round() as u32).clamp(5, 600);
        }
    }
    default_secs
}

fn read_aod_config_from_dconf() -> AodConfig {
    let mut cfg = AodConfig::default();
    let out = Command::new("/bin/su")
        .args([
            "-s",
            "/bin/sh",
            "ceres",
            "-c",
            "dconf dump /org/asteroidos/settings/",
        ])
        .output();
    let Ok(out) = out else {
        return cfg;
    };
    if !out.status.success() {
        return cfg;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        let line = line.trim();
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "always-on-display" => cfg.aod_enabled = v.trim() == "true",
                "aod-schedule-enabled" => cfg.sched_enabled = v.trim() == "true",
                "aod-schedule-start" => cfg.start_min = parse_hhmm(v, 20 * 60),
                "aod-schedule-end" => cfg.end_min = parse_hhmm(v, 5 * 60),
                "auto-screen-off" => cfg.auto_screen_off = v.trim() == "true",
                "screen-timeout" => cfg.screen_timeout = parse_timeout_secs(v, 15),
                "ai35g-power-profile" => {
                    let p = v.trim().trim_matches('\'').trim_matches('"');
                    cfg.power_profile = match p {
                        "performance" => 1,
                        "battery" => 2,
                        _ => 0,
                    };
                }
                _ => {}
            }
        }
    }
    cfg
}

fn run_mcetool(args: &[&str]) {
    let status = Command::new("/usr/sbin/mcetool").args(args).status();
    if status.is_err() {
        let _ = Command::new("/usr/bin/mcetool").args(args).status();
    }
}

fn apply_mce_lpm(enable: bool) {
    let arg = if enable {
        "--set-low-power-mode=enabled"
    } else {
        "--set-low-power-mode=disabled"
    };
    run_mcetool(&[arg]);
    eprintln!(
        "[ai35g-powerd] AOD schedule enforced: low-power-mode={}",
        if enable { "enabled" } else { "disabled" }
    );
}

fn apply_mce_auto_screen_off(enable: bool, timeout_secs: u32) {
    if enable {
        let dim_arg = format!("--set-dim-timeout={}", timeout_secs);
        run_mcetool(&[
            "--set-inhibit-mode=disabled",
            "--set-tklock-blank=enabled",
            "--set-never-blank=disabled",
            "--set-dim-timeouts=15,30,60,120,300",
            &dim_arg,
            "--set-blank-timeout=3",
        ]);
        eprintln!(
            "[ai35g-powerd] auto screen-off enabled (dim={}s, blank=+3s)",
            timeout_secs
        );
    } else {
        run_mcetool(&[
            "--set-inhibit-mode=stay-on",
            "--set-tklock-blank=disabled",
        ]);
        eprintln!("[ai35g-powerd] auto screen-off disabled (stay-on)");
    }
}

fn spawn_aod_schedule_watcher(disp_state: Arc<AtomicU8>) {
    thread::spawn(move || {
        // Wait briefly at boot for MCE and dconf to settle
        thread::sleep(Duration::from_secs(3));

        let mut last_mtime: Option<SystemTime> = fs::metadata(CERES_DCONF_DB)
            .ok()
            .and_then(|m| m.modified().ok());
        let mut cfg = read_aod_config_from_dconf();
        let mut last_applied_lpm: Option<bool> = None;
        let mut last_applied_blank: Option<(bool, u32)> = None;
        let mut last_profile: Option<u8> = None;

        let inotify_fd = unsafe { inotify_init1(IN_CLOEXEC) };
        let mut watch_added = false;
        let dir_cstr = format!("{}\0", CERES_DCONF_DIR);
        let mut ev_buf = [0u8; 4096];

        loop {
            if inotify_fd >= 0 && !watch_added && Path::new(CERES_DCONF_DIR).exists() {
                let wd = unsafe {
                    inotify_add_watch(
                        inotify_fd,
                        dir_cstr.as_ptr(),
                        IN_MOVED_TO | IN_CLOSE_WRITE | IN_CREATE,
                    )
                };
                if wd >= 0 {
                    watch_added = true;
                }
            }

            let cur_mtime = fs::metadata(CERES_DCONF_DB)
                .ok()
                .and_then(|m| m.modified().ok());
            if cur_mtime != last_mtime {
                last_mtime = cur_mtime;
                let new_cfg = read_aod_config_from_dconf();
                if new_cfg != cfg {
                    eprintln!(
                        "[ai35g-powerd] display config updated: aod={} sched={} {:02}:{:02}->{:02}:{:02} auto_off={} timeout={}s profile={}",
                        new_cfg.aod_enabled,
                        new_cfg.sched_enabled,
                        new_cfg.start_min / 60,
                        new_cfg.start_min % 60,
                        new_cfg.end_min / 60,
                        new_cfg.end_min % 60,
                        new_cfg.auto_screen_off,
                        new_cfg.screen_timeout,
                        new_cfg.power_profile
                    );
                    cfg = new_cfg;
                }
            }

            if last_profile != Some(cfg.power_profile) {
                POWER_PROFILE.store(cfg.power_profile, Ordering::Relaxed);
                let st = disp_state.load(Ordering::SeqCst);
                let active = match st {
                    DISP_ON | DISP_DIM => true,
                    DISP_OFF => false,
                    _ => {
                        let br: u32 = read_trim(BACKLIGHT_BRIGHTNESS)
                            .and_then(|s| s.parse().ok())
                            .unwrap_or(1);
                        br > 25
                    }
                };
                tune_power_profile(cfg.power_profile, active);
                last_profile = Some(cfg.power_profile);
            }

            let (now_min, now_sec) = local_time_parts();
            let want_lpm = cfg.aod_enabled
                && (!cfg.sched_enabled
                    || is_in_schedule_window(now_min, cfg.start_min, cfg.end_min));
            if last_applied_lpm != Some(want_lpm) {
                apply_mce_lpm(want_lpm);
                last_applied_lpm = Some(want_lpm);
            }

            let want_blank = (cfg.auto_screen_off, cfg.screen_timeout);
            if last_applied_blank != Some(want_blank) {
                apply_mce_auto_screen_off(want_blank.0, want_blank.1);
                last_applied_blank = Some(want_blank);
            }

            let timeout_ms = if cfg.aod_enabled && cfg.sched_enabled {
                secs_until_schedule_boundary(now_sec, cfg.start_min, cfg.end_min)
            } else {
                -1
            };

            if inotify_fd >= 0 && watch_added {
                let mut pfd = PollFd {
                    fd: inotify_fd,
                    events: POLLIN,
                    revents: 0,
                };
                let rc = unsafe { poll(&mut pfd as *mut PollFd, 1, timeout_ms) };
                if rc > 0 && (pfd.revents & POLLIN) != 0 {
                    let _ = unsafe {
                        read(
                            inotify_fd,
                            ev_buf.as_mut_ptr() as *mut std::ffi::c_void,
                            ev_buf.len(),
                        )
                    };
                    // Brief debounce for atomic dconf rename + sync
                    thread::sleep(Duration::from_millis(100));
                }
            } else {
                // Fallback only until /home/ceres/.config/dconf exists
                let sleep_ms = if timeout_ms > 0 {
                    (timeout_ms as u64).min(5_000)
                } else {
                    5_000
                };
                thread::sleep(Duration::from_millis(sleep_ms));
            }
        }
    });
}

fn query_mce_display_state() -> u8 {
    let out = Command::new("/usr/bin/dbus-send")
        .args([
            "--system",
            "--print-reply",
            "--dest=com.nokia.mce",
            "/com/nokia/mce/request",
            "com.nokia.mce.request.get_display_status",
        ])
        .output();
    if let Ok(out) = out {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains("string \"on\"") {
                return DISP_ON;
            } else if text.contains("string \"dimmed\"") {
                return DISP_DIM;
            } else if text.contains("string \"off\"") {
                return DISP_OFF;
            }
        }
    }
    DISP_UNKNOWN
}

fn update_disp_state(disp: &Arc<(Mutex<u8>, Condvar)>, atomic_st: &Arc<AtomicU8>, new_st: u8) {
    atomic_st.store(new_st, Ordering::SeqCst);
    let (lock, cvar) = &**disp;
    if let Ok(mut guard) = lock.lock() {
        if *guard != new_st {
            *guard = new_st;
            cvar.notify_all();
        }
    }
}

fn spawn_mce_display_monitor(disp: Arc<(Mutex<u8>, Condvar)>, atomic_st: Arc<AtomicU8>) {
    thread::spawn(move || loop {
        let initial = query_mce_display_state();
        if initial != DISP_UNKNOWN {
            update_disp_state(&disp, &atomic_st, initial);
        }

        let child = Command::new("/usr/bin/dbus-monitor")
            .args([
                "--system",
                "type='signal',interface='com.nokia.mce.signal',member='display_status_ind'",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        let Ok(mut child) = child else {
            thread::sleep(Duration::from_secs(5));
            continue;
        };
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if line.contains("string \"on\"") {
                    // Lift CPUfreq cap immediately on wake for zero-lag unblank!
                    write_sysfs(CPUFREQ_MAX, "1300000");
                    update_disp_state(&disp, &atomic_st, DISP_ON);
                } else if line.contains("string \"dimmed\"") {
                    update_disp_state(&disp, &atomic_st, DISP_DIM);
                } else if line.contains("string \"off\"") {
                    update_disp_state(&disp, &atomic_st, DISP_OFF);
                }
            }
        }
        let _ = child.wait();
        thread::sleep(Duration::from_secs(2));
    });
}

fn spawn_vibrator_bridge() {
    if !Path::new(VIBRATOR_ENABLE).exists() {
        eprintln!(
            "[ai35g-powerd] {} not found; skipping ffmemless vibrator bridge",
            VIBRATOR_ENABLE
        );
        return;
    }
    thread::spawn(|| {
        let mut f = loop {
            if let Ok(file) = OpenOptions::new().read(true).write(true).open("/dev/uinput") {
                break file;
            }
            thread::sleep(Duration::from_millis(500));
        };
        let fd = f.as_raw_fd();
        unsafe {
            let _ = ioctl(fd, UI_SET_EVBIT, EV_FF as u64);
            for bit in [
                FF_RUMBLE,
                FF_PERIODIC,
                FF_CONSTANT,
                FF_SQUARE,
                FF_TRIANGLE,
                FF_SINE,
                FF_GAIN,
            ] {
                let _ = ioctl(fd, UI_SET_FFBIT, bit);
            }
        }
        let mut udev = UinputUserDev {
            name: [0u8; 80],
            bustype: 0x06,
            vendor: 0x1782,
            product: 0x2721,
            version: 1,
            ff_effects_max: 16,
            absmax: [0; 64],
            absmin: [0; 64],
            absfuzz: [0; 64],
            absflat: [0; 64],
        };
        let label = b"ai35g-vibrator";
        udev.name[..label.len()].copy_from_slice(label);
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&udev as *const UinputUserDev) as *const u8,
                std::mem::size_of::<UinputUserDev>(),
            )
        };
        if f.write_all(bytes).is_err() || unsafe { ioctl(fd, UI_DEV_CREATE) } < 0 {
            eprintln!("[ai35g-powerd] failed to create uinput ff-memless vibrator");
            return;
        }
        eprintln!("[ai35g-powerd] native Rust uinput ff-memless vibrator bridge ready");

        let mut durations = [80u16; 32];
        let mut raw = [0u8; 24];
        while f.read_exact(&mut raw).is_ok() {
            let ev: InputEvent = unsafe { std::ptr::read(raw.as_ptr() as *const InputEvent) };
            match (ev.ev_type, ev.code) {
                (EV_UINPUT, UI_FF_UPLOAD) => {
                    let mut up = UinputFfUpload {
                        request_id: ev.value as u32,
                        retval: 0,
                        effect: [0u8; 48],
                        old: [0u8; 48],
                    };
                    unsafe {
                        if ioctl(fd, UI_BEGIN_FF_UPLOAD, &mut up as *mut _) == 0 {
                            let id = i16::from_ne_bytes([up.effect[2], up.effect[3]]);
                            let len = u16::from_ne_bytes([up.effect[10], up.effect[11]]);
                            if id >= 0 && (id as usize) < durations.len() {
                                durations[id as usize] = if len == 0 { 80 } else { len.min(5000) };
                            }
                            up.retval = 0;
                            let _ = ioctl(fd, UI_END_FF_UPLOAD, &mut up as *mut _);
                        }
                    }
                }
                (EV_UINPUT, UI_FF_ERASE) => {
                    let mut er = UinputFfErase {
                        request_id: ev.value as u32,
                        retval: 0,
                        effect_id: 0,
                    };
                    unsafe {
                        if ioctl(fd, UI_BEGIN_FF_ERASE, &mut er as *mut _) == 0 {
                            er.retval = 0;
                            let _ = ioctl(fd, UI_END_FF_ERASE, &mut er as *mut _);
                        }
                    }
                }
                (EV_FF, id) => {
                    if ev.value > 0 {
                        let ms = durations.get(id as usize).copied().unwrap_or(80);
                        write_sysfs(VIBRATOR_ENABLE, &ms.to_string());
                    } else {
                        write_sysfs(VIBRATOR_ENABLE, "0");
                    }
                }
                _ => {}
            }
        }
    });
}

fn boot_pm_sys() {
    if read_trim(PMIC_STATUS).as_deref() == Some("started") {
        eprintln!("[ai35g-powerd] pm_sys already running");
        return;
    }
    let src_path = if Path::new(PM_SYS_PART).exists() {
        PM_SYS_PART
    } else if Path::new(PM_SYS_ALT).exists() {
        PM_SYS_ALT
    } else {
        return;
    };
    if !Path::new(PMIC_LOAD).exists() {
        return;
    }

    write_sysfs(PMIC_STOP, "1");
    let mut raw = vec![0u8; PM_SYS_MAX_LEN];
    let n = match File::open(src_path).and_then(|mut f| f.read(&mut raw)) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    raw.truncate(n);
    let trimmed = raw
        .iter()
        .rposition(|&b| b != 0 && b != 0xff)
        .map(|i| ((i + 1 + 3) & !3).min(PM_SYS_MAX_LEN))
        .unwrap_or(n);
    raw.truncate(trimmed);

    if let Ok(mut dst) = OpenOptions::new().write(true).open(PMIC_LOAD) {
        if dst.write_all(&raw).is_ok() {
            write_sysfs(PMIC_START, "1");
            eprintln!(
                "[ai35g-powerd] pm_sys loaded ({} bytes <= 0xe400), status={:?}",
                raw.len(),
                read_trim(PMIC_STATUS)
            );
        }
    }
}

fn ensure_lte_modem_off() {
    if !Path::new("/etc/ai35g/enable-modem").exists() && Path::new(CPTL_STOP).exists() {
        write_sysfs(CPTL_STOP, "1");
        eprintln!("[ai35g-powerd] LTE modem kept powered down for maximum battery life");
    }
}

fn init_alsa_mixer() {
    if !Path::new("/usr/bin/amixer").exists() {
        return;
    }
    let controls = [
        ("VBC Switch", "1"),
        ("VBC DMA Switch", "1"),
        ("VBC INT Switch", "1"),
        ("Inter PA Config", "304"),
        ("Speaker Mute", "0"),
        ("DAC Playback Volume", "2"),
        ("SPKL Playback Volume", "2"),
        ("SPKL Mixer DACLSPKL Switch", "1"),
        ("Speaker Function", "1"),
        ("ADC LRCLK Select", "1"),
        ("ADC1 LRCLK Select", "1"),
        ("ADCL Capture Volume", "5"),
        ("ADCR Capture Volume", "5"),
        ("ADCL Mixer MainMICADCL Switch", "1"),
        ("Mic Function", "1"),
    ];
    for (ctl, val) in controls {
        let name_arg = format!("name={}", ctl);
        let _ = Command::new("/usr/bin/amixer")
            .args(["-c", "0", "cset", &name_arg, val])
            .output();
    }
    eprintln!("[ai35g-powerd] ALSA VBC/SC2721 speaker (PA=304) & mic routes initialized via cset");
}

fn tune_power_profile(profile: u8, screen_on: bool) {
    let allow_hotplug = Path::new("/etc/ai35g/enable-hotplug").exists();
    write_sysfs(CPUFREQ_GOV, "schedutil");
    write_sysfs(CPUFREQ_MIN, "768000");
    let gpu_min = format!("{}/min_freq", GPU_DEVFREQ);
    let gpu_max = format!("{}/max_freq", GPU_DEVFREQ);
    if screen_on {
        match profile {
            1 => {
                // Performance: keep big cores and GPU clocks high while awake.
                write_sysfs(CPUFREQ_MIN, "900000");
                write_sysfs(CPUFREQ_MAX, "1300000");
                write_sysfs(&gpu_min, "600000000");
                write_sysfs(&gpu_max, "680000000");
            }
            2 => {
                // Battery saver: cap CPU and GPU while awake.
                write_sysfs(CPUFREQ_MAX, "900000");
                write_sysfs(&gpu_min, "256000000");
                write_sysfs(&gpu_max, "256000000");
            }
            _ => {
                write_sysfs(CPUFREQ_MAX, "1300000");
                write_sysfs(&gpu_min, "256000000");
                write_sysfs(&gpu_max, "680000000");
            }
        }
        if allow_hotplug {
            for cpu in 1..4 {
                write_sysfs(&format!("/sys/devices/system/cpu/cpu{}/online", cpu), "1");
            }
        }
    } else {
        // Keep idle/AOD cores pinned at 768 MHz @ 0.90 V after AOD animation settles
        write_sysfs(CPUFREQ_MAX, "768000");
        write_sysfs(&gpu_min, "256000000");
        write_sysfs(&gpu_max, "256000000");
        if allow_hotplug {
            for cpu in 2..4 {
                write_sysfs(&format!("/sys/devices/system/cpu/cpu{}/online", cpu), "0");
            }
        }
    }
}

fn main() {
    eprintln!("[ai35g-powerd] starting UNISOC SL8541E / Cortex-A53 power, AOD schedule & haptics manager");
    boot_pm_sys();
    ensure_lte_modem_off();
    init_alsa_mixer();
    spawn_vibrator_bridge();

    // Leave /sys/power/mem_sleep alone: kernel cmdline defaults to s2idle and
    // ai35g-pmsys-load.service switches it to deep once CM4 pm_sys is ready.
    write_sysfs("/proc/sys/vm/dirty_writeback_centisecs", "1500");
    write_sysfs("/proc/sys/vm/dirty_expire_centisecs", "3000");

    let disp_state = Arc::new(AtomicU8::new(DISP_UNKNOWN));
    let disp_wait = Arc::new((Mutex::new(DISP_UNKNOWN), Condvar::new()));
    spawn_mce_display_monitor(Arc::clone(&disp_wait), Arc::clone(&disp_state));
    spawn_aod_schedule_watcher(Arc::clone(&disp_state));

    let mut capped = false;
    let mut off_since: Option<Instant> = None;
    let mut applied_profile: Option<u8> = None;

    tune_power_profile(POWER_PROFILE.load(Ordering::Relaxed), true);

    let (lock, cvar) = &*disp_wait;
    let mut guard = lock.lock().unwrap();
    loop {
        let st = *guard;
        let active = match st {
            DISP_ON | DISP_DIM => true,
            DISP_OFF => false,
            _ => {
                let br: u32 = read_trim(BACKLIGHT_BRIGHTNESS)
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(1);
                br > 25
            }
        };

        let profile = POWER_PROFILE.load(Ordering::Relaxed);
        if active {
            off_since = None;
            if capped || applied_profile != Some(profile) {
                tune_power_profile(profile, true);
                capped = false;
                applied_profile = Some(profile);
            }
            // Event-driven sleep: 0 wakeups until MCE display_status_ind changes
            guard = if st == DISP_UNKNOWN {
                cvar.wait_timeout(guard, Duration::from_secs(3)).unwrap().0
            } else {
                cvar.wait(guard).unwrap()
            };
        } else {
            // Wait 1.5s after entering OFF/AOD so QML fade/burn-in shift finishes at full speed
            let started = *off_since.get_or_insert_with(Instant::now);
            let grace = Duration::from_millis(1500);
            let elapsed = started.elapsed();
            if !capped && elapsed < grace {
                guard = cvar.wait_timeout(guard, grace - elapsed).unwrap().0;
            } else {
                if !capped {
                    tune_power_profile(profile, false);
                    capped = true;
                    applied_profile = Some(profile);
                }
                // Event-driven sleep: 0 wakeups while screen is OFF/AOD
                guard = if st == DISP_UNKNOWN {
                    cvar.wait_timeout(guard, Duration::from_secs(5)).unwrap().0
                } else {
                    cvar.wait(guard).unwrap()
                };
            }
        }
    }
}
