use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2,
    Rect, RichText, Sense, Stroke, Ui, Vec2,
};
use serde::Deserialize;

mod topmost;

const DEFAULT_SOCK_PATH: &str = "/run/ai35g-updater.sock";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(800);
const BUSY_REPAINT: Duration = Duration::from_millis(400);
const CONFIRM_TIMEOUT: Duration = Duration::from_secs(6);
const REBOOT_FEEDBACK: Duration = Duration::from_secs(8);

const BG: Color32 = Color32::from_rgb(0x05, 0x07, 0x0D);
const CARD: Color32 = Color32::from_rgb(0x0F, 0x14, 0x21);
const CARD_ALT: Color32 = Color32::from_rgb(0x16, 0x1E, 0x30);
const RIM: Color32 = Color32::from_rgb(0x27, 0x33, 0x4B);
const TEXT: Color32 = Color32::from_rgb(0xF1, 0xF5, 0xF9);
const MUTED: Color32 = Color32::from_rgb(0x93, 0xA4, 0xBB);
const INDIGO: Color32 = Color32::from_rgb(0x63, 0x66, 0xF1);
const CYAN: Color32 = Color32::from_rgb(0x38, 0xBD, 0xF8);
const EMERALD: Color32 = Color32::from_rgb(0x10, 0xB9, 0x81);
const AMBER: Color32 = Color32::from_rgb(0xF5, 0x9E, 0x0B);
const CORAL: Color32 = Color32::from_rgb(0xF4, 0x3F, 0x5E);
const WARN_BG: Color32 = Color32::from_rgb(0x1B, 0x16, 0x0B);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lang {
    Pt,
    En,
}

impl Lang {
    fn detect() -> Self {
        let raw = std::env::var("LC_ALL")
            .ok()
            .filter(|v| !v.is_empty())
            .or_else(|| std::env::var("LANG").ok().filter(|v| !v.is_empty()))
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
    loop {
        let fg = topmost::is_foreground(self_pid);
        foreground.store(fg, Ordering::Relaxed);
        if fg {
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
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = BG;
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.inactive.bg_fill = CARD_ALT;
        visuals.widgets.hovered.bg_fill = CARD_ALT;
        visuals.widgets.active.bg_fill = INDIGO;
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
        cc.egui_ctx.set_visuals(visuals);
        cc.egui_ctx.options_mut(|opts| {
            opts.input_options.max_click_dist = 24.0_f32;
        });

        // Prefer Noto Sans / Open Sans for crisp stems and PT-BR accents (skrifa renderer).
        if let Ok(bytes) = std::fs::read("/usr/share/fonts/NotoSans-Regular.ttf")
            .or_else(|_| std::fs::read("/usr/share/fonts/OpenSans-Regular.ttf"))
        {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "watch_sans".to_owned(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "watch_sans".to_owned());
            cc.egui_ctx.set_fonts(fonts);
        }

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

impl eframe::App for UpdatesApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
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
        let lang = self.lang;
        let snap = self.status.clone();
        let connected = self.connected;
        let ready = self.ready();
        let confirm = self.cleanup_confirm_at.is_some();
        let reboot_sent = self.reboot_sent_at.is_some();
        let state = snap.as_ref().map(|s| s.state.as_str()).unwrap_or("");
        let show_verify = connected == Some(true) && matches!(state, "idle" | "up_to_date");
        let mut bottom_action = Action::None;

        egui::Panel::bottom("updates-bottom")
            .show_separator_line(false)
            .frame(Frame::new().fill(BG).inner_margin(Margin {
                left: 24,
                right: 24,
                top: 4,
                bottom: 16,
            }))
            .show(ui, |ui| {
                if show_verify {
                    let can = ready && !snap.as_ref().map(|s| s.busy).unwrap_or(false);
                    if pill_button(
                        ui,
                        lang.t("Verificar atualizações", "Check for updates"),
                        ui.available_width(),
                        46.0_f32,
                        INDIGO,
                        TEXT,
                        false,
                        can,
                    ) {
                        bottom_action = Action::Cmd(Cmd::Check);
                    }
                    ui.add_space(8.0_f32);
                }
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(lang.t(
                            "Canal oficial • assinatura Ed25519",
                            "Official channel • Ed25519 signed",
                        ))
                        .size(10.5_f32)
                        .color(MUTED),
                    );
                });
            });

        let mut card_action = Action::None;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin {
                left: 24,
                right: 24,
                top: 20,
                bottom: 6,
            }))
            .show(ui, |ui| {
                draw_header(ui, snap.as_ref(), lang);
                ui.add_space(10.0_f32);
                let card_h = ui.available_height().max(140.0_f32);
                let inner_h = (card_h - 32.0_f32).max(0.0_f32);
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0_f32, RIM))
                    .corner_radius(CornerRadius::same(18))
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(inner_h);
                        card_action = draw_card(
                            ui,
                            snap.as_ref(),
                            connected,
                            lang,
                            inner_h,
                            ready,
                            confirm,
                            reboot_sent,
                        );
                    });
            });

        let action = if bottom_action != Action::None {
            bottom_action
        } else {
            card_action
        };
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BusyKind {
    Checking,
    Downloading,
    Verifying,
    Installing,
    Cleaning,
}

fn draw_header(ui: &mut Ui, snap: Option<&Status>, lang: Lang) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(lang.t("Atualizações", "Updates"))
                .size(22.0_f32)
                .strong()
                .color(TEXT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let channel = snap
                .map(|s| s.channel.trim())
                .filter(|c| !c.is_empty())
                .unwrap_or("");
            if !channel.is_empty() {
                let label = match lang {
                    Lang::Pt => format!("CANAL {}", channel.to_uppercase()),
                    Lang::En => format!("{} CHANNEL", channel.to_uppercase()),
                };
                Frame::new()
                    .fill(INDIGO.gamma_multiply(0.20_f32))
                    .stroke(Stroke::new(1.0_f32, CYAN.gamma_multiply(0.55_f32)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(9, 4))
                    .show(ui, |ui| {
                        ui.label(RichText::new(label).size(10.0_f32).strong().color(CYAN));
                    });
            }
        });
    });
    ui.add_space(2.0_f32);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(lang.t("Versão atual", "Current version"))
                .size(11.5_f32)
                .color(MUTED),
        );
        let current = snap
            .map(|s| s.current_version.trim())
            .filter(|s| !s.is_empty())
            .unwrap_or("—");
        ui.label(RichText::new(current).size(12.5_f32).strong().color(TEXT));
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_card(
    ui: &mut Ui,
    snap: Option<&Status>,
    connected: Option<bool>,
    lang: Lang,
    inner_h: f32,
    ready: bool,
    confirm: bool,
    reboot_sent: bool,
) -> Action {
    if connected == Some(false) {
        return draw_unavailable(ui, lang);
    }
    if connected.is_none() {
        return draw_connecting(ui, lang);
    }
    let Some(snap) = snap else {
        return draw_connecting(ui, lang);
    };
    match snap.state.as_str() {
        "checking" => draw_busy(ui, snap, lang, BusyKind::Checking, inner_h),
        "downloading" => draw_busy(ui, snap, lang, BusyKind::Downloading, inner_h),
        "verifying" => draw_busy(ui, snap, lang, BusyKind::Verifying, inner_h),
        "installing" => draw_busy(ui, snap, lang, BusyKind::Installing, inner_h),
        "cleaning" => draw_busy(ui, snap, lang, BusyKind::Cleaning, inner_h),
        "update_available" => draw_update(ui, snap, lang, inner_h, ready, confirm),
        "error" => draw_error(ui, snap, lang, inner_h, ready, confirm),
        "reboot_required" => draw_reboot(ui, snap, lang, inner_h, ready, reboot_sent),
        "up_to_date" => {
            if snap.needs_cleanup || snap.low_space() {
                draw_cleanup(ui, snap, lang, inner_h, ready, confirm)
            } else {
                draw_up_to_date(ui, snap, lang, inner_h)
            }
        }
        _ => {
            if snap.needs_cleanup || snap.low_space() {
                draw_cleanup(ui, snap, lang, inner_h, ready, confirm)
            } else {
                draw_idle(ui, lang, inner_h)
            }
        }
    }
}

fn draw_connecting(ui: &mut Ui, lang: Lang) -> Action {
    let time = ui.input(|i| i.time);
    ui.add_space(84.0_f32);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(lang.t("Conectando...", "Connecting..."))
                .size(18.0_f32)
                .strong()
                .color(TEXT),
        );
        ui.add_space(6.0_f32);
        ui.label(
            RichText::new(lang.t(
                "Falando com o serviço de atualização.",
                "Talking to the update service.",
            ))
            .size(12.0_f32)
            .color(MUTED),
        );
    });
    ui.add_space(18.0_f32);
    progress_bar(ui, 0.0_f32, time, true, CYAN);
    Action::None
}

fn draw_unavailable(ui: &mut Ui, lang: Lang) -> Action {
    let mut action = Action::None;
    ui.add_space(36.0_f32);
    ui.vertical_centered(|ui| {
        draw_badge(ui, Icon::Warning, 32.0_f32, AMBER);
        ui.add_space(10.0_f32);
        ui.add(
            egui::Label::new(
                RichText::new(lang.t(
                    "Serviço de atualização indisponível",
                    "Update service unavailable",
                ))
                .size(18.0_f32)
                .strong()
                .color(TEXT),
            )
            .wrap(),
        );
        ui.add_space(6.0_f32);
        ui.add(
            egui::Label::new(
                RichText::new(lang.t(
                    "O serviço de atualização não está respondendo. Verifique se o ai35g-updaterd está em execução.",
                    "The update service isn't responding. Make sure ai35g-updaterd is running.",
                ))
                .size(12.0_f32)
                .color(MUTED),
            )
            .wrap(),
        );
    });
    ui.add_space(16.0_f32);
    if pill_button(
        ui,
        lang.t("Tentar novamente", "Try again"),
        ui.available_width(),
        46.0_f32,
        INDIGO,
        TEXT,
        false,
        true,
    ) {
        action = Action::Cmd(Cmd::Status);
    }
    action
}

fn draw_idle(ui: &mut Ui, lang: Lang, inner_h: f32) -> Action {
    let top = ((inner_h - 144.0_f32) * 0.46_f32).clamp(8.0_f32, 96.0_f32);
    ui.add_space(top);
    ui.vertical_centered(|ui| {
        draw_badge(ui, Icon::ArrowUp, 34.0_f32, CYAN);
        ui.add_space(10.0_f32);
        ui.label(
            RichText::new(lang.t("Pronto para verificar", "Ready to check"))
                .size(21.0_f32)
                .strong()
                .color(TEXT),
        );
        ui.add_space(6.0_f32);
        ui.add(
            egui::Label::new(
                RichText::new(lang.t(
                    "Toque em Verificar atualizações para procurar uma nova versão.",
                    "Tap Check for updates to look for a new version.",
                ))
                .size(12.5_f32)
                .color(MUTED),
            )
            .wrap(),
        );
    });
    Action::None
}

fn draw_up_to_date(ui: &mut Ui, snap: &Status, lang: Lang, inner_h: f32) -> Action {
    let latest = snap
        .latest_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let content_h = if latest.is_some() {
        148.0_f32
    } else {
        130.0_f32
    };
    let top = ((inner_h - content_h) * 0.46_f32).clamp(8.0_f32, 96.0_f32);
    ui.add_space(top);
    ui.vertical_centered(|ui| {
        draw_badge(ui, Icon::Check, 34.0_f32, EMERALD);
        ui.add_space(10.0_f32);
        ui.label(
            RichText::new(lang.t("Tudo atualizado", "Up to date"))
                .size(22.0_f32)
                .strong()
                .color(TEXT),
        );
        ui.add_space(6.0_f32);
        ui.add(
            egui::Label::new(
                RichText::new(lang.t(
                    "Você está na versão mais recente.",
                    "You're on the latest version.",
                ))
                .size(12.5_f32)
                .color(MUTED),
            )
            .wrap(),
        );
        if let Some(latest) = latest {
            ui.add_space(6.0_f32);
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    lang.t("Versão mais recente:", "Latest version:"),
                    latest
                ))
                .size(11.5_f32)
                .color(MUTED.gamma_multiply(0.9_f32)),
            );
        }
    });
    Action::None
}

fn cleanup_button_style(lang: Lang, confirm: bool) -> (&'static str, Color32, Color32) {
    if confirm {
        (lang.t("Confirmar limpeza", "Confirm cleanup"), CORAL, TEXT)
    } else {
        (lang.t("Liberar espaço", "Liberate space"), AMBER, BG)
    }
}

fn draw_cleanup(
    ui: &mut Ui,
    snap: &Status,
    lang: Lang,
    inner_h: f32,
    ready: bool,
    confirm: bool,
) -> Action {
    let mut action = Action::None;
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
    ui.add_space(((inner_h - 222.0_f32) * 0.46_f32).clamp(4.0_f32, 60.0_f32));
    ui.vertical_centered(|ui| {
        draw_badge(ui, Icon::Warning, 28.0_f32, AMBER);
        ui.add_space(8.0_f32);
        ui.label(RichText::new(title).size(20.0_f32).strong().color(TEXT));
        ui.add_space(6.0_f32);
        ui.add(egui::Label::new(RichText::new(body).size(12.0_f32).color(MUTED)).wrap());
        ui.add_space(4.0_f32);
        ui.add(egui::Label::new(RichText::new(info).size(11.5_f32).color(MUTED)).wrap());
    });
    ui.add_space(14.0_f32);
    let (label, bg, fg) = cleanup_button_style(lang, confirm);
    if pill_button(
        ui,
        label,
        ui.available_width(),
        46.0_f32,
        bg,
        fg,
        false,
        ready,
    ) {
        action = if confirm {
            Action::Cmd(Cmd::Cleanup)
        } else {
            Action::StartCleanupConfirm
        };
    }
    action
}

fn space_warning(ui: &mut Ui, snap: &Status, lang: Lang, ready: bool, confirm: bool) -> Action {
    let mut action = Action::None;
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
    let (label, bg, fg) = cleanup_button_style(lang, confirm);
    Frame::new()
        .fill(WARN_BG)
        .stroke(Stroke::new(1.0_f32, AMBER.gamma_multiply(0.45_f32)))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).size(12.5_f32).strong().color(AMBER));
            ui.label(RichText::new(detail).size(11.5_f32).color(MUTED));
            ui.add_space(2.0_f32);
            if pill_button(
                ui,
                label,
                ui.available_width(),
                44.0_f32,
                bg,
                fg,
                false,
                ready,
            ) {
                action = if confirm {
                    Action::Cmd(Cmd::Cleanup)
                } else {
                    Action::StartCleanupConfirm
                };
            }
        });
    action
}

fn draw_update(
    ui: &mut Ui,
    snap: &Status,
    lang: Lang,
    inner_h: f32,
    ready: bool,
    confirm: bool,
) -> Action {
    let mut action = Action::None;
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

    ui.label(
        RichText::new(lang.t("Nova versão disponível", "Update available"))
            .size(12.5_f32)
            .strong()
            .color(CYAN),
    );
    ui.label(RichText::new(latest).size(22.0_f32).strong().color(TEXT));
    if let Some(date) = &published {
        ui.label(
            RichText::new(format!("{} {}", lang.t("Publicada em", "Published"), date))
                .size(11.5_f32)
                .color(MUTED),
        );
    }
    ui.add_space(4.0_f32);

    let pub_h = if published.is_some() {
        17.0_f32
    } else {
        0.0_f32
    };
    let reserved = if space_issue {
        17.0_f32 + 30.0_f32 + pub_h + 12.0_f32 + 16.0_f32 + 18.0_f32 + 118.0_f32 + 14.0_f32
    } else {
        17.0_f32 + 30.0_f32 + pub_h + 12.0_f32 + 16.0_f32 + 18.0_f32 + 102.0_f32 + 14.0_f32
    };
    let notes_h = (inner_h - reserved).clamp(44.0_f32, 136.0_f32);

    ui.label(
        RichText::new(lang.t("Notas da versão", "Release notes"))
            .size(11.0_f32)
            .color(MUTED),
    );
    egui::ScrollArea::vertical()
        .id_salt("updates-notes")
        .max_height(notes_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if notes.is_empty() {
                ui.label(
                    RichText::new(lang.t(
                        "Sem notas para esta versão.",
                        "No release notes for this version.",
                    ))
                    .size(12.0_f32)
                    .color(MUTED),
                );
            } else {
                ui.add(
                    egui::Label::new(RichText::new(notes.as_str()).size(12.0_f32).color(TEXT))
                        .wrap(),
                );
            }
        });
    ui.add_space(2.0_f32);

    ui.horizontal(|ui| {
        ui.label(
            RichText::new(lang.t("Tamanho do download", "Download size"))
                .size(11.5_f32)
                .color(MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let value = if download_bytes > 0 {
                fmt_bytes(download_bytes, lang)
            } else {
                "—".to_string()
            };
            ui.label(RichText::new(value).size(12.5_f32).strong().color(TEXT));
        });
    });
    ui.add_space(4.0_f32);

    let can = ready && !snap.busy;
    if space_issue {
        action = space_warning(ui, snap, lang, can, confirm);
    } else {
        if pill_button(
            ui,
            lang.t("Instalar atualização", "Install update"),
            ui.available_width(),
            48.0_f32,
            INDIGO,
            TEXT,
            false,
            can,
        ) {
            action = Action::Cmd(Cmd::Install);
        }
        ui.add_space(2.0_f32);
        if pill_button(
            ui,
            lang.t("Verificar novamente", "Check again"),
            ui.available_width(),
            40.0_f32,
            CARD_ALT,
            TEXT,
            true,
            can,
        ) {
            action = Action::Cmd(Cmd::Check);
        }
    }
    action
}

fn draw_error(
    ui: &mut Ui,
    snap: &Status,
    lang: Lang,
    inner_h: f32,
    ready: bool,
    confirm: bool,
) -> Action {
    let mut action = Action::None;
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
    let badge_r = if space_issue { 22.0_f32 } else { 26.0_f32 };
    let title_size = if space_issue { 18.0_f32 } else { 20.0_f32 };
    ui.add_space(if space_issue { 2.0_f32 } else { 12.0_f32 });
    ui.vertical_centered(|ui| {
        draw_badge(ui, Icon::Warning, badge_r, CORAL);
        ui.add_space(6.0_f32);
        ui.label(
            RichText::new(lang.t("Não foi possível atualizar", "Update failed"))
                .size(title_size)
                .strong()
                .color(TEXT),
        );
    });
    ui.add_space(8.0_f32);
    let err_h = if space_issue {
        (inner_h - 312.0_f32).clamp(36.0_f32, 60.0_f32)
    } else {
        (inner_h - 250.0_f32).clamp(60.0_f32, 118.0_f32)
    };
    Frame::new()
        .fill(CARD_ALT)
        .stroke(Stroke::new(1.0_f32, CORAL.gamma_multiply(0.35_f32)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::ScrollArea::vertical()
                .id_salt("updates-error")
                .max_height(err_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            RichText::new(err_text.as_str()).size(12.0_f32).color(TEXT),
                        )
                        .wrap(),
                    );
                });
        });
    ui.add_space(8.0_f32);
    let can = ready && !snap.busy;
    if pill_button(
        ui,
        lang.t("Tentar novamente", "Try again"),
        ui.available_width(),
        44.0_f32,
        INDIGO,
        TEXT,
        false,
        can,
    ) {
        action = Action::Cmd(Cmd::Check);
    }
    if space_issue {
        ui.add_space(6.0_f32);
        let next = space_warning(ui, snap, lang, can, confirm);
        if next != Action::None {
            action = next;
        }
    }
    action
}

fn draw_reboot(
    ui: &mut Ui,
    snap: &Status,
    lang: Lang,
    inner_h: f32,
    ready: bool,
    reboot_sent: bool,
) -> Action {
    let mut action = Action::None;
    let version = if !snap.installed_version.trim().is_empty() {
        snap.installed_version.trim()
    } else {
        snap.current_version.trim()
    };
    let content_h = if version.is_empty() {
        200.0_f32
    } else {
        218.0_f32
    };
    let top = ((inner_h - content_h) * 0.48_f32).clamp(8.0_f32, 90.0_f32);
    ui.add_space(top);
    ui.vertical_centered(|ui| {
        draw_badge(ui, Icon::Power, 32.0_f32, EMERALD);
        ui.add_space(10.0_f32);
        ui.label(
            RichText::new(lang.t("Atualização instalada", "Update installed"))
                .size(22.0_f32)
                .strong()
                .color(TEXT),
        );
        ui.add_space(6.0_f32);
        ui.add(
            egui::Label::new(
                RichText::new(lang.t("Reinicie para aplicar.", "Restart to apply."))
                    .size(14.0_f32)
                    .color(TEXT),
            )
            .wrap(),
        );
        if !version.is_empty() {
            ui.add_space(5.0_f32);
            ui.label(
                RichText::new(format!(
                    "{} {}",
                    lang.t("Versão instalada:", "Installed version:"),
                    version
                ))
                .size(11.5_f32)
                .color(MUTED),
            );
        }
    });
    ui.add_space(20.0_f32);
    let label = if reboot_sent {
        lang.t("Reiniciando...", "Restarting...")
    } else {
        lang.t("Reiniciar agora", "Restart now")
    };
    let can = ready && snap.can_reboot && !reboot_sent;
    if pill_button(
        ui,
        label,
        ui.available_width(),
        56.0_f32,
        INDIGO,
        TEXT,
        false,
        can,
    ) {
        action = Action::Cmd(Cmd::Reboot);
    }
    if !snap.can_reboot && !reboot_sent {
        ui.add_space(6.0_f32);
        ui.vertical_centered(|ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(lang.t(
                        "Reinício indisponível no momento.",
                        "Restart unavailable right now.",
                    ))
                    .size(11.0_f32)
                    .color(AMBER),
                )
                .wrap(),
            );
        });
    }
    action
}

fn draw_busy(ui: &mut Ui, snap: &Status, lang: Lang, kind: BusyKind, inner_h: f32) -> Action {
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
    let top = ((inner_h - 158.0_f32) * 0.48_f32).clamp(10.0_f32, 110.0_f32);
    ui.add_space(top);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(phase).size(20.0_f32).strong().color(TEXT));
        ui.add_space(10.0_f32);
        ui.label(
            RichText::new(format!("{}%", pct))
                .size(40.0_f32)
                .strong()
                .color(CYAN),
        );
    });
    ui.add_space(12.0_f32);
    progress_bar(ui, progress, time, progress <= 0.0_f32, CYAN);
    ui.add_space(12.0_f32);
    ui.vertical_centered(|ui| {
        ui.add(egui::Label::new(RichText::new(hint).size(12.0_f32).color(MUTED)).wrap());
    });
    Action::None
}

#[derive(Clone, Copy)]
enum Icon {
    Check,
    ArrowUp,
    Warning,
    Power,
}

fn draw_badge(ui: &mut Ui, icon: Icon, radius: f32, accent: Color32) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(radius * 2.0_f32, radius * 2.0_f32), Sense::hover());
    let c = rect.center();
    let p = ui.painter();
    p.circle_filled(c, radius, accent.gamma_multiply(0.15_f32));
    p.circle_stroke(
        c,
        radius - 1.0_f32,
        Stroke::new(1.4_f32, accent.gamma_multiply(0.55_f32)),
    );
    let w = (radius * 0.11_f32).clamp(2.6_f32, 3.6_f32);
    let s = radius * 0.46_f32;
    match icon {
        Icon::Check => {
            stroke_polyline(
                p,
                &[
                    c + vec2(-s * 0.90_f32, 0.02_f32 * s),
                    c + vec2(-s * 0.24_f32, 0.66_f32 * s),
                    c + vec2(s * 0.95_f32, -0.55_f32 * s),
                ],
                w,
                accent,
            );
        }
        Icon::ArrowUp => {
            p.line_segment(
                [c + vec2(0.0_f32, s), c + vec2(0.0_f32, -s)],
                Stroke::new(w, accent),
            );
            stroke_polyline(
                p,
                &[
                    c + vec2(-s * 0.75_f32, -s * 0.22_f32),
                    c + vec2(0.0_f32, -s),
                    c + vec2(s * 0.75_f32, -s * 0.22_f32),
                ],
                w,
                accent,
            );
        }
        Icon::Warning => {
            p.line_segment(
                [
                    c + vec2(0.0_f32, -s * 0.95_f32),
                    c + vec2(0.0_f32, s * 0.25_f32),
                ],
                Stroke::new(w + 0.4_f32, accent),
            );
            p.circle_filled(c + vec2(0.0_f32, s * 0.72_f32), w * 0.62_f32, accent);
        }
        Icon::Power => {
            let arc_r = s * 1.02_f32;
            let start = -std::f32::consts::FRAC_PI_2 + 0.62_f32;
            let end = std::f32::consts::PI * 1.5_f32 - 0.62_f32;
            let n = 26;
            let mut prev = c + vec2(start.cos() * arc_r, start.sin() * arc_r);
            for i in 1..=n {
                let a = start + (end - start) * (i as f32 / n as f32);
                let pt = c + vec2(a.cos() * arc_r, a.sin() * arc_r);
                p.line_segment([prev, pt], Stroke::new(w, accent));
                prev = pt;
            }
            p.line_segment(
                [
                    c + vec2(0.0_f32, -s * 1.34_f32),
                    c + vec2(0.0_f32, -s * 0.12_f32),
                ],
                Stroke::new(w, accent),
            );
        }
    }
}

fn stroke_polyline(p: &egui::Painter, pts: &[Pos2], width: f32, col: Color32) {
    for seg in pts.windows(2) {
        p.line_segment([seg[0], seg[1]], Stroke::new(width, col));
    }
    for pt in pts {
        p.circle_filled(*pt, width * 0.5_f32, col);
    }
}

fn progress_bar(ui: &mut Ui, value: f32, time: f64, indeterminate: bool, accent: Color32) {
    let w = ui.available_width();
    let h = 14.0_f32;
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(7), CARD_ALT);
    p.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, RIM.gamma_multiply(0.8_f32)),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink(3.0_f32);
    if inner.width() <= 1.0_f32 {
        return;
    }
    if indeterminate {
        let seg_w = inner.width() * 0.30_f32;
        let travel = (inner.width() - seg_w).max(0.0_f32);
        let phase = ((time * 0.55_f64) % 2.0_f64) as f32;
        let t = if phase <= 1.0_f32 {
            phase
        } else {
            2.0_f32 - phase
        };
        let x = inner.left() + travel * t;
        let seg = Rect::from_min_max(pos2(x, inner.top()), pos2(x + seg_w, inner.bottom()));
        p.rect_filled(seg, CornerRadius::same(4), accent.gamma_multiply(0.85_f32));
    } else {
        let frac = (value / 100.0_f32).clamp(0.0_f32, 1.0_f32);
        if frac > 0.0_f32 {
            let fw = (inner.width() * frac).max(8.0_f32).min(inner.width());
            let filled = Rect::from_min_max(inner.min, pos2(inner.left() + fw, inner.bottom()));
            p.rect_filled(filled, CornerRadius::same(4), accent);
        }
    }
}

fn pill_button(
    ui: &mut Ui,
    label: &str,
    w: f32,
    h: f32,
    bg: Color32,
    fg: Color32,
    outline: bool,
    enabled: bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(w, h), Sense::click());
    let radius = CornerRadius::same((h * 0.5_f32) as u8);
    let p = ui.painter();
    if !enabled {
        p.rect_filled(rect, radius, CARD_ALT.gamma_multiply(0.55_f32));
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, RIM.gamma_multiply(0.7_f32)),
            egui::StrokeKind::Inside,
        );
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(if h >= 50.0_f32 {
                15.0_f32
            } else if h >= 44.0_f32 {
                14.0_f32
            } else {
                13.0_f32
            }),
            MUTED.gamma_multiply(0.75_f32),
        );
        return false;
    }
    let fill = if resp.is_pointer_button_down_on() {
        bg.gamma_multiply(0.80_f32)
    } else {
        bg
    };
    p.rect_filled(rect, radius, fill);
    if outline {
        p.rect_stroke(
            rect,
            radius,
            Stroke::new(1.0_f32, RIM),
            egui::StrokeKind::Inside,
        );
    }
    let size = if h >= 50.0_f32 {
        15.0_f32
    } else if h >= 44.0_f32 {
        14.0_f32
    } else {
        13.0_f32
    };
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(size),
        fg,
    );
    resp.clicked()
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
