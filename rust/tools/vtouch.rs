// vtouch: virtual touchscreen via /dev/uinput, driven by a FIFO of text commands.
// Usage: vtouch /tmp/vtouch.fifo
// Commands: tap X Y [hold_ms] | down X Y | move X Y | up | swipe X1 Y1 X2 Y2 [ms]
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::io::AsRawFd;
use std::thread;
use std::time::Duration;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct InputEvent { tv_sec: i64, tv_usec: i64, ev_type: u16, code: u16, value: i32 }
#[repr(C)]
struct UinputUserDev {
    name: [u8; 80], bustype: u16, vendor: u16, product: u16, version: u16, ff_effects_max: u32,
    absmax: [i32; 64], absmin: [i32; 64], absfuzz: [i32; 64], absflat: [i32; 64],
}
const EV_SYN: u16 = 0x00; const EV_KEY: u16 = 0x01; const EV_ABS: u16 = 0x03;
const SYN_REPORT: u16 = 0x00;
const BTN_TOUCH: u16 = 0x14a; const BTN_TOOL_FINGER: u16 = 0x145;
const ABS_X: u16 = 0x00; const ABS_Y: u16 = 0x01; const ABS_MT_TOUCH_MAJOR: u16 = 0x30;
const ABS_MT_SLOT: u16 = 0x2f; const ABS_MT_TRACKING_ID: u16 = 0x39;
const ABS_MT_POSITION_X: u16 = 0x35; const ABS_MT_POSITION_Y: u16 = 0x36;
const INPUT_PROP_DIRECT: u64 = 1;
const UI_DEV_CREATE: u64 = 0x5501;
const UI_SET_EVBIT: u64 = 0x40045564;
const UI_SET_KEYBIT: u64 = 0x40045565;
const UI_SET_ABSBIT: u64 = 0x40045567;
const UI_SET_PROPBIT: u64 = 0x4004556e;
const XMAX: i32 = 411; const YMAX: i32 = 501;
extern "C" { fn ioctl(fd: i32, request: u64, ...) -> i32; }

fn create_vtouch() -> Option<File> {
    let mut f = OpenOptions::new().read(true).write(true).open("/dev/uinput").ok()?;
    let fd = f.as_raw_fd();
    unsafe {
        for (req, val) in [
            (UI_SET_EVBIT, EV_KEY as u64), (UI_SET_EVBIT, EV_ABS as u64),
            (UI_SET_KEYBIT, BTN_TOUCH as u64), (UI_SET_KEYBIT, BTN_TOOL_FINGER as u64),
            (UI_SET_ABSBIT, ABS_X as u64), (UI_SET_ABSBIT, ABS_Y as u64),
            (UI_SET_ABSBIT, ABS_MT_SLOT as u64), (UI_SET_ABSBIT, ABS_MT_TRACKING_ID as u64),
            (UI_SET_ABSBIT, ABS_MT_POSITION_X as u64), (UI_SET_ABSBIT, ABS_MT_POSITION_Y as u64),
            (UI_SET_ABSBIT, ABS_MT_TOUCH_MAJOR as u64), (UI_SET_PROPBIT, INPUT_PROP_DIRECT),
        ] { if ioctl(fd, req, val) < 0 { eprintln!("ioctl {:#x} failed", req); return None; } }
    }
    let mut u = UinputUserDev {
        name: [0u8; 80], bustype: 0x06, vendor: 0x1782, product: 0x8542, version: 1, ff_effects_max: 0,
        absmax: [0; 64], absmin: [0; 64], absfuzz: [0; 64], absflat: [0; 64],
    };
    let label = b"ai35g-vtouch"; u.name[..label.len()].copy_from_slice(label);
    u.absmax[ABS_X as usize] = XMAX; u.absmax[ABS_Y as usize] = YMAX;
    u.absmax[ABS_MT_POSITION_X as usize] = XMAX; u.absmax[ABS_MT_POSITION_Y as usize] = YMAX;
    u.absmax[ABS_MT_TOUCH_MAJOR as usize] = 255;
    let bytes = unsafe { std::slice::from_raw_parts(&u as *const _ as *const u8, std::mem::size_of::<UinputUserDev>()) };
    f.write_all(bytes).ok()?;
    unsafe { if ioctl(fd, UI_DEV_CREATE) < 0 { return None; } }
    Some(f)
}

fn emit_frame(f: &mut File, evs: &[(u16, u16, i32)]) {
    let mut bytes = Vec::with_capacity((evs.len() + 1) * 24);
    for &(t, c, v) in evs {
        let ev = InputEvent { tv_sec: 0, tv_usec: 0, ev_type: t, code: c, value: v };
        bytes.extend_from_slice(unsafe {
            std::slice::from_raw_parts(&ev as *const _ as *const u8, 24)
        });
    }
    let syn = InputEvent { tv_sec: 0, tv_usec: 0, ev_type: EV_SYN, code: SYN_REPORT, value: 0 };
    bytes.extend_from_slice(unsafe {
        std::slice::from_raw_parts(&syn as *const _ as *const u8, 24)
    });
    let _ = f.write_all(&bytes);
}

fn pos_events(x: i32, y: i32) -> [(u16, u16, i32); 5] {
    [
        (EV_ABS, ABS_X, x),
        (EV_ABS, ABS_Y, y),
        (EV_ABS, ABS_MT_POSITION_X, x),
        (EV_ABS, ABS_MT_POSITION_Y, y),
        (EV_ABS, ABS_MT_TOUCH_MAJOR, 20),
    ]
}

fn pos(f: &mut File, x: i32, y: i32) {
    let mut evs = vec![(EV_ABS, ABS_MT_SLOT, 0)];
    evs.extend_from_slice(&pos_events(x, y));
    emit_frame(f, &evs);
}

fn down(f: &mut File, x: i32, y: i32) {
    let mut evs = vec![(EV_ABS, ABS_MT_SLOT, 0), (EV_ABS, ABS_MT_TRACKING_ID, 0)];
    evs.extend_from_slice(&pos_events(x, y));
    evs.push((EV_KEY, BTN_TOOL_FINGER, 1));
    evs.push((EV_KEY, BTN_TOUCH, 1));
    emit_frame(f, &evs);
}

fn up(f: &mut File) {
    emit_frame(f, &[
        (EV_ABS, ABS_MT_SLOT, 0),
        (EV_ABS, ABS_MT_TRACKING_ID, -1),
        (EV_KEY, BTN_TOUCH, 0),
        (EV_KEY, BTN_TOOL_FINGER, 0),
    ]);
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "/tmp/vtouch.fifo".to_string());
    let mut f = loop {
        if let Some(f) = create_vtouch() { break f; }
        thread::sleep(Duration::from_secs(1));
    };
    eprintln!("[vtouch] device created; FIFO {}", path);
    thread::sleep(Duration::from_millis(300));
    let mut reader: Option<BufReader<File>> = None;
    let mut line = String::new();
    let mut down_state = false;
    loop {
        if reader.is_none() {
            match File::open(&path) {
                Ok(fifo) => reader = Some(BufReader::new(fifo)),
                Err(_) => {
                    thread::sleep(Duration::from_millis(200));
                    continue;
                }
            }
        }
        line.clear();
        let n = reader.as_mut().unwrap().read_line(&mut line).unwrap_or(0);
        if n == 0 {
            // FIFO writer closed (or read error): wait for a new writer
            // instead of spinning on EOF.
            reader = None;
            thread::sleep(Duration::from_millis(100));
            continue;
        }
        let cmd = line.trim();
        if cmd.is_empty() { continue; }
        let p: Vec<&str> = cmd.split_whitespace().collect();
        match p[0] {
            "tap" => {
                let x: i32 = p.get(1).and_then(|s| s.parse().ok()).unwrap_or(206);
                let y: i32 = p.get(2).and_then(|s| s.parse().ok()).unwrap_or(251);
                let hold: u64 = p.get(3).and_then(|s| s.parse().ok()).unwrap_or(70);
                down(&mut f, x, y); thread::sleep(Duration::from_millis(hold)); up(&mut f);
                eprintln!("[vtouch] tap {} {}", x, y);
            }
            "down" => {
                let x: i32 = p.get(1).and_then(|s| s.parse().ok()).unwrap_or(206);
                let y: i32 = p.get(2).and_then(|s| s.parse().ok()).unwrap_or(251);
                down(&mut f, x, y); down_state = true; eprintln!("[vtouch] down {} {}", x, y);
            }
            "move" => {
                let x: i32 = p.get(1).and_then(|s| s.parse().ok()).unwrap_or(206);
                let y: i32 = p.get(2).and_then(|s| s.parse().ok()).unwrap_or(251);
                pos(&mut f, x, y); eprintln!("[vtouch] move {} {}", x, y);
            }
            "up" => { if down_state { up(&mut f); down_state = false; eprintln!("[vtouch] up"); } }
            "swipe" => {
                let x1: i32 = p.get(1).and_then(|s| s.parse().ok()).unwrap_or(380);
                let y1: i32 = p.get(2).and_then(|s| s.parse().ok()).unwrap_or(251);
                let x2: i32 = p.get(3).and_then(|s| s.parse().ok()).unwrap_or(30);
                let y2: i32 = p.get(4).and_then(|s| s.parse().ok()).unwrap_or(251);
                let ms: u64 = p.get(5).and_then(|s| s.parse().ok()).unwrap_or(250);
                let steps = 12u64;
                down(&mut f, x1, y1); down_state = true;
                for i in 1..=steps {
                    thread::sleep(Duration::from_millis(ms / steps));
                    let x = x1 + (x2 - x1) * i as i32 / steps as i32;
                    let y = y1 + (y2 - y1) * i as i32 / steps as i32;
                    pos(&mut f, x, y);
                }
                thread::sleep(Duration::from_millis(40));
                up(&mut f); down_state = false;
                eprintln!("[vtouch] swipe {} {} -> {} {}", x1, y1, x2, y2);
            }
            _ => eprintln!("[vtouch] unknown: {}", cmd),
        }
    }
}
