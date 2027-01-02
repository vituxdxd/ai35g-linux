use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

const ETC_LOCALE: &str = "/etc/locale.conf";
const USER_LOCALE: &str = "/home/.system/var/lib/environment/1000/locale.conf";
const USER_UID: u32 = 1000;
const USER_GID: u32 = 1000;

fn valid_locale(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '@' | '-'))
}

fn write_locale_file(path: &str, content: &str, uid: u32, gid: u32, mode: u32) -> Result<(), String> {
    if let Some(parent) = Path::new(path).parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {}: {}", parent.display(), e))?;
    }
    let tmp = format!("{}.tmp", path);
    {
        let mut f = File::create(&tmp).map_err(|e| format!("criar {}: {}", tmp, e))?;
        f.write_all(content.as_bytes()).map_err(|e| e.to_string())?;
        f.sync_all().map_err(|e| e.to_string())?;
    }
    let cpath = std::ffi::CString::new(tmp.clone()).map_err(|_| "path inválido".to_string())?;
    unsafe { libc::chown(cpath.as_ptr(), uid, gid); }
    let _ = fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(mode));
    fs::rename(&tmp, path).map_err(|e| format!("renomear {}: {}", path, e))?;
    Ok(())
}

fn set_locale(locale: &str) -> Result<(), String> {
    if !valid_locale(locale) {
        return Err(format!("locale inválido rejeitado: {:?}", locale));
    }
    let etc_content = format!("LANG={}\n", locale);
    write_locale_file(ETC_LOCALE, &etc_content, 0, 0, 0o644)?;
    let user_content = format!("# This is the default locale\nLANG={}\n", locale);
    write_locale_file(USER_LOCALE, &user_content, USER_UID, USER_GID, 0o644)?;
    eprintln!("[ai35g-localed] persisted LANG={} to {} and {}", locale, ETC_LOCALE, USER_LOCALE);
    Ok(())
}

fn read_etc_lang() -> Option<String> {
    let s = fs::read_to_string(ETC_LOCALE).ok()?;
    for line in s.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("LANG=") {
            let v = v.trim().trim_matches('"');
            if valid_locale(v) {
                return Some(v.to_string());
            }
        }
    }
    None
}

fn read_user_lang() -> Option<String> {
    let s = fs::read_to_string(USER_LOCALE).ok()?;
    for line in s.lines() {
        let line = line.trim();
        if let Some(v) = line.strip_prefix("LANG=") {
            return Some(v.trim().trim_matches('"').to_string());
        }
    }
    None
}

fn parse_locale_arg(line: &str) -> Option<String> {
    let t = line.trim();
    if let Some(rest) = t.strip_prefix("string \"") {
        if let Some(end) = rest.rfind('"') {
            let val = &rest[..end];
            if valid_locale(val) {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn spawn_monitor() {
    loop {
        let child = Command::new("/usr/bin/dbus-monitor")
            .args([
                "--system",
                "type='method_call',interface='org.nemomobile.lipstick',member='selectLocale'",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match child {
            Ok(mut c) => {
                if let Some(stdout) = c.stdout.take() {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Some(loc) = parse_locale_arg(&line) {
                            if let Err(e) = set_locale(&loc) {
                                eprintln!("[ai35g-localed] erro ao persistir {}: {}", loc, e);
                            }
                        }
                    }
                }
                let _ = c.wait();
            }
            Err(e) => eprintln!("[ai35g-localed] falha ao iniciar dbus-monitor: {}", e),
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn main() {
    eprintln!("[ai35g-localed] starting locale persistence bridge");
    // On boot, if /etc/locale.conf was updated externally (systemd-localed),
    // propagate it to the per-user EnvironmentFile read by user@1000.service.
    if let Some(etc) = read_etc_lang() {
        if read_user_lang().as_deref() != Some(etc.as_str()) {
            if let Err(e) = set_locale(&etc) {
                eprintln!("[ai35g-localed] startup sync failed: {}", e);
            }
        }
    }
    spawn_monitor();
}
