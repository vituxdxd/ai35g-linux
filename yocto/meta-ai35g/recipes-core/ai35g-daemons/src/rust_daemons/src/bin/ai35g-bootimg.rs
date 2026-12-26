use std::env;
use std::fs;
use std::process;

fn align(n: usize, page: usize) -> usize {
    (n + page - 1) / page * page
}

fn write_u32_le(buf: &mut [u8], off: usize, v: u32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 6 {
        eprintln!("Usage: ai35g-bootimg <kernel> <ramdisk.gz> <sprd_dtb> <cmdline> <out_boot.img>");
        process::exit(1);
    }
    let kernel = fs::read(&args[1]).expect("read kernel");
    let ramdisk = fs::read(&args[2]).expect("read ramdisk");
    let dtb = fs::read(&args[3]).expect("read dtb");
    let cmdline = args[4].as_bytes();
    let out_path = &args[5];

    let page_sz = 2048usize;
    let mut hdr = vec![0u8; page_sz];
    hdr[0..8].copy_from_slice(b"ANDROID!");
    write_u32_le(&mut hdr, 8, kernel.len() as u32);
    write_u32_le(&mut hdr, 12, 0x0000_8000); // kernel_addr (exact watch value)
    write_u32_le(&mut hdr, 16, ramdisk.len() as u32);
    write_u32_le(&mut hdr, 20, 0x0540_0000); // ramdisk_addr (exact watch value)
    write_u32_le(&mut hdr, 24, 0);           // second_size
    write_u32_le(&mut hdr, 28, 0x00f0_0000); // second_addr
    write_u32_le(&mut hdr, 32, 0x0000_0100); // tags_addr
    write_u32_le(&mut hdr, 36, page_sz as u32);
    write_u32_le(&mut hdr, 40, dtb.len() as u32); // SPRD DT table size
    write_u32_le(&mut hdr, 44, 0x1004_013b); // os_version (matches stock watch boot.img)

    let clen = cmdline.len().min(511);
    hdr[64..64 + clen].copy_from_slice(&cmdline[..clen]);

    let mut out = Vec::with_capacity(page_sz + align(kernel.len(), page_sz) + align(ramdisk.len(), page_sz) + align(dtb.len(), page_sz));
    out.extend_from_slice(&hdr);
    out.extend_from_slice(&kernel);
    out.resize(align(out.len(), page_sz), 0);
    out.extend_from_slice(&ramdisk);
    out.resize(align(out.len(), page_sz), 0);
    out.extend_from_slice(&dtb);
    out.resize(align(out.len(), page_sz), 0);

    fs::write(out_path, &out).expect("write boot.img");
    println!("Built {} ({} bytes): kernel={} ramdisk={} dtb={}", out_path, out.len(), kernel.len(), ramdisk.len(), dtb.len());
}
