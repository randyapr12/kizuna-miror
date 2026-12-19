// Kizuna Mirror v2.0 — native Rust UI (egui) around the same engines as v1.x:
// UxPlay (AirPlay receiver) for iPhone, scrcpy for Android.
// The Electron shell is gone; this single exe is the whole UI/launcher.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod android;
mod iphone;
mod settings;
mod sys;

use eframe::egui;
use settings::Settings;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};

const VERSION: &str = "2.0.6";

// Palette (matches the v1.x dark UI)
const BG: egui::Color32 = egui::Color32::from_rgb(10, 10, 22);
const CARD: egui::Color32 = egui::Color32::from_rgb(20, 20, 42);
const CARD2: egui::Color32 = egui::Color32::from_rgb(27, 27, 56);
const CARD_HOVER: egui::Color32 = egui::Color32::from_rgb(34, 34, 68);
const BORDER: egui::Color32 = egui::Color32::from_rgb(42, 42, 74);
const TEXT: egui::Color32 = egui::Color32::from_rgb(232, 233, 245);
const MUTED: egui::Color32 = egui::Color32::from_rgb(154, 155, 181);
const ACCENT: egui::Color32 = egui::Color32::from_rgb(79, 109, 245);
const GREEN: egui::Color32 = egui::Color32::from_rgb(47, 191, 113);
const RED: egui::Color32 = egui::Color32::from_rgb(229, 72, 77);
const LOG_COLOR: egui::Color32 = egui::Color32::from_rgb(190, 196, 220);

enum Msg {
    Log(String),
    AndroidLog(String),
    AndroidStarted(Child),
    AndroidStartFailed,
    WifiIp(String),
    EngineExternal(bool),
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Iphone,
    Android,
}

struct App {
    settings: Settings,
    last_saved: Settings,
    tab: Tab,
    log_lines: Vec<String>,
    log_text: String,
    log_dirty: bool,
    engine: Option<Child>,
    // Real engine process alive even after its launcher (our child) exited.
    engine_external: bool,
    last_proc_check: std::time::Instant,
    android_proc: Option<Child>,
    android_starting: bool,
    obs_status: String,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    fn new() -> Self {
        let settings = settings::load();
        let (tx, rx) = channel();
        let mut app = Self {
            last_saved: settings.clone(),
            settings,
            tab: Tab::Iphone,
            log_lines: Vec::new(),
            log_text: String::new(),
            log_dirty: true,
            engine: None,
            engine_external: false,
            last_proc_check: std::time::Instant::now(),
            android_proc: None,
            android_starting: false,
            obs_status: iphone::obs_status_text(),
            tx,
            rx,
        };
        // Clean slate: an engine left over from a previous session competes
        // for the AirPlay ports/mDNS and makes mirroring laggy and flaky.
        if sys::kill_by_image(sys::ENGINE_IMAGE) {
            app.log("Engine sisa dari sesi sebelumnya ditemukan dan dibersihkan. Klik \"Mulai Receiver\" untuk mulai bersih.");
        }
        app.log("Kizuna Mirror siap. Klik \"Mulai Receiver\", lalu pilih nama di atas dari Screen Mirroring iPhone.");
        app
    }

    fn log(&mut self, text: &str) {
        for line in text.lines() {
            self.log_lines
                .push(format!("[{}] {}", sys::timestamp(), line));
        }
        if self.log_lines.len() > 800 {
            let excess = self.log_lines.len() - 800;
            self.log_lines.drain(0..excess);
        }
        self.log_dirty = true;
    }

    fn engine_running(&self) -> bool {
        self.engine.is_some() || self.engine_external
    }
    fn android_running(&self) -> bool {
        self.android_proc.is_some() || self.android_starting
    }

    // ---- iPhone engine ----
    fn start_engine(&mut self, ctx: &egui::Context) {
        if self.engine_running() {
            self.log("Receiver sudah berjalan.");
            return;
        }
        let s = self.settings.clone();
        if s.pin_enabled
            && !(s.pin_code.len() == 4 && s.pin_code.chars().all(|c| c.is_ascii_digit()))
        {
            self.log("PIN harus tepat 4 digit angka, atau matikan opsi PIN.");
            return;
        }
        let exe = iphone::engine_exe();
        if !exe.exists() {
            self.log(&format!("Engine tidak ditemukan: {}", exe.display()));
            return;
        }
        self.log(&format!(
            "Memulai receiver \"{}\" preset {} via {}{}...",
            s.receiver_name,
            s.preset,
            if s.conn == "usb" { "USB" } else { "Wi-Fi" },
            if s.low_latency { " + Mode Lancar" } else { "" }
        ));
        // Guarantee a single engine instance: a leftover from an earlier
        // start would fight this one for ports 7000-7002 and mDNS.
        if sys::kill_by_image(sys::ENGINE_IMAGE) {
            self.log("Engine lama dibersihkan dulu supaya tidak dobel.");
            std::thread::sleep(std::time::Duration::from_millis(400));
        }
        let rc = iphone::write_uxplayrc(&s);
        // The engine actually reads its options from arguments.txt (see
        // iphone::write_arguments_txt) -- without this, it silently runs
        // with its built-in defaults (30 fps cap, no D3D11 pipeline).
        let argtxt = iphone::write_arguments_txt(&s);
        let args = iphone::build_args(&s);
        self.log(&format!(
            "Menulis konfigurasi: {} + {}",
            rc.map(|p| p.display().to_string())
                .unwrap_or_else(|| "(uxplayrc gagal)".into()),
            argtxt
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "(arguments.txt gagal!)".into())
        ));
        if iphone::programdata_arguments_exists() {
            self.log("PERINGATAN: ada C:\\ProgramData\\uxplay-windows\\arguments.txt yang menimpa konfigurasi aplikasi ini. Hapus file itu supaya preset/fps dari sini yang dipakai engine.");
        }
        if s.mode == "obs" {
            self.log("Catatan Mode OBS: pipeline RTP tidak bisa ditulis ke arguments.txt engine (parser-nya tidak menerima spasi), jadi pipeline hanya dikirim lewat argumen CLI. Kalau source OBS tetap kosong, itu batas engine ini — Mode Jendela adalah jalur yang terverifikasi smooth.");
        }
        self.log(&format!("Menjalankan engine: uxplay-windows.exe {}", args.join(" ")));
        let spawned = sys::quiet_command(&exe.to_string_lossy())
            .args(&args)
            .current_dir(sys::engine_dir())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn();
        match spawned {
            Ok(mut child) => {
                if let Some(out) = child.stdout.take() {
                    spawn_reader(out, self.tx.clone(), ctx.clone(), false);
                }
                if let Some(err) = child.stderr.take() {
                    spawn_reader(err, self.tx.clone(), ctx.clone(), false);
                }
                self.engine = Some(child);
                if s.low_latency && cfg!(windows) {
                    let tx = self.tx.clone();
                    let ctx2 = ctx.clone();
                    std::thread::spawn(move || {
                        // The spawned process is only a launcher; the real
                        // engine appears a moment later under the same image
                        // name. Raise priority by name, twice, to catch it.
                        std::thread::sleep(std::time::Duration::from_millis(1200));
                        if sys::set_priority_high_by_image(sys::ENGINE_IMAGE) {
                            let _ = tx.send(Msg::Log(
                                "Mode Lancar: prioritas proses engine = High.".into(),
                            ));
                            ctx2.request_repaint();
                        }
                        std::thread::sleep(std::time::Duration::from_millis(2500));
                        let _ = sys::set_priority_high_by_image(sys::ENGINE_IMAGE);
                    });
                }
                let how = if s.conn == "usb" {
                    format!(
                        "Mode USB: Personal Hotspot iPhone harus ON, kabel tercolok, dan Wi-Fi iPhone OFF. Di iPhone: Control Center > Screen Mirroring > \"{}\".",
                        s.receiver_name
                    )
                } else {
                    format!(
                        "Di iPhone: Control Center > Screen Mirroring > \"{}\".",
                        s.receiver_name
                    )
                };
                self.log(&format!("Receiver berjalan. {}", how));
            }
            Err(e) => self.log(&format!("Gagal menjalankan engine: {}", e)),
        }
    }

    fn stop_engine(&mut self) {
        let had_child = self.engine.is_some();
        if let Some(mut child) = self.engine.take() {
            self.log(&format!("Menghentikan engine (PID {})...", child.id()));
            sys::kill_tree(&mut child);
        }
        // The real engine outlives its launcher; kill it by image name too.
        let killed = sys::kill_by_image(sys::ENGINE_IMAGE);
        self.engine_external = false;
        if had_child || killed {
            self.log("Receiver dihentikan.");
        } else {
            self.log("Receiver memang sedang berhenti.");
        }
    }

    // ---- Android (scrcpy) ----
    fn start_android(&mut self, ctx: &egui::Context) {
        if self.android_running() {
            self.log("[Android] Mirroring Android sudah berjalan.");
            return;
        }
        if !android::scrcpy_exe().exists() {
            self.log(&format!(
                "[Android] Engine Android (scrcpy) tidak ditemukan: {}",
                android::scrcpy_exe().display()
            ));
            return;
        }
        self.android_starting = true;
        let a = self.settings.android.clone();
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        self.log("[Android] Memulai mirroring...");
        std::thread::spawn(move || {
            let log = |t: String| {
                let _ = tx.send(Msg::AndroidLog(t));
                ctx2.request_repaint();
            };
            let serial = match android::resolve_serial(&a, &log) {
                Ok(s) => s,
                Err(e) => {
                    log(e);
                    let _ = tx.send(Msg::AndroidStartFailed);
                    ctx2.request_repaint();
                    return;
                }
            };
            let record_path = if a.record { Some(android::record_path()) } else { None };
            let args = android::build_args(&a, &serial, record_path.as_ref());
            log(format!("Perangkat: {}", serial));
            log(format!("Menjalankan: scrcpy {}", args.join(" ")));
            if let Some(rp) = &record_path {
                log(format!("Rekaman disimpan ke: {}", rp.display()));
            }
            let spawned = sys::quiet_command(&android::scrcpy_exe().to_string_lossy())
                .args(&args)
                .current_dir(sys::android_engine_dir())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn();
            match spawned {
                Ok(mut child) => {
                    if let Some(out) = child.stdout.take() {
                        spawn_reader(out, tx.clone(), ctx2.clone(), true);
                    }
                    if let Some(err) = child.stderr.take() {
                        spawn_reader(err, tx.clone(), ctx2.clone(), true);
                    }
                    log(format!(
                        "Mirroring Android berjalan ({}). Jendela \"Kizuna Mirror - Android\" bisa langsung ditangkap OBS via Window Capture.",
                        serial
                    ));
                    let _ = tx.send(Msg::AndroidStarted(child));
                }
                Err(e) => {
                    log(format!("Gagal menjalankan scrcpy: {}", e));
                    let _ = tx.send(Msg::AndroidStartFailed);
                }
            }
            ctx2.request_repaint();
        });
    }

    fn stop_android(&mut self) {
        match self.android_proc.take() {
            Some(mut child) => {
                self.log(&format!("[Android] Menghentikan scrcpy (PID {})...", child.id()));
                sys::kill_tree(&mut child);
                self.log("[Android] Mirroring Android dihentikan.");
            }
            None => self.log("[Android] Mirroring Android memang sedang berhenti."),
        }
    }

    fn poll_children(&mut self, ctx: &egui::Context) {
        if let Some(child) = &mut self.engine {
            if let Ok(Some(status)) = child.try_wait() {
                let code = status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into());
                self.engine = None;
                if sys::process_running(sys::ENGINE_IMAGE) {
                    // Launcher exited, real engine continues detached.
                    self.engine_external = true;
                    self.log("Engine utama berjalan (launcher selesai) — tetap terpantau, tombol Berhenti tetap berfungsi.");
                } else {
                    self.engine_external = false;
                    self.log(&format!("Engine berhenti (kode {}).", code));
                }
            }
        }
        // Keep the status honest if the detached engine dies on its own
        // (or appears) while we hold no child handle. Checked off-thread.
        if self.last_proc_check.elapsed() >= std::time::Duration::from_secs(1) {
            self.last_proc_check = std::time::Instant::now();
            let tx = self.tx.clone();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let running = sys::process_running(sys::ENGINE_IMAGE);
                if tx.send(Msg::EngineExternal(running)).is_ok() {
                    ctx2.request_repaint();
                }
            });
        }
        if let Some(child) = &mut self.android_proc {
            if let Ok(Some(status)) = child.try_wait() {
                let code = status.code().map(|c| c.to_string()).unwrap_or_else(|| "?".into());
                self.android_proc = None;
                self.log(&format!("[Android] scrcpy berhenti (kode {}).", code));
            }
        }
    }

    fn drain_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Log(t) => self.log(&t),
                Msg::AndroidLog(t) => self.log(&format!("[Android] {}", t)),
                Msg::AndroidStarted(child) => {
                    self.android_starting = false;
                    self.android_proc = Some(child);
                }
                Msg::AndroidStartFailed => {
                    self.android_starting = false;
                }
                Msg::WifiIp(ip) => {
                    self.settings.android.wifi_ip = ip;
                }
                Msg::EngineExternal(running) => {
                    if self.engine.is_none() {
                        if self.engine_external && !running {
                            self.log("Engine berhenti.");
                        }
                        self.engine_external = running;
                    }
                }
            }
        }
    }
}

fn spawn_reader<R: std::io::Read + Send + 'static>(
    reader: R,
    tx: Sender<Msg>,
    ctx: egui::Context,
    android: bool,
) {
    std::thread::spawn(move || {
        let buf = BufReader::new(reader);
        for line in buf.lines() {
            match line {
                Ok(l) => {
                    let l = l.trim_end().to_string();
                    if !l.is_empty() {
                        let msg = if android { Msg::AndroidLog(l) } else { Msg::Log(l) };
                        if tx.send(msg).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
                Err(_) => break,
            }
        }
    });
}

// ---------- small UI helpers ----------

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::none()
        .fill(CARD)
        .rounding(12.0)
        .stroke(egui::Stroke::new(1.0, BORDER))
        .inner_margin(egui::Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

fn section_title(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(16.0).strong().color(TEXT));
    ui.add_space(8.0);
}

fn label_small(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(12.0).color(MUTED));
}

/// Selectable option card (title + one-line description), like the v1.x chips.
fn chip(ui: &mut egui::Ui, width: f32, active: bool, title: &str, desc: &str) -> bool {
    let height = 54.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let fill = if active {
        ACCENT
    } else if resp.hovered() {
        CARD_HOVER
    } else {
        CARD2
    };
    ui.painter()
        .rect(rect, 10.0, fill, egui::Stroke::new(1.0, BORDER));
    let title_color = if active { egui::Color32::WHITE } else { TEXT };
    let desc_color = if active {
        egui::Color32::from_rgb(219, 227, 255)
    } else {
        MUTED
    };
    ui.painter().text(
        rect.min + egui::vec2(12.0, 8.0),
        egui::Align2::LEFT_TOP,
        title,
        egui::FontId::proportional(14.5),
        title_color,
    );
    ui.painter().text(
        rect.min + egui::vec2(12.0, 30.0),
        egui::Align2::LEFT_TOP,
        desc,
        egui::FontId::proportional(11.0),
        desc_color,
    );
    resp.clicked()
}

/// Row of chips; returns the index clicked, if any.
fn chip_row(
    ui: &mut egui::Ui,
    options: &[(&str, &str)],
    active_idx: usize,
) -> Option<usize> {
    let n = options.len() as f32;
    let spacing = 8.0;
    let width = (ui.available_width() - spacing * (n - 1.0)) / n;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = spacing;
        for (i, (title, desc)) in options.iter().enumerate() {
            if chip(ui, width, i == active_idx, title, desc) {
                clicked = Some(i);
            }
        }
    });
    clicked
}

fn big_button(ui: &mut egui::Ui, text: &str, fill: egui::Color32, enabled: bool) -> bool {
    let btn = egui::Button::new(
        egui::RichText::new(text).size(15.0).strong().color(egui::Color32::WHITE),
    )
    .fill(fill)
    .rounding(10.0)
    .min_size(egui::vec2(ui.available_width(), 42.0));
    ui.add_enabled(enabled, btn).clicked()
}

fn ghost_button(ui: &mut egui::Ui, text: &str) -> bool {
    let btn = egui::Button::new(egui::RichText::new(text).size(13.0).color(TEXT))
        .fill(CARD2)
        .rounding(9.0)
        .stroke(egui::Stroke::new(1.0, BORDER))
        .min_size(egui::vec2(ui.available_width(), 34.0));
    ui.add(btn).clicked()
}

fn small_button(ui: &mut egui::Ui, text: &str, primary: bool) -> bool {
    let (fill, color) = if primary {
        (ACCENT, egui::Color32::WHITE)
    } else {
        (CARD2, TEXT)
    };
    let btn = egui::Button::new(egui::RichText::new(text).size(13.0).color(color))
        .fill(fill)
        .rounding(8.0)
        .stroke(egui::Stroke::new(1.0, BORDER))
        .min_size(egui::vec2(0.0, 32.0));
    ui.add(btn).clicked()
}

fn status_pill(ui: &mut egui::Ui, running: bool, on_text: &str) {
    let (dot, text) = if running {
        (GREEN, on_text)
    } else {
        (RED, "Berhenti")
    };
    egui::Frame::none()
        .fill(CARD2)
        .rounding(999.0)
        .stroke(egui::Stroke::new(1.0, BORDER))
        .inner_margin(egui::Margin::symmetric(12.0, 6.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 5.0, dot);
                ui.label(egui::RichText::new(text).size(13.0).color(TEXT));
            });
        });
}

fn steps(ui: &mut egui::Ui, lines: &[&str]) {
    for line in lines {
        ui.label(egui::RichText::new(*line).size(13.0).color(TEXT));
    }
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(12.0).color(MUTED));
}

// ---------- panels ----------

impl App {
    fn iphone_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // Hero: receiver name + connection + steps | action buttons
        card(ui, |ui| {
            let total = ui.available_width();
            let left_w = (total * 0.62).max(420.0);
            let right_w = (total - left_w - 18.0).max(200.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    label_small(ui, "Nama receiver yang muncul di iPhone");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.settings.receiver_name)
                            .desired_width(left_w)
                            .font(egui::FontId::proportional(16.0)),
                    );
                    ui.add_space(10.0);
                    label_small(ui, "Koneksi iPhone");
                    let conn_idx = if self.settings.conn == "usb" { 1 } else { 0 };
                    if let Some(i) = chip_row(
                        ui,
                        &[
                            ("Wi-Fi", "Cara biasa — PC & iPhone satu jaringan"),
                            ("USB", "Lewat kabel + hotspot (eksperimental)"),
                        ],
                        conn_idx,
                    ) {
                        self.settings.conn = if i == 1 { "usb".into() } else { "wifi".into() };
                        self.log(if i == 1 {
                            "[iPhone] Koneksi USB dipilih — jalur hotspot kabel + port legacy. Berlaku saat receiver dimulai."
                        } else {
                            "[iPhone] Koneksi Wi-Fi dipilih. Berlaku saat receiver dimulai."
                        });
                    }
                    ui.add_space(10.0);
                    if self.settings.conn == "usb" {
                        steps(
                            ui,
                            &[
                                "1. Di iPhone: Pengaturan > Personal Hotspot > aktifkan \"Izinkan Orang Lain Bergabung\"",
                                "2. Colok iPhone ke PC pakai kabel data — pilih Percaya/Trust kalau ditanya",
                                "3. Matikan Wi-Fi di iPhone (biar mirroring maksa lewat kabel; data seluler boleh tetap nyala)",
                                "4. Klik Mulai Receiver, lalu Control Center > Screen Mirroring > pilih nama di atas",
                                "Perlu iTunes terpasang (driver Apple). Klik Deteksi iPhone USB buat cek kesiapan PC-mu.",
                            ],
                        );
                    } else {
                        steps(
                            ui,
                            &[
                                "1. PC & iPhone di Wi-Fi yang sama (5 GHz buat 1080p60; PC pakai kabel LAN = jauh lebih lancar)",
                                "2. Klik Mulai Receiver di samping",
                                "3. Di iPhone: geser Control Center > Screen Mirroring > pilih nama di atas",
                                "4. Jendela mirroring muncul sendiri — bisa fullscreen & di-capture OBS",
                            ],
                        );
                    }
                });
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    let running = self.engine_running();
                    if big_button(ui, "Mulai Receiver", ACCENT, !running) {
                        self.start_engine(ctx);
                    }
                    ui.add_space(8.0);
                    if big_button(ui, "Berhenti", RED, running) {
                        self.stop_engine();
                    }
                    ui.add_space(8.0);
                    if ghost_button(ui, "Buka Firewall (sekali saja)") {
                        self.open_firewall();
                    }
                    ui.add_space(8.0);
                    if ghost_button(ui, "Diagnostik") {
                        self.run_diagnostics(ctx);
                    }
                    ui.add_space(8.0);
                    if ghost_button(ui, "Deteksi iPhone USB") {
                        self.run_usb_detect(ctx);
                    }
                });
            });
        });
        ui.add_space(12.0);

        // Mode Output
        card(ui, |ui| {
            section_title(ui, "Mode Output");
            let mode_idx = if self.settings.mode == "obs" { 1 } else { 0 };
            if let Some(i) = chip_row(
                ui,
                &[
                    ("Mode Jendela", "Nonton langsung di PC, jendela terpisah"),
                    ("Mode OBS Langsung", "Video+audio lurus ke OBS (fix layar hitam)"),
                ],
                mode_idx,
            ) {
                self.settings.mode = if i == 1 { "obs".into() } else { "window".into() };
                if i == 1 {
                    self.obs_status = iphone::obs_status_text();
                    self.log("Mode OBS Langsung dipilih — receiver tidak menampilkan jendela, video+audio dikirim ke OBS (port UDP 5004/5006). Berlaku saat receiver dimulai.");
                } else {
                    self.log("Mode Jendela dipilih — video tampil di jendela engine seperti biasa. Berlaku saat receiver dimulai.");
                }
            }
            if self.settings.mode == "obs" {
                ui.add_space(10.0);
                steps(
                    ui,
                    &[
                        "1. Klik Pasang Plugin OBS (sekali saja, klik Yes di UAC), tutup OBS total bila sedang terbuka",
                        "2. Klik Buka OBS (mode Kizuna) — OBS harus dibuka dari sini supaya plugin menemukan runtime GStreamer",
                        "3. Di OBS: Sources > + > GStreamer Source, tempel pipeline di bawah ini ke kolom pipeline-nya",
                        "4. Di Kizuna Mirror pilih mode ini lalu Mulai Receiver, sambungkan iPhone seperti biasa",
                    ],
                );
                ui.add_space(8.0);
                label_small(ui, "Pipeline OBS (video + audio, satu source)");
                let pipeline = iphone::obs_pipeline_combined(&self.settings);
                egui::Frame::none()
                    .fill(CARD2)
                    .rounding(8.0)
                    .stroke(egui::Stroke::new(1.0, BORDER))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&pipeline)
                                    .monospace()
                                    .size(11.5)
                                    .color(LOG_COLOR),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if small_button(ui, "Salin Pipeline", true) {
                        ctx.copy_text(pipeline.clone());
                        self.log("Pipeline OBS disalin. Tempel ke GStreamer Source di OBS.");
                    }
                    if small_button(ui, "Pasang Plugin OBS", false) {
                        self.install_obs_plugin();
                    }
                    if small_button(ui, "Buka OBS (mode Kizuna)", false) {
                        self.launch_obs();
                    }
                    ui.label(egui::RichText::new(&self.obs_status).size(12.0).color(MUTED));
                });
                ui.add_space(6.0);
                hint(ui, "Di mode ini TIDAK ada jendela video di desktop — itu normal, gambarnya hanya ada di OBS. Audio iPhone ikut masuk lewat source yang sama.");
            }
        });
        ui.add_space(12.0);

        // Kualitas
        card(ui, |ui| {
            section_title(ui, "Kualitas");
            let presets = ["720p60", "1080p30", "1080p60", "4k60"];
            let preset_idx = presets
                .iter()
                .position(|p| *p == self.settings.preset)
                .unwrap_or(2);
            if let Some(i) = chip_row(
                ui,
                &[
                    ("720p · 60fps", "Ringan, Wi-Fi ramai"),
                    ("1080p · 30fps", "Stabil, hemat bandwith"),
                    ("1080p · 60fps", "Rekomendasi · HD mulus"),
                    ("4K · 60fps", "H.265 · eksperimental"),
                ],
                preset_idx,
            ) {
                self.settings.preset = presets[i].into();
                self.log(&format!(
                    "Preset dipilih: {} (berlaku saat receiver dimulai ulang)",
                    presets[i]
                ));
            }
            ui.add_space(10.0);
            let obs_mode = self.settings.mode == "obs";
            ui.add_enabled(
                !obs_mode,
                egui::Checkbox::new(&mut self.settings.fullscreen, "Fullscreen saat mirroring"),
            );
            ui.checkbox(
                &mut self.settings.hw_decode,
                "Pipeline D3D11 di GPU (sink D3D11, decoder dipilih otomatis — kunci smooth 60fps; matikan kalau layar hitam)",
            );
            ui.checkbox(
                &mut self.settings.low_latency,
                "Mode Lancar (ANTI-DELAY, nyalakan buat streaming) — frame langsung ditampilkan tanpa ditahan sinkronisasi, buffer audio kecil, prioritas proses tinggi",
            );
            ui.checkbox(&mut self.settings.audio, "Audio dari iPhone keluar di PC");
            ui.checkbox(&mut self.settings.fps_data, "Tampilkan data FPS di log");
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.settings.pin_enabled, "PIN 4 digit");
                ui.add(
                    egui::TextEdit::singleline(&mut self.settings.pin_code)
                        .desired_width(70.0)
                        .hint_text("1234"),
                );
            });
            ui.add_space(8.0);
            hint(ui, "Catatan jujur: resolusi/fps final ditentukan iPhone & jaringanmu. 1080p60 butuh Wi-Fi 5 GHz dan sinyal bagus. Tips anti-lag terbesar: hubungkan PC ke router pakai kabel LAN (PC lewat Wi-Fi = dua hop nirkabel, itu biang lag paling umum), iPhone di 5 GHz dekat router, dan biarkan Mode Lancar menyala. Konten DRM (Netflix, Apple TV+) akan tampil hitam di semua receiver non-Apple — itu proteksi dari Apple, bukan bug.");
            ui.add_space(4.0);
            hint(ui, "Kalau tetap pakai Mode Jendela + OBS Window Capture: matikan Fullscreen di atas (fullscreen = penyebab klasik layar hitam di OBS), jalankan OBS sebagai Administrator, dan di properti Window Capture set Capture Method ke Windows 10 (1903 and up). Game Capture memang tidak cocok untuk jendela ini. Cara paling pasti tetap Mode OBS Langsung.");
        });
        ui.add_space(12.0);

        // USB experimental note
        egui::Frame::none()
            .fill(CARD)
            .rounding(12.0)
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(120, 90, 30)))
            .inner_margin(egui::Margin::same(14.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                section_title(ui, "Mode USB iPhone — eksperimental");
                ui.label(egui::RichText::new("Jalur USB memakai Personal Hotspot lewat kabel (driver resmi Apple dari iTunes) + set port lama UxPlay. Ini bukan AirPlay-USB \"asli\" ala AirServer — itu teknologi tertutup berbayar yang tidak bisa ditiru proyek open-source. Di banyak PC cara ini jalan dan jauh lebih stabil daripada Wi-Fi, tapi Apple tidak pernah membuka jalur ini resmi buat aplikasi pihak ketiga, jadi hasil akhirnya tergantung iPhone/iOS kamu. Kalau nama receiver tidak muncul juga setelah Wi-Fi iPhone dimatikan, berarti iOS kamu tidak menawarkannya lewat kabel — pakai Wi-Fi + Mode Lancar, atau Mode OBS Langsung buat streaming.").size(13.0).color(TEXT));
            });
    }

    fn android_panel(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        card(ui, |ui| {
            let total = ui.available_width();
            let left_w = (total * 0.62).max(420.0);
            let right_w = (total - left_w - 18.0).max(200.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(left_w);
                    label_small(ui, "Koneksi HP Android");
                    let conn_idx = if self.settings.android.conn == "wifi" { 1 } else { 0 };
                    if let Some(i) = chip_row(
                        ui,
                        &[
                            ("USB", "Paling stabil buat 1080p60"),
                            ("Wi-Fi", "Tanpa kabel, jaringan 5 GHz"),
                        ],
                        conn_idx,
                    ) {
                        self.settings.android.conn =
                            if i == 1 { "wifi".into() } else { "usb".into() };
                        self.log(&format!(
                            "[Android] Koneksi: {}",
                            if i == 1 { "WI-FI" } else { "USB" }
                        ));
                    }
                    ui.add_space(10.0);
                    steps(
                        ui,
                        &[
                            "1. Di HP: Pengaturan > Tentang ponsel > tap Nomor versi 7x, lalu Opsi Pengembang > aktifkan USB Debugging",
                            "2. Colok USB, terima prompt \"Izinkan USB debugging\" di HP (centang Selalu izinkan)",
                            "3. Klik Mulai Mirroring Android — jendela HP muncul dan bisa dikontrol pakai mouse/keyboard PC",
                            "Xiaomi: kalau kontrol tidak jalan, aktifkan juga \"USB debugging (Security settings)\" di Opsi Pengembang",
                        ],
                    );
                    if self.settings.android.conn == "wifi" {
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(&mut self.settings.android.wifi_ip)
                                    .desired_width(220.0)
                                    .hint_text("IP HP, contoh 192.168.1.20"),
                            );
                            if small_button(ui, "Aktifkan Wi-Fi via USB", false) {
                                self.run_wifi_enable(ctx);
                            }
                        });
                    }
                });
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.set_width(right_w);
                    status_pill(ui, self.android_running(), "Mirroring berjalan");
                    ui.add_space(10.0);
                    let running = self.android_running();
                    if big_button(ui, "Mulai Mirroring Android", ACCENT, !running) {
                        self.start_android(ctx);
                    }
                    ui.add_space(8.0);
                    if big_button(ui, "Berhenti", RED, running) {
                        self.stop_android();
                    }
                    ui.add_space(8.0);
                    if ghost_button(ui, "Deteksi Perangkat") {
                        self.run_android_devices(ctx);
                    }
                });
            });
        });
        ui.add_space(12.0);

        card(ui, |ui| {
            section_title(ui, "Kualitas Android");
            let presets = ["a720p60", "1080p60", "1080p120", "native"];
            let preset_idx = presets
                .iter()
                .position(|p| *p == self.settings.android.preset)
                .unwrap_or(1);
            if let Some(i) = chip_row(
                ui,
                &[
                    ("720p · 60fps", "Ringan · 8 Mbps"),
                    ("1080p · 60fps", "Rekomendasi · 16 Mbps"),
                    ("1080p · 120fps", "Buat HP 120Hz · 24 Mbps"),
                    ("Native", "Resolusi penuh HP · 32 Mbps"),
                ],
                preset_idx,
            ) {
                self.settings.android.preset = presets[i].into();
                self.log(&format!("[Android] Preset: {}", presets[i]));
            }
            ui.add_space(8.0);
            let codec_idx = if self.settings.android.codec == "h265" { 1 } else { 0 };
            if let Some(i) = chip_row(
                ui,
                &[
                    ("Codec H.264", "Paling kompatibel"),
                    ("Codec H.265", "Lebih tajam, HP flagship"),
                ],
                codec_idx,
            ) {
                self.settings.android.codec = if i == 1 { "h265".into() } else { "h264".into() };
                self.log(&format!(
                    "[Android] Codec: {}",
                    if i == 1 { "H265" } else { "H264" }
                ));
            }
            ui.add_space(10.0);
            let a = &mut self.settings.android;
            ui.checkbox(&mut a.audio, "Audio HP keluar di PC (Android 11+)");
            ui.checkbox(&mut a.control, "Kontrol HP pakai mouse & keyboard PC");
            ui.checkbox(&mut a.fullscreen, "Fullscreen");
            ui.checkbox(&mut a.screen_off, "Matikan layar HP saat mirroring (hemat baterai)");
            ui.checkbox(&mut a.stay_awake, "Jaga layar HP tetap menyala");
            ui.checkbox(&mut a.record, "Rekam ke MP4 (tersimpan di Videos\\KizunaMirror)");
            ui.add_space(8.0);
            hint(ui, "OBS: jendela mirroring Android ini judulnya \"Kizuna Mirror - Android\" dan normal ditangkap pakai Window Capture biasa — tidak ada kasus hitam kayak mode jendela iPhone. Buat hasil paling stabil di 1080p60, pakai koneksi USB.");
        });
    }

    // ---- async helpers (threads -> log) ----
    fn open_firewall(&mut self) {
        if !cfg!(windows) {
            self.log("Buka Firewall: hanya untuk Windows.");
            return;
        }
        let script = sys::scripts_dir().join("Open-Firewall.ps1");
        if !script.exists() {
            self.log(&format!("Script firewall tidak ditemukan: {}", script.display()));
            return;
        }
        sys::run_elevated_ps1(
            &script,
            &format!(" -EngineExe \"{}\"", iphone::engine_exe().display()),
        );
        self.log("Jendela UAC akan muncul — klik Yes, script akan membuka port 7000-7002 (TCP/UDP) + 5353 (UDP) + port legacy USB (TCP 7100, UDP 6000/6001/7011) untuk jaringan Private.");
    }

    fn run_diagnostics(&mut self, ctx: &egui::Context) {
        self.log("Menjalankan diagnostik...");
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let out = iphone::diagnostics();
            let _ = tx.send(Msg::Log(out));
            ctx2.request_repaint();
        });
    }

    fn run_usb_detect(&mut self, ctx: &egui::Context) {
        self.log("[USB] Mengecek kesiapan Mode USB iPhone...");
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            for line in iphone::usb_detect() {
                let _ = tx.send(Msg::Log(format!("[USB] {}", line)));
            }
            ctx2.request_repaint();
        });
    }

    fn run_android_devices(&mut self, ctx: &egui::Context) {
        self.log("[Android] Mendeteksi perangkat...");
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let out = android::run_adb(&["devices"]);
            let devices = android::parse_devices(&out);
            if devices.is_empty() {
                let _ = tx.send(Msg::AndroidLog(format!(
                    "Tidak ada perangkat. Output adb: {}",
                    if out.is_empty() { "(kosong)".into() } else { out }
                )));
            } else {
                for d in devices {
                    let _ = tx.send(Msg::AndroidLog(format!(
                        "Perangkat: {} ({})",
                        d.serial, d.state
                    )));
                }
            }
            ctx2.request_repaint();
        });
    }

    fn run_wifi_enable(&mut self, ctx: &egui::Context) {
        let tx = self.tx.clone();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let log = |t: String| {
                let _ = tx.send(Msg::AndroidLog(t));
                ctx2.request_repaint();
            };
            match android::wifi_enable(&log) {
                Ok(ip) => {
                    log(format!(
                        "Wi-Fi aktif di {}:5555. Kabel USB sekarang boleh dicabut. Pilih koneksi Wi-Fi lalu klik Mulai.",
                        ip
                    ));
                    let _ = tx.send(Msg::WifiIp(ip));
                }
                Err(e) => log(e),
            }
            ctx2.request_repaint();
        });
    }

    fn install_obs_plugin(&mut self) {
        if !cfg!(windows) {
            self.log("Pasang Plugin OBS: hanya untuk Windows.");
            return;
        }
        let script = sys::scripts_dir().join("Install-ObsPlugin.ps1");
        if !script.exists() {
            self.log(&format!("Script plugin OBS tidak ditemukan: {}", script.display()));
            return;
        }
        let dll = sys::obs_plugin_dll();
        if !dll.exists() {
            self.log(&format!("File plugin tidak ditemukan: {}", dll.display()));
            return;
        }
        sys::run_elevated_ps1(&script, &format!(" -PluginDll \"{}\"", dll.display()));
        self.log("Jendela UAC akan muncul — klik Yes. Plugin obs-gstreamer akan disalin ke folder OBS. Setelah itu WAJIB tutup OBS total, lalu buka lagi lewat tombol \"Buka OBS (mode Kizuna)\".");
    }

    fn launch_obs(&mut self) {
        if !cfg!(windows) {
            self.log("Buka OBS: hanya untuk Windows.");
            return;
        }
        let exe = iphone::obs_exe_path();
        if !exe.exists() {
            self.log(&format!("OBS tidak ditemukan di {}", exe.display()));
            return;
        }
        if !iphone::obs_plugin_installed() {
            self.log("Plugin obs-gstreamer belum terpasang. Klik \"Pasang Plugin OBS\" dulu, ya.");
            return;
        }
        let gst_plugins = sys::engine_dir().join("lib").join("gstreamer-1.0");
        let path_env = format!(
            "{};{}",
            sys::engine_dir().display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let spawned = std::process::Command::new(&exe)
            .current_dir(exe.parent().unwrap_or(std::path::Path::new(".")))
            .env("PATH", path_env)
            .env("GST_PLUGIN_PATH", &gst_plugins)
            .env("GST_PLUGIN_SYSTEM_PATH", &gst_plugins)
            .spawn();
        match spawned {
            Ok(_) => {
                self.log("OBS dibuka dengan runtime GStreamer Kizuna Mirror (PATH + GST_PLUGIN_PATH mengarah ke folder engine).");
                self.log("OBS dibuka (mode Kizuna). Tambahkan source \"GStreamer Source\" lalu tempel pipeline dari panel Mode OBS.");
            }
            Err(e) => self.log(&format!("Gagal membuka OBS: {}", e)),
        }
        self.obs_status = iphone::obs_status_text();
    }

    fn open_engine_native(&mut self) {
        let exe = iphone::engine_exe();
        if !exe.exists() {
            self.log("Engine tidak ditemukan.");
            return;
        }
        match std::process::Command::new(&exe)
            .current_dir(sys::engine_dir())
            .spawn()
        {
            Ok(_) => self.log("UI bawaan engine dibuka. Nama default-nya \"uxplay-windows\" — atur argumen lewat menu Edit UxPlay Arguments di sana bila perlu."),
            Err(e) => self.log(&format!("Gagal membuka UI engine: {}", e)),
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_messages();
        self.poll_children(ctx);
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.engine_running() {
                self.stop_engine();
            }
            if self.android_proc.is_some() {
                self.stop_android();
            }
        }
        if self.settings != self.last_saved {
            settings::save(&self.settings);
            self.last_saved = self.settings.clone();
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(500));

        // Header + tabs
        egui::TopBottomPanel::top("header")
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::same(14.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::hover());
                    ui.painter().rect(rect, 11.0, ACCENT, egui::Stroke::NONE);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "K",
                        egui::FontId::proportional(24.0),
                        egui::Color32::WHITE,
                    );
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Kizuna Mirror")
                                    .size(21.0)
                                    .strong()
                                    .color(TEXT),
                            );
                            ui.label(
                                egui::RichText::new(format!("v{}", VERSION))
                                    .size(12.0)
                                    .color(MUTED),
                            );
                        });
                        ui.label(
                            egui::RichText::new(
                                "Mirroring iPhone ke Windows · AirPlay · sampai 1080p60",
                            )
                            .size(12.5)
                            .color(MUTED),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        status_pill(ui, self.engine_running(), "Berjalan — siap mirroring");
                    });
                });
                ui.add_space(12.0);
                let tab_idx = if self.tab == Tab::Android { 1 } else { 0 };
                if let Some(i) = chip_row(
                    ui,
                    &[
                        ("iPhone (AirPlay)", "Mirroring dari iPhone / iPad"),
                        ("Android (USB / Wi-Fi)", "Mirroring + kontrol HP Android"),
                    ],
                    tab_idx,
                ) {
                    self.tab = if i == 1 { Tab::Android } else { Tab::Iphone };
                }
            });

        // Log (bottom)
        egui::TopBottomPanel::bottom("log")
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::same(14.0)))
            .show(ctx, |ui| {
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Log").size(16.0).strong().color(TEXT));
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| {
                                if small_button(ui, "Bersihkan", false) {
                                    self.log_lines.clear();
                                    self.log_dirty = true;
                                }
                                if small_button(ui, "Folder engine", false) {
                                    sys::open_folder(&sys::engine_dir());
                                }
                                if small_button(ui, "Buka UI bawaan engine", false) {
                                    self.open_engine_native();
                                }
                            },
                        );
                    });
                    ui.add_space(6.0);
                    if self.log_dirty {
                        self.log_text = self.log_lines.join("\n");
                        self.log_dirty = false;
                    }
                    egui::ScrollArea::vertical()
                        .max_height(150.0)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&self.log_text)
                                        .monospace()
                                        .size(11.5)
                                        .color(LOG_COLOR),
                                )
                                .selectable(true)
                                .wrap(),
                            );
                        });
                });
            });

        // Main content
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin::same(14.0)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    match self.tab {
                        Tab::Iphone => self.iphone_panel(ui, ctx),
                        Tab::Android => self.android_panel(ui, ctx),
                    }
                    ui.add_space(12.0);
                    ui.label(
                        egui::RichText::new(
                            "iPhone: UxPlay 1.73.6 (GPLv3) · Android: scrcpy 5.0.1 (Genymobile, Apache-2.0) · UI Rust (egui) oleh Kizuna untuk Randy",
                        )
                        .size(11.5)
                        .color(MUTED),
                    );
                });
            });
    }
}

fn load_icon() -> egui::IconData {
    // Icon ships as base64 text (icon.png.b64) so the source tree is text-only.
    let bytes = decode_base64(include_str!("../icon.png.b64")).unwrap_or_default();
    match image::load_from_memory(&bytes) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            egui::IconData {
                rgba: rgba.into_raw(),
                width: w,
                height: h,
            }
        }
        Err(_) => egui::IconData::default(),
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Kizuna Mirror")
            .with_inner_size([1020.0, 760.0])
            .with_min_inner_size([880.0, 640.0])
            .with_icon(load_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Kizuna Mirror",
        options,
        Box::new(|cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.panel_fill = BG;
            visuals.window_fill = BG;
            visuals.extreme_bg_color = CARD2;
            visuals.override_text_color = Some(TEXT);
            cc.egui_ctx.set_visuals(visuals);
            Ok(Box::new(App::new()))
        }),
    )
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    for (i, c) in alphabet.iter().enumerate() {
        table[*c as usize] = i as u8;
    }
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut nbits = 0;
    for ch in input.bytes() {
        if ch == b'=' || ch.is_ascii_whitespace() {
            continue;
        }
        let v = table[ch as usize];
        if v == 255 {
            return None;
        }
        acc = (acc << 6) | v as u32;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Some(out)
}
