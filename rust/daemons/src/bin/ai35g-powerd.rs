use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

const PM_SYS_PART: &str = "/dev/block/platform/soc/soc:ap-ahb/20600000.sdio/by-name/pm_sys";
const PM_SYS_ALT: &str = "/dev/mmcblk0p31";
const PM_SYS_MAX_LEN: usize = 0xe400; // Exact DTB reg = <0x0 0xe400> (58,368 bytes)
const PMIC_STOP: &str = "/proc/pmic/stop";
const PMIC_LOAD: &str = "/proc/pmic/pm_sys";
const PMIC_START: &str = "/proc/pmic/start";
const PMIC_STATUS: &str = "/proc/pmic/status";
const CPTL_STOP: &str = "/proc/cptl/stop";
const BACKLIGHT_BRIGHTNESS: &str = "/sys/class/backlight/sprd_backlight/brightness";
const VIBRATOR_ENABLE: &str = "/sys/class/timed_output/vibrator/enable";
const CPUFREQ_MAX: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq";
const CPUFREQ_MIN: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_min_freq";
const CPUFREQ_GOV: &str = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor";

// Linux 64-bit uinput / FF ABI (verified against Linux 4.4 aarch64 headers)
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

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

fn write_sysfs(path: &str, val: &str) {
    if let Ok(mut f) = OpenOptions::new().write(true).open(path) {
        let _ = f.write_all(val.as_bytes());
    }
}

fn read_trim(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn spawn_vibrator_bridge() {
    if !Path::new(VIBRATOR_ENABLE).exists() {
        eprintln!("[ai35g-powerd] {} not found; skipping ffmemless vibrator bridge", VIBRATOR_ENABLE);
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
            for bit in [FF_RUMBLE, FF_PERIODIC, FF_CONSTANT, FF_SQUARE, FF_TRIANGLE, FF_SINE, FF_GAIN] {
                let _ = ioctl(fd, UI_SET_FFBIT, bit);
            }
        }
        let mut udev = UinputUserDev {
            name: [0u8; 80],
            bustype: 0x06, // BUS_VIRTUAL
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
        eprintln!("[ai35g-powerd] pm_sys partition not found");
        return;
    };

    if !Path::new(PMIC_LOAD).exists() {
        eprintln!("[ai35g-powerd] /proc/pmic/pm_sys not present");
        return;
    }

    write_sysfs(PMIC_STOP, "1");
    let mut raw = vec![0u8; PM_SYS_MAX_LEN];
    let n = match File::open(src_path).and_then(|mut f| f.read(&mut raw)) {
        Ok(n) if n > 0 => n,
        _ => {
            eprintln!("[ai35g-powerd] failed to read pm_sys firmware");
            return;
        }
    };
    raw.truncate(n);
    let trimmed = raw
        .iter()
        .rposition(|&b| b != 0 && b != 0xff)
        .map(|i| ((i + 1 + 3) & !3).min(PM_SYS_MAX_LEN))
        .unwrap_or(n);
    raw.truncate(trimmed);

    if let Ok(mut dst) = OpenOptions::new().write(true).open(PMIC_LOAD) {
        if let Err(e) = dst.write_all(&raw) {
            eprintln!("[ai35g-powerd] write pm_sys ({} bytes) failed: {}", raw.len(), e);
        } else {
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
    // Exact UNISOC VBC + SC2721 speaker & mic routes verified from stock /vendor/etc/tiny_hw.xml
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

fn tune_power_profile(screen_on: bool) {
    let allow_hotplug = Path::new("/etc/ai35g/enable-hotplug").exists();
    if screen_on {
        write_sysfs(CPUFREQ_GOV, "interactive");
        write_sysfs(CPUFREQ_MIN, "768000");
        write_sysfs(CPUFREQ_MAX, "1400000");
        if allow_hotplug {
            for cpu in 1..4 {
                write_sysfs(&format!("/sys/devices/system/cpu/cpu{}/online", cpu), "1");
            }
        }
    } else {
        write_sysfs(CPUFREQ_MIN, "768000");
        write_sysfs(CPUFREQ_MAX, "900000");
        write_sysfs(CPUFREQ_GOV, "powersave");
        if allow_hotplug {
            for cpu in 2..4 {
                write_sysfs(&format!("/sys/devices/system/cpu/cpu{}/online", cpu), "0");
            }
        }
    }
}

fn main() {
    eprintln!("[ai35g-powerd] starting UNISOC SL8541E / Cortex-A53 power & haptics manager");
    boot_pm_sys();
    ensure_lte_modem_off();
    init_alsa_mixer();
    spawn_vibrator_bridge();

    write_sysfs("/proc/sys/vm/dirty_writeback_centisecs", "1500");
    write_sysfs("/proc/sys/vm/dirty_expire_centisecs", "3000");
    write_sysfs("/proc/sys/vm/laptop_mode", "5");

    let mut last_screen_on: Option<bool> = None;
    loop {
        let br: u32 = read_trim(BACKLIGHT_BRIGHTNESS)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let screen_on = br > 0;
        if last_screen_on != Some(screen_on) {
            tune_power_profile(screen_on);
            last_screen_on = Some(screen_on);
        }
        thread::sleep(Duration::from_millis(if screen_on { 500 } else { 2000 }));
    }
}
