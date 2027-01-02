use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::ffi::{c_char, c_void, CStr, CString};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const DOMAIN: &[u8] = b"ai35g-release-manifest-v1\n";
pub const CONFIG_PATH: &str = "/etc/ai35g-updater/config.json";
pub const DEFAULT_BASE_URL: &str = "https://raw.githubusercontent.com/vituxdxd/ai35g-linux/main/updates/stable";
pub const SOCKET_PATH: &str = "/run/ai35g-updater.sock";
pub const RUN_DIR: &str = "/run/ai35g-updater";
pub const SDCARD_DIR: &str = "/mnt/sdcard/media/0";
pub const STATE_DIR: &str = "/mnt/sdcard/media/0/.ai35g-updater";
pub const STATE_FILE: &str = "/mnt/sdcard/media/0/.ai35g-updater/state.json";
pub const PENDING_FILE: &str = "/mnt/sdcard/media/0/.ai35g-updater/pending.json";
pub const ROOTFS_FILE: &str = "/mnt/sdcard/media/0/asteroidos.ext4";
pub const ROOTFS_NEW: &str = "/mnt/sdcard/media/0/asteroidos-new.ext4";
pub const ROOTFS_PREV: &str = "/mnt/sdcard/media/0/asteroidos-prev.ext4";
pub const ROOTFS_WORK: &str = "/mnt/sdcard/media/0/asteroidos-work.ext4";
pub const UPDATE_DIR: &str = "/mnt/sdcard/media/0/.ai35g-updater/downloads";
pub const BOOT_DEV: &str = "/dev/mmcblk0p32";
pub const BOOT_SYSFS_SIZE: &str = "/sys/class/block/mmcblk0p32/size";
pub const BOOT_PREV: &str = "/mnt/sdcard/media/0/ai35g-boot-prev.img";
pub const TEST_BOOT_FLAG: &str = "/mnt/sdcard/.ai35g-test-boot";
pub const ADB_OK: &str = "/mnt/sdcard/adb_ok";
pub const VERSION_FILE: &str = "/etc/ai35g-version";
pub const MAX_MANIFEST_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct AssetInfo {
    pub name: String,
    pub kind: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Status {
    pub current_version: String,
    pub channel: String,
    pub latest_version: Option<String>,
    pub published_at: Option<String>,
    pub notes: String,
    pub state: String,
    pub busy: bool,
    pub progress: u32,
    pub error: Option<String>,
    pub needs_cleanup: bool,
    pub free_bytes: u64,
    pub required_bytes: u64,
    pub can_reboot: bool,
    pub assets: Vec<AssetInfo>,
    pub installed_version: String,
}

impl Status {
    pub fn initial(version: String, channel: String) -> Self {
        Self {
            current_version: version.clone(),
            channel,
            latest_version: None,
            published_at: None,
            notes: String::new(),
            state: "idle".into(),
            busy: false,
            progress: 0,
            error: None,
            needs_cleanup: false,
            free_bytes: 0,
            required_bytes: 0,
            can_reboot: false,
            assets: Vec::new(),
            installed_version: version,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Request {
    pub cmd: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_channel")]
    pub channel: String,
    #[serde(default = "default_base_url")]
    pub base_url: String,
    #[serde(default)]
    pub allow_insecure_http: bool,
    #[serde(default = "default_pubkey_file")]
    pub public_key_file: String,
}

fn default_channel() -> String { "stable".into() }
fn default_base_url() -> String { DEFAULT_BASE_URL.into() }
fn default_pubkey_file() -> String { "/etc/ai35g-updater/release.pub".into() }

impl Default for Config {
    fn default() -> Self {
        Self {
            channel: default_channel(),
            base_url: default_base_url(),
            allow_insecure_http: false,
            public_key_file: default_pubkey_file(),
        }
    }
}

impl Config {
    pub fn load() -> Result<Self, String> {
        let path = std::env::var("AI35G_UPDATER_CONFIG").unwrap_or_else(|_| CONFIG_PATH.to_string());
        match fs::read_to_string(&path) {
            Ok(s) => serde_json::from_str(&s).map_err(|e| format!("configuração inválida: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && path == CONFIG_PATH => Ok(Self::default()),
            Err(e) => Err(format!("ler configuração: {e}")),
        }
    }
    pub fn base_url_trimmed(&self) -> &str {
        self.base_url.trim_end_matches('/')
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct InstalledState {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub installed_at: String,
    #[serde(default)]
    pub previous_version: Option<String>,
    #[serde(default)]
    pub components: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ManifestArtifact {
    pub name: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub url: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub raw_size_bytes: Option<u64>,
    #[serde(default)]
    pub raw_sha256: Option<String>,
}

impl ManifestArtifact {
    pub fn resolved_kind(&self) -> String {
        if let Some(k) = &self.kind {
            let k = k.to_ascii_lowercase();
            if k == "boot" || k == "rootfs" {
                return k;
            }
        }
        let lower = self.name.to_ascii_lowercase();
        if lower.contains("boot") {
            "boot".into()
        } else if lower.contains("ext4") || lower.contains("rootfs") {
            "rootfs".into()
        } else {
            "unknown".into()
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(default = "default_schema")]
    pub schema: u32,
    pub device: String,
    pub channel: String,
    pub version: String,
    #[serde(default)]
    pub kernel: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub notes: String,
    pub artifacts: Vec<ManifestArtifact>,
}

fn default_schema() -> u32 { 1 }

impl Manifest {
    pub fn validate(&self, cfg: &Config) -> Result<(), String> {
        if self.schema < 1 || self.schema > 2 {
            return Err(format!("schema de manifesto não suportado: {}", self.schema));
        }
        if self.device != "ai35g" {
            return Err(format!("device inesperado no manifesto: {}", self.device));
        }
        if self.channel != cfg.channel {
            return Err(format!("canal do manifesto ({}) diferente do canal configurado ({})", self.channel, cfg.channel));
        }
        if self.version.is_empty() || self.version.len() > 128 || !self.version.chars().all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c)) {
            return Err("versão inválida no manifesto".into());
        }
        if self.artifacts.is_empty() {
            return Err("manifesto sem artefatos".into());
        }
        let mut names = HashSet::new();
        let mut kinds = HashSet::new();
        for a in &self.artifacts {
            if !names.insert(&a.name) || !kinds.insert(a.resolved_kind()) {
                return Err("artefatos duplicados no manifesto".into());
            }
            if a.raw_size_bytes.is_some_and(|n| n == 0 || n > 4 * 1024 * 1024 * 1024) {
                return Err(format!("tamanho descompactado inválido para {}", a.name));
            }
            if a.name == "boot.img" || a.name.is_empty() || a.name.contains('/') || a.name.contains('\\') || a.name == "." || a.name == ".." {
                return Err(format!("nome de artefato inválido: {}", a.name));
            }
            if a.size_bytes == 0 || a.size_bytes > 4 * 1024 * 1024 * 1024 {
                return Err(format!("tamanho inválido para {}", a.name));
            }
            if !is_sha256_hex(&a.sha256) {
                return Err(format!("sha256 inválido para {}", a.name));
            }
            if let Some(r) = &a.raw_sha256 {
                if !is_sha256_hex(r) {
                    return Err(format!("raw_sha256 inválido para {}", a.name));
                }
            }
            let safe_url = a.url.starts_with("https://") || (cfg.allow_insecure_http && a.url.starts_with("http://"));
            if !safe_url {
                return Err(format!("URL não permitida para {}: {}", a.name, a.url));
            }
            if a.resolved_kind() == "unknown" {
                return Err(format!("tipo de artefato desconhecido: {}", a.name));
            }
        }
        Ok(())
    }
    pub fn asset_infos(&self) -> Vec<AssetInfo> {
        self.artifacts.iter().map(|a| AssetInfo {
            name: a.name.clone(),
            kind: a.resolved_kind(),
            size_bytes: a.size_bytes,
        }).collect()
    }
}

pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

pub fn hex_decode(s: &str) -> Result<Vec<u8>, String> {
    let s = s.trim();
    if s.len() % 2 != 0 {
        return Err("hex com tamanho ímpar".into());
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let b = s.as_bytes();
    let val = |c: u8| -> Result<u8, String> {
        match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            b'A'..=b'F' => Ok(c - b'A' + 10),
            _ => Err("hex inválido".into()),
        }
    };
    for i in (0..b.len()).step_by(2) {
        out.push((val(b[i])? << 4) | val(b[i + 1])?);
    }
    Ok(out)
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut s, "{:02x}", b);
    }
    s
}

pub fn read_public_key(cfg: &Config) -> Result<[u8; 32], String> {
    let raw = fs::read_to_string(&cfg.public_key_file)
        .map_err(|e| format!("ler chave pública: {e}"))?;
    let mut token = None;
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        let cand = if parts.len() >= 2 { parts[parts.len() - 1] } else { parts[0] };
        if cand.len() == 64 && cand.chars().all(|c| c.is_ascii_hexdigit()) {
            token = Some(cand.to_string());
            break;
        }
        if line.len() == 64 && line.chars().all(|c| c.is_ascii_hexdigit()) {
            token = Some(line.to_string());
            break;
        }
    }
    let token = token.ok_or_else(|| "chave pública Ed25519 inválida ou ausente".to_string())?;
    let bytes = hex_decode(&token)?;
    if bytes.len() != 32 {
        return Err("chave pública Ed25519 precisa de 32 bytes".into());
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

pub fn verify_manifest_signature(manifest_bytes: &[u8], sig_bytes: &[u8], pubkey: &[u8; 32]) -> Result<(), String> {
    if sig_bytes.len() != 64 {
        return Err(format!("assinatura Ed25519 com tamanho inválido: {} bytes", sig_bytes.len()));
    }
    let key = VerifyingKey::from_bytes(pubkey).map_err(|_| "chave pública Ed25519 inválida".to_string())?;
    let mut sig_arr = [0u8; 64];
    sig_arr.copy_from_slice(sig_bytes);
    let sig = Signature::from_bytes(&sig_arr);
    let mut msg = Vec::with_capacity(DOMAIN.len() + manifest_bytes.len());
    msg.extend_from_slice(DOMAIN);
    msg.extend_from_slice(manifest_bytes);
    key.verify_strict(&msg, &sig).map_err(|_| "assinatura do manifesto inválida".to_string())
}

pub fn sha256_file(path: &Path) -> Result<(String, u64), String> {
    let f = File::open(path).map_err(|e| format!("abrir {}: {}", path.display(), e))?;
    let mut r = BufReader::new(f);
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let n = r.read(&mut buf).map_err(|e| format!("ler {}: {}", path.display(), e))?;
        if n == 0 { break; }
        h.update(&buf[..n]);
        total += n as u64;
    }
    Ok((hex_encode(&h.finalize()), total))
}

pub fn now_iso() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    if mo <= 2 { y += 1; }
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, mo, d, h, m, s)
}

pub fn free_bytes(path: &str) -> u64 {
    let Ok(cpath) = CString::new(path) else { return 0; };
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut st) };
    if rc != 0 { return 0; }
    (st.f_bavail as u64).saturating_mul(st.f_frsize as u64)
}

pub fn file_size(path: &str) -> Option<u64> {
    fs::metadata(path).ok().map(|m| m.len())
}

pub fn read_installed_state() -> InstalledState {
    if let Ok(s) = fs::read_to_string(STATE_FILE) {
        if let Ok(st) = serde_json::from_str::<InstalledState>(&s) {
            if !st.version.is_empty() {
                return st;
            }
        }
    }
    let mut st = InstalledState::default();
    if let Ok(v) = fs::read_to_string(VERSION_FILE) {
        st.version = v.trim().to_string();
    }
    st
}

pub fn save_installed_state(st: &InstalledState) -> Result<(), String> {
    ensure_state_dir()?;
    let data = serde_json::to_vec_pretty(st).map_err(|e| e.to_string())?;
    atomic_write(STATE_FILE, &data, 0o644)
}

pub fn atomic_write(path: &str, data: &[u8], mode: u32) -> Result<(), String> {
    let tmp = format!("{}.tmp.{}", path, std::process::id());
    let mut f = OpenOptions::new().write(true).create_new(true).mode(mode).open(&tmp)
        .map_err(|e| format!("criar {tmp}: {e}"))?;
    let result = f.write_all(data).and_then(|_| f.sync_all()).and_then(|_| fs::rename(&tmp, path));
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result.map_err(|e| format!("gravar {path}: {e}"))
}

pub fn url_allowed(url: &str, allow_insecure: bool) -> bool {
    url.starts_with("https://") || (allow_insecure && url.starts_with("http://"))
}

pub fn curl_download(url: &str, dest: &Path, allow_insecure: bool, max_time: u64, max_bytes: u64, mut on_progress: impl FnMut(u64)) -> Result<(), String> {
    if !url_allowed(url, allow_insecure) {
        return Err(format!("URL bloqueada: {}", url));
    }
    if dest.exists() {
        fs::remove_file(dest).map_err(|e| format!("limpar destino: {e}"))?;
    }
    let proto = if url.starts_with("https://") { "=https" } else { "=http" };
    let mut child = Command::new("/usr/bin/curl")
        .args([
            "--disable", "--fail", "--location", "--silent", "--show-error",
            "--max-redirs", "8", "--max-filesize", &max_bytes.to_string(),
            "--proto-redir", proto,
            "--connect-timeout", "20", "--max-time", &max_time.to_string(),
            "--proto", proto, "--output",
        ])
        .arg(dest)
        .arg("--url")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("executar curl: {}", e))?;
    loop {
        if let Some(len) = fs::metadata(dest).ok().map(|m| m.len()) {
            on_progress(len);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    let mut err = String::new();
                    if let Some(mut se) = child.stderr.take() {
                        let _ = se.read_to_string(&mut err);
                    }
                    return Err(format!("curl falhou ({}): {}", status.code().unwrap_or(-1), err.trim()));
                }
                if let Some(len) = fs::metadata(dest).ok().map(|m| m.len()) {
                    on_progress(len);
                }
                return Ok(());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(120)),
            Err(e) => return Err(format!("aguardar curl: {}", e)),
        }
    }
}

pub fn zstd_content_size(path: &Path) -> Option<u64> {
    let mut f = File::open(path).ok()?;
    let mut hdr = [0u8; 18];
    let n = f.read(&mut hdr).ok()?;
    if n < 5 { return None; }
    if u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) != 0xFD2FB528 {
        return None;
    }
    let fhd = hdr[4];
    let fcs_flag = (fhd >> 6) & 3;
    let single_segment = ((fhd >> 5) & 1) == 1;
    let dict_flag = fhd & 3;
    let mut pos = 5usize;
    if !single_segment {
        if n < pos + 1 { return None; }
        pos += 1;
    }
    let dict_size = match dict_flag { 0 => 0, 1 => 1, 2 => 2, _ => 4 };
    pos += dict_size;
    let fcs_size = match fcs_flag { 0 => if single_segment { 1 } else { 0 }, 1 => 2, 2 => 4, _ => 8 };
    if fcs_size == 0 { return None; }
    if n < pos + fcs_size { return None; }
    let mut val = 0u64;
    for i in 0..fcs_size {
        val |= (hdr[pos + i] as u64) << (8 * i);
    }
    if fcs_size == 2 { val += 256; }
    Some(val)
}

struct ZstdFns {
    dl: *mut c_void,
    create: unsafe extern "C" fn() -> *mut c_void,
    init: unsafe extern "C" fn(*mut c_void) -> usize,
    decompress: unsafe extern "C" fn(*mut c_void, *mut ZstdOut, *mut ZstdIn) -> usize,
    is_error: unsafe extern "C" fn(usize) -> u32,
    get_error_name: unsafe extern "C" fn(usize) -> *const c_char,
    free: unsafe extern "C" fn(*mut c_void) -> usize,
}

#[repr(C)]
struct ZstdIn { src: *const c_void, size: usize, pos: usize }
#[repr(C)]
struct ZstdOut { dst: *mut c_void, size: usize, pos: usize }

impl ZstdFns {
    fn load() -> Result<Self, String> {
        let libname = CString::new("libzstd.so.1").unwrap();
        let dl = unsafe { libc::dlopen(libname.as_ptr(), libc::RTLD_NOW) };
        if dl.is_null() {
            let e = unsafe { CStr::from_ptr(libc::dlerror()) }.to_string_lossy().to_string();
            return Err(format!("dlopen libzstd.so.1: {}", e));
        }
        unsafe fn sym<T: Copy>(dl: *mut c_void, name: &[u8]) -> Result<T, String> {
            let cname = CString::new(name).unwrap();
            let p = libc::dlsym(dl, cname.as_ptr());
            if p.is_null() {
                return Err(format!("símbolo zstd ausente: {}", String::from_utf8_lossy(name)));
            }
            Ok(std::mem::transmute_copy(&p))
        }
        unsafe {
            Ok(Self {
                dl,
                create: sym(dl, b"ZSTD_createDStream")?,
                init: sym(dl, b"ZSTD_initDStream")?,
                decompress: sym(dl, b"ZSTD_decompressStream")?,
                is_error: sym(dl, b"ZSTD_isError")?,
                get_error_name: sym(dl, b"ZSTD_getErrorName")?,
                free: sym(dl, b"ZSTD_freeDStream")?,
            })
        }
    }
    fn err_name(&self, code: usize) -> String {
        unsafe { CStr::from_ptr((self.get_error_name)(code)).to_string_lossy().to_string() }
    }
}

impl Drop for ZstdFns {
    fn drop(&mut self) {
        if !self.dl.is_null() {
            unsafe { libc::dlclose(self.dl); }
        }
    }
}

fn is_zero(buf: &[u8]) -> bool {
    buf.iter().all(|&b| b == 0)
}

pub struct DecompressOutput {
    pub size: u64,
    pub sha256: String,
}

pub fn decompress_zst(input: &Path, output: &Path, sparse: bool, max_bytes: u64, mut on_progress: impl FnMut(u64)) -> Result<DecompressOutput, String> {
    let zstd = ZstdFns::load()?;
    let fin = File::open(input).map_err(|e| format!("abrir {}: {}", input.display(), e))?;
    let mut reader = BufReader::new(fin);
    let fout = OpenOptions::new().create_new(true).mode(0o600).write(true).open(output)
        .map_err(|e| format!("criar {}: {}", output.display(), e))?;
    let mut writer = std::io::BufWriter::with_capacity(256 * 1024, fout);
    let ds = unsafe { (zstd.create)() };
    if ds.is_null() { return Err("ZSTD_createDStream falhou".into()); }
    let init_res = unsafe { (zstd.init)(ds) };
    if unsafe { (zstd.is_error)(init_res) } != 0 {
        unsafe { (zstd.free)(ds); }
        return Err(format!("ZSTD_initDStream: {}", zstd.err_name(init_res)));
    }
    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut last_ret = 0usize;
    let mut in_buf = vec![0u8; 256 * 1024];
    let mut out_buf = vec![0u8; 512 * 1024];
    let mut logical_pos = 0u64;
    let result: Result<(), String> = (|| -> Result<(), String> {
        loop {
        let n = reader.read(&mut in_buf).map_err(|e| format!("ler {}: {}", input.display(), e))?;
        if n == 0 { break; }
        let mut zin = ZstdIn { src: in_buf.as_ptr() as *const c_void, size: n, pos: 0 };
        while zin.pos < zin.size {
            let mut zout = ZstdOut { dst: out_buf.as_mut_ptr() as *mut c_void, size: out_buf.len(), pos: 0 };
            let ret = unsafe { (zstd.decompress)(ds, &mut zout, &mut zin) };
            if unsafe { (zstd.is_error)(ret) } != 0 {
                return Err(format!("ZSTD_decompressStream: {}", zstd.err_name(ret)));
            }
            last_ret = ret;
            if zout.pos > 0 {
                if total + zout.pos as u64 > max_bytes {
                    return Err("imagem descompactada excede o limite".into());
                }
                let out = &out_buf[..zout.pos];
                hasher.update(out);
                if sparse {
                    let mut off = 0usize;
                    while off < out.len() {
                        let end = (off + 64 * 1024).min(out.len());
                        let chunk = &out[off..end];
                        if !is_zero(chunk) {
                            writer.seek(SeekFrom::Start(logical_pos + off as u64)).map_err(|e| format!("seek saída: {}", e))?;
                            writer.write_all(chunk).map_err(|e| format!("escrever saída: {}", e))?;
                        }
                        off = end;
                    }
                } else {
                    writer.write_all(out).map_err(|e| format!("escrever saída: {}", e))?;
                }
                logical_pos += zout.pos as u64;
                total += zout.pos as u64;
                on_progress(total);
                if zout.pos == zout.size && zin.pos < zin.size {
                    continue;
                }
            }
            if ret == 0 && zin.pos == zin.size {
                break;
            }
            if zout.pos == 0 && zin.pos == zin.size {
                break;
            }
        }
        }
        Ok(()) })();
    unsafe { (zstd.free)(ds); }
    if let Err(e) = result {
        return Err(e);
    }
    if last_ret != 0 {
        return Err(format!("stream zstd truncado (código {})", last_ret));
    }
    writer.flush().map_err(|e| format!("flush saída: {}", e))?;
    let f = writer.into_inner().map_err(|e| format!("finalizar saída: {}", e))?;
    f.set_len(logical_pos).map_err(|e| format!("definir tamanho saída: {}", e))?;
    f.sync_all().map_err(|e| format!("fsync saída: {}", e))?;

    Ok(DecompressOutput { size: total, sha256: hex_encode(&hasher.finalize()) })
}

pub fn partition_size_bytes(sysfs_size: &str) -> Option<u64> {
    let s = fs::read_to_string(sysfs_size).ok()?;
    let sectors: u64 = s.trim().parse().ok()?;
    Some(sectors * 512)
}

pub fn sha256_reader_bytes(mut r: impl Read, size: u64) -> Result<String, String> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    let mut left = size;
    while left > 0 {
        let want = (left as usize).min(buf.len());
        r.read_exact(&mut buf[..want]).map_err(|e| format!("ler dispositivo: {}", e))?;
        h.update(&buf[..want]);
        left -= want as u64;
    }
    Ok(hex_encode(&h.finalize()))
}

pub fn write_all_sync(path: &str, data: &[u8]) -> Result<(), String> {
    let mut f = OpenOptions::new().write(true).open(path).map_err(|e| format!("abrir {}: {}", path, e))?;
    f.write_all(data).map_err(|e| format!("escrever {}: {}", path, e))?;
    f.sync_all().map_err(|e| format!("sync {}: {}", path, e))?;
    Ok(())
}

pub fn sync_all() {
    let _ = Command::new("/bin/sync").status();
    unsafe { libc::sync(); }
}

pub fn chmod_dir_public(path: &str) -> Result<(), String> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

pub fn battery_ok() -> Result<bool, String> {
    let base = Path::new("/sys/class/power_supply");
    let entries = fs::read_dir(base).map_err(|e| format!("ler {}: {}", base.display(), e))?;
    for e in entries.flatten() {
        let p = e.path();
        let typ = fs::read_to_string(p.join("type")).unwrap_or_default();
        if typ.trim() != "Battery" { continue; }
        let status = fs::read_to_string(p.join("status")).unwrap_or_default();
        let st = status.trim().to_ascii_lowercase();
        if st == "charging" || st == "full" { return Ok(true); }
        let cap: i32 = fs::read_to_string(p.join("capacity")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(-1);
        return Ok((15..=100).contains(&cap));
    }
    Err("bateria não detectada".into())
}

pub fn validate_artifact_url(url: &str, allow_insecure: bool) -> Result<(), String> {
    if !url_allowed(url, allow_insecure) { return Err(format!("URL bloqueada: {}", url)); }
    Ok(())
}

pub fn reboot_system() -> Result<(), String> {
    let status = Command::new("/usr/bin/systemctl").arg("reboot").status().map_err(|e| e.to_string())?;
    if status.success() { Ok(()) } else { Err("falha ao reiniciar".into()) }
}

pub fn ensure_state_dir() -> Result<(), String> {
    makedirs(STATE_DIR, 0o755)
}

pub fn remove_file_if_exists(path: &str) -> u64 {
    match fs::metadata(path) {
        Ok(m) if m.is_file() => {
            let len = m.len();
            if fs::remove_file(path).is_ok() { len } else { 0 }
        }
        _ => 0,
    }
}

pub fn find_battery_threshold_ok() -> bool {
    battery_ok().unwrap_or(false)
}

pub fn list_legacy_backups() -> Vec<&'static str> {
    let mut v = Vec::new();
    if Path::new(ROOTFS_WORK).is_file() { v.push(ROOTFS_WORK); }
    if Path::new(ROOTFS_PREV).is_file() { v.push(ROOTFS_PREV); }
    if Path::new(BOOT_PREV).is_file() { v.push(BOOT_PREV); }
    v
}

pub fn makedirs(path: &str, mode: u32) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("criar {}: {}", path, e))?;
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_dir() || meta.uid() != 0 || meta.mode() & 0o022 != 0 {
        return Err(format!("diretório inseguro: {path}"));
    }
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn sample_cfg() -> Config {
        Config::default()
    }

    fn sample_manifest() -> Manifest {
        Manifest {
            schema: 1,
            device: "ai35g".into(),
            channel: "stable".into(),
            version: "v2026.12.31-k7.4-v138".into(),
            kernel: "7.4.0-ai35g".into(),
            published_at: "2026-12-31T04:23:30Z".into(),
            notes: "test".into(),
            artifacts: vec![
                ManifestArtifact {
                    name: "asteroid-boot.img.zst".into(),
                    size_bytes: 12_251_181,
                    sha256: "a".repeat(64),
                    url: "https://example.invalid/asteroid-boot.img.zst".into(),
                    kind: Some("boot".into()),
                    raw_size_bytes: Some(36_700_160),
                    raw_sha256: Some("b".repeat(64)),
                },
                ManifestArtifact {
                    name: "asteroidos.ext4.zst".into(),
                    size_bytes: 217_555_537,
                    sha256: "c".repeat(64),
                    url: "https://example.invalid/asteroidos.ext4.zst".into(),
                    kind: Some("rootfs".into()),
                    raw_size_bytes: Some(1_342_177_280),
                    raw_sha256: Some("d".repeat(64)),
                },
            ],
        }
    }

    #[test]
    fn manifest_validation_accepts_valid_and_rejects_bad_cases() {
        let cfg = sample_cfg();
        let valid = sample_manifest();
        assert!(valid.validate(&cfg).is_ok());

        let mut dup_kind = valid.clone();
        dup_kind.artifacts[1].kind = Some("boot".into());
        assert!(dup_kind.validate(&cfg).is_err());

        let mut bad_name = valid.clone();
        bad_name.artifacts[0].name = "../evil.zst".into();
        assert!(bad_name.validate(&cfg).is_err());

        let mut reserved_boot = valid.clone();
        reserved_boot.artifacts[0].name = "boot.img".into();
        assert!(reserved_boot.validate(&cfg).is_err());

        let mut bad_url = valid.clone();
        bad_url.artifacts[0].url = "http://example.invalid/boot.zst".into();
        assert!(bad_url.validate(&cfg).is_err());

        let mut bad_device = valid.clone();
        bad_device.device = "other".into();
        assert!(bad_device.validate(&cfg).is_err());
    }

    #[test]
    fn signature_verification_checks_domain_and_integrity() {
        let signing_key = SigningKey::from_bytes(&[7u8; 32]);
        let pubkey = signing_key.verifying_key().to_bytes();
        let manifest_bytes = br#"{"schema":1,"device":"ai35g"}"#;

        let mut msg = Vec::new();
        msg.extend_from_slice(DOMAIN);
        msg.extend_from_slice(manifest_bytes);
        let sig = signing_key.sign(&msg).to_bytes();

        assert!(verify_manifest_signature(manifest_bytes, &sig, &pubkey).is_ok());
        assert!(verify_manifest_signature(br#"{"schema":2,"device":"ai35g"}"#, &sig, &pubkey).is_err());
        assert!(verify_manifest_signature(manifest_bytes, &sig[..63], &pubkey).is_err());

        // Raw signature without domain prefix must be rejected.
        let raw_sig = signing_key.sign(manifest_bytes).to_bytes();
        assert!(verify_manifest_signature(manifest_bytes, &raw_sig, &pubkey).is_err());
    }

    #[test]
    fn url_and_hex_helpers() {
        assert!(url_allowed("https://example.invalid/a", false));
        assert!(!url_allowed("http://example.invalid/a", false));
        assert!(url_allowed("http://example.invalid/a", true));
        assert!(!url_allowed("file:///etc/passwd", true));
        assert!(is_sha256_hex(&"0123456789abcdef".repeat(4)));
        assert!(!is_sha256_hex("short"));
        assert_eq!(hex_encode(&hex_decode("deadbeef").unwrap()), "deadbeef");
    }
}
