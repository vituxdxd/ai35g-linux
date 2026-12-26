use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::io::{AsRawFd, FromRawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
    fn signal(sig: i32, handler: extern "C" fn(i32)) -> usize;
}

const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;
static RUNNING: AtomicBool = AtomicBool::new(true);

extern "C" fn handle_stop(_: i32) {
    RUNNING.store(false, Ordering::SeqCst);
}

// Linux i2c-dev ioctls
const I2C_SLAVE: u64 = 0x0703;

// Linux GPIO v2 character device ioctls (aarch64)
const GPIO_V2_GET_LINE_IOCTL: u64 = 0xc250_b407;
const GPIO_V2_LINE_SET_VALUES_IOCTL: u64 = 0xc010_b40f;
const GPIO_V2_LINE_FLAG_OUTPUT: u64 = 1 << 3;
const GPIO_V2_LINE_ATTR_ID_OUTPUT_VALUES: u32 = 2;

// Hardware constants verified on Microwear ULTRA Ai 3 5G (ai35g)
const I2C1_DEV: &str = "/dev/i2c-1";
const GPIOCHIP0_DEV: &str = "/dev/gpiochip0";
const OCH1970_ADDR: u64 = 0x0d;
const OCH1970_RST_GPIO: u32 = 132;
const OCH1970_CHIP_ID: u8 = 0x48;
const PROBE_0X39_ADDR: u64 = 0x39;
const STATE_DIR: &str = "/run/ai35g-sensors";

// Optional uinput keys matching vendor DT (boot_dtb.dts och1970@0d)
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const SYN_REPORT: u16 = 0x00;
const KEY_F1: u16 = 59; // 0x3b linux,open
const KEY_F2: u16 = 60; // 0x3c linux,front
const KEY_F3: u16 = 61; // 0x3d linux,back
const KEY_F8: u16 = 66; // 0x42 linux,close
const UI_DEV_CREATE: u64 = 0x5501;
const UI_SET_EVBIT: u64 = 0x4004_5564;
const UI_SET_KEYBIT: u64 = 0x4004_5565;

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

struct GpioOut {
    _chip: File,
    line: File,
}

impl GpioOut {
    fn request(chip_path: &str, offset: u32, consumer: &str, initial_high: bool) -> Result<Self, String> {
        let chip = OpenOptions::new()
            .read(true)
            .open(chip_path)
            .map_err(|e| format!("open {chip_path}: {e}"))?;

        // struct gpio_v2_line_request (592 bytes on aarch64)
        let mut req = [0u8; 592];
        req[0..4].copy_from_slice(&offset.to_ne_bytes());
        let cb = consumer.as_bytes();
        let clen = cb.len().min(31);
        req[256..256 + clen].copy_from_slice(&cb[..clen]);
        // config.flags @ 288
        req[288..296].copy_from_slice(&GPIO_V2_LINE_FLAG_OUTPUT.to_ne_bytes());
        // config.num_attrs @ 296
        req[296..300].copy_from_slice(&1u32.to_ne_bytes());
        // config.attrs[0] @ 320: id(u32), pad(u32), values(u64), mask(u64)
        req[320..324].copy_from_slice(&GPIO_V2_LINE_ATTR_ID_OUTPUT_VALUES.to_ne_bytes());
        let val: u64 = if initial_high { 1 } else { 0 };
        req[328..336].copy_from_slice(&val.to_ne_bytes());
        req[336..344].copy_from_slice(&1u64.to_ne_bytes());
        // num_lines @ 560
        req[560..564].copy_from_slice(&1u32.to_ne_bytes());

        let rc = unsafe { ioctl(chip.as_raw_fd(), GPIO_V2_GET_LINE_IOCTL, req.as_mut_ptr()) };
        if rc < 0 {
            return Err(format!("GPIO_V2_GET_LINE_IOCTL gpio {offset}: {}", std::io::Error::last_os_error()));
        }
        let line_fd = i32::from_ne_bytes(req[588..592].try_into().unwrap());
        let line = unsafe { File::from_raw_fd(line_fd) };
        Ok(Self { _chip: chip, line })
    }

    fn set(&self, high: bool) -> Result<(), String> {
        let mut vals = [0u8; 16];
        let bits: u64 = if high { 1 } else { 0 };
        vals[0..8].copy_from_slice(&bits.to_ne_bytes());
        vals[8..16].copy_from_slice(&1u64.to_ne_bytes());
        let rc = unsafe { ioctl(self.line.as_raw_fd(), GPIO_V2_LINE_SET_VALUES_IOCTL, vals.as_mut_ptr()) };
        if rc < 0 {
            return Err(format!("GPIO_V2_LINE_SET_VALUES_IOCTL: {}", std::io::Error::last_os_error()));
        }
        Ok(())
    }
}

impl Drop for GpioOut {
    fn drop(&mut self) {
        let _ = self.set(false);
    }
}

struct I2cDev {
    file: File,
}

impl I2cDev {
    fn open(path: &str, addr: u64) -> Result<Self, String> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| format!("open {path}: {e}"))?;
        let rc = unsafe { ioctl(file.as_raw_fd(), I2C_SLAVE, addr) };
        if rc < 0 {
            return Err(format!("I2C_SLAVE 0x{addr:02x}: {}", std::io::Error::last_os_error()));
        }
        Ok(Self { file })
    }

    fn read_regs(&mut self, reg: u8, buf: &mut [u8]) -> Result<(), String> {
        self.file.write_all(&[reg]).map_err(|e| format!("i2c wr reg 0x{reg:02x}: {e}"))?;
        self.file.read_exact(buf).map_err(|e| format!("i2c rd reg 0x{reg:02x}: {e}"))?;
        Ok(())
    }

    fn write_reg(&mut self, reg: u8, val: u8) -> Result<(), String> {
        self.file.write_all(&[reg, val]).map_err(|e| format!("i2c wr 0x{reg:02x}=0x{val:02x}: {e}"))?;
        Ok(())
    }
}

struct Och1970 {
    i2c: I2cDev,
    rst: GpioOut,
    awake: bool,
}

#[derive(Copy, Clone, Debug)]
struct HallSample {
    id: u8,
    status: u16,
    x: i16,
    y: i16,
    z: i16,
}

impl Och1970 {
    fn new() -> Result<Self, String> {
        let rst = GpioOut::request(GPIOCHIP0_DEV, OCH1970_RST_GPIO, "ai35g-och1970", false)?;
        let i2c = I2cDev::open(I2C1_DEV, OCH1970_ADDR)?;
        Ok(Self { i2c, rst, awake: false })
    }

    fn wake_and_init(&mut self) -> Result<u8, String> {
        self.rst.set(true)?;
        self.awake = true;
        thread::sleep(Duration::from_millis(20));

        let mut id = [0u8; 2];
        self.i2c.read_regs(0x00, &mut id)?;
        if id[0] != OCH1970_CHIP_ID {
            let _ = self.sleep();
            return Err(format!("unexpected OCH1970 chip_id: 0x{:02x} (expected 0x{OCH1970_CHIP_ID:02x})", id[0]));
        }

        // Exact vendor init sequence on reg 0x21 (continuous mode, results in 0x2e)
        let mut c = [0u8; 1];
        self.i2c.read_regs(0x21, &mut c)?;
        let mut v = c[0] & 0xf0;
        self.i2c.write_reg(0x21, v)?;
        v |= 0x0e;
        self.i2c.write_reg(0x21, v)?;
        self.i2c.read_regs(0x21, &mut c)?;
        self.i2c.write_reg(0x21, c[0] & 0xef)?;
        self.i2c.read_regs(0x21, &mut c)?;
        self.i2c.write_reg(0x21, c[0] | 0x20)?;
        Ok(id[0])
    }

    fn read_sample(&mut self, id: u8) -> Result<HallSample, String> {
        if !self.awake {
            return Err("OCH1970 is asleep".to_string());
        }
        let deadline = Instant::now() + Duration::from_millis(120);
        let mut st = [0u8; 2];
        loop {
            self.i2c.read_regs(0x10, &mut st)?;
            if (st[1] & 0x01) != 0 {
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!("OCH1970 DRDY timeout (status=0x{:02x}{:02x})", st[0], st[1]));
            }
            thread::sleep(Duration::from_millis(10));
        }

        let mut raw = [0u8; 8];
        self.i2c.read_regs(0x17, &mut raw)?;
        let z = i16::from_be_bytes([raw[2], raw[3]]);
        let y = i16::from_be_bytes([raw[4], raw[5]]);
        let x = i16::from_be_bytes([raw[6], raw[7]]);
        Ok(HallSample {
            id,
            status: u16::from_be_bytes(st),
            x,
            y,
            z,
        })
    }

    fn sleep(&mut self) -> Result<(), String> {
        self.awake = false;
        self.rst.set(false)
    }
}

fn write_state(name: &str, content: &str) {
    let _ = fs::create_dir_all(STATE_DIR);
    let tmp = format!("{STATE_DIR}/.{name}.tmp");
    let dst = format!("{STATE_DIR}/{name}");
    if fs::write(&tmp, content).is_ok() {
        let _ = fs::rename(&tmp, &dst);
    }
}

fn create_uinput_hall() -> Option<File> {
    let mut f = OpenOptions::new().read(true).write(true).open("/dev/uinput").ok()?;
    let fd = f.as_raw_fd();
    unsafe {
        if ioctl(fd, UI_SET_EVBIT, EV_KEY as u64) < 0 { return None; }
        for key in [KEY_F1, KEY_F2, KEY_F3, KEY_F8] {
            if ioctl(fd, UI_SET_KEYBIT, key as u64) < 0 { return None; }
        }
    }
    let mut dev = UinputUserDev {
        name: [0; 80],
        bustype: 0x18, // BUS_I2C
        vendor: 0x1970,
        product: 0x0001,
        version: 1,
        ff_effects_max: 0,
        absmax: [0; 64],
        absmin: [0; 64],
        absfuzz: [0; 64],
        absflat: [0; 64],
    };
    let name = b"ai35g-och1970";
    dev.name[..name.len()].copy_from_slice(name);
    let bytes = unsafe {
        std::slice::from_raw_parts(&dev as *const UinputUserDev as *const u8, std::mem::size_of::<UinputUserDev>())
    };
    f.write_all(bytes).ok()?;
    unsafe {
        if ioctl(fd, UI_DEV_CREATE) < 0 { return None; }
    }
    Some(f)
}

fn emit_key(f: &mut File, code: u16) {
    let events = [
        InputEvent { ev_type: EV_KEY, code, value: 1, ..Default::default() },
        InputEvent { ev_type: EV_SYN, code: SYN_REPORT, value: 0, ..Default::default() },
        InputEvent { ev_type: EV_KEY, code, value: 0, ..Default::default() },
        InputEvent { ev_type: EV_SYN, code: SYN_REPORT, value: 0, ..Default::default() },
    ];
    let bytes = unsafe {
        std::slice::from_raw_parts(events.as_ptr() as *const u8, std::mem::size_of_val(&events))
    };
    let _ = f.write_all(bytes);
}

fn find_sc7a22_iio() -> Option<PathBuf> {
    for entry in fs::read_dir("/sys/bus/iio/devices").ok()?.flatten() {
        let p = entry.path();
        if let Ok(name) = fs::read_to_string(p.join("name")) {
            if name.trim() == "sc7a22" {
                return Some(p);
            }
        }
    }
    None
}

fn cmd_och_read() -> Result<(), String> {
    let mut och = Och1970::new()?;
    let id = och.wake_and_init()?;
    let sample = och.read_sample(id)?;
    och.sleep()?;
    let line = format!(
        "id=0x{:02x} status=0x{:04x} x={} y={} z={}\n",
        sample.id, sample.status, sample.x, sample.y, sample.z
    );
    write_state("och1970", &line);
    print!("{line}");
    Ok(())
}

fn cmd_och_daemon(args: &[String]) -> Result<(), String> {
    let mut interval_ms: u64 = 250;
    let mut always_on = false;
    let mut use_uinput = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--interval-ms" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    interval_ms = v.parse().unwrap_or(250).max(50);
                }
            }
            "--always-on" => always_on = true,
            "--uinput" => use_uinput = true,
            _ => {}
        }
        i += 1;
    }

    unsafe {
        signal(SIGINT, handle_stop);
        signal(SIGTERM, handle_stop);
    }

    let _ = fs::create_dir_all(STATE_DIR);
    let enable_path = format!("{STATE_DIR}/och1970_enable");
    if !Path::new(&enable_path).exists() {
        let _ = fs::write(&enable_path, if always_on { "1\n" } else { "0\n" });
    }

    let mut och = Och1970::new()?;
    let mut uinput = if use_uinput { create_uinput_hall() } else { None };
    let mut active_id: Option<u8> = None;
    let mut last_state: i8 = 0;

    while RUNNING.load(Ordering::SeqCst) {
        let enabled = always_on
            || fs::read_to_string(&enable_path)
                .map(|s| s.trim() == "1")
                .unwrap_or(false);

        if !enabled {
            if active_id.take().is_some() {
                let _ = och.sleep();
                write_state("och1970_state", "sleep\n");
            }
            thread::sleep(Duration::from_millis(1000));
            continue;
        }

        let id = match active_id {
            Some(id) => id,
            None => match och.wake_and_init() {
                Ok(id) => {
                    active_id = Some(id);
                    write_state("och1970_state", "active\n");
                    id
                }
                Err(e) => {
                    eprintln!("och1970 wake error: {e}");
                    thread::sleep(Duration::from_millis(2000));
                    continue;
                }
            },
        };

        if let Ok(s) = och.read_sample(id) {
            let line = format!(
                "id=0x{:02x} status=0x{:04x} x={} y={} z={}\n",
                s.id, s.status, s.x, s.y, s.z
            );
            write_state("och1970", &line);

            // Optional coarse flip event detection when explicitly enabled with --uinput
            if let Some(ui) = uinput.as_mut() {
                let state: i8 = if s.z < -4000 { -1 } else if s.z > 4000 { 1 } else { 0 };
                if state != 0 && state != last_state {
                    emit_key(ui, if state < 0 { KEY_F8 } else { KEY_F1 });
                    last_state = state;
                }
            }
        }
        thread::sleep(Duration::from_millis(interval_ms));
    }

    let _ = och.sleep();
    write_state("och1970_state", "stopped\n");
    Ok(())
}

fn cmd_steps_read() -> Result<(), String> {
    let dir = find_sc7a22_iio().ok_or("sc7a22 IIO device not found")?;
    let path = dir.join("in_steps_input");
    let val = fs::read_to_string(&path)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    print!("{}", val);
    Ok(())
}

fn cmd_steps_reset() -> Result<(), String> {
    let dir = find_sc7a22_iio().ok_or("sc7a22 IIO device not found")?;
    let path = dir.join("in_steps_reset");
    fs::write(&path, "1\n").map_err(|e| format!("write {}: {e}", path.display()))?;
    println!("steps reset ok");
    Ok(())
}

fn cmd_probe_0x39() -> Result<(), String> {
    let mut i2c = I2cDev::open(I2C1_DEV, PROBE_0X39_ADDR)?;
    let mut b = [0u8; 1];
    let mut nz = Vec::new();
    for r in 0x80u8..=0x9fu8 {
        i2c.read_regs(r, &mut b)?;
        if b[0] != 0 {
            nz.push(format!("{r:02x}:{:02x}", b[0]));
        }
    }
    println!("i2c-1@0x39 nonzero(0x80..0x9f): {}", if nz.is_empty() { "none".to_string() } else { nz.join(" ") });
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let res = match args.get(1).map(|s| s.as_str()).unwrap_or("och-read") {
        "och-read" => cmd_och_read(),
        "och-daemon" => cmd_och_daemon(&args[2..]),
        "steps-read" => cmd_steps_read(),
        "steps-reset" => cmd_steps_reset(),
        "probe-0x39" => cmd_probe_0x39(),
        other => Err(format!(
            "usage: ai35g-sensord <och-read|och-daemon [--interval-ms N] [--always-on] [--uinput]|steps-read|steps-reset|probe-0x39> (got {other})"
        )),
    };
    if let Err(e) = res {
        eprintln!("ai35g-sensord: {e}");
        std::process::exit(1);
    }
}
