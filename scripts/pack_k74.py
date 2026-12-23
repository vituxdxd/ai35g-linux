#!/usr/bin/env python3
import argparse, struct, subprocess, tempfile
from pathlib import Path

ap = argparse.ArgumentParser()
ap.add_argument("--kernel", required=True)
ap.add_argument("--ramdisk", required=True)
ap.add_argument("--dtb", required=True)
ap.add_argument("--out", required=True)
ap.add_argument("--shim", default="/srv/ai35g/out/kernel74/shim.bin")
ap.add_argument("--template", default="/srv/ai35g/out/kernel74/linux74-boot-v20.img")
ap.add_argument("--sprddtb", default="/srv/ai35g/rust_daemons/target/release/ai35g-sprddtb")
ap.add_argument("--avbtool", default="/srv/ai35g/avb/avbtool")
ap.add_argument("--key", default="/srv/ai35g/avb/rsa4096_vbmeta.pem")
ap.add_argument("--part-size", type=int, default=36700160)
args = ap.parse_args()

k = Path(args.kernel).read_bytes()
r = Path(args.ramdisk).read_bytes()
dtb = Path(args.dtb).read_bytes()
if dtb[:4] == b"\xd0\x0d\xfe\xed":
    with tempfile.NamedTemporaryFile(suffix=".sprddtb") as tf:
        subprocess.run([args.sprddtb, args.dtb, tf.name], check=True)
        dtb = Path(tf.name).read_bytes()
assert dtb[:4] == b"SPRD", f"DTB must have SPRD header, got magic={dtb[:4]!r}"

shim = bytearray(Path(args.shim).read_bytes())

# Update payload_len (.quad at end of shim.bin) rounded up to 16 bytes
rounded = (len(k) + 15) & ~15
assert rounded <= 0x03600000, f"Kernel too large for shim image_size: {rounded}"
shim[-8:] = struct.pack("<Q", rounded)
shimmed = bytes(shim).ljust(4096, b"\x00") + k

orig = Path(args.template).read_bytes()[:2048]
magic, _, kaddr, _, raddr, ssz, saddr, tags, psz, _, osv = struct.unpack("<8s10I", orig[:48])
assert psz == 2048
hdr = struct.pack("<8s10I", magic, len(shimmed), kaddr, len(r), raddr, 0, saddr, tags, psz, len(dtb), osv)
hdr = (hdr + orig[48:1632]).ljust(psz, b"\x00")

def pad(b):
    rem = len(b) % psz
    return b + (b"\x00" * (psz - rem) if rem else b"")

out = hdr + pad(shimmed) + pad(r) + pad(dtb)
Path(args.out).write_bytes(out)
subprocess.run([
    args.avbtool, "add_hash_footer",
    "--image", args.out,
    "--partition_name", "boot",
    "--partition_size", str(args.part_size),
    "--algorithm", "SHA256_RSA4096",
    "--key", args.key,
], check=True)
print(f"Packed & AVB-signed {args.out}: raw={len(out)} final={Path(args.out).stat().st_size} k={len(k)} (shim payload_len={rounded}) r={len(r)} dtb={len(dtb)} magic={dtb[:4].decode()}")
