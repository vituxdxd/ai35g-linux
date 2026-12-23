use std::env;
use std::fs;
use std::process;

fn align(n: usize, a: usize) -> usize {
    (n + a - 1) / a * a
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: ai35g-sprddtb <in.dtb> <out_sprd_dtb> [plat_id=0x2668] [sub=0x1] [rev=0x20000]");
        process::exit(1);
    }
    let dtb = fs::read(&args[1]).expect("read input dtb");
    if dtb.len() < 4 || &dtb[0..4] != b"\xd0\x0d\xfe\xed" {
        eprintln!("Input is not a valid FDT blob (bad magic)");
        process::exit(1);
    }
    let parse_u32 = |s: &str| -> u32 {
        if let Some(hex) = s.strip_prefix("0x") {
            u32::from_str_radix(hex, 16).expect("bad hex")
        } else {
            s.parse().expect("bad int")
        }
    };
    let plat = args.get(3).map(|s| parse_u32(s)).unwrap_or(0x2668);
    let sub  = args.get(4).map(|s| parse_u32(s)).unwrap_or(0x1);
    let rev  = args.get(5).map(|s| parse_u32(s)).unwrap_or(0x20000);

    let hdr_sz = 0x800usize;
    let dt_sz = align(dtb.len(), 2048);
    let mut out = vec![0u8; hdr_sz + dt_sz];
    out[0..4].copy_from_slice(b"SPRD");
    out[4..8].copy_from_slice(&1u32.to_le_bytes());       // version
    out[8..12].copy_from_slice(&1u32.to_le_bytes());      // entry count
    out[12..16].copy_from_slice(&plat.to_le_bytes());     // sprd,sc-id[0]
    out[16..20].copy_from_slice(&sub.to_le_bytes());      // sprd,sc-id[1]
    out[20..24].copy_from_slice(&rev.to_le_bytes());      // sprd,sc-id[2]
    out[24..28].copy_from_slice(&(hdr_sz as u32).to_le_bytes());
    out[28..32].copy_from_slice(&(dt_sz as u32).to_le_bytes());
    out[hdr_sz..hdr_sz + dtb.len()].copy_from_slice(&dtb);

    fs::write(&args[2], &out).expect("write sprd_dtb");
    println!("Packed SPRD DTB: {} -> {} ({} bytes, plat=0x{:x} sub=0x{:x} rev=0x{:x})",
             args[1], args[2], out.len(), plat, sub, rev);
}
