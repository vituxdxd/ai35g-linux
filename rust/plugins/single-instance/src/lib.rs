use std::ffi::c_char;
use std::ffi::CStr;
use std::fs::{self, OpenOptions};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

static LOCK_FD: Mutex<i32> = Mutex::new(-1);
const RAISE_KEY: &str = "/org/asteroidos/launcher/raise-request";

fn lock_path(app_name: &str) -> String {
    let base = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/run/user/1000".to_string());
    let rel = app_name.trim_start_matches('/');
    format!("{}/single-instance-locks/{}/instance.lock", base.trim_end_matches('/'), rel)
}

#[no_mangle]
pub extern "C" fn lock(app_name: *const c_char) -> bool {
    if app_name.is_null() {
        return false;
    }
    let name = match unsafe { CStr::from_ptr(app_name) }.to_str() {
        Ok(s) => s,
        Err(_) => return false,
    };
    let path = lock_path(name);
    if let Some(parent) = Path::new(&path).parent() {
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o777));
    }
    let file = match OpenOptions::new().write(true).create(true).mode(0o666).open(&path) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let mut fl = libc::flock {
        l_type: libc::F_WRLCK as i16,
        l_whence: libc::SEEK_SET as i16,
        l_start: 0,
        l_len: 1,
        l_pid: 0,
    };
    let rc = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &mut fl) };
    if rc == -1 {
        return false;
    }
    match LOCK_FD.lock() {
        Ok(mut g) => {
            *g = file.as_raw_fd();
            std::mem::forget(file);
            true
        }
        Err(_) => false,
    }
}

#[no_mangle]
pub extern "C" fn unlock() {
    if let Ok(mut g) = LOCK_FD.lock() {
        if *g >= 0 {
            unsafe { libc::close(*g); }
            *g = -1;
        }
    }
}

fn token_from_binary(binary: &str) -> String {
    let base = Path::new(binary)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(binary);
    let mut s = base.to_ascii_lowercase();
    if let Some(stripped) = s.strip_suffix(".so") {
        s = stripped.to_string();
    }
    if let Some(stripped) = s.strip_prefix("asteroid-") {
        s = stripped.to_string();
    }
    let filtered: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if filtered.is_empty() { "app".to_string() } else { filtered }
}

#[no_mangle]
pub extern "C" fn activateExistingInstance(binary: *const c_char) -> bool {
    if binary.is_null() {
        return false;
    }
    let name = match unsafe { CStr::from_ptr(binary) }.to_str() {
        Ok(s) => s,
        Err(_) => return false,
    };
    let token = token_from_binary(name);
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let value = format!("{}|{}", token, nonce);
    let gvariant = format!("'{}'", value);
    let status = Command::new("/usr/bin/dconf")
        .args(["write", RAISE_KEY, &gvariant])
        .status();
    match status {
        Ok(s) if s.success() => {
            eprintln!("[ai35g-single-instance] raise request for {} ({})", name, token);
            true
        }
        Ok(s) => {
            eprintln!("[ai35g-single-instance] dconf write failed: {}", s);
            false
        }
        Err(e) => {
            eprintln!("[ai35g-single-instance] dconf exec failed: {}", e);
            false
        }
    }
}
