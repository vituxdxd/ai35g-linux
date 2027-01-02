use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, Frame, Label, Layout, Margin, Painter, Pos2,
    RichText, Sense, Stroke, Ui, Vec2,
};
use serde::Deserialize;

mod asteroid_ui;
mod topmost;

use asteroid_ui::{UPDATES, WHITE};

const DEFAULT_SOCK_PATH: &str = "/run/ai35g-updater.sock";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(800);
const BUSY_REPAINT: Duration = Duration::from_millis(400);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(6);
const REBOOT_FEEDBACK: Duration = Duration::from_secs(8);

/// Margens laterais seguras (gesto de borda de 22 px do compositor).
const SIDE_MARGIN: i8 = 24;
/// Margem inferior do dock; mantem o conteudo terminando em y <= 472.
const DOCK_BOTTOM_MARGIN: i8 = 30;
/// Faixa reservada ao handle de Recents do compositor (y >= 476).
#[cfg(test)]
const RECENTS_HANDLE_Y: f32 = 476.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    Pt,
    En,
}

fn locale_from_conf() -> Option<String> {
    let raw = std::fs::read_to_string("/etc/locale.conf").ok()?;
    for line in raw.lines() {
        let line = line.trim();
        if let Some(val) = line.strip_prefix("LANG=") {
            let clean = val.trim().trim_matches('"').trim_matches('\'');
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
        }
    }
    None
}

impl Lang {
    fn detect() -> Self {
        let raw = std::env::var("LC_ALL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("LANG").ok().filter(|v| !v.trim().is_empty()))
            .or_else(locale_from_conf)
            .unwrap_or_default();
        if raw.trim().to_ascii_lowercase().starts_with("pt") {
            Lang::Pt
        } else {
            Lang::En
        }
    }

    fn t<'a>(&self, pt: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::Pt => pt,
            Lang::En => en,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
#[allow(dead_code)]
struct Asset {
    name: String,
    kind: String,
    size_bytes: u64,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct Status {
    current_version: String,
    channel: String,
    latest_version: Option<String>,
    published_at: Option<String>,
    notes: String,
    state: String,
    busy: bool,
    progress: f32,
    error: Option<String>,
    needs_cleanup: bool,
    free_bytes: u64,
    required_bytes: u64,
    can_reboot: bool,
    assets: Vec<Asset>,
    installed_version: String,
}

impl Status {
    fn low_space(&self) -> bool {
        self.required_bytes > 0 && self.free_bytes < self.required_bytes
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cmd {
    Status,
    Check,
    Install,
    Cleanup,
    Reboot,
}

impl Cmd {
    fn wire(self) -> &'static str {
        match self {
            Cmd::Status => "status",
            Cmd::Check => "check",
            Cmd::Install => "install",
            Cmd::Cleanup => "cleanup",
            Cmd::Reboot => "reboot",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    None,
    Cmd(Cmd),
    StartCleanupConfirm,
}

enum Event {
    Snapshot { status: Status, from_action: bool },
    Unavailable,
}

fn sock_path() -> String {
    std::env::var("AI35G_UPDATER_SOCK")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_SOCK_PATH.to_string())
}

fn request(cmd: &str) -> Result<Status, String> {
    let mut stream = UnixStream::connect(sock_path()).map_err(|e| format!("connect: {e}"))?;
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));
    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));
    let req = format!("{{\"cmd\":\"{cmd}\"}}\n");
    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.flush())
        .map_err(|e| format!("write: {e}"))?;
    let mut reader = BufReader::new(&mut stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("read: {e}"))?;
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Err("empty response".to_string());
    }
    serde_json::from_str::<Status>(trimmed).map_err(|e| format!("parse: {e}"))
}

fn action_worker(ctx: egui::Context, cmd_rx: Receiver<Cmd>, ev_tx: Sender<Event>) {
    while let Ok(cmd) = cmd_rx.recv() {
        let event = match request(cmd.wire()) {
            Ok(status) => Event::Snapshot {
                status,
                from_action: true,
            },
            Err(_) => Event::Unavailable,
        };
        let _ = ev_tx.send(event);
        ctx.request_repaint();
    }
}

fn poll_worker(ctx: egui::Context, ev_tx: Sender<Event>, foreground: Arc<AtomicBool>) {
    let self_pid = std::process::id();
    let mut first_poll = true;
    loop {
        let fg = topmost::is_foreground(self_pid);
        foreground.store(fg, Ordering::Relaxed);
        if first_poll || fg {
            first_poll = false;
            let event = match request("status") {
                Ok(status) => Event::Snapshot {
                    status,
                    from_action: false,
                },
                Err(_) => Event::Unavailable,
            };
            let _ = ev_tx.send(event);
            ctx.request_repaint();
        }
        thread::sleep(POLL_INTERVAL);
    }
}

struct UpdatesApp {
    lang: Lang,
    cmd_tx: Sender<Cmd>,
    ev_rx: Receiver<Event>,
    status: Option<Status>,
    connected: Option<bool>,
    auto_checked: bool,
    inflight_until: Option<Instant>,
    cleanup_confirm_at: Option<Instant>,
    reboot_sent_at: Option<Instant>,
    cursor_hidden: bool,
    foreground: Arc<AtomicBool>,
}

impl UpdatesApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        asteroid_ui::setup(&cc.egui_ctx);

        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
        let (ev_tx, ev_rx) = mpsc::channel::<Event>();
        let ctx_worker = cc.egui_ctx.clone();
        let ev_worker = ev_tx.clone();
        thread::spawn(move || action_worker(ctx_worker, cmd_rx, ev_worker));
        let foreground = Arc::new(AtomicBool::new(true));
        let ctx_poll = cc.egui_ctx.clone();
        let fg_poll = foreground.clone();
        thread::spawn(move || poll_worker(ctx_poll, ev_tx, fg_poll));

        Self {
            lang: Lang::detect(),
            cmd_tx,
            ev_rx,
            status: None,
            connected: None,
            auto_checked: false,
            inflight_until: None,
            cleanup_confirm_at: None,
            reboot_sent_at: None,
            cursor_hidden: false,
            foreground,
        }
    }

    fn ready(&self) -> bool {
        self.inflight_until.is_none()
    }

    fn send_cmd(&mut self, cmd: Cmd) {
        if cmd != Cmd::Status {
            self.cleanup_confirm_at = None;
        }
        if self.cmd_tx.send(cmd).is_ok() {
            self.inflight_until = Some(Instant::now() + REQUEST_TIMEOUT + Duration::from_secs(2));
            if cmd == Cmd::Reboot {
                self.reboot_sent_at = Some(Instant::now());
            }
        } else {
            self.connected = Some(false);
            self.inflight_until = None;
        }
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.ev_rx.try_recv() {
            match event {
                Event::Snapshot {
                    status,
                    from_action,
                } => {
                    self.connected = Some(true);
                    if from_action {
                        self.inflight_until = None;
                    }
                    let state_changed = self.status.as_ref().map(|s| s.state.as_str())
                        != Some(status.state.as_str());
                    if state_changed {
                        self.cleanup_confirm_at = None;
                        if status.state != "reboot_required" {
                            self.reboot_sent_at = None;
                        }
                    }
                    if !self.auto_checked {
                        self.auto_checked = true;
                        let should_check = status.state == "idle" && !status.busy;
                        self.status = Some(status);
                        if should_check {
                            self.send_cmd(Cmd::Check);
                        }
                        continue;
                    }
                    self.status = Some(status);
                }
                Event::Unavailable => {
                    self.connected = Some(false);
                    self.inflight_until = None;
                    self.cleanup_confirm_at = None;
                    self.reboot_sent_at = None;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Classificacao de tela (mesma precedencia do draw_card original)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BusyKind {
    Checking,
    Downloading,
    Verifying,
    Installing,
    Confirming,
    Cleaning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Connecting,
    Unavailable,
    Busy(BusyKind),
    Update,
    Error,
    Reboot,
    Cleanup,
    UpToDate,
    Idle,
}

fn classify(snap: Option<&Status>, connected: Option<bool>) -> Screen {
    if connected == Some(false) {
        return Screen::Unavailable;
    }
    if connected.is_none() {
        return Screen::Connecting;
    }
    let Some(snap) = snap else {
        return Screen::Connecting;
    };
    match snap.state.as_str() {
        "checking" => Screen::Busy(BusyKind::Checking),
        "downloading" => Screen::Busy(BusyKind::Downloading),
        "verifying" => Screen::Busy(BusyKind::Verifying),
        "installing" => Screen::Busy(BusyKind::Installing),
        "confirming" => Screen::Busy(BusyKind::Confirming),
        "cleaning" => Screen::Busy(BusyKind::Cleaning),
        "update_available" => Screen::Update,
        "error" => Screen::Error,
        "reboot_required" => Screen::Reboot,
        "up_to_date" => {
            if snap.needs_cleanup || snap.low_space() {
                Screen::Cleanup
            } else {
                Screen::UpToDate
            }
        }
        _ => {
            if snap.needs_cleanup || snap.low_space() {
                Screen::Cleanup
            } else {
                Screen::Idle
            }
        }
    }
}

impl eframe::App for UpdatesApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        asteroid_ui::clear_color(UPDATES)
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !std::mem::replace(&mut self.cursor_hidden, true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorVisible(false));
        }
        ctx.set_cursor_icon(egui::CursorIcon::None);

        self.drain_events();

        if let Some(t) = self.inflight_until {
            if Instant::now() >= t {
                self.inflight_until = None;
            }
        }
        if let Some(t) = self.cleanup_confirm_at {
            if t.elapsed() >= CONFIRM_TIMEOUT {
                self.cleanup_confirm_at = None;
            }
        }
        if let Some(t) = self.reboot_sent_at {
            if t.elapsed() >= REBOOT_FEEDBACK {
                self.reboot_sent_at = None;
            }
        }

        let busy = self.connected == Some(true)
            && self
                .status
                .as_ref()
                .map(|s| {
                    s.busy
                        || matches!(
                            s.state.as_str(),
                            "checking" | "downloading" | "verifying" | "installing" | "cleaning"
                        )
                })
                .unwrap_or(false);
        if self.foreground.load(Ordering::Relaxed)
            && (busy || self.connected.is_none() || self.cleanup_confirm_at.is_some())
        {
            ctx.request_repaint_after(BUSY_REPAINT);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        asteroid_ui::paint_background(ui.ctx(), UPDATES);

        let lang = self.lang;
        let snap = self.status.clone();
        let connected = self.connected;
        let ready = self.ready();
        let confirm = self.cleanup_confirm_at.is_some();
        let reboot_sent = self.reboot_sent_at.is_some();
        let state = snap.as_ref().map(|s| s.state.as_str()).unwrap_or("");
        let busy = snap.as_ref().map(|s| s.busy).unwrap_or(false);
        let show_verify = connected == Some(true) && matches!(state, "idle" | "up_to_date");
        let screen = classify(snap.as_ref(), connected);
        let mut action = Action::None;

        // Dock inferior transparente: acoes do estado atual, sempre acima da
        // faixa do handle de Recents (margem inferior >= 30 px).
        egui::Panel::bottom("updates-bottom")
            .show_separator_line(false)
            .frame(Frame::new().inner_margin(Margin {
                left: SIDE_MARGIN,
                right: SIDE_MARGIN,
                top: 4,
                bottom: DOCK_BOTTOM_MARGIN,
            }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                match screen {
                    Screen::Unavailable => {
                        if asteroid_ui::primary_action_button(
                            ui,
                            lang.t("Tentar novamente", "Try again"),
                            true,
                        )
                        .clicked()
                        {
                            action = Action::Cmd(Cmd::Status);
                        }
                    }
                    Screen::Idle | Screen::UpToDate => {
                        let can = ready && !busy;
                        if asteroid_ui::primary_action_button(
                            ui,
                            lang.t("Verificar atualizações", "Check for updates"),
                            can,
                        )
                        .clicked()
                        {
                            action = Action::Cmd(Cmd::Check);
                        }
                    }
                    Screen::Cleanup => {
                        if show_verify {
                            let can = ready && !busy;
                            if secondary_pill_button(
                                ui,
                                lang.t("Verificar atualizações", "Check for updates"),
                                can,
                            )
                            .clicked()
                            {
                                action = Action::Cmd(Cmd::Check);
                            }
                            ui.add_space(8.0);
                        }
                        let label = cleanup_label(lang, confirm);
                        let can = ready && !busy;
                        if asteroid_ui::primary_action_button(ui, label, can).clicked() {
                            action = if confirm {
                                Action::Cmd(Cmd::Cleanup)
                            } else {
                                Action::StartCleanupConfirm
                            };
                        }
                    }
                    Screen::Update => {
                        if let Some(s) = snap.as_ref() {
                            let space_issue = s.needs_cleanup || s.low_space();
                            let can = ready && !s.busy;
                            if space_issue {
                                let label = cleanup_label(lang, confirm);
                                if asteroid_ui::primary_action_button(ui, label, can).clicked() {
                                    action = if confirm {
                                        Action::Cmd(Cmd::Cleanup)
                                    } else {
                                        Action::StartCleanupConfirm
                                    };
                                }
                            } else {
                                if secondary_pill_button(
                                    ui,
                                    lang.t("Verificar novamente", "Check again"),
                                    can,
                                )
                                .clicked()
                                {
                                    action = Action::Cmd(Cmd::Check);
                                }
                                ui.add_space(8.0);
                                if asteroid_ui::primary_action_button(
                                    ui,
                                    lang.t("Instalar atualização", "Install update"),
                                    can,
                                )
                                .clicked()
                                {
                                    action = Action::Cmd(Cmd::Install);
                                }
                            }
                        }
                    }
                    Screen::Error => {
                        if let Some(s) = snap.as_ref() {
                            let space_issue = s.needs_cleanup || s.low_space();
                            let can = ready && !s.busy;
                            if space_issue {
                                let label = cleanup_label(lang, confirm);
                                if secondary_pill_button(ui, label, can).clicked() {
                                    action = if confirm {
                                        Action::Cmd(Cmd::Cleanup)
                                    } else {
                                        Action::StartCleanupConfirm
                                    };
                                }
                                ui.add_space(8.0);
                            }
                            if asteroid_ui::primary_action_button(
                                ui,
                                lang.t("Tentar novamente", "Try again"),
                                can,
                            )
                            .clicked()
                            {
                                action = Action::Cmd(Cmd::Check);
                            }
                        }
                    }
                    Screen::Reboot => {
                        if let Some(s) = snap.as_ref() {
                            let label = if reboot_sent {
                                lang.t("Reiniciando...", "Restarting...")
                            } else {
                                lang.t("Reiniciar agora", "Restart now")
                            };
                            let can = ready && s.can_reboot && !reboot_sent;
                            if asteroid_ui::primary_action_button(ui, label, can).clicked() {
                                action = Action::Cmd(Cmd::Reboot);
                            }
                        }
                    }
                    Screen::Connecting | Screen::Busy(_) => {}
                }
            });

        egui::CentralPanel::default()
            .frame(Frame::new().inner_margin(Margin {
                left: SIDE_MARGIN,
                right: SIDE_MARGIN,
                top: 0,
                bottom: 0,
            }))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
                asteroid_ui::paint_header(ui, lang.t("Atualizações", "Updates"));
                draw_page_meta(ui, snap.as_ref(), lang);
                match screen {
                    Screen::Connecting => draw_connecting(ui, lang),
                    Screen::Unavailable => draw_unavailable(ui, lang),
                    Screen::Busy(kind) => {
                        if let Some(s) = snap.as_ref() {
                            draw_busy(ui, s, lang, kind);
                        } else {
                            draw_connecting(ui, lang);
                        }
                    }
                    Screen::Update => {
                        if let Some(s) = snap.as_ref() {
                            draw_update(ui, s, lang);
                        } else {
                            draw_connecting(ui, lang);
                        }
                    }
                    Screen::Error => {
                        if let Some(s) = snap.as_ref() {
                            draw_error(ui, s, lang);
                        } else {
                            draw_connecting(ui, lang);
                        }
                    }
                    Screen::Reboot => {
                        if let Some(s) = snap.as_ref() {
                            draw_reboot(ui, s, lang, reboot_sent);
                        } else {
                            draw_connecting(ui, lang);
                        }
                    }
                    Screen::Cleanup => {
                        if let Some(s) = snap.as_ref() {
                            draw_cleanup(ui, s, lang);
                        } else {
                            draw_connecting(ui, lang);
                        }
                    }
                    Screen::UpToDate => {
                        if let Some(s) = snap.as_ref() {
                            draw_up_to_date(ui, s, lang);
                        } else {
                            draw_connecting(ui, lang);
                        }
                    }
                    Screen::Idle => draw_idle(ui, lang),
                }
            });

        match action {
            Action::None => {}
            Action::Cmd(cmd) => {
                self.send_cmd(cmd);
                ui.ctx().request_repaint();
            }
            Action::StartCleanupConfirm => {
                self.cleanup_confirm_at = Some(Instant::now());
                ui.ctx().request_repaint();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Componentes visuais AsteroidOS
// ---------------------------------------------------------------------------

fn cleanup_label(lang: Lang, confirm: bool) -> &'static str {
    if confirm {
        lang.t("Confirmar limpeza", "Confirm cleanup")
    } else {
        lang.t("Liberar espaço", "Liberate space")
    }
}

fn top_spacer(ui: &mut Ui, content_h: f32, bias: f32) {
    let avail = ui.available_height();
    let top = ((avail - content_h) * bias).clamp(6.0_f32, 96.0_f32);
    ui.add_space(top);
}

fn hairline(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    asteroid_ui::paint_hairline(ui.painter(), rect, asteroid_ui::hairline());
}

fn draw_page_meta(ui: &mut Ui, snap: Option<&Status>, lang: Lang) {
    let current = snap
        .map(|s| s.current_version.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    let channel = snap
        .map(|s| s.channel.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("");
    let mut meta = format!("{} {}", lang.t("Versão atual", "Current version"), current);
    if !channel.is_empty() {
        match lang {
            Lang::Pt => meta.push_str(&format!(" · CANAL {}", channel.to_uppercase())),
            Lang::En => meta.push_str(&format!(" · {} CHANNEL", channel.to_uppercase())),
        }
    }
    ui.vertical_centered(|ui| {
        ui.add(
            Label::new(
                RichText::new(meta)
                    .font(asteroid_ui::font_regular(12.0))
                    .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
        ui.add_space(2.0);
        ui.add(
            Label::new(
                RichText::new(lang.t(
                    "Canal oficial • assinatura Ed25519",
                    "Official channel • Ed25519 signed",
                ))
                .font(asteroid_ui::font_regular(10.5))
                .color(asteroid_ui::text_faint()),
            )
            .wrap(),
        );
    });
    ui.add_space(6.0);
}

enum DiscIcon {
    Glyph(asteroid_ui::Icon),
    Power,
}

fn draw_status_disc(ui: &mut Ui, radius: f32, icon: DiscIcon, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(radius * 2.0, radius * 2.0), Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    asteroid_ui::paint_circle_disc(painter, center, radius, WHITE, 0.16);
    match icon {
        DiscIcon::Glyph(glyph) => {
            asteroid_ui::paint_icon(painter, center, radius * 0.98, glyph, color)
        }
        DiscIcon::Power => paint_power(painter, center, radius * 1.05, color),
    }
}

/// Icone de power no mesmo estilo de traco dos icones do modulo compartilhado.
fn paint_power(painter: &Painter, center: Pos2, size: f32, color: Color32) {
    let s = size.max(1.0);
    let stroke = Stroke::new((s * 0.07).clamp(1.8, 2.2), color);
    let arc_r = s * 0.34;
    let start = -std::f32::consts::FRAC_PI_2 + 0.62;
    let end = std::f32::consts::PI * 1.5 - 0.62;
    let n = 26;
    let mut prev = center + vec2(start.cos() * arc_r, start.sin() * arc_r);
    painter.circle_filled(prev, stroke.width * 0.5, color);
    for i in 1..=n {
        let a = start + (end - start) * (i as f32 / n as f32);
        let pt = center + vec2(a.cos() * arc_r, a.sin() * arc_r);
        painter.line_segment([prev, pt], stroke);
        prev = pt;
    }
    painter.circle_filled(prev, stroke.width * 0.5, color);
    let top = center + vec2(0.0, -s * 0.44);
    let bottom = center + vec2(0.0, -s * 0.02);
    painter.line_segment([top, bottom], stroke);
    painter.circle_filled(top, stroke.width * 0.5, color);
    painter.circle_filled(bottom, stroke.width * 0.5, color);
}

fn paint_arc(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    start: f32,
    sweep: f32,
    stroke: Stroke,
) {
    if sweep.abs() < 0.001_f32 || radius <= 0.0_f32 {
        return;
    }
    let steps = ((sweep.abs() / std::f32::consts::TAU * 64.0).ceil() as usize).max(4);
    let mut prev = center + vec2(start.cos() * radius, start.sin() * radius);
    let first = prev;
    for i in 1..=steps {
        let t = i as f32 / steps as f32;
        let a = start + sweep * t;
        let pt = center + vec2(a.cos() * radius, a.sin() * radius);
        painter.line_segment([prev, pt], stroke);
        prev = pt;
    }
    if stroke.width > 0.0_f32 {
        painter.circle_filled(first, stroke.width * 0.5, stroke.color);
        painter.circle_filled(prev, stroke.width * 0.5, stroke.color);
    }
}

fn draw_spinner(ui: &mut Ui, diameter: f32, time: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    let radius = (diameter * 0.5 - 3.0).max(4.0);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(2.0, Color32::from_white_alpha(54)),
    );
    let start = -std::f32::consts::FRAC_PI_2 + (time * 0.9) as f32;
    paint_arc(
        painter,
        center,
        radius,
        start,
        std::f32::consts::TAU * 0.28,
        Stroke::new(2.6, WHITE),
    );
}

fn draw_progress_ring(
    ui: &mut Ui,
    diameter: f32,
    progress: f32,
    time: f64,
    pct: i32,
    indeterminate: bool,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::hover());
    let center = rect.center();
    let painter = ui.painter();
    let radius = (diameter * 0.5 - 5.0).max(4.0);
    painter.circle_stroke(
        center,
        radius,
        Stroke::new(2.0, Color32::from_white_alpha(54)),
    );
    let arc_stroke = Stroke::new(2.8, WHITE);
    if indeterminate {
        let start = -std::f32::consts::FRAC_PI_2 + (time * 0.55) as f32;
        paint_arc(
            painter,
            center,
            radius,
            start,
            std::f32::consts::TAU * 0.28,
            arc_stroke,
        );
    } else {
        let frac = (progress / 100.0).clamp(0.0, 1.0);
        if frac > 0.0_f32 {
            paint_arc(
                painter,
                center,
                radius,
                -std::f32::consts::FRAC_PI_2,
                std::f32::consts::TAU * frac,
                arc_stroke,
            );
        }
    }
    painter.text(
        center,
        Align2::CENTER_CENTER,
        format!("{}%", pct),
        asteroid_ui::font_regular(30.0),
        WHITE,
    );
}

fn secondary_pill_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    let width = ui.available_width().max(80.0);
    let height = 44.0_f32;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let (fill_a, border_a) = if !enabled {
        (0.03_f32, 0.12_f32)
    } else if pressed {
        (0.18, 0.50)
    } else if hovered {
        (0.12, 0.42)
    } else {
        (0.06, 0.30)
    };
    let fill = Color32::from_white_alpha((fill_a * 255.0).round() as u8);
    let border = Color32::from_white_alpha((border_a * 255.0).round() as u8);
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(22),
        fill,
        Stroke::new(1.0, border),
        egui::StrokeKind::Inside,
    );
    let text_color = if enabled {
        WHITE
    } else {
        Color32::from_white_alpha(110)
    };
    let clip = rect
        .shrink2(vec2(16.0, 0.0))
        .intersect(ui.clip_rect());
    let text_painter = painter.with_clip_rect(clip);
    text_painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        asteroid_ui::font_regular(16.0),
        text_color,
    );
    response
}

fn draw_connecting(ui: &mut Ui, lang: Lang) {
    let time = ui.input(|i| i.time);
    top_spacer(ui, 140.0, 0.42);
    ui.vertical_centered(|ui| {
        draw_spinner(ui, 68.0, time);
        ui.add_space(12.0);
        ui.label(
            RichText::new(lang.t("Conectando...", "Connecting..."))
                .font(asteroid_ui::font_regular(21.0))
                .color(WHITE),
        );
        ui.add_space(4.0);
        ui.add(
            Label::new(
                RichText::new(lang.t(
                    "Falando com o serviço de atualização.",
                    "Talking to the update service.",
                ))
                .font(asteroid_ui::font_regular(12.5))
                .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
    });
}

fn draw_unavailable(ui: &mut Ui, lang: Lang) {
    top_spacer(ui, 170.0, 0.40);
    ui.vertical_centered(|ui| {
        draw_status_disc(
            ui,
            30.0,
            DiscIcon::Glyph(asteroid_ui::Icon::Warning),
            asteroid_ui::warning(),
        );
        ui.add_space(10.0);
        ui.add(
            Label::new(
                RichText::new(lang.t(
                    "Serviço de atualização indisponível",
                    "Update service unavailable",
                ))
                .font(asteroid_ui::font_regular(20.0))
                .color(WHITE),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(lang.t(
                    "O serviço de atualização não está respondendo. Verifique se o ai35g-updaterd está em execução.",
                    "The update service isn't responding. Make sure ai35g-updaterd is running.",
                ))
                .font(asteroid_ui::font_regular(12.5))
                .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
    });
}

fn draw_idle(ui: &mut Ui, lang: Lang) {
    top_spacer(ui, 140.0, 0.42);
    ui.vertical_centered(|ui| {
        draw_status_disc(
            ui,
            32.0,
            DiscIcon::Glyph(asteroid_ui::Icon::ArrowUp),
            WHITE,
        );
        ui.add_space(12.0);
        ui.label(
            RichText::new(lang.t("Pronto para verificar", "Ready to check"))
                .font(asteroid_ui::font_regular(21.0))
                .color(WHITE),
        );
        ui.add_space(4.0);
        ui.add(
            Label::new(
                RichText::new(lang.t(
                    "Toque em Verificar atualizações para procurar uma nova versão.",
                    "Tap Check for updates to look for a new version.",
                ))
                .font(asteroid_ui::font_regular(12.5))
                .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
    });
}

fn draw_up_to_date(ui: &mut Ui, snap: &Status, lang: Lang) {
    let latest = snap
        .latest_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    top_spacer(ui, 160.0, 0.42);
    ui.vertical_centered(|ui| {
        draw_status_disc(ui, 32.0, DiscIcon::Glyph(asteroid_ui::Icon::Check), WHITE);
        ui.add_space(12.0);
        ui.label(
            RichText::new(lang.t("Tudo atualizado", "Up to date"))
                .font(asteroid_ui::font_regular(21.0))
                .color(WHITE),
        );
        ui.add_space(4.0);
        ui.add(
            Label::new(
                RichText::new(lang.t(
                    "Você está na versão mais recente.",
                    "You're on the latest version.",
                ))
                .font(asteroid_ui::font_regular(12.5))
                .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
        if let Some(latest) = latest {
            ui.add_space(8.0);
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    lang.t("Versão mais recente:", "Latest version:"),
                    latest
                ))
                .font(asteroid_ui::font_regular(12.0))
                .color(asteroid_ui::text_muted()),
            );
        }
    });
}

fn draw_cleanup(ui: &mut Ui, snap: &Status, lang: Lang) {
    let low = snap.low_space();
    let title = if low && !snap.needs_cleanup {
        lang.t("Espaço insuficiente", "Not enough space")
    } else {
        lang.t("Limpeza necessária", "Cleanup needed")
    };
    let body = if low && !snap.needs_cleanup {
        lang.t(
            "Libere espaço para poder baixar a próxima atualização.",
            "Free up space to download the next update.",
        )
    } else {
        lang.t(
            "Arquivos temporários de atualizações anteriores ocupam espaço.",
            "Temporary files from previous updates are taking up space.",
        )
    };
    let mut info = format!(
        "{} {}",
        lang.t("Espaço livre:", "Free space:"),
        fmt_bytes(snap.free_bytes, lang)
    );
    if low && snap.required_bytes > 0 {
        info.push_str(&format!(
            " · {} {}",
            lang.t("Necessário:", "Required:"),
            fmt_bytes(snap.required_bytes, lang)
        ));
    }
    top_spacer(ui, 160.0, 0.38);
    ui.vertical_centered(|ui| {
        draw_status_disc(
            ui,
            28.0,
            DiscIcon::Glyph(asteroid_ui::Icon::Warning),
            asteroid_ui::warning(),
        );
        ui.add_space(10.0);
        ui.label(
            RichText::new(title)
                .font(asteroid_ui::font_regular(20.0))
                .color(WHITE),
        );
        ui.add_space(4.0);
        ui.add(
            Label::new(
                RichText::new(body)
                    .font(asteroid_ui::font_regular(12.5))
                    .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(info)
                    .font(asteroid_ui::font_regular(12.0))
                    .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
    });
}

fn draw_space_note(ui: &mut Ui, snap: &Status, lang: Lang) {
    let low = snap.low_space();
    let title = if low {
        lang.t("Espaço insuficiente", "Not enough space")
    } else {
        lang.t("Limpeza necessária", "Cleanup needed")
    };
    let detail = if low {
        format!(
            "{} {} · {} {}",
            lang.t("Livres:", "Free:"),
            fmt_bytes(snap.free_bytes, lang),
            lang.t("Necessário:", "Required:"),
            fmt_bytes(snap.required_bytes, lang)
        )
    } else {
        lang.t(
            "Arquivos temporários de atualizações anteriores.",
            "Temporary files from previous updates.",
        )
        .to_string()
    };
    ui.label(
        RichText::new(title)
            .font(asteroid_ui::font_bold(11.0))
            .color(asteroid_ui::warning()),
    );
    ui.add_space(2.0);
    ui.add(
        Label::new(
            RichText::new(detail)
                .font(asteroid_ui::font_regular(11.5))
                .color(asteroid_ui::text_muted()),
        )
        .wrap(),
    );
}

fn draw_update(ui: &mut Ui, snap: &Status, lang: Lang) {
    let space_issue = snap.low_space() || snap.needs_cleanup;
    let latest = snap
        .latest_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("—");
    let published = snap.published_at.as_deref().and_then(|s| fmt_date(s, lang));
    let total_assets: u64 = snap.assets.iter().map(|a| a.size_bytes).sum();
    let download_bytes = if total_assets > 0 {
        total_assets
    } else {
        snap.required_bytes
    };
    let notes = truncate_chars(snap.notes.trim(), 1800);
    let avail_h = ui.available_height();

    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(lang.t("Nova versão disponível", "Update available"))
                .font(asteroid_ui::font_regular(12.0))
                .color(asteroid_ui::text_muted()),
        );
        ui.add_space(2.0);
        ui.add(
            Label::new(
                RichText::new(latest)
                    .font(asteroid_ui::font_regular(24.0))
                    .color(WHITE),
            )
            .wrap(),
        );
        if let Some(date) = &published {
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("{} {}", lang.t("Publicada em", "Published"), date))
                    .font(asteroid_ui::font_regular(11.5))
                    .color(asteroid_ui::text_faint()),
            );
        }
    });
    ui.add_space(8.0);
    hairline(ui);
    ui.add_space(6.0);
    ui.label(
        RichText::new(lang.t("Notas da versão", "Release notes").to_uppercase())
            .font(asteroid_ui::font_bold(10.5))
            .color(asteroid_ui::text_muted()),
    );
    ui.add_space(4.0);

    let fixed_above = if published.is_some() {
        104.0_f32
    } else {
        87.0_f32
    };
    let fixed_below = if space_issue { 92.0_f32 } else { 34.0_f32 };
    let notes_max = (avail_h - fixed_above - fixed_below).clamp(36.0_f32, 170.0_f32);
    egui::ScrollArea::vertical()
        .id_salt("updates-notes")
        .max_height(notes_max)
        .auto_shrink([false, false])
        .scroll_source(egui::scroll_area::ScrollSource::ALL)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if notes.is_empty() {
                ui.add(
                    Label::new(
                        RichText::new(lang.t(
                            "Sem notas para esta versão.",
                            "No release notes for this version.",
                        ))
                        .font(asteroid_ui::font_regular(12.0))
                        .color(asteroid_ui::text_muted()),
                    )
                    .wrap(),
                );
            } else {
                ui.add(
                    Label::new(
                        RichText::new(notes.as_str())
                            .font(asteroid_ui::font_regular(12.5))
                            .color(WHITE),
                    )
                    .wrap(),
                );
            }
        });
    ui.add_space(6.0);
    hairline(ui);
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(lang.t("Tamanho do download", "Download size"))
                .font(asteroid_ui::font_regular(12.5))
                .color(asteroid_ui::text_muted()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let value = if download_bytes > 0 {
                fmt_bytes(download_bytes, lang)
            } else {
                "—".to_string()
            };
            ui.label(
                RichText::new(value)
                    .font(asteroid_ui::font_bold(12.5))
                    .color(WHITE),
            );
        });
    });
    if space_issue {
        ui.add_space(6.0);
        draw_space_note(ui, snap, lang);
    }
}

fn draw_error(ui: &mut Ui, snap: &Status, lang: Lang) {
    let space_issue = snap.needs_cleanup || snap.low_space();
    let raw_error = snap
        .error
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            lang.t(
                "O serviço de atualização retornou um erro.",
                "The update service returned an error.",
            )
        });
    let err_text = truncate_chars(raw_error, 1200);
    let avail_h = ui.available_height();
    let disc_r = if space_issue { 22.0_f32 } else { 26.0_f32 };
    let title_size = if space_issue { 19.0_f32 } else { 20.0_f32 };
    ui.add_space(4.0);
    ui.vertical_centered(|ui| {
        draw_status_disc(
            ui,
            disc_r,
            DiscIcon::Glyph(asteroid_ui::Icon::Warning),
            asteroid_ui::warning(),
        );
        ui.add_space(8.0);
        ui.add(
            Label::new(
                RichText::new(lang.t("Não foi possível atualizar", "Update failed"))
                    .font(asteroid_ui::font_regular(title_size))
                    .color(WHITE),
            )
            .wrap(),
        );
    });
    ui.add_space(8.0);
    let fixed = 4.0
        + disc_r * 2.0
        + 8.0
        + 25.0
        + 8.0
        + if space_issue {
            6.0 + 1.0 + 6.0 + 62.0
        } else {
            0.0
        };
    let err_max = (avail_h - fixed).clamp(36.0_f32, 150.0_f32);
    egui::ScrollArea::vertical()
        .id_salt("updates-error")
        .max_height(err_max)
        .auto_shrink([false, true])
        .scroll_source(egui::scroll_area::ScrollSource::ALL)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(
                    RichText::new(err_text.as_str())
                        .font(asteroid_ui::font_regular(12.5))
                        .color(WHITE),
                )
                .wrap(),
            );
        });
    if space_issue {
        ui.add_space(6.0);
        hairline(ui);
        ui.add_space(6.0);
        draw_space_note(ui, snap, lang);
    }
}

fn draw_reboot(ui: &mut Ui, snap: &Status, lang: Lang, reboot_sent: bool) {
    let version = snap.latest_version.as_deref().unwrap_or(&snap.installed_version).trim();
    top_spacer(ui, 170.0, 0.42);
    ui.vertical_centered(|ui| {
        draw_status_disc(ui, 32.0, DiscIcon::Power, WHITE);
        ui.add_space(12.0);
        ui.label(
            RichText::new(lang.t("Atualização pronta", "Update ready"))
                .font(asteroid_ui::font_regular(21.0))
                .color(WHITE),
        );
        ui.add_space(4.0);
        ui.add(
            Label::new(
                RichText::new(lang.t("Reinicie para aplicar.", "Restart to apply."))
                    .font(asteroid_ui::font_regular(14.0))
                    .color(WHITE),
            )
            .wrap(),
        );
        if !version.is_empty() {
            ui.add_space(6.0);
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "{} {}",
                        lang.t("Nova versão:", "New version:"),
                        version
                    ))
                    .font(asteroid_ui::font_regular(12.0))
                    .color(asteroid_ui::text_muted()),
                )
                .wrap(),
            );
        }
        if !snap.can_reboot && !reboot_sent {
            ui.add_space(8.0);
            ui.add(
                Label::new(
                    RichText::new(lang.t(
                        "Reinício indisponível no momento.",
                        "Restart unavailable right now.",
                    ))
                    .font(asteroid_ui::font_regular(11.5))
                    .color(asteroid_ui::warning()),
                )
                .wrap(),
            );
        }
    });
}

fn draw_busy(ui: &mut Ui, snap: &Status, lang: Lang, kind: BusyKind) {
    let (phase, hint) = match kind {
        BusyKind::Checking => (
            lang.t("Verificando atualizações...", "Checking for updates..."),
            lang.t(
                "Procurando uma nova versão no canal oficial.",
                "Looking for a new version on the official channel.",
            ),
        ),
        BusyKind::Downloading => (
            lang.t("Baixando...", "Downloading..."),
            lang.t(
                "Baixando os arquivos da atualização.",
                "Downloading the update files.",
            ),
        ),
        BusyKind::Verifying => (
            lang.t("Verificando...", "Verifying..."),
            lang.t(
                "Conferindo a assinatura Ed25519 e os hashes.",
                "Checking the Ed25519 signature and hashes.",
            ),
        ),
        BusyKind::Installing => (
            lang.t("Instalando...", "Installing..."),
            lang.t(
                "Aplicando a atualização. Não desligue o relógio.",
                "Applying the update. Don't turn off the watch.",
            ),
        ),
        BusyKind::Confirming => (
            lang.t("Confirmando a atualização...", "Confirming the update..."),
            lang.t("Aguarde a verificação após a reinicialização.", "Waiting for the check after restart."),
        ),
        BusyKind::Cleaning => (
            lang.t("Limpando...", "Cleaning..."),
            lang.t(
                "Removendo arquivos temporários.",
                "Removing temporary files.",
            ),
        ),
    };
    let progress = if snap.progress.is_finite() {
        snap.progress.clamp(0.0_f32, 100.0_f32)
    } else {
        0.0_f32
    };
    let pct = progress.round() as i32;
    let time = ui.input(|i| i.time);
    let indeterminate = progress <= 0.0_f32;
    top_spacer(ui, 195.0, 0.42);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(phase)
                .font(asteroid_ui::font_regular(21.0))
                .color(WHITE),
        );
        ui.add_space(12.0);
        draw_progress_ring(ui, 112.0, progress, time, pct, indeterminate);
        ui.add_space(12.0);
        ui.add(
            Label::new(
                RichText::new(hint)
                    .font(asteroid_ui::font_regular(12.5))
                    .color(asteroid_ui::text_muted()),
            )
            .wrap(),
        );
    });
}

fn fmt_bytes(bytes: u64, lang: Lang) -> String {
    let b = bytes as f64;
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    let s = if b >= GIB {
        format!("{:.2} GB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MB", b / MIB)
    } else if b >= KIB {
        format!("{:.0} KB", b / KIB)
    } else {
        format!("{:.0} B", b)
    };
    match lang {
        Lang::Pt => s.replace('.', ","),
        Lang::En => s,
    }
}

fn fmt_date(raw: &str, lang: Lang) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let date = s.split('T').next().unwrap_or(s);
    let parts: Vec<&str> = date.split('-').collect();
    if parts.len() == 3 {
        if let (Ok(y), Ok(m), Ok(d)) = (
            parts[0].parse::<i32>(),
            parts[1].parse::<u32>(),
            parts[2].parse::<u32>(),
        ) {
            if (1..=12).contains(&m) && (1..=31).contains(&d) {
                return Some(match lang {
                    Lang::Pt => format!("{:02}/{:02}/{}", d, m, y),
                    Lang::En => {
                        const MONTHS: [&str; 12] = [
                            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
                            "Nov", "Dec",
                        ];
                        format!("{} {}, {}", MONTHS[(m - 1) as usize], d, y)
                    }
                });
            }
        }
    }
    Some(s.to_string())
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars).collect();
        out.push('…');
        out
    }
}

fn main() -> eframe::Result<()> {
    let lang = Lang::detect();
    let title = lang.t("Atualizações", "Updates");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_app_id("ai35g-updates")
            .with_inner_size(Vec2::new(412.0_f32, 502.0_f32))
            .with_min_inner_size(Vec2::new(320.0_f32, 320.0_f32))
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        title,
        options,
        Box::new(|cc| Ok(Box::new(UpdatesApp::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status_with(state: &str) -> Status {
        Status {
            state: state.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn classify_maps_connection_and_states() {
        assert_eq!(classify(None, None), Screen::Connecting);
        assert_eq!(classify(None, Some(false)), Screen::Unavailable);
        assert_eq!(
            classify(Some(&status_with("idle")), Some(true)),
            Screen::Idle
        );
        assert_eq!(
            classify(Some(&status_with("up_to_date")), Some(true)),
            Screen::UpToDate
        );
        assert_eq!(
            classify(Some(&status_with("checking")), Some(true)),
            Screen::Busy(BusyKind::Checking)
        );
        assert_eq!(
            classify(Some(&status_with("downloading")), Some(true)),
            Screen::Busy(BusyKind::Downloading)
        );
        assert_eq!(
            classify(Some(&status_with("verifying")), Some(true)),
            Screen::Busy(BusyKind::Verifying)
        );
        assert_eq!(
            classify(Some(&status_with("installing")), Some(true)),
            Screen::Busy(BusyKind::Installing)
        );
        assert_eq!(
            classify(Some(&status_with("confirming")), Some(true)),
            Screen::Busy(BusyKind::Confirming)
        );
        assert_eq!(
            classify(Some(&status_with("cleaning")), Some(true)),
            Screen::Busy(BusyKind::Cleaning)
        );
        assert_eq!(
            classify(Some(&status_with("update_available")), Some(true)),
            Screen::Update
        );
        assert_eq!(
            classify(Some(&status_with("error")), Some(true)),
            Screen::Error
        );
        assert_eq!(
            classify(Some(&status_with("reboot_required")), Some(true)),
            Screen::Reboot
        );
        let mut cleanup = status_with("up_to_date");
        cleanup.needs_cleanup = true;
        assert_eq!(classify(Some(&cleanup), Some(true)), Screen::Cleanup);
        let mut low = status_with("idle");
        low.free_bytes = 10;
        low.required_bytes = 20;
        assert_eq!(classify(Some(&low), Some(true)), Screen::Cleanup);
        let mut busy_idle = status_with("idle");
        busy_idle.busy = true;
        assert_eq!(classify(Some(&busy_idle), Some(true)), Screen::Idle);
    }

    #[test]
    fn bytes_format_per_language() {
        assert_eq!(fmt_bytes(1024, Lang::Pt), "1 KB");
        assert_eq!(fmt_bytes(2 * 1024 * 1024 + 512 * 1024, Lang::Pt), "2,5 MB");
        assert_eq!(fmt_bytes(2 * 1024 * 1024 + 512 * 1024, Lang::En), "2.5 MB");
        assert_eq!(fmt_bytes(3 * 1024 * 1024 * 1024, Lang::En), "3.00 GB");
        assert_eq!(fmt_bytes(0, Lang::Pt), "0 B");
    }

    #[test]
    fn date_format_per_language() {
        assert_eq!(
            fmt_date("2026-12-31T10:00:00Z", Lang::Pt).as_deref(),
            Some("31/12/2026")
        );
        assert_eq!(
            fmt_date("2026-12-31T10:00:00Z", Lang::En).as_deref(),
            Some("Dec 31, 2026")
        );
        assert_eq!(fmt_date("  ", Lang::Pt), None);
        assert_eq!(fmt_date("garbage", Lang::En).as_deref(), Some("garbage"));
    }

    #[test]
    fn truncation_and_labels() {
        assert_eq!(truncate_chars("abcdef", 3), "abc…");
        assert_eq!(truncate_chars("abc", 3), "abc");
        assert_eq!(cleanup_label(Lang::Pt, false), "Liberar espaço");
        assert_eq!(cleanup_label(Lang::Pt, true), "Confirmar limpeza");
        assert_eq!(cleanup_label(Lang::En, false), "Liberate space");
        assert_eq!(cleanup_label(Lang::En, true), "Confirm cleanup");
    }

    #[test]
    fn safe_layout_constants() {
        assert!(SIDE_MARGIN >= 24);
        assert!(DOCK_BOTTOM_MARGIN >= 30);
        assert!(502.0_f32 - DOCK_BOTTOM_MARGIN as f32 <= RECENTS_HANDLE_Y);
    }
}
