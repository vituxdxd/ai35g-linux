use ai35g_updater::*;
use std::collections::BTreeMap;
use sha2::Digest;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt};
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

fn set_error(shared: &Arc<Shared>, msg: String) {
    eprintln!("[ai35g-updaterd] ERROR: {}", msg);
    let mut st = shared.status.lock().unwrap();
    st.busy = false;
    st.state = "error".to_string();
    st.can_reboot = false;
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
    let backup = if req.iter().any(|a| a.resolved_kind() == "boot") {
        partition_size_bytes(BOOT_SYSFS_SIZE).unwrap_or(0)
    } else { 0 };
    req.iter().map(|a| a.size_bytes.saturating_add(raw_estimate(a))).sum::<u64>() + backup
}

fn do_check(shared: Arc<Shared>) {
    let cfg = shared.cfg.clone();
    let result: Result<(), String> = (|| {
        makedirs(RUN_DIR, 0o755)?;
        let manifest_tmp = format!("{}/manifest.json", RUN_DIR);
        let sig_tmp = format!("{}/manifest.json.sig", RUN_DIR);
        let base = cfg.base_url_trimmed();
        let murl = format!("{}/manifest.json", base);
        let surl = format!("{}/manifest.json.sig", base);
        let _ = fs::remove_file(&manifest_tmp);
        let _ = fs::remove_file(&sig_tmp);
        curl_download(&murl, Path::new(&manifest_tmp), cfg.allow_insecure_http, 60, MAX_MANIFEST_BYTES, |_| {})?;
        curl_download(&surl, Path::new(&sig_tmp), cfg.allow_insecure_http, 60, 64, |_| {})?;
        if file_size(&manifest_tmp).unwrap_or(0) > MAX_MANIFEST_BYTES || file_size(&sig_tmp) != Some(64) {
            return Err("tamanho inválido do manifesto ou da assinatura".into());
        }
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
        if let (Some(old), Some(new)) = (release_order(&current), release_order(&manifest.version)) {
            if new < old { return Err("o canal oferece uma versão anterior à instalada".into()); }
        }
        let req = required_artifacts(&manifest, &installed, &current);
        let is_up_to_date = manifest.version == current && req.is_empty();
        let required_bytes = if is_up_to_date { 0 } else { estimate_required_bytes(&req) };
        let free = free_bytes(SDCARD_DIR);
        *shared.manifest.lock().unwrap() = Some(manifest.clone());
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
        Ok(())
    })();
    if let Err(e) = result {
        set_error(&shared, e);
    }
}

fn clean_downloads() -> Result<u64, String> {
    makedirs(UPDATE_DIR, 0o700)?;
    let mut freed = 0;
    for entry in fs::read_dir(UPDATE_DIR).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if let Some(name) = path.to_str() {
            freed += remove_file_if_exists(name);
        }
    }
    Ok(freed)
}

fn do_cleanup(shared: Arc<Shared>) {
    let mut freed = match clean_downloads() {
        Ok(bytes) => bytes,
        Err(e) => { set_error(&shared, e); return; }
    };
    for p in list_legacy_backups() {
        freed += remove_file_if_exists(p);
    }
    let free = free_bytes(SDCARD_DIR);
    let mut st = shared.status.lock().unwrap();
    st.free_bytes = free;
    st.needs_cleanup = st.required_bytes > 0 && free < st.required_bytes;
    st.busy = false;
    st.progress = 0;
    st.error = None;
    if let Some(latest) = &st.latest_version {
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
        clean_downloads()?;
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
            curl_download(&a.url, Path::new(&dest), cfg.allow_insecure_http, 3600, a.size_bytes, |len| {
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
        let mut boot_raw = None;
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
            let limit = raw_expected.unwrap_or(4 * 1024 * 1024 * 1024).min(4 * 1024 * 1024 * 1024);
            let res = decompress_zst(Path::new(&comp), Path::new(ROOTFS_NEW), true, limit, |done| {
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
            let part_size = partition_size_bytes(BOOT_SYSFS_SIZE).ok_or("tamanho da partição boot desconhecido")?;
            let res = decompress_zst(Path::new(&comp), Path::new(&out), false, part_size, |_| {})?;
            if let Some(exp) = raw_expected {
                if res.size != exp { return Err(format!("tamanho da imagem boot inesperado: {} != {}", res.size, exp)); }
            }
            if let Some(exp_hash) = &a.raw_sha256 {
                if res.sha256 != exp_hash.to_ascii_lowercase() { return Err("SHA-256 da imagem boot descompactada não confere".into()); }
            }
            if res.size < 1024 * 1024 {
                return Err("imagem boot suspeita (menor que 1 MB)".into());
            }
            boot_raw = Some(out);
        }
        // Phase 3: commit
        {
            let mut st = shared.status.lock().unwrap();
            st.state = "installing".into();
            st.progress = 90;
        }
        // Prepare pending metadata without changing the mounted rootfs.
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
        stage_update(new_installed, rootfs.is_some(), boot_raw.as_deref())?;
        if let Err(e) = clean_downloads() {
            eprintln!("[ai35g-updaterd] limpeza dos downloads: {e}");
        }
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
        if !Path::new(PENDING_FILE).exists() {
            let _ = fs::remove_file(ROOTFS_NEW);
            let _ = clean_downloads();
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

fn release_order(version: &str) -> Option<(u32, u32, u32, u32)> {
    let (date, build) = version.strip_prefix('v')?.rsplit_once("-v")?;
    let mut parts = date.split('-').next()?.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?,
          parts.next()?.parse().ok()?, build.parse().ok()?))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Pending {
    installed: InstalledState,
    boot_id: String,
    root_inode: u64,
    boot_hash: Option<String>,
    ready: bool,
}

fn boot_id() -> Result<String, String> {
    fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())
}

fn boot_hash() -> Result<String, String> {
    let size = partition_size_bytes(BOOT_SYSFS_SIZE).ok_or("tamanho da partição boot desconhecido")?;
    sha256_reader_bytes(File::open(BOOT_DEV).map_err(|e| e.to_string())?, size)
}

fn save_pending(pending: &Pending) -> Result<(), String> {
    let data = serde_json::to_vec(pending).map_err(|e| e.to_string())?;
    atomic_write(PENDING_FILE, &data, 0o600)?;
    sync_all();
    Ok(())
}

fn stage_update(installed: InstalledState, swap: bool, boot: Option<&str>) -> Result<(), String> {
    let root = if swap { ROOTFS_NEW } else { ROOTFS_FILE };
    let mut pending = Pending {
        installed,
        boot_id: boot_id()?,
        root_inode: fs::metadata(root).map_err(|e| e.to_string())?.ino(),
        boot_hash: None,
        ready: false,
    };
    let mut image = Vec::new();
    let mut backup = Vec::new();
    if let Some(path) = boot {
        let size = partition_size_bytes(BOOT_SYSFS_SIZE).ok_or("tamanho da partição boot desconhecido")? as usize;
        image = fs::read(path).map_err(|e| e.to_string())?;
        if image.len() > size { return Err("imagem boot maior que a partição".into()); }
        image.resize(size, 0);
        backup.resize(size, 0);
        File::open(BOOT_DEV).and_then(|mut f| f.read_exact(&mut backup)).map_err(|e| e.to_string())?;
        atomic_write(BOOT_PREV, &backup, 0o600)?;
        pending.boot_hash = Some(hex_encode(&sha2::Sha256::digest(&image)));
    }
    if !find_battery_threshold_ok() {
        return Err("Bateria insuficiente para instalar a atualização.".into());
    }
    let mut old_root_saved = false;
    let mut boot_write_started = false;
    let boot_needs_write = if let Some(expected) = &pending.boot_hash {
        hex_encode(&sha2::Sha256::digest(&backup)) != *expected
    } else {
        false
    };
    save_pending(&pending)?;
    let result = (|| -> Result<(), String> {
        if Path::new(ADB_OK).exists() { fs::remove_file(ADB_OK).map_err(|e| e.to_string())?; }
        atomic_write(TEST_BOOT_FLAG, b"1\n", 0o600)?;
        sync_all();
        if swap {
            // Keep the boot path valid across both renames, even if power is lost.
            let link = format!("{ROOTFS_PREV}.tmp.{}", std::process::id());
            fs::hard_link(ROOTFS_FILE, &link).map_err(|e| format!("guardar rootfs anterior: {e}"))?;
            if let Err(e) = fs::rename(&link, ROOTFS_PREV) {
                let _ = fs::remove_file(&link);
                return Err(format!("guardar rootfs anterior: {e}"));
            }
            sync_all();
            fs::rename(ROOTFS_NEW, ROOTFS_FILE).map_err(|e| format!("instalar rootfs: {e}"))?;
            old_root_saved = true;
            sync_all();
        }
        if let Some(expected) = &pending.boot_hash {
            if boot_needs_write {
                boot_write_started = true;
                write_all_sync(BOOT_DEV, &image)?;
                if boot_hash()? != *expected { return Err("verificação do boot falhou".into()); }
            } else {
                eprintln!("[ai35g-updaterd] partição boot já está idêntica; pulando gravação");
            }
        }
        pending.ready = true;
        save_pending(&pending)
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        if boot_write_started {
            let restore = write_all_sync(BOOT_DEV, &backup).and_then(|_| {
                if boot_hash()? != hex_encode(&sha2::Sha256::digest(&backup)) {
                    return Err("hash do backup divergente".into());
                }
                Ok(())
            });
            if let Err(e) = restore { failures.push(format!("boot: {e}")); }
        }
        if old_root_saved {
            if let Err(e) = fs::rename(ROOTFS_PREV, ROOTFS_FILE) { failures.push(format!("rootfs: {e}")); }
        }
        sync_all();
        if !failures.is_empty() {
            return Err(format!("{error}. Falha na restauração: {}", failures.join(", ")));
        }
        if Path::new(TEST_BOOT_FLAG).exists() { fs::remove_file(TEST_BOOT_FLAG).map_err(|e| e.to_string())?; }
        fs::remove_file(PENDING_FILE).map_err(|e| e.to_string())?;
        sync_all();
        return Err(format!("{error}. Versão anterior preservada."));
    }
    Ok(())
}

fn recover_pending(status: &mut Status, confirm: bool) -> Result<(), String> {
    let data = match fs::read(PENDING_FILE) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    };
    let pending: Pending = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if !pending.ready { return Err("instalação interrompida. Preserve os arquivos de recuperação.".into()); }
    let same_boot = pending.boot_id == boot_id()?;
    if same_boot {
        if confirm { return Err("reinicialização ainda pendente".into()); }
        status.state = "reboot_required".into();
        status.can_reboot = true;
        status.latest_version = Some(pending.installed.version.clone());
        status.progress = 100;
        return Ok(());
    }
    if fs::metadata(ROOTFS_FILE).map_err(|e| e.to_string())?.ino() != pending.root_inode {
        return Err("rootfs diferente da atualização pendente".into());
    }
    if let Some(expected) = &pending.boot_hash {
        if boot_hash()? != *expected { return Err("boot diferente da atualização pendente".into()); }
    }
    if confirm || (!Path::new(TEST_BOOT_FLAG).exists() && Path::new(ADB_OK).is_file()) {
        save_installed_state(&pending.installed)?;
        atomic_write(VERSION_FILE, format!("{}\n", pending.installed.version).as_bytes(), 0o644)?;
        sync_all();
        fs::remove_file(PENDING_FILE).map_err(|e| e.to_string())?;
        sync_all();
    } else {
        status.state = "confirming".into();
        status.latest_version = Some(pending.installed.version);
    }
    Ok(())
}

fn set_runtime_perms(socket_path: &str) -> Result<(), String> {
    makedirs(RUN_DIR, 0o755)?;
    let mode = fs::Permissions::from_mode(0o660);
    fs::set_permissions(socket_path, mode).map_err(|e| e.to_string())?;
    let gname = std::ffi::CString::new("wheel").unwrap();
    let grp = unsafe { libc::getgrnam(gname.as_ptr()) };
    if grp.is_null() { return Err("grupo wheel ausente".into()); }
    let gid = unsafe { (*grp).gr_gid };
    let cpath = std::ffi::CString::new(socket_path).map_err(|_| "socket path inválido".to_string())?;
    if unsafe { libc::chown(cpath.as_ptr(), 0, gid) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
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
    let task = {
        let mut st = shared.status.lock().unwrap();
        let blocked = st.busy || st.state == "reboot_required" || st.state == "confirming"
            || Path::new(PENDING_FILE).exists() || Path::new(TEST_BOOT_FLAG).exists();
        let work: Option<(&str, fn(Arc<Shared>))> = match cmd.as_str() {
            "check" if !blocked => Some(("checking", do_check)),
            "install" if !blocked && st.state == "update_available" => Some(("downloading", do_install)),
            "cleanup" if !blocked => Some(("cleaning", do_cleanup)),
            "reboot" if st.can_reboot && !st.busy => {
                st.busy = true;
                let sh = Arc::clone(&shared);
                thread::spawn(move || {
                    thread::sleep(Duration::from_millis(400));
                    if let Err(e) = reboot_system() { set_error(&sh, e); }
                });
                None
            }
            _ => None,
        };
        if let Some((state, run)) = work {
            if state == "checking" {
                st.latest_version = None;
                st.assets.clear();
                st.notes.clear();
                st.required_bytes = 0;
                st.needs_cleanup = false;
                *shared.manifest.lock().unwrap() = None;
            }
            st.busy = true;
            st.state = state.into();
            st.progress = 0;
            st.error = None;
            Some(run)
        } else { None }
    };
    if let Some(run) = task {
        let sh = Arc::clone(&shared);
        thread::spawn(move || run(sh));
    }
    let st = snapshot(&shared);
    if let Ok(mut s) = serde_json::to_string(&st) {
        s.push('\n');
        let _ = stream.write_all(s.as_bytes());
        let _ = stream.flush();
    }
}

fn main() {
    let cfg = Config::load().unwrap_or_else(|e| {
        eprintln!("[ai35g-updaterd] {e}");
        std::process::exit(1)
    });
    ensure_state_dir().unwrap_or_else(|e| {
        eprintln!("[ai35g-updaterd] {e}");
        std::process::exit(1)
    });
    let mut status = Status::initial(String::new(), cfg.channel.clone());
    let confirm = std::env::args().nth(1).as_deref() == Some("--confirm-boot");
    if let Err(e) = recover_pending(&mut status, confirm) {
        eprintln!("[ai35g-updaterd] {e}");
        if confirm { std::process::exit(1); }
        status.state = "error".into();
        status.error = Some(e);
    }
    if confirm { return; }
    let installed = read_installed_state();
    let version = if installed.version.is_empty() { "desconhecida".into() } else { installed.version.clone() };
    status.current_version = version.clone();
    status.installed_version = version;
    eprintln!("[ai35g-updaterd] starting; channel={} base_url={}", cfg.channel, cfg.base_url_trimmed());
    makedirs(RUN_DIR, 0o755).unwrap_or_else(|e| {
        eprintln!("[ai35g-updaterd] {e}");
        std::process::exit(1)
    });
    let _ = fs::remove_file(SOCKET_PATH);
    let listener = match UnixListener::bind(SOCKET_PATH) {
        Ok(l) => l,
        Err(e) => { eprintln!("[ai35g-updaterd] bind {}: {}", SOCKET_PATH, e); std::process::exit(1); }
    };
    if let Err(e) = set_runtime_perms(SOCKET_PATH) {
        eprintln!("[ai35g-updaterd] perms: {}", e);
        std::process::exit(1);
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
