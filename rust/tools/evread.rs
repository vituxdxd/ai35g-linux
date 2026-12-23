// evread: prints input events from /dev/input/eventX for a duration.
// Build: rustc --target aarch64-unknown-linux-musl -O evread.rs
use std::fs::File;
use std::io::Read;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dev = args.get(1).cloned().unwrap_or_else(|| "/dev/input/event1".to_string());
    let secs: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(15);
    let mut f = File::open(&dev).expect("open input device");
    let start = Instant::now();
    let mut buf = [0u8; 24];
    while start.elapsed() < Duration::from_secs(secs) {
        if f.read_exact(&mut buf).is_err() { break; }
        let t = i64::from_ne_bytes(buf[0..8].try_into().unwrap());
        let _u = i64::from_ne_bytes(buf[8..16].try_into().unwrap());
        let ty = u16::from_ne_bytes(buf[16..18].try_into().unwrap());
        let code = u16::from_ne_bytes(buf[18..20].try_into().unwrap());
        let val = i32::from_ne_bytes(buf[20..24].try_into().unwrap());
        println!("{:8.3}s type={} code={} value={} (t={})", start.elapsed().as_secs_f64(), ty, code, val, t);
    }
}
