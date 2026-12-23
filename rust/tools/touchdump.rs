// touchdump: reads raw Hynitron touch frames from /dev/i2c-3 (addr 0x5a)
// using I2C_RDWR (1-byte cmd 0x00 + 33-byte read), printing only changed frames.
// Build: rustc --target aarch64-unknown-linux-musl -O touchdump.rs
use std::fs::File;
use std::os::fd::AsRawFd;
use std::time::{Duration, Instant};

#[repr(C)]
struct I2cMsg { addr: u16, flags: u16, len: u16, buf: *mut u8 }
#[repr(C)]
struct I2cRdwr { msgs: *mut I2cMsg, nmsgs: u32 }

unsafe extern "C" {
    fn ioctl(fd: i32, request: u64, ...) -> i32;
}
const I2C_RDWR: u64 = 0x0707;

fn read_frame(fd: i32, addr: u16) -> std::io::Result<[u8; 33]> {
    let mut cmd: u8 = 0x00;
    let mut buf = [0u8; 33];
    let mut msgs = [
        I2cMsg { addr, flags: 0, len: 1, buf: &mut cmd as *mut u8 },
        I2cMsg { addr, flags: 1, len: 33, buf: buf.as_mut_ptr() },
    ];
    let mut data = I2cRdwr { msgs: msgs.as_mut_ptr(), nmsgs: 2 };
    let rc = unsafe { ioctl(fd, I2C_RDWR, &mut data as *mut I2cRdwr) };
    if rc != 2 { return Err(std::io::Error::last_os_error()); }
    Ok(buf)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let addr: u16 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0x5a);
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(30);
    let f = File::open("/dev/i2c-3").expect("open /dev/i2c-3");
    let fd = f.as_raw_fd();
    println!("# touchdump addr=0x{:02x} dur={}s", addr, secs);
    let start = Instant::now();
    let mut last = [0xffu8; 33];
    while start.elapsed() < Duration::from_secs(secs) {
        match read_frame(fd, addr) {
            Ok(buf) => {
                if buf != last {
                    print!("{:8.3}s", start.elapsed().as_secs_f64());
                    for b in &buf { print!(" {:02x}", b); }
                    println!();
                    last = buf;
                }
            }
            Err(e) => { eprintln!("ERR {e}"); }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
