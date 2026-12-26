use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const LISTEN_ADDR: &str = "127.0.0.1:18080";
const HOME_URL: &str = "http://127.0.0.1:18080/";
const DEFAULT_START_URL: &str = "https://www.google.com/";
const SERVO_BIN: &str = "/opt/servo/servoshell";
const YT_DLP_BIN: &str = "/usr/bin/yt-dlp";
const CFG_DIR: &str = "/etc/ai35g-browser";

#[derive(Clone)]
struct Config {
    use_gpu: bool,
    dark_oled: bool,
}

struct SharedState {
    exit_flag: AtomicBool,
    cfg: Mutex<Config>,
    servo: Mutex<Option<Child>>,
    video: Mutex<Option<Child>>,
    last_video_msg: Mutex<String>,
    history: Mutex<Vec<String>>,
}

impl Drop for SharedState {
    fn drop(&mut self) {
        if let Ok(mut g) = self.video.lock() {
            if let Some(mut c) = g.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        if let Ok(mut g) = self.servo.lock() {
            if let Some(mut c) = g.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}


fn ensure_session_env(cmd: &mut Command) {
    let xdg = env::var("XDG_RUNTIME_DIR")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/run/user/1000".to_string());
    cmd.env("XDG_RUNTIME_DIR", &xdg);

    let wayland = env::var("WAYLAND_DISPLAY")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| {
            if let Ok(rd) = fs::read_dir(&xdg) {
                let mut names: Vec<String> = rd
                    .flatten()
                    .filter_map(|e| e.file_name().into_string().ok())
                    .filter(|n| n.starts_with("wayland-") && !n.ends_with(".lock"))
                    .collect();
                names.sort();
                if let Some(first) = names.into_iter().next() {
                    return first;
                }
            }
            "wayland-0".to_string()
        });
    cmd.env("WAYLAND_DISPLAY", &wayland);

    if env::var("DBUS_SESSION_BUS_ADDRESS").map(|v| v.is_empty()).unwrap_or(true) {
        cmd.env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}/bus", xdg));
    }
    if env::var("PULSE_SERVER").map(|v| v.is_empty()).unwrap_or(true) {
        cmd.env("PULSE_SERVER", format!("unix:{}/pulse/native", xdg));
    }
}

fn config_path() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| "/home/ceres".to_string());
    PathBuf::from(home).join(".config/ai35g-browser/settings.conf")
}

fn load_config() -> Config {
    let mut cfg = Config {
        use_gpu: false,
        dark_oled: false,
    };
    if let Ok(txt) = fs::read_to_string(config_path()) {
        for line in txt.lines() {
            if let Some(v) = line.strip_prefix("render_mode=") {
                cfg.use_gpu = v.trim() == "gpu";
            } else if let Some(v) = line.strip_prefix("dark_oled=") {
                cfg.dark_oled = v.trim() == "1";
            }
        }
    }
    cfg
}

fn save_config(cfg: &Config) {
    let p = config_path();
    if let Some(parent) = p.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let body = format!(
        "render_mode={}\ndark_oled={}\n",
        if cfg.use_gpu { "gpu" } else { "sw" },
        if cfg.dark_oled { 1 } else { 0 }
    );
    let _ = fs::write(p, body);
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let (Some(h), Some(l)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                    out.push((h << 4) | l);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k), url_decode(v));
        } else {
            map.insert(url_decode(pair), String::new());
        }
    }
    map
}

fn extract_json_str(line: &str, key: &str) -> Option<String> {
    let pat = format!("\"{}\":", key);
    let idx = line.find(&pat)?;
    let rest = line[idx + pat.len()..].trim_start();
    if !rest.starts_with('"') {
        return None;
    }
    let bytes = rest.as_bytes();
    let mut out = String::new();
    let mut i = 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some(out),
            b'\\' if i + 1 < bytes.len() => {
                i += 1;
                match bytes[i] {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push(' '),
                    b'r' => {}
                    b't' => out.push(' '),
                    b'u' if i + 4 < bytes.len() => {
                        if let Ok(code) = u32::from_str_radix(
                            std::str::from_utf8(&bytes[i + 1..i + 5]).unwrap_or("3f"),
                            16,
                        ) {
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        i += 4;
                    }
                    other => out.push(other as char),
                }
            }
            _ => {
                let s = &rest[i..];
                if let Some(ch) = s.chars().next() {
                    out.push(ch);
                    i += ch.len_utf8();
                    continue;
                }
                break;
            }
        }
        i += 1;
    }
    None
}

fn normalize_url(input: &str) -> String {
    let t = input.trim();
    if t.is_empty() {
        return HOME_URL.to_string();
    }
    if t.starts_with("http://") || t.starts_with("https://") {
        return t.to_string();
    }
    if !t.contains(' ') && t.contains('.') {
        return format!("https://{}", t);
    }
    format!("https://www.google.com/search?q={}", url_encode(t))
}

fn base_css() -> &'static str {
    r#"
* { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
html, body {
  margin: 0; padding: 0;
  background: #000; color: #f2f2f2;
  font-family: "Open Sans", "Noto Sans", sans-serif;
  font-size: 16px;
}
.wrap { padding: 14px 14px 72px; max-width: 412px; margin: 0 auto; }
h1 { font-size: 20px; margin: 4px 0 12px; font-weight: 600; color: #fff; }
.bar { display: flex; gap: 6px; margin-bottom: 10px; }
input[type=text] {
  flex: 1; min-width: 0;
  background: #16161a; color: #fff;
  border: 1px solid #333; border-radius: 12px;
  padding: 11px 12px; font-size: 15px;
}
button, .btn {
  background: #00838f; color: #fff; border: 0;
  border-radius: 12px; padding: 11px 14px;
  font-size: 14px; font-weight: 600;
  text-decoration: none; display: inline-flex;
  align-items: center; justify-content: center;
}
.btn-yt { background: #c62828; }
.btn-sec { background: #1e1e24; border: 1px solid #333; }
.grid {
  display: grid; grid-template-columns: 1fr 1fr; gap: 8px;
  margin-bottom: 14px;
}
.tile {
  background: #121216; border: 1px solid #26262e;
  border-radius: 14px; padding: 14px 10px;
  text-align: center; color: #fff; text-decoration: none;
  font-size: 15px; font-weight: 600;
}
.tile small { display: block; color: #8c8c98; font-weight: 400; font-size: 12px; margin-top: 2px; }
.card {
  background: #121216; border: 1px solid #26262e;
  border-radius: 12px; padding: 10px 12px; margin-bottom: 8px;
}
.card-title { font-size: 14px; color: #fff; margin-bottom: 6px; line-height: 1.3; }
.card-meta { font-size: 12px; color: #9a9aa6; margin-bottom: 8px; }
.row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }
.note { font-size: 12px; color: #8c8c98; line-height: 1.4; margin-top: 8px; }
.hist a { display: block; color: #80deea; font-size: 13px; padding: 5px 0; text-decoration: none; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
"#
}

fn page_home(state: &SharedState) -> String {
    let cfg = state.cfg.lock().unwrap().clone();
    let msg = state.last_video_msg.lock().unwrap().clone();
    let hist = state.history.lock().unwrap().clone();
    let hist_html = if hist.is_empty() {
        String::new()
    } else {
        let mut s = String::from("<div class=\"card hist\"><div class=\"card-meta\">Recentes</div>");
        for u in hist.iter().rev().take(5) {
            s.push_str(&format!(
                "<a href=\"/go?q={}\">{}</a>",
                url_encode(u),
                html_escape(u)
            ));
        }
        s.push_str("</div>");
        s
    };
    let msg_html = if msg.is_empty() {
        String::new()
    } else {
        format!("<div class=\"card\"><div class=\"card-meta\">{}</div></div>", html_escape(&msg))
    };

    format!(
        r#"<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Navegador</title><style>{css}</style></head>
<body><div class="wrap">
<h1>Navegador</h1>
<form class="bar" action="/go" method="get">
  <input type="text" name="q" placeholder="URL ou busca no Google..." autocomplete="off">
  <button type="submit">Ir</button>
</form>
<form class="bar" action="/yt" method="get">
  <input type="text" name="q" placeholder="Buscar no YouTube..." autocomplete="off">
  <button class="btn-yt" type="submit">YT</button>
</form>
{msg}
<div class="grid">
  <a class="tile" href="https://m.youtube.com">YouTube<small>Site com JS</small></a>
  <a class="tile" href="/yt?q=lofi+beats">Videos<small>Player leve 360p</small></a>
  <a class="tile" href="https://www.google.com/">Google<small>Pagina inicial</small></a>
  <a class="tile" href="https://pt.m.wikipedia.org">Wikipedia<small>Mobile</small></a>
  <a class="tile" href="https://news.ycombinator.com">Hacker News<small>Leitura</small></a>
  <a class="tile" href="https://github.com/vituxdxd/ai35g-linux">GitHub<small>ai35g-linux</small></a>
</div>
<div class="card">
  <div class="card-meta">Ajustes de desempenho</div>
  <div class="row">
    <a class="btn {gpu_cls}" href="/mode?gpu={gpu_next}">{gpu_lbl}</a>
    <a class="btn btn-sec" href="/stop-video">Parar video</a>
    <a class="btn btn-sec" href="/exit">Sair</a>
  </div>
  <div class="note">O modo Software exibe imagens e textos sem falhas do shader Mali-T820. Trocar Software/GPU vale ao reabrir o app.</div>
</div>
{hist}
</div></body></html>"#,
        css = base_css(),
        msg = msg_html,
        gpu_cls = if cfg.use_gpu { "" } else { "btn-sec" },
        gpu_next = if cfg.use_gpu { 0 } else { 1 },
        gpu_lbl = if cfg.use_gpu {
            "GPU: Panfrost (beta)"
        } else {
            "Render: Software (estavel)"
        },
        hist = hist_html
    )
}

fn page_yt_search(query: &str) -> String {
    let q = query.trim();
    let mut cards = String::new();
    if !q.is_empty() {
        let target = format!("ytsearch6:{}", q);
        let out = Command::new(YT_DLP_BIN)
            .args([
                "--flat-playlist",
                "--no-warnings",
                "--socket-timeout",
                "15",
                "--dump-json",
                &target,
            ])
            .output();
        match out {
            Ok(o) if o.status.success() => {
                let text = String::from_utf8_lossy(&o.stdout);
                for line in text.lines() {
                    let id = extract_json_str(line, "id").unwrap_or_default();
                    let title =
                        extract_json_str(line, "title").unwrap_or_else(|| "Video".to_string());
                    let channel = extract_json_str(line, "channel")
                        .or_else(|| extract_json_str(line, "uploader"))
                        .unwrap_or_default();
                    if id.is_empty() {
                        continue;
                    }
                    let watch_url = format!("https://www.youtube.com/watch?v={}", id);
                    cards.push_str(&format!(
                        r#"<div class="card">
<div class="card-title">{t}</div>
<div class="card-meta">{c}</div>
<div class="row">
  <a class="btn btn-yt" href="/play?url={u}">Assistir 360p</a>
  <a class="btn btn-sec" href="{w}">Abrir pagina</a>
</div></div>"#,
                        t = html_escape(&title),
                        c = html_escape(&channel),
                        u = url_encode(&watch_url),
                        w = html_escape(&watch_url)
                    ));
                }
                if cards.is_empty() {
                    cards.push_str("<div class=\"card\"><div class=\"card-meta\">Nenhum video encontrado.</div></div>");
                }
            }
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                cards.push_str(&format!(
                    "<div class=\"card\"><div class=\"card-meta\">Erro no yt-dlp: {}</div></div>",
                    html_escape(err.trim())
                ));
            }
            Err(e) => {
                cards.push_str(&format!(
                    "<div class=\"card\"><div class=\"card-meta\">yt-dlp indisponivel: {}</div></div>",
                    html_escape(&e.to_string())
                ));
            }
        }
    }

    format!(
        r#"<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>YouTube</title><style>{css}</style></head>
<body><div class="wrap">
<div class="row" style="margin-bottom:8px">
  <a class="btn btn-sec" href="/">Inicio</a>
  <h1 style="margin:0">Videos</h1>
</div>
<form class="bar" action="/yt" method="get">
  <input type="text" name="q" value="{q}" placeholder="Buscar video...">
  <button class="btn-yt" type="submit">Buscar</button>
</form>
{cards}
</div></body></html>"#,
        css = base_css(),
        q = html_escape(q),
        cards = cards
    )
}

fn spawn_video_player(state: &Arc<SharedState>, page_url: &str) -> String {
    if let Ok(mut g) = state.video.lock() {
        if let Some(mut c) = g.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
    let out = Command::new(YT_DLP_BIN)
        .args([
            "-g",
            "--no-playlist",
            "--no-warnings",
            "--socket-timeout",
            "15",
            "-f",
            "18/best[height<=480][vcodec^=avc1]/bestvideo[height<=360][vcodec^=avc1][protocol=https]+bestaudio[ext=m4a][protocol=https]/bestvideo[height<=360][ext=mp4]+bestaudio[ext=m4a]/best",
            page_url,
        ])
        .output();

    let urls: Vec<String> = match out {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| l.starts_with("http://") || l.starts_with("https://"))
            .collect(),
        Ok(o) => {
            let err = String::from_utf8_lossy(&o.stderr).trim().to_string();
            return format!("Erro ao resolver video: {}", err);
        }
        Err(e) => return format!("yt-dlp indisponivel: {}", e),
    };

    if urls.is_empty() {
        return "Nao encontrei stream compativel para este video.".to_string();
    }

    let mut gst_cmd = Command::new("/usr/bin/gst-launch-1.0");
    if urls.len() >= 2 {
        gst_cmd.args([
            "-q",
            "uridecodebin3",
            &format!("uri={}", urls[0]),
            "!",
            "queue",
            "max-size-time=2000000000",
            "!",
            "videoconvert",
            "!",
            "waylandsink",
            "uridecodebin3",
            &format!("uri={}", urls[1]),
            "!",
            "queue",
            "max-size-time=2000000000",
            "!",
            "audioconvert",
            "!",
            "audioresample",
            "!",
            "pulsesink",
        ]);
    } else {
        gst_cmd.args([
            "-q",
            "playbin3",
            &format!("uri={}", urls[0]),
            "video-sink=waylandsink",
            "audio-sink=pulsesink",
        ]);
    }
    ensure_session_env(&mut gst_cmd);
    let err_stdio = fs::File::create("/tmp/ai35g-gst.log")
        .map(Stdio::from)
        .unwrap_or_else(|_| Stdio::null());
    let child = gst_cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(err_stdio)
        .spawn();

    match child {
        Ok(mut c) => {
            thread::sleep(Duration::from_millis(400));
            if let Ok(Some(st)) = c.try_wait() {
                let err = fs::read_to_string("/tmp/ai35g-gst.log").unwrap_or_default();
                let short: String = err.trim().chars().take(240).collect();
                return format!("GStreamer saiu cedo ({}) [{} URLs]: {}", st, urls.len(), short);
            }
            *state.video.lock().unwrap() = Some(c);
            format!(
                "Reproduzindo via GStreamer ({} stream(s)). Toque em Parar video para voltar.",
                urls.len()
            )
        }
        Err(e) => format!("Falha ao abrir gst-launch-1.0: {}", e),
    }
}

fn send_http(mut stream: TcpStream, status: &str, ctype: &str, body: &str, extra: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {len}\r\nConnection: close\r\n{extra}\r\n{body}",
        status = status,
        ctype = ctype,
        len = body.len(),
        extra = extra,
        body = body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream, state: Arc<SharedState>) {
    let mut buf = [0u8; 4096];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let req = String::from_utf8_lossy(&buf[..n]);
    let first = req.lines().next().unwrap_or("");
    let target = first.split_whitespace().nth(1).unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let params = parse_query(query);

    match path {
        "/" => send_http(stream, "200 OK", "text/html; charset=utf-8", &page_home(&state), ""),
        "/go" => {
            let dest = normalize_url(params.get("q").map(|s| s.as_str()).unwrap_or(""));
            if dest != HOME_URL {
                let mut h = state.history.lock().unwrap();
                h.retain(|x| x != &dest);
                h.push(dest.clone());
                if h.len() > 20 {
                    h.remove(0);
                }
            }
            let extra = format!("Location: {}\r\n", dest);
            send_http(stream, "302 Found", "text/plain", "", &extra);
        }
        "/yt" => {
            let q = params.get("q").map(|s| s.as_str()).unwrap_or("");
            send_http(stream, "200 OK", "text/html; charset=utf-8", &page_yt_search(q), "");
        }
        "/play" => {
            let u = params.get("url").map(|s| s.as_str()).unwrap_or("");
            let msg = if u.starts_with("http://") || u.starts_with("https://") {
                spawn_video_player(&state, u)
            } else {
                "URL de video invalida.".to_string()
            };
            *state.last_video_msg.lock().unwrap() = msg.clone();
            let body = format!(
                r#"<!doctype html><html lang="pt-BR"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Player</title><style>{css}</style></head>
<body><div class="wrap">
<h1>Player de video</h1>
<div class="card"><div class="card-title">{m}</div></div>
<div class="row">
  <a class="btn btn-yt" href="/stop-video">Parar video</a>
  <a class="btn btn-sec" href="/">Inicio</a>
</div>
</div></body></html>"#,
                css = base_css(),
                m = html_escape(&msg)
            );
            send_http(
                stream,
                "200 OK",
                "text/html; charset=utf-8",
                &body,
                "Access-Control-Allow-Origin: *\r\n",
            );
        }
        "/stop-video" => {
            if let Ok(mut g) = state.video.lock() {
                if let Some(mut c) = g.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            *state.last_video_msg.lock().unwrap() = "Video parado.".to_string();
            send_http(stream, "302 Found", "text/plain", "", "Location: /\r\n");
        }
        "/mode" => {
            let mut cfg = state.cfg.lock().unwrap();
            if let Some(g) = params.get("gpu") {
                cfg.use_gpu = g != "0";
                save_config(&cfg);
            }
            send_http(stream, "302 Found", "text/plain", "", "Location: /\r\n");
        }
        "/exit" => {
            send_http(
                stream,
                "200 OK",
                "text/plain",
                "bye",
                "Access-Control-Allow-Origin: *\r\n",
            );
            state.exit_flag.store(true, Ordering::SeqCst);
            if let Ok(mut g) = state.video.lock() {
                if let Some(mut c) = g.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            if let Ok(mut g) = state.servo.lock() {
                if let Some(mut c) = g.take() {
                    let _ = c.kill();
                }
            }
        }
        _ => send_http(stream, "404 Not Found", "text/plain", "not found", ""),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let start_url = args
        .first()
        .map(|s| normalize_url(s))
        .unwrap_or_else(|| DEFAULT_START_URL.to_string());

    let cfg = load_config();
    let state = Arc::new(SharedState {
        exit_flag: AtomicBool::new(false),
        cfg: Mutex::new(cfg.clone()),
        servo: Mutex::new(None),
        video: Mutex::new(None),
        last_video_msg: Mutex::new(String::new()),
        history: Mutex::new(Vec::new()),
    });

    let listener = match TcpListener::bind(LISTEN_ADDR) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ai35g-browser: bind {} failed: {}", LISTEN_ADDR, e);
            std::process::exit(1);
        }
    };
    let _ = listener.set_nonblocking(true);

    let srv_state = Arc::clone(&state);
    thread::spawn(move || {
        while !srv_state.exit_flag.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let st = Arc::clone(&srv_state);
                    thread::spawn(move || handle_client(stream, st));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(25));
                }
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        }
    });

    let home = env::var("HOME").unwrap_or_else(|_| "/home/ceres".to_string());
    let servo_cfg = format!("{}/.config/servo", home);
    let _ = fs::create_dir_all(&servo_cfg);

    let mut cmd = Command::new(SERVO_BIN);
    cmd.args([
        "--no-native-titlebar",
        "--window-size=412x502",
        "--screen-size=412x502",
        "--layout-threads=2",
        "--user-agent=android",
        &format!("--config-dir={}", servo_cfg),
        &format!("--prefs-file={}/servo-prefs.json", CFG_DIR),
        &format!("--user-stylesheet={}/watch.css", CFG_DIR),
        &format!("--userscripts={}/userscripts", CFG_DIR),
        &start_url,
    ]);
    ensure_session_env(&mut cmd);
    cmd.env("PAN_MESA_DEBUG", "noafbc");
    if cfg.use_gpu {
        cmd.env("MESA_GL_VERSION_OVERRIDE", "3.2");
        cmd.env("MESA_GLSL_VERSION_OVERRIDE", "150");
    } else {
        cmd.env("LIBGL_ALWAYS_SOFTWARE", "1");
        cmd.env("SURFMAN_FORCE_GLES", "1");
    }

    match cmd.spawn() {
        Ok(child) => {
            *state.servo.lock().unwrap() = Some(child);
        }
        Err(e) => {
            eprintln!("ai35g-browser: failed to spawn {}: {}", SERVO_BIN, e);
            std::process::exit(1);
        }
    }

    loop {
        if state.exit_flag.load(Ordering::SeqCst) {
            break;
        }
        let exited = {
            let mut g = state.servo.lock().unwrap();
            if let Some(c) = g.as_mut() {
                match c.try_wait() {
                    Ok(Some(_)) => true,
                    Ok(None) => false,
                    Err(_) => true,
                }
            } else {
                true
            }
        };
        if exited {
            break;
        }
        thread::sleep(Duration::from_millis(120));
    }
    state.exit_flag.store(true, Ordering::SeqCst);
}
