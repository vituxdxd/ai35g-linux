use ai35g_updater::*;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

struct Shared {
    cfg: Config,
    status: Mutex<Status>,
    manifest: Mutex<Option<Manifest>>,
    installed: Mutex<InstalledState>,
}

fn snapshot(shared: &Arc<Shared>) -> Status {
    let mut st = shared.status.lock().unwrap().clone();
    let free = free_bytes(SDCARD_DIR);
    st.free_bytes = free;
    if !st.busy && st.required_bytes > 0 && st.state != "reboot_required" {
        st.needs_cleanup = free < st.required_bytes;
    }
    st
}

fn set_busy(shared: &Arc<Shared>, busy: bool, state: &str) {
    let mut st = shared.status.lock().unwrap();
    st.busy = busy;
    st.state = state.to_string();
    if busy {
        st.error = None;
    }
}

fn set_error(shared: &Arc<Shared>, msg: String) {
    eprintln!("[ai35g-updaterd] ERROR: {}", msg);
    let mut st = shared.status.lock().unwrap();
    st.busy = false;
    st.state = "error".to_string();
    st.error = Some(msg);
}

fn required_artifacts(manifest: &Manifest, installed: &InstalledState, current_version: &str) -> Vec<ManifestArtifact> {
    if manifest.version != current_version {
        return manifest.artifacts.iter().cloned().collect();
    }
    // Same version: only flag artifacts when we already recorded component
    // hashes and they differ. A clean v138 install has no state file yet, so
    // version equality means up to date instead of offering a reinstall.
    if installed.components.is_empty() {
        return Vec::new();
    }
    manifest.artifacts.iter().filter(|a| {
        let k = a.resolved_kind();
        installed.components.get(&k) != Some(&a.sha256)
    }).cloned().collect()
}

fn raw_estimate(a: &ManifestArtifact) -> u64 {
    if let Some(r) = a.raw_size_bytes { return r; }
    if a.resolved_kind() == "boot" { a.size_bytes.saturating_mul(4) } else { a.size_bytes.saturating_mul(7) }
}

fn estimate_required_bytes(req: &[ManifestArtifact]) -> u64 {
    req.iter().map(|a| a.size_bytes.saturating_add(raw_estimate(a))).sum()
}

fn do_check(shared: Arc<Shared>) {
    let cfg = shared.cfg.clone();
    let result: Result<(), String> = (|| {
        let _ = makedirs(RUN_DIR, 0o755);
        let manifest_tmp = format!("{}/manifest.json", RUN_DIR);
        let sig_tmp = format!("{}/manifest.json.sig", RUN_DIR);
        let base = cfg.base_url_trimmed();
        let murl = format!("{}/manifest.json", base);
        let surl = format!("{}/manifest.json.sig", base);
        let _ = fs::remove_file(&manifest_tmp);
        let _ = fs::remove_file(&sig_tmp);
        curl_download(&murl, Path::new(&manifest_tmp), cfg.allow_insecure_http, 60, |_| {})?;
        curl_download(&surl, Path::new(&sig_tmp), cfg.allow_insecure_http, 60, |_| {})?;
        let mbytes = fs::read(&manifest_tmp).map_err(|e| format!("ler manifesto: {}", e))?;
        let sbytes = fs::read(&sig_tmp).map_err(|e| format!("ler assinatura: {}", e))?;
        if mbytes.len() as u64 > MAX_MANIFEST_BYTES {
            return Err("manifesto grande demais".into());
        }
        let pubkey = read_public_key(&cfg)?;
        verify_manifest_signature(&mbytes, &sbytes, &pubkey)?;
        let manifest: Manifest = serde_json::from_slice(&mbytes).map_err(|e| format!("manifesto JSON inválido: {}", e))?;
        manifest.validate(&cfg)?;
        let installed = shared.installed.lock().unwrap().clone();
        let current = if installed.version.is_empty() { "desconhecida".to_string() } else { installed.version.clone() };
        let req = required_artifacts(&manifest, &installed, &current);
        let is_up_to_date = manifest.version == current && req.is_empty();
        let required_bytes = if is_up_to_date { 0 } else { estimate_required_bytes(&req) };
        let free = free_bytes(SDCARD_DIR);
        {
            let mut st = shared.status.lock().unwrap();
            st.current_version = current.clone();
            st.installed_version = current.clone();
            st.channel = manifest.channel.clone();
            st.latest_version = Some(manifest.version.clone());
            st.published_at = Some(manifest.published_at.clone());
            st.notes = manifest.notes.clone();
            st.assets = manifest.asset_infos();
            st.required_bytes = required_bytes;
            st.free_bytes = free;
            st.needs_cleanup = required_bytes > 0 && free < required_bytes;
            st.busy = false;
            st.progress = if is_up_to_date { 100 } else { 0 };
            st.error = None;
            st.can_reboot = false;
            st.state = if is_up_to_date { "up_to_date".into() } else { "update_available".into() };
        }
        *shared.manifest.lock().unwrap() = Some(manifest);
        Ok(())
    })();
    if let Err(e) = result {
        set_error(&shared, e);
    }
}

fn do_cleanup(shared: Arc<Shared>) {
    let mut freed = 0u64;
    for p in list_legacy_backups() {
        let n = remove_file_if_exists(p);
        if n > 0 { eprintln!("[ai35g-updaterd] removed legacy backup {} ({} bytes)", p, n); }
        freed += n;
    }
    if let Ok(entries) = fs::read_dir(UPDATE_DIR) {
        for e in entries.flatten() {
            let p = e.path();
            if let Some(s) = p.to_str() {
                freed += remove_file_if_exists(s);
            }
        }
    }
    let free = free_bytes(SDCARD_DIR);
    let mut st = shared.status.lock().unwrap();
    st.free_bytes = free;
    st.needs_cleanup = st.required_bytes > 0 && free < st.required_bytes;
    st.busy = false;
    st.progress = 0;
    st.error = None;
    if st.state == "reboot_required" {
        // Keep reboot state; cleanup is harmless.
    } else if let Some(latest) = &st.latest_version {
        st.state = if *latest == st.current_version && st.required_bytes == 0 { "up_to_date".into() } else { "update_available".into() };
    } else {
        st.state = "idle".into();
    }
    eprintln!("[ai35g-updaterd] cleanup freed {} bytes; free now {}", freed, free);
}

fn do_install(shared: Arc<Shared>) {
    let cfg = shared.cfg.clone();
    let manifest = match shared.manifest.lock().unwrap().clone() {
        Some(m) => m,
        None => { set_error(&shared, "Verifique atualizações antes de instalar.".into()); return; }
    };
    if !find_battery_threshold_ok() {
        set_error(&shared, "Bateria muito baixa (mínimo 15%). Carregue antes de atualizar.".into());
        return;
    }
    let result: Result<(), String> = (|| {
        let installed = shared.installed.lock().unwrap().clone();
        let current = if installed.version.is_empty() { "desconhecida".to_string() } else { installed.version.clone() };
        let req = required_artifacts(&manifest, &installed, &current);
        if req.is_empty() {
            return Err("Nada para atualizar.".into());
        }
        let est = estimate_required_bytes(&req);
        let free = free_bytes(SDCARD_DIR);
        {
            let mut st = shared.status.lock().unwrap();
            st.required_bytes = est;
            st.free_bytes = free;
            st.needs_cleanup = free < est;
        }
        if free < est {
            return Err(format!("Espaço insuficiente no armazenamento: livre {} MB, necessário {} MB. Use Liberar espaço.", free / 1024 / 1024, est / 1024 / 1024));
        }
        makedirs(UPDATE_DIR, 0o700)?;
        if let Ok(entries) = fs::read_dir(UPDATE_DIR) {
            for e in entries.flatten() {
                if let Some(s) = e.path().to_str() { let _ = fs::remove_file(s); }
            }
        }
        // Phase 1: download
        {
            let mut st = shared.status.lock().unwrap();
            st.state = "downloading".into();
            st.progress = 0;
            st.error = None;
            st.busy = true;
        }
        let total_download: u64 = req.iter().map(|a| a.size_bytes).sum();
        let mut completed: u64 = 0;
        for a in &req {
            validate_artifact_url(&a.url, cfg.allow_insecure_http)?;
            let dest = format!("{}/{}", UPDATE_DIR, a.name);
            let done_before = completed;
            let total_dl = total_download.max(1);
            curl_download(&a.url, Path::new(&dest), cfg.allow_insecure_http, 3600, |len| {
                let p = ((done_before + len) * 50 / total_dl).min(50) as u32;
                if let Ok(mut st) = shared.status.lock() { st.progress = p; }
            })?;
            let (sha, sz) = sha256_file(Path::new(&dest))?;
            if sz != a.size_bytes {
                let _ = fs::remove_file(&dest);
                return Err(format!("tamanho inesperado em {}: {} != {}", a.name, sz, a.size_bytes));
            }
            if sha != a.sha256.to_ascii_lowercase() {
                let _ = fs::remove_file(&dest);
                return Err(format!("SHA-256 inválido em {} (download corrompido ou adulterado)", a.name));
            }
            completed += sz;
        }
        // Phase 2: decompress and validate into staging files
        {
            let mut st = shared.status.lock().unwrap();
            st.state = "verifying".into();
            st.progress = 55;
        }
        let rootfs = req.iter().find(|a| a.resolved_kind() == "rootfs");
        let boot = req.iter().find(|a| a.resolved_kind() == "boot");
        let mut boot_raw: Option<(u64, Option<String>, String)> = None;
        if let Some(a) = rootfs {
            let comp = format!("{}/{}", UPDATE_DIR, a.name);
            let raw_expected = a.raw_size_bytes.or_else(|| zstd_content_size(Path::new(&comp)));
            if let Some(raw) = raw_expected {
                let need = raw.saturating_add(16 * 1024 * 1024);
                let free_now = free_bytes(SDCARD_DIR);
                if free_now < need {
                    return Err(format!("Espaço insuficiente para descompactar a imagem: livre {} MB, necessário {} MB.", free_now / 1024 / 1024, need / 1024 / 1024));
                }
            }
            let _ = fs::remove_file(ROOTFS_NEW);
            let total_raw = raw_expected.unwrap_or(1).max(1);
            let res = decompress_zst(Path::new(&comp), Path::new(ROOTFS_NEW), true, |done| {
                let p = 55 + ((done.saturating_mul(30) / total_raw).min(30)) as u32;
                if let Ok(mut st) = shared.status.lock() { st.progress = p.min(85); }
            });
            let res = match res {
                Ok(r) => r,
                Err(e) => { let _ = fs::remove_file(ROOTFS_NEW); return Err(format!("descompactar rootfs: {}", e)); }
            };
            if let Some(exp) = raw_expected {
                if res.size != exp { let _ = fs::remove_file(ROOTFS_NEW); return Err(format!("tamanho da imagem rootfs inesperado: {} != {}", res.size, exp)); }
            }
            if let Some(exp_hash) = &a.raw_sha256 {
                if res.sha256 != exp_hash.to_ascii_lowercase() {
                    let _ = fs::remove_file(ROOTFS_NEW);
                    return Err("SHA-256 da imagem rootfs descompactada não confere".into());
                }
            }
            if !check_ext4_magic(Path::new(ROOTFS_NEW)) {
                let _ = fs::remove_file(ROOTFS_NEW);
                return Err("imagem rootfs inválida (magic ext4 ausente)".into());
            }
            if res.size < 16 * 1024 * 1024 {
                let _ = fs::remove_file(ROOTFS_NEW);
                return Err("imagem rootfs suspeita (menor que 16 MB)".into());
            }
        }
        if let Some(a) = boot {
            let comp = format!("{}/{}", UPDATE_DIR, a.name);
            let raw_expected = a.raw_size_bytes.or_else(|| zstd_content_size(Path::new(&comp)));
            let out = format!("{}/boot.img", UPDATE_DIR);
            let _ = fs::remove_file(&out);
            let res = decompress_zst(Path::new(&comp), Path::new(&out), false, |_| {})?;
            if let Some(exp) = raw_expected {
                if res.size != exp { return Err(format!("tamanho da imagem boot inesperado: {} != {}", res.size, exp)); }
            }
            if let Some(exp_hash) = &a.raw_sha256 {
                if res.sha256 != exp_hash.to_ascii_lowercase() { return Err("SHA-256 da imagem boot descompactada não confere".into()); }
            }
            let part_size = partition_size_bytes(BOOT_SYSFS_SIZE).ok_or_else(|| "não foi possível ler o tamanho da partição boot".to_string())?;
            if res.size > part_size {
                return Err(format!("imagem boot ({} bytes) maior que a partição boot ({} bytes)", res.size, part_size));
            }
            if res.size < 1024 * 1024 {
                return Err("imagem boot suspeita (menor que 1 MB)".into());
            }
            boot_raw = Some((res.size, Some(res.sha256), out));
        }
        // Phase 3: commit
        {
            let mut st = shared.status.lock().unwrap();
            st.state = "installing".into();
            st.progress = 90;
        }
        let mut rootfs_swapped = false;
        if rootfs.is_some() {
            if Path::new(ROOTFS_PREV).exists() {
                fs::remove_file(ROOTFS_PREV).map_err(|e| format!("remover rootfs anterior: {}", e))?;
            }
            fs::rename(ROOTFS_FILE, ROOTFS_PREV).map_err(|e| format!("guardar rootfs anterior: {}", e))?;
            if let Err(e) = fs::rename(ROOTFS_NEW, ROOTFS_FILE) {
                let _ = fs::rename(ROOTFS_PREV, ROOTFS_FILE);
                return Err(format!("instalar novo rootfs: {}", e));
            }
            rootfs_swapped = true;
            sync_all();
        }
        if let Some((bsize, _bsha, bpath)) = &boot_raw {
            if let Err(e) = flash_boot(bpath, *bsize, rootfs_swapped) {
                if rootfs_swapped {
                    let _ = fs::remove_file(ROOTFS_FILE);
                    let _ = fs::rename(ROOTFS_PREV, ROOTFS_FILE);
                    sync_all();
                }
                return Err(e);
            }
        }
        // Arm watchdog and clear stale ok flag.
        let _ = fs::remove_file(ADB_OK);
        {
            let f = File::create(TEST_BOOT_FLAG).map_err(|e| format!("criar flag de teste: {}", e))?;
            let _ = f.sync_all();
        }
        sync_all();
        // Update persistent state.
        let mut new_installed = installed.clone();
        new_installed.previous_version = if installed.version.is_empty() { None } else { Some(installed.version.clone()) };
        new_installed.version = manifest.version.clone();
        new_installed.installed_at = now_iso();
        let mut comps: BTreeMap<String, String> = installed.components.clone();
        for a in &manifest.artifacts {
            let k = a.resolved_kind();
            if k != "unknown" { comps.insert(k, a.sha256.clone()); }
        }
        new_installed.components = comps;
        save_installed_state(&new_installed)?;
        let _ = atomic_write(VERSION_FILE, format!("{}\n", manifest.version).as_bytes(), 0o644);
        *shared.installed.lock().unwrap() = new_installed;
        // Remove staged downloads to free userdata.
        if let Ok(entries) = fs::read_dir(UPDATE_DIR) {
            for e in entries.flatten() {
                if let Some(s) = e.path().to_str() { let _ = fs::remove_file(s); }
            }
        }
        let _ = fs::remove_file(&format!("{}/boot.img", UPDATE_DIR));
        {
            let mut st = shared.status.lock().unwrap();
            st.busy = false;
            st.state = "reboot_required".into();
            st.progress = 100;
            st.error = None;
            st.can_reboot = true;
            st.needs_cleanup = false;
            st.required_bytes = 0;
            st.free_bytes = free_bytes(SDCARD_DIR);
            st.latest_version = Some(manifest.version.clone());
            st.notes = manifest.notes.clone();
            st.published_at = Some(manifest.published_at.clone());
            st.assets = manifest.asset_infos();
        }
        eprintln!("[ai35g-updaterd] update {} staged; reboot required", manifest.version);
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(ROOTFS_NEW);
        if let Ok(entries) = fs::read_dir(UPDATE_DIR) {
            for entry in entries.flatten() {
                if let Some(s) = entry.path().to_str() { let _ = fs::remove_file(s); }
            }
        }
        set_error(&shared, e);
    }
}

fn check_ext4_magic(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else { return false; };
    if f.seek(SeekFrom::Start(0x438)).is_err() { return false; }
    let mut b = [0u8; 2];
    if f.read_exact(&mut b).is_err() { return false; }
    u16::from_le_bytes(b) == 0xEF53
}

fn flash_boot(image_path: &str, image_size: u64, _rootfs_swapped: bool) -> Result<(), String> {
    let part_size = partition_size_bytes(BOOT_SYSFS_SIZE).ok_or_else(|| "tamanho da partição boot desconhecido".to_string())?;
    // Backup current boot partition.
    {
        let mut dev = File::open(BOOT_DEV).map_err(|e| format!("abrir {} para backup: {}", BOOT_DEV, e))?;
        let mut out = File::create(BOOT_PREV).map_err(|e| format!("criar backup boot: {}", e))?;
        let mut buf = vec![0u8; 256 * 1024];
        let mut left = part_size;
        while left > 0 {
            let want = (left as usize).min(buf.len());
            dev.read_exact(&mut buf[..want]).map_err(|e| format!("ler boot atual: {}", e))?;
            out.write_all(&buf[..want]).map_err(|e| format!("gravar backup boot: {}", e))?;
            left -= want as u64;
        }
        out.sync_all().map_err(|e| format!("sync backup boot: {}", e))?;
    }
    let img = fs::read(image_path).map_err(|e| format!("ler imagem boot: {}", e))?;
    if img.len() as u64 != image_size || img.len() as u64 > part_size {
        return Err("tamanho da imagem boot inconsistente".into());
    }
    {
        let mut dev = OpenOptions::new().write(true).open(BOOT_DEV).map_err(|e| format!("abrir {} para gravar: {}", BOOT_DEV, e))?;
        dev.seek(SeekFrom::Start(0)).map_err(|e| format!("seek boot: {}", e))?;
        dev.write_all(&img).map_err(|e| format!("gravar boot: {}", e))?;
        if (img.len() as u64) < part_size {
            let zeros = vec![0u8; 64 * 1024];
            let mut left = part_size - img.len() as u64;
            while left > 0 {
                let n = (left as usize).min(zeros.len());
                dev.write_all(&zeros[..n]).map_err(|e| format!("zerar resto do boot: {}", e))?;
                left -= n as u64;
            }
        }
        dev.sync_all().map_err(|e| format!("sync boot: {}", e))?;
    }
    // Read back and verify.
    let mut dev = File::open(BOOT_DEV).map_err(|e| format!("reabrir boot: {}", e))?;
    let got = sha256_reader_bytes(&mut dev, part_size).map_err(|e| format!("verificar boot: {}", e))?;
    let mut payload = img.clone();
    if (payload.len() as u64) < part_size {
        payload.resize(part_size as usize, 0);
    }
    let (want, _) = {
        use sha2::{Digest, Sha256};
        let mut h = Sha256::new();
        h.update(&payload);
        (hex_encode(&h.finalize()), payload.len())
    };
    if got != want {
        // Restore previous boot image.
        if let Ok(backup) = fs::read(BOOT_PREV) {
            let ok = write_all_sync(BOOT_DEV, &backup).is_ok();
            sync_all();
            if ok { return Err("verificação do boot falhou; backup anterior restaurado".into()); }
        }
        return Err("verificação do boot falhou e o backup não pôde ser restaurado".into());
    }
    sync_all();
    Ok(())
}

fn set_runtime_perms(socket_path: &str) -> Result<(), String> {
    let _ = makedirs(RUN_DIR, 0o755);
    let mode = fs::Permissions::from_mode(0o660);
    fs::set_permissions(socket_path, mode).map_err(|e| e.to_string())?;
    let gname = std::ffi::CString::new("wheel").unwrap();
    let grp = unsafe { libc::getgrnam(gname.as_ptr()) };
    let gid = if grp.is_null() { 0 } else { unsafe { (*grp).gr_gid } };
    let cpath = std::ffi::CString::new(socket_path).map_err(|_| "socket path inválido".to_string())?;
    unsafe { libc::chown(cpath.as_ptr(), 0, gid); }
    Ok(())
}

fn handle_client(mut stream: UnixStream, shared: Arc<Shared>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let reader = BufReader::new(match stream.try_clone() { Ok(s) => s, Err(_) => return });
    let mut line = String::new();
    if reader.take(4096).read_line(&mut line).is_err() {
        return;
    }
    let req: Request = serde_json::from_str(line.trim()).unwrap_or(Request { cmd: "status".into() });
    let cmd = req.cmd.trim().to_ascii_lowercase();
    match cmd.as_str() {
        "status" => {}
        "check" => {
            let (busy, reboot_req) = {
                let st = shared.status.lock().unwrap();
                (st.busy, st.state == "reboot_required")
            };
            if !busy && !reboot_req {
                set_busy(&shared, true, "checking");
                {
                    let mut st = shared.status.lock().unwrap();
                    st.progress = 0;
                    st.error = None;
                }
                let sh = Arc::clone(&shared);
                thread::spawn(move || do_check(sh));
            }
        }
        "install" => {
            let (busy, state) = {
                let st = shared.status.lock().unwrap();
                (st.busy, st.state.clone())
            };
            if !busy {
                if state == "update_available" {
                    set_busy(&shared, true, "downloading");
                    {
                        let mut st = shared.status.lock().unwrap();
                        st.progress = 0;
                        st.error = None;
                    }
                    let sh = Arc::clone(&shared);
                    thread::spawn(move || do_install(sh));
                } else if state != "reboot_required" {
                    set_error(&shared, "Nada para atualizar. Verifique atualizações primeiro.".into());
                }
            }
        }
        "cleanup" => {
            let busy = shared.status.lock().unwrap().busy;
            if !busy {
                set_busy(&shared, true, "cleaning");
                let mut st = shared.status.lock().unwrap();
                st.progress = 0;
                st.error = None;
                drop(st);
                let sh = Arc::clone(&shared);
                thread::spawn(move || do_cleanup(sh));
            }
        }
        "reboot" => {
            let can = shared.status.lock().unwrap().can_reboot;
            if can {
                thread::spawn(|| {
                    thread::sleep(Duration::from_millis(400));
                    let _ = reboot_system();
                });
            }
        }
        _ => {}
    }
    let st = snapshot(&shared);
    if let Ok(mut s) = serde_json::to_string(&st) {
        s.push('\n');
        let _ = stream.write_all(s.as_bytes());
        let _ = stream.flush();
    }
}

fn main() {
    let cfg = Config::load();
    let installed = read_installed_state();
    let mut version = installed.version.clone();
    if version.is_empty() {
        version = "desconhecida".into();
    }
    let status = Status::initial(version, cfg.channel.clone());
    eprintln!("[ai35g-updaterd] starting; channel={} base_url={}", cfg.channel, cfg.base_url_trimmed());
    ensure_state_dir();
    let _ = makedirs(RUN_DIR, 0o755);
    let _ = fs::remove_file(SOCKET_PATH);
    let listener = match UnixListener::bind(SOCKET_PATH) {
        Ok(l) => l,
        Err(e) => { eprintln!("[ai35g-updaterd] bind {}: {}", SOCKET_PATH, e); std::process::exit(1); }
    };
    if let Err(e) = set_runtime_perms(SOCKET_PATH) {
        eprintln!("[ai35g-updaterd] perms: {}", e);
    }
    let shared = Arc::new(Shared {
        cfg,
        status: Mutex::new(status),
        manifest: Mutex::new(None),
        installed: Mutex::new(installed),
    });
    for conn in listener.incoming() {
        match conn {
            Ok(stream) => {
                let sh = Arc::clone(&shared);
                thread::spawn(move || handle_client(stream, sh));
            }
            Err(e) => eprintln!("[ai35g-updaterd] accept: {}", e),
        }
    }
}
