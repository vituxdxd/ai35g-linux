use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::thread;
use std::time::Duration;

// Linux 64-bit input_event (aarch64: timeval = 16 bytes, type = u16, code = u16, value = i32)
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

const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const EV_REL: u16 = 0x02;
const SYN_REPORT: u16 = 0x00;
const REL_X: u16 = 0x00;
const REL_WHEEL: u16 = 0x08;
const BTN_LEFT: u16 = 0x110;
const KEY_ESC: u16 = 1;
const KEY_HOME: u16 = 102;
const KEY_F9: u16 = 67;   // 0x43 side button
const KEY_F11: u16 = 87;  // 0x57 function button

// Linux uinput ioctl numbers (aarch64)
const UI_DEV_CREATE: u64 = 0x5501;
const UI_SET_EVBIT: u64 = 0x40045564;
const UI_SET_KEYBIT: u64 = 0x40045565;
const UI_SET_RELBIT: u64 = 0x40045566;

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}

fn create_uinput_crown() -> Option<File> {
    let mut f = OpenOptions::new().read(true).write(true).open("/dev/uinput").ok()?;
    let fd = f.as_raw_fd();
    unsafe {
        if ioctl(fd, UI_SET_EVBIT, EV_REL as u64) < 0 { return None; }
        if ioctl(fd, UI_SET_RELBIT, REL_WHEEL as u64) < 0 { return None; }
        if ioctl(fd, UI_SET_EVBIT, EV_KEY as u64) < 0 { return None; }
        if ioctl(fd, UI_SET_KEYBIT, BTN_LEFT as u64) < 0 { return None; }
        if ioctl(fd, UI_SET_KEYBIT, KEY_ESC as u64) < 0 { return None; }
        if ioctl(fd, UI_SET_KEYBIT, KEY_HOME as u64) < 0 { return None; }
    }
    let mut udev = UinputUserDev {
        name: [0u8; 80],
        bustype: 0x06, // BUS_VIRTUAL
        vendor: 0x1782,
        product: 0x8541,
        version: 1,
        ff_effects_max: 0,
        absmax: [0; 64],
        absmin: [0; 64],
        absfuzz: [0; 64],
        absflat: [0; 64],
    };
    let label = b"ai35g-crown";
    udev.name[..label.len()].copy_from_slice(label);
    let bytes = unsafe {
        std::slice::from_raw_parts(
            (&udev as *const UinputUserDev) as *const u8,
            std::mem::size_of::<UinputUserDev>(),
        )
    };
    f.write_all(bytes).ok()?;
    unsafe {
        if ioctl(fd, UI_DEV_CREATE) < 0 { return None; }
    }
    Some(f)
}

fn emit(f: &mut File, ev_type: u16, code: u16, value: i32) {
    let ev = InputEvent { tv_sec: 0, tv_usec: 0, ev_type, code, value };
    let syn = InputEvent { tv_sec: 0, tv_usec: 0, ev_type: EV_SYN, code: SYN_REPORT, value: 0 };
    let mut buf = [0u8; 48];
    unsafe {
        std::ptr::copy_nonoverlapping(&ev as *const _ as *const u8, buf.as_mut_ptr(), 24);
        std::ptr::copy_nonoverlapping(&syn as *const _ as *const u8, buf.as_mut_ptr().add(24), 24);
    }
    let _ = f.write_all(&buf);
}

fn find_input_by_name(target: &str) -> Option<String> {
    for i in 0..16 {
        let p = format!("/sys/class/input/event{}/device/name", i);
        if let Ok(name) = std::fs::read_to_string(&p) {
            if name.trim() == target {
                return Some(format!("/dev/input/event{}", i));
            }
        }
    }
    None
}

fn main() {
    eprintln!("[ai35g-crownd] starting rotary crown & side button bridge");
    let mut uinput = loop {
        if let Some(f) = create_uinput_crown() {
            break f;
        }
        thread::sleep(Duration::from_secs(1));
    };

    // Spawn side-button remapper thread if sprd-gpio-keys exists
    if let Some(keys_dev) = find_input_by_name("sprd-gpio-keys") {
        if let Ok(mut u_keys) = uinput.try_clone() {
            thread::spawn(move || {
                if let Ok(mut f) = File::open(&keys_dev) {
                    let mut raw = [0u8; 24];
                    while f.read_exact(&mut raw).is_ok() {
                        let ev: InputEvent = unsafe { std::ptr::read(raw.as_ptr() as *const InputEvent) };
                        if ev.ev_type == EV_KEY {
                            match ev.code {
                                KEY_F9 => emit(&mut u_keys, EV_KEY, KEY_ESC, ev.value),
                                KEY_F11 => emit(&mut u_keys, EV_KEY, KEY_HOME, ev.value),
                                _ => {}
                            }
                        }
                    }
                }
            });
        }
    }

    let rotary_path = if Path::new("/dev/input/rotary").exists() {
        "/dev/input/rotary".to_string()
    } else {
        find_input_by_name("rotary@0").unwrap_or_else(|| "/dev/input/event0".to_string())
    };
    eprintln!("[ai35g-crownd] listening on {}", rotary_path);

    loop {
        if let Ok(mut f) = File::open(&rotary_path) {
            let mut raw = [0u8; 24];
            while f.read_exact(&mut raw).is_ok() {
                let ev: InputEvent = unsafe { std::ptr::read(raw.as_ptr() as *const InputEvent) };
                if ev.ev_type == EV_REL && ev.code == REL_X && ev.value != 0 {
                    // Forward crown detents as REL_WHEEL for AsteroidOS Qt6 evdevmouse
                    emit(&mut uinput, EV_REL, REL_WHEEL, ev.value);
                }
            }
        }
        thread::sleep(Duration::from_secs(1));
    }
}
