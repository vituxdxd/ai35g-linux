//! ai35g-propd: Pure 64-bit Rust Android Bionic Property Service for AsteroidOS on ULTRA Ai 3 5G.
//!
//! Replaces bloated Android /system/bin/init with a ~330 KB Cortex-A53 native Rust daemon that:
//! 1. Populates /dev/__properties__/u:object_r:default_prop:s0 & properties_serial using exact
//!    Android Bionic prop_area v0xfc6ed0ab binary trie layout (verified against watch libc.so).
//! 2. Hardlinks any contexts declared in /vendor/etc/selinux/nonplat_property_contexts so every
//!    bionic lookup resolves cleanly regardless of SELinux context prefix.
//! 3. Loads /vendor/build.prop, /vendor/default.prop, /system/build.prop, /proc/cmdline serialno,
//!    and essential sp9832e HAL routing properties (ro.hardware=sp9832e, etc.).
//! 4. Serves live property_set() updates over /dev/socket/property_service (PROP_MSG_SETPROP & SETPROP2).
//! 5. Creates /dev/block/platform/.../by-name/wcnmodem symlink for Marlin2 Wi-Fi/BT firmware loading
//!    and signals /dev/.coldboot_done for asteroid-launcher.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex};

const PROP_AREA_SIZE: usize = 128 * 1024;
const HEADER_SIZE: usize = 128;
const PROP_AREA_MAGIC: u32 = 0x504f_5250; // "PROP"
const PROP_AREA_VERSION: u32 = 0xfc6e_d0ab;
const PROP_VALUE_MAX: usize = 92;

const PROP_MSG_SETPROP: u32 = 1;
const PROP_MSG_SETPROP2: u32 = 0x0002_0001;

const PROP_DIR: &str = "/dev/__properties__";
const DEFAULT_CTX: &str = "u:object_r:default_prop:s0";

struct PropArea {
    buf: Vec<u8>,
    file: File,
}

#[inline]
fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn cmp_prop_name(a: &[u8], b: &[u8]) -> Ordering {
    match a.len().cmp(&b.len()) {
        Ordering::Equal => a.cmp(b),
        other => other,
    }
}

impl PropArea {
    fn create(path: &Path) -> std::io::Result<Self> {
        let mut buf = vec![0u8; PROP_AREA_SIZE];
        // Header:
        // +0: bytes_used = 20 (root prop_bt node, 20 bytes empty name)
        // +4: serial = 0
        // +8: magic = PROP_AREA_MAGIC
        // +12: version = PROP_AREA_VERSION
        let bytes_used: u32 = 20;
        buf[0..4].copy_from_slice(&bytes_used.to_le_bytes());
        buf[4..8].copy_from_slice(&0u32.to_le_bytes());
        buf[8..12].copy_from_slice(&PROP_AREA_MAGIC.to_le_bytes());
        buf[12..16].copy_from_slice(&PROP_AREA_VERSION.to_le_bytes());

        let _ = fs::remove_file(path);
        let mut file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(true)
            .open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o644))?;
        file.write_all(&buf)?;
        file.sync_data()?;
        Ok(Self { buf, file })
    }

    #[inline]
    fn read_u32(&self, abs_off: usize) -> u32 {
        u32::from_le_bytes(self.buf[abs_off..abs_off + 4].try_into().unwrap())
    }

    #[inline]
    fn write_u32(&mut self, abs_off: usize, val: u32) {
        self.buf[abs_off..abs_off + 4].copy_from_slice(&val.to_le_bytes());
    }

    fn alloc(&mut self, size: usize) -> Option<u32> {
        let used = self.read_u32(0) as usize;
        let aligned = align4(size);
        if HEADER_SIZE + used + aligned > PROP_AREA_SIZE {
            return None;
        }
        let off = used as u32;
        self.write_u32(0, (used + aligned) as u32);
        Some(off)
    }

    fn new_prop_bt(&mut self, name: &[u8]) -> Option<u32> {
        let off = self.alloc(20 + name.len() + 1)?;
        let abs = HEADER_SIZE + off as usize;
        self.write_u32(abs, name.len() as u32);
        self.write_u32(abs + 4, 0);
        self.write_u32(abs + 8, 0);
        self.write_u32(abs + 12, 0);
        self.write_u32(abs + 16, 0);
        self.buf[abs + 20..abs + 20 + name.len()].copy_from_slice(name);
        self.buf[abs + 20 + name.len()] = 0;
        Some(off)
    }

    fn new_prop_info(&mut self, full_name: &[u8], value: &[u8]) -> Option<u32> {
        let vlen = value.len().min(PROP_VALUE_MAX - 1);
        let off = self.alloc(96 + full_name.len() + 1)?;
        let abs = HEADER_SIZE + off as usize;
        let serial = (vlen as u32) << 24;
        self.write_u32(abs, serial);
        self.buf[abs + 4..abs + 96].fill(0);
        self.buf[abs + 4..abs + 4 + vlen].copy_from_slice(&value[..vlen]);
        self.buf[abs + 96..abs + 96 + full_name.len()].copy_from_slice(full_name);
        self.buf[abs + 96 + full_name.len()] = 0;
        Some(off)
    }

    fn find_or_insert_bt(&mut self, mut cur_off: u32, seg: &[u8]) -> Option<u32> {
        loop {
            let abs = HEADER_SIZE + cur_off as usize;
            let nlen = self.read_u32(abs) as usize;
            let cur_name = self.buf[abs + 20..abs + 20 + nlen].to_vec();
            match cmp_prop_name(seg, &cur_name) {
                Ordering::Equal => return Some(cur_off),
                Ordering::Less => {
                    let left = self.read_u32(abs + 8);
                    if left != 0 {
                        cur_off = left;
                    } else {
                        let new_off = self.new_prop_bt(seg)?;
                        self.write_u32(abs + 8, new_off);
                        return Some(new_off);
                    }
                }
                Ordering::Greater => {
                    let right = self.read_u32(abs + 12);
                    if right != 0 {
                        cur_off = right;
                    } else {
                        let new_off = self.new_prop_bt(seg)?;
                        self.write_u32(abs + 12, new_off);
                        return Some(new_off);
                    }
                }
            }
        }
    }

    fn set(&mut self, key: &str, val: &str) -> bool {
        if key.is_empty() || key.starts_with('.') || key.ends_with('.') || key.contains("..") {
            return false;
        }
        let mut cur_off: u32 = 0; // root node
        for seg in key.split('.') {
            let abs = HEADER_SIZE + cur_off as usize;
            let child = self.read_u32(abs + 16);
            if child == 0 {
                let Some(new_child) = self.new_prop_bt(seg.as_bytes()) else {
                    return false;
                };
                self.write_u32(abs + 16, new_child);
                cur_off = new_child;
            } else {
                let Some(found) = self.find_or_insert_bt(child, seg.as_bytes()) else {
                    return false;
                };
                cur_off = found;
            }
        }
        let abs = HEADER_SIZE + cur_off as usize;
        let existing_prop = self.read_u32(abs + 4);
        let vbytes = val.as_bytes();
        let vlen = vbytes.len().min(PROP_VALUE_MAX - 1);
        if existing_prop != 0 {
            let pabs = HEADER_SIZE + existing_prop as usize;
            let old_serial = self.read_u32(pabs);
            let next_counter = ((old_serial & 0x00ff_ffff) + 2) & 0x00ff_ffff;
            let new_serial = ((vlen as u32) << 24) | next_counter;
            self.buf[pabs + 4..pabs + 96].fill(0);
            self.buf[pabs + 4..pabs + 4 + vlen].copy_from_slice(&vbytes[..vlen]);
            self.write_u32(pabs, new_serial);
        } else {
            let Some(poff) = self.new_prop_info(key.as_bytes(), vbytes) else {
                return false;
            };
            self.write_u32(abs + 4, poff);
        }
        let area_serial = self.read_u32(4).wrapping_add(1);
        self.write_u32(4, area_serial);
        true
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let used = HEADER_SIZE + self.read_u32(0) as usize;
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&self.buf[..used.min(PROP_AREA_SIZE)])?;
        Ok(())
    }

    #[cfg(test)]
    fn get(&self, key: &str) -> Option<String> {
        let mut cur_off: u32 = 0;
        for seg in key.split('.') {
            let abs = HEADER_SIZE + cur_off as usize;
            let mut node = self.read_u32(abs + 16);
            if node == 0 {
                return None;
            }
            loop {
                let nabs = HEADER_SIZE + node as usize;
                let nlen = self.read_u32(nabs) as usize;
                let nname = &self.buf[nabs + 20..nabs + 20 + nlen];
                match cmp_prop_name(seg.as_bytes(), nname) {
                    Ordering::Equal => {
                        cur_off = node;
                        break;
                    }
                    Ordering::Less => {
                        node = self.read_u32(nabs + 8);
                        if node == 0 {
                            return None;
                        }
                    }
                    Ordering::Greater => {
                        node = self.read_u32(nabs + 12);
                        if node == 0 {
                            return None;
                        }
                    }
                }
            }
        }
        let abs = HEADER_SIZE + cur_off as usize;
        let poff = self.read_u32(abs + 4);
        if poff == 0 {
            return None;
        }
        let pabs = HEADER_SIZE + poff as usize;
        let serial = self.read_u32(pabs);
        let vlen = (serial >> 24) as usize;
        String::from_utf8(self.buf[pabs + 4..pabs + 4 + vlen].to_vec()).ok()
    }
}

fn load_prop_file(area: &mut PropArea, path: &str) {
    if let Ok(text) = fs::read_to_string(path) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let k = k.trim();
                let v = v.trim();
                if !k.is_empty() {
                    area.set(k, v);
                }
            }
        }
    }
}

fn read_cmdline_param(key: &str) -> Option<String> {
    let cmdline = fs::read_to_string("/proc/cmdline").ok()?;
    let prefix = format!("{key}=");
    for tok in cmdline.split_whitespace() {
        if let Some(val) = tok.strip_prefix(&prefix) {
            return Some(val.to_string());
        }
    }
    None
}

fn link_vendor_contexts(default_path: &Path) {
    let mut contexts: HashSet<String> = HashSet::new();
    for ctx_file in [
        "/vendor/etc/selinux/nonplat_property_contexts",
        "/vendor/etc/selinux/vendor_property_contexts",
        "/nonplat_property_contexts",
        "/plat_property_contexts",
    ] {
        if let Ok(text) = fs::read_to_string(ctx_file) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') {
                    continue;
                }
                let mut parts = line.split_whitespace();
                let _prefix = parts.next();
                if let Some(ctx) = parts.next() {
                    if ctx != DEFAULT_CTX && ctx.starts_with("u:object_r:") {
                        contexts.insert(ctx.to_string());
                    }
                }
            }
        }
    }
    for ctx in contexts {
        let p = Path::new(PROP_DIR).join(&ctx);
        let _ = fs::remove_file(&p);
        let _ = fs::hard_link(default_path, &p);
    }
}

fn setup_wcn_and_hw_nodes() {
    // Ensure Marlin2 WCN partition symlink exists for sprdwcn_bsp wcn_parn_parser.c
    for dir in [
        "/dev/block/platform/soc/soc:ap-ahb/20600000.sdio/by-name",
        "/dev/block/platform/sdio_emmc/by-name",
        "/dev/block/by-name",
    ] {
        let _ = fs::create_dir_all(dir);
        for (name, dev) in [
            ("gpsgl", "/dev/mmcblk0p23"),
            ("gpsbd", "/dev/mmcblk0p24"),
            ("wcnmodem", "/dev/mmcblk0p25"),
            ("pm_sys", "/dev/mmcblk0p31"),
            ("userdata", "/dev/mmcblk0p38"),
            ("vendor", "/dev/mmcblk0p35"),
            ("prodnv", "/dev/mmcblk0p1"),
            ("persist", "/dev/mmcblk0p26"),
        ] {
            let link = Path::new(dir).join(name);
            if !link.exists() {
                let _ = symlink(dev, &link);
            }
        }
    }
    // Ensure device node permissions for graphical/binder/sensor users
    for path in [
        "/dev/binder",
        "/dev/hwbinder",
        "/dev/vndbinder",
        "/dev/ashmem",
        "/dev/ion",
        "/dev/mali0",
        "/dev/adf0",
        "/dev/adf-interface0.0",
        "/dev/adf-overlay-engine0.0",
        "/dev/gsp",
        "/dev/ttyBT0",
        "/dev/vhci",
        "/sys/class/backlight/sprd_backlight/brightness",
        "/sys/class/timed_output/vibrator/enable",
    ] {
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o666));
    }
}

fn read_u32_le(s: &mut UnixStream) -> std::io::Result<u32> {
    let mut b = [0u8; 4];
    s.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn read_len_string(s: &mut UnixStream) -> std::io::Result<String> {
    let len = read_u32_le(s)? as usize;
    if len > 4096 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "too long"));
    }
    let mut b = vec![0u8; len];
    s.read_exact(&mut b)?;
    Ok(String::from_utf8_lossy(&b).trim_end_matches('\0').to_string())
}

fn handle_client(mut stream: UnixStream, area: Arc<Mutex<PropArea>>) {
    let Ok(cmd) = read_u32_le(&mut stream) else {
        return;
    };
    match cmd {
        PROP_MSG_SETPROP2 => {
            if let (Ok(name), Ok(value)) = (read_len_string(&mut stream), read_len_string(&mut stream)) {
                if let Ok(mut guard) = area.lock() {
                    guard.set(&name, &value);
                    let _ = guard.flush();
                }
                let _ = stream.write_all(&0u32.to_le_bytes()); // PROP_SUCCESS = 0
            }
        }
        PROP_MSG_SETPROP => {
            let mut msg = [0u8; 32 + 92];
            if stream.read_exact(&mut msg).is_ok() {
                let name = String::from_utf8_lossy(&msg[0..32])
                    .split('\0')
                    .next()
                    .unwrap_or("")
                    .to_string();
                let value = String::from_utf8_lossy(&msg[32..124])
                    .split('\0')
                    .next()
                    .unwrap_or("")
                    .to_string();
                if let Ok(mut guard) = area.lock() {
                    guard.set(&name, &value);
                    let _ = guard.flush();
                }
            }
        }
        _ => {}
    }
}

fn main() {
    let _ = fs::create_dir_all(PROP_DIR);
    let _ = fs::set_permissions(PROP_DIR, fs::Permissions::from_mode(0o755));
    let _ = fs::create_dir_all("/dev/socket");
    let _ = fs::set_permissions("/dev/socket", fs::Permissions::from_mode(0o755));

    // Write minimal /plat_property_contexts mapping everything to default_prop
    let _ = fs::write("/plat_property_contexts", format!("* {DEFAULT_CTX}\n"));
    let _ = fs::set_permissions("/plat_property_contexts", fs::Permissions::from_mode(0o644));

    let default_path = Path::new(PROP_DIR).join(DEFAULT_CTX);
    let serial_path = Path::new(PROP_DIR).join("properties_serial");

    let mut area = PropArea::create(&default_path).expect("failed to create default prop_area");
    let _serial = PropArea::create(&serial_path).expect("failed to create properties_serial");

    // Load stock vendor & system properties first
    load_prop_file(&mut area, "/vendor/default.prop");
    load_prop_file(&mut area, "/vendor/build.prop");
    load_prop_file(&mut area, "/system/build.prop");

    // Core sp9832e / sl8541e_1h10 hardware HAL discovery properties
    let serialno = read_cmdline_param("androidboot.serialno")
        .unwrap_or_default();
    let overrides = [
        ("ro.hardware", "sp9832e"),
        ("ro.boot.hardware", "sp9832e"),
        ("ro.board.platform", "sp9832e"),
        ("ro.product.board", "sl8541e_1h10"),
        ("ro.hardware.gralloc", "sp9832e"),
        ("ro.hardware.hwcomposer", "sp9832e"),
        ("ro.hardware.sensors", "sp9832e"),
        ("ro.hardware.lights", "sp9832e"),
        ("ro.hardware.vulkan", "sp9832e"),
        ("ro.sf.lcd_density", "320"),
        ("ro.sf.lcd_width", "410"),
        ("ro.sf.lcd_height", "502"),
        ("ro.product.device", "sl8541e_1h10"),
        ("ro.opengles.version", "196610"),
        ("ro.property_service.version", "2"),
        ("ro.boot.serialno", serialno.as_str()),
        ("ro.serialno", serialno.as_str()),
        ("sys.usb.controller", "musb-hdrc.0.auto"),
        ("wifi.interface", "wlan0"),
        ("init.svc.hwservicemanager", "running"),
        ("init.svc.vndservicemanager", "running"),
        ("init.svc.bluetooth-1-0", "running"),
        ("init.svc.vendor.bluetooth-1-0", "running"),
        ("ro.wcn.hardware.etcpath", "/vendor/etc"),
        ("sys.boot_completed", "1"),
    ];
    for (k, v) in overrides {
        area.set(k, v);
    }
    let _ = area.flush();

    // Hardlink all vendor property contexts to the same prop_area file
    link_vendor_contexts(&default_path);
    setup_wcn_and_hw_nodes();

    // Create /dev/.coldboot_done so asteroid-launcher-precondition proceeds immediately
    let _ = fs::write("/dev/.coldboot_done", "1\n");

    // Listen on /dev/socket/property_service
    let sock_path = "/dev/socket/property_service";
    let _ = fs::remove_file(sock_path);
    let listener = UnixListener::bind(sock_path).expect("bind property_service");
    let _ = fs::set_permissions(sock_path, fs::Permissions::from_mode(0o666));

    eprintln!("ai35g-propd: ready (ro.hardware=sp9832e, serial={serialno})");

    let shared = Arc::new(Mutex::new(area));
    for stream in listener.incoming().flatten() {
        let a = Arc::clone(&shared);
        std::thread::spawn(move || handle_client(stream, a));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_prop_area_trie_roundtrip() {
        let p = Path::new("/tmp/test_ai35g_prop_area");
        let mut a = PropArea::create(p).unwrap();
        let pairs = [
            ("ro.hardware", "sp9832e"),
            ("ro.hardware.gralloc", "sp9832e"),
            ("ro.hardware.hwcomposer", "sp9832e"),
            ("ro.hardware.sensors", "sp9832e"),
            ("ro.sf.lcd_density", "320"),
            ("init.svc.bluetooth-1-0", "running"),
        ("init.svc.vendor.bluetooth-1-0", "running"),
        ("ro.wcn.hardware.etcpath", "/vendor/etc"),
            ("sys.boot_completed", "0"),
        ];
        for (k, v) in pairs {
            assert!(a.set(k, v));
        }
        assert!(a.set("sys.boot_completed", "1"));
        for (k, v) in pairs {
            let expected = if k == "sys.boot_completed" { "1" } else { v };
            assert_eq!(a.get(k).as_deref(), Some(expected), "mismatch for {k}");
        }
        assert_eq!(a.get("ro.nonexistent"), None);
        let _ = fs::remove_file(p);
    }
}
