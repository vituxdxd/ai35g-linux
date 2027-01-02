use ai35g_updater::*;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

fn request(cmd: &str) -> Result<Status, String> {
    let mut stream = UnixStream::connect(SOCKET_PATH).map_err(|e| format!("conectar {}: {}", SOCKET_PATH, e))?;
    stream.set_read_timeout(Some(Duration::from_secs(30))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let line = serde_json::to_string(&Request { cmd: cmd.into() }).map_err(|e| e.to_string())? + "\n";
    stream.write_all(line.as_bytes()).map_err(|e| format!("enviar comando: {}", e))?;
    stream.flush().ok();
    let mut reader = BufReader::new(stream);
    let mut resp = String::new();
    reader.read_line(&mut resp).map_err(|e| format!("ler resposta: {}", e))?;
    serde_json::from_str::<Status>(resp.trim()).map_err(|e| format!("resposta inválida: {} ({})", e, resp.trim()))
}

fn print_status(st: &Status) {
    println!("versao_instalada: {}", st.current_version);
    println!("canal: {}", st.channel);
    println!("estado: {}", st.state);
    println!("versao_disponivel: {}", st.latest_version.clone().unwrap_or_else(|| "-".into()));
    if !st.notes.is_empty() {
        println!("notas: {}", st.notes.lines().next().unwrap_or(""));
    }
    println!("progresso: {}%", st.progress);
    println!("armazenamento_livre_mb: {}", st.free_bytes / 1024 / 1024);
    println!("armazenamento_necessario_mb: {}", st.required_bytes / 1024 / 1024);
    println!("precisa_limpeza: {}", st.needs_cleanup);
    println!("pode_reiniciar: {}", st.can_reboot);
    if let Some(e) = &st.error {
        println!("erro: {}", e);
    }
}

fn verify_files(manifest: &str, sig: &str, pubkey: &str) -> Result<(), String> {
    let m = std::fs::read(manifest).map_err(|e| format!("ler {}: {}", manifest, e))?;
    let s = std::fs::read(sig).map_err(|e| format!("ler {}: {}", sig, e))?;
    let key_bytes = if pubkey.len() == 64 && pubkey.chars().all(|c| c.is_ascii_hexdigit()) {
        hex_decode(pubkey)?
    } else {
        let raw = std::fs::read_to_string(pubkey).map_err(|e| format!("ler {}: {}", pubkey, e))?;
        let mut token = None;
        for line in raw.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') { continue; }
            let parts: Vec<&str> = line.split_whitespace().collect();
            let cand = if parts.len() >= 2 { parts[parts.len() - 1] } else { parts[0] };
            if cand.len() == 64 && cand.chars().all(|c| c.is_ascii_hexdigit()) {
                token = Some(cand.to_string());
                break;
            }
        }
        let token = token.ok_or_else(|| "chave pública inválida".to_string())?;
        hex_decode(&token)?
    };
    if key_bytes.len() != 32 { return Err("chave pública Ed25519 precisa de 32 bytes".into()); }
    let mut key = [0u8; 32];
    key.copy_from_slice(&key_bytes);
    verify_manifest_signature(&m, &s, &key)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.get(0).cloned().unwrap_or_else(|| "status".into());
    if cmd == "verify" {
        if args.len() < 4 {
            eprintln!("uso: ai35g-updater verify <manifest> <assinatura> <arquivo-chave-hex|hex>");
            std::process::exit(2);
        }
        match verify_files(&args[1], &args[2], &args[3]) {
            Ok(()) => { println!("assinatura Ed25519 válida"); std::process::exit(0); }
            Err(e) => { eprintln!("assinatura inválida: {}", e); std::process::exit(1); }
        }
    }
    let json = args.iter().any(|a| a == "--json");
    let wait = matches!(cmd.as_str(), "check" | "install" | "cleanup");
    let mut st = match request(&cmd) {
        Ok(s) => s,
        Err(e) => { eprintln!("ai35g-updater: {}", e); std::process::exit(2); }
    };
    if wait {
        let mut last_progress = 999u32;
        let mut last_state = String::new();
        loop {

            if !json && (st.progress != last_progress || st.state != last_state) {
                eprintln!("[{}] {}%", st.state, st.progress);
                last_progress = st.progress;
                last_state = st.state.clone();
            }
            if !st.busy { break; }
            std::thread::sleep(Duration::from_millis(400));
            match request("status") {
                Ok(s) => st = s,
                Err(e) => { eprintln!("ai35g-updater: {}", e); std::process::exit(2); }
            }
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&st).unwrap_or_default());
    } else {
        print_status(&st);
    }
    if let Some(_) = &st.error { std::process::exit(1); }
}
