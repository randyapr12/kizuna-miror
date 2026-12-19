// iPhone (AirPlay / UxPlay) logic, ported 1:1 from the Electron v1.3 app.
use crate::settings::Settings;
use crate::sys;
use std::path::PathBuf;

pub struct Preset {
    pub res: &'static str,
    pub fps: &'static str,
    pub h265: bool,
}

pub fn preset(name: &str) -> Preset {
    match name {
        "720p60" => Preset { res: "1280x720@60", fps: "60", h265: false },
        "1080p30" => Preset { res: "1920x1080@30", fps: "30", h265: false },
        "4k60" => Preset { res: "3840x2160@60", fps: "60", h265: true },
        _ => Preset { res: "1920x1080@60", fps: "60", h265: false },
    }
}

pub const OBS_VIDEO_PORT: u16 = 5004;
pub const OBS_AUDIO_PORT: u16 = 5006;

pub fn engine_exe() -> PathBuf {
    sys::engine_dir().join("uxplay-windows.exe")
}

pub fn build_args(s: &Settings) -> Vec<String> {
    let p = preset(&s.preset);
    let name = {
        let n = s.receiver_name.trim();
        if n.is_empty() { "Kizuna Mirror".to_string() } else { n.to_string() }
    };
    let mut args: Vec<String> = vec![
        "-n".into(),
        name,
        "-nh".into(),
        "-s".into(),
        p.res.into(),
        "-fps".into(),
        p.fps.into(),
    ];
    // USB mode uses UxPlay's legacy port set (the documented wired recipe):
    // TCP 7000/7001/7100 + UDP 6000/6001/7011. Wi-Fi keeps the modern set
    // (TCP+UDP 7000/7001/7002 via "-p 7000").
    if s.conn == "usb" {
        args.push("-p".into());
    } else {
        args.push("-p".into());
        args.push("7000".into());
    }
    if p.h265 {
        args.push("-h265".into());
    }
    if s.mode == "obs" {
        // OBS Direct: engine does not render a window at all. Decrypted video
        // is re-sent as RTP/H.264(5) to OBS (obs-gstreamer source), audio as
        // RTP/L16. Bypasses Window/Game Capture entirely (they show black for
        // the engine's fullscreen D3D11 window).
        args.push("-vrtp".into());
        args.push(format!(
            "config-interval=1 ! udpsink host=127.0.0.1 port={}",
            OBS_VIDEO_PORT
        ));
        if s.audio {
            args.push("-artp".into());
            args.push(format!("pt=96 ! udpsink host=127.0.0.1 port={}", OBS_AUDIO_PORT));
        } else {
            args.push("-as".into());
            args.push("0".into());
        }
    } else {
        if s.fullscreen {
            args.push("-fs".into());
        }
        if s.hw_decode {
            // Only pin the sink to D3D11 and let decodebin auto-plug the
            // decoder/converter chain (it picks d3d11h264dec + download/
            // convert as needed, correctly negotiated by GStreamer itself).
            // Explicitly forcing "-vd d3d11h264dec -vc d3d11convert" (v2.0.2/
            // v2.0.3) made UxPlay fail to construct its video pipeline at
            // mirroring start ("video_source Internal data stream error")
            // even though the same elements chain fine in a manual
            // gst pipeline on the same PC -- UxPlay's own pipeline
            // construction (appsrc caps / inserted capsfilter) does not
            // negotiate with the forced D3D11Memory chain.
            args.push("-vs".into());
            args.push("d3d11videosink".into());
        }
        // Mode Lancar = low-latency: "-vsync no" presents frames the instant
        // they decode instead of holding them for timestamp synchronization,
        // and "-al 0.05" shrinks the audio latency reported to the client
        // (video is held back to stay in sync with audio, so a smaller
        // value also cuts video delay). v2.0.2 removed "-vsync no" fearing
        // judder, but the patah-patah back then was the 30 fps cap from the
        // stale arguments.txt, not pacing; with a true 60 fps source Randy
        // reported the synchronized path's delay as the bigger problem
        // (2026-12-20), so low-latency presentation is back.
        if s.low_latency {
            args.push("-vsync".into());
            args.push("no".into());
            args.push("-al".into());
            args.push("0.05".into());
        }
        if !s.audio {
            args.push("-as".into());
            args.push("0".into());
        }
    }
    if s.pin_enabled && s.pin_code.len() == 4 && s.pin_code.chars().all(|c| c.is_ascii_digit()) {
        args.push(format!("-pin{}", s.pin_code));
    }
    if s.fps_data {
        args.push("-FPSdata".into());
    }
    args.push("-nofreeze".into());
    args
}

// UxPlay also reads startup options from ~/.uxplayrc (one option per line,
// no leading "-"). Write it so the engine GUI path uses the same settings.
// A pre-existing foreign .uxplayrc is backed up once, never overwritten blindly.
pub fn write_uxplayrc(s: &Settings) -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let rc_path = home.join(".uxplayrc");
    let args = build_args(s);
    let mut lines: Vec<String> = vec!["# Kizuna Mirror".to_string()];
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(key) = a.strip_prefix('-') {
            let next = args.get(i + 1);
            match next {
                Some(v) if !v.starts_with('-') => {
                    // Quote values containing spaces (e.g. -vrtp/-artp
                    // pipelines) so the rc parser keeps them as one argument.
                    if v.contains(' ') {
                        lines.push(format!("{} \"{}\"", key, v));
                    } else {
                        lines.push(format!("{} {}", key, v));
                    }
                    i += 2;
                }
                _ => {
                    lines.push(key.to_string());
                    i += 1;
                }
            }
        } else {
            i += 1;
        }
    }
    if rc_path.exists() {
        if let Ok(old) = std::fs::read_to_string(&rc_path) {
            if !old.starts_with("# Kizuna Mirror") {
                let bak = home.join(".uxplayrc.bak-kizuna");
                if !bak.exists() {
                    let _ = std::fs::write(&bak, old);
                }
            }
        }
    }
    let content = lines.join("\r\n") + "\r\n";
    std::fs::write(&rc_path, content).ok()?;
    Some(rc_path)
}

// CRITICAL (root cause of the "patah-patah" reports, found 2026-12-20):
// the bundled uxplay-windows engine does NOT take its options from our
// command line. Like upstream leapbtw/uxplay-windows, it reads them from
// %APPDATA%\leapbtw\uxplay-windows\arguments.txt (a machine-wide
// %ProgramData%\uxplay-windows\arguments.txt takes precedence if present),
// falling back to the built-in default "-n uxplay-windows -nh". Our app
// only wrote ~/.uxplayrc + CLI args, so arguments.txt kept that default
// from first install and the engine ran without our preset/-fps 60/D3D11
// sink/Mode Lancar options ever being guaranteed to apply (UxPlay's own
// default framerate cap is 30 fps). Write arguments.txt on every start so
// the engine really runs with the settings shown in the UI. A pre-existing
// foreign file is backed up once, never overwritten blindly.
pub fn arguments_txt_path() -> Option<PathBuf> {
    let base = dirs::config_dir()?;
    Some(
        base.join("leapbtw")
            .join("uxplay-windows")
            .join("arguments.txt"),
    )
}

pub fn programdata_arguments_exists() -> bool {
    PathBuf::from(r"C:\ProgramData\uxplay-windows\arguments.txt").exists()
}

pub fn write_arguments_txt(s: &Settings) -> Option<PathBuf> {
    let path = arguments_txt_path()?;
    let dir = path.parent()?;
    std::fs::create_dir_all(dir).ok()?;
    // The engine's arguments.txt parser splits the whole file on whitespace
    // with NO quote handling (verified on Randy's PC 2026-12-20: quoted,
    // single-quoted, backslash-escaped and one-per-line forms all make the
    // engine exit immediately). Every value must be a single token:
    // - receiver name: whitespace becomes "-" ("Kizuna Mirror" would kill
    //   the engine; it shows on the iPhone as "Kizuna-Mirror"),
    // - -vrtp/-artp pipelines contain required spaces and cannot be
    //   expressed at all, so they are left out of the file (they are still
    //   passed on the command line; OBS Direct is best-effort with this
    //   engine build).
    let raw = build_args(s);
    let mut args: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        let a = &raw[i];
        if (a == "-vrtp" || a == "-artp") && i + 1 < raw.len() {
            i += 2;
            continue;
        }
        if a == "-n" && i + 1 < raw.len() {
            args.push(a.clone());
            args.push(
                raw[i + 1]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join("-"),
            );
            i += 2;
            continue;
        }
        args.push(a.clone());
        i += 1;
    }
    let line = args.join(" ");
    if path.exists() {
        if let Ok(old) = std::fs::read_to_string(&path) {
            let bak = dir.join("arguments.txt.bak-kizuna");
            if !bak.exists() && old.trim() != line {
                let _ = std::fs::write(&bak, old);
            }
        }
    }
    std::fs::write(&path, line + "\r\n").ok()?;
    Some(path)
}

pub fn obs_pipeline_combined(s: &Settings) -> String {
    let p = preset(&s.preset);
    let (enc, depay) = if p.h265 { ("H265", "rtph265depay") } else { ("H264", "rtph264depay") };
    let video = format!(
        "udpsrc port={} ! application/x-rtp,media=video,encoding-name={},payload=96 ! {} ! decodebin ! videoconvert ! video.",
        OBS_VIDEO_PORT, enc, depay
    );
    let audio = format!(
        "udpsrc port={} ! application/x-rtp,media=audio,encoding-name=L16,clock-rate=44100,channels=2,payload=96 ! rtpL16depay ! audioconvert ! audio.",
        OBS_AUDIO_PORT
    );
    format!("{} {}", video, audio)
}

pub fn obs_exe_path() -> PathBuf {
    PathBuf::from(r"C:\Program Files\obs-studio\bin\64bit\obs64.exe")
}

pub fn obs_plugin_installed() -> bool {
    PathBuf::from(r"C:\Program Files\obs-studio\obs-plugins\64bit\obs-gstreamer.dll").exists()
}

pub fn obs_status_text() -> String {
    format!(
        "OBS: {} · Plugin: {}",
        if obs_exe_path().exists() { "ketemu" } else { "tidak ditemukan" },
        if obs_plugin_installed() { "terpasang" } else { "belum terpasang" }
    )
}

pub fn diagnostics() -> String {
    if !cfg!(windows) {
        return format!(
            "Diagnostik lengkap hanya jalan di Windows.\nEngine: {} -> {}",
            engine_exe().display(),
            if engine_exe().exists() { "ADA" } else { "TIDAK ADA" }
        );
    }
    let exe = engine_exe().to_string_lossy().replace('\'', "''");
    let cmd = [
        format!("Write-Output ('Engine: ' + (Test-Path '{}'))", exe),
        "Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254*' } | ForEach-Object { Write-Output ('IP lokal: ' + $_.IPAddress + ' (' + $_.InterfaceAlias + ')') }".to_string(),
        "Get-Process uxplay-windows,mDNSResponder -ErrorAction SilentlyContinue | ForEach-Object { Write-Output ('Proses: ' + $_.ProcessName + ' PID ' + $_.Id) }".to_string(),
        "Get-Service Bonjour -ErrorAction SilentlyContinue | ForEach-Object { Write-Output ('Bonjour Service: ' + $_.Status) }".to_string(),
        "Get-NetFirewallRule -DisplayName 'Kizuna Mirror*' -ErrorAction SilentlyContinue | ForEach-Object { Write-Output ('Firewall rule: ' + $_.DisplayName + ' ' + $_.Enabled) }".to_string(),
    ]
    .join("; ");
    let out = sys::run_powershell(&cmd);
    let trimmed = out.trim().to_string();
    if trimmed.is_empty() {
        "Tidak ada output diagnostik.".to_string()
    } else {
        trimmed
    }
}

// Readiness check for iPhone USB mode. The wired path is: iPhone Personal
// Hotspot over the USB cable (Apple's own "Apple Mobile Device Ethernet"
// adapter, installed with iTunes) gives phone and PC a shared IP link
// (172.20.10.x); the receiver then runs on UxPlay's legacy ports on all
// interfaces, that link included.
pub fn usb_detect() -> Vec<String> {
    if !cfg!(windows) {
        return vec!["Deteksi USB hanya jalan di Windows.".to_string()];
    }
    let cmd = [
        "$svc = Get-Service 'Apple Mobile Device Service' -ErrorAction SilentlyContinue; if ($svc) { Write-Output ('AMDS=' + $svc.Status) } else { Write-Output 'AMDS=Missing' }",
        "$dev = Get-PnpDevice -PresentOnly -ErrorAction SilentlyContinue | Where-Object { $_.FriendlyName -match 'Apple iPhone|Apple Mobile Device USB' } | Select-Object -First 3; if ($dev) { $dev | ForEach-Object { Write-Output ('DEVICE=' + $_.FriendlyName) } } else { Write-Output 'DEVICE=None' }",
        "$ad = Get-NetAdapter -ErrorAction SilentlyContinue | Where-Object { $_.InterfaceDescription -match 'Apple' } | Select-Object -First 2; if ($ad) { $ad | ForEach-Object { Write-Output ('ADAPTER=' + $_.Name + ' [' + $_.Status + ']'); $ip = Get-NetIPAddress -InterfaceIndex $_.ifIndex -AddressFamily IPv4 -ErrorAction SilentlyContinue | Select-Object -First 1; if ($ip) { Write-Output ('TETHERIP=' + $ip.IPAddress) } } } else { Write-Output 'ADAPTER=None' }",
    ]
    .join("; ");
    let out = sys::run_powershell(&cmd);
    let mut lines: Vec<String> = Vec::new();
    let mut amds_ok = false;
    let mut device_ok = false;
    if out.contains("AMDS=Running") {
        amds_ok = true;
        lines.push("Apple Mobile Device Service: berjalan — driver USB iPhone siap.".into());
    } else if out.contains("AMDS=Missing") {
        lines.push("Apple Mobile Device Service: TIDAK ADA — install iTunes dari apple.com dulu (driver iPhone-nya dari sana).".into());
    } else {
        lines.push("Apple Mobile Device Service: terpasang tapi berhenti — buka Services, Start layanan itu, atau restart PC.".into());
    }
    let devs: Vec<&str> = out
        .lines()
        .filter_map(|l| l.strip_prefix("DEVICE="))
        .map(|v| v.trim())
        .filter(|v| *v != "None")
        .collect();
    if !devs.is_empty() {
        device_ok = true;
        for d in &devs {
            lines.push(format!("iPhone via USB: terdeteksi — {}.", d));
        }
    } else {
        lines.push("iPhone via USB: belum terdeteksi — colok kabel DATA, buka kunci iPhone, dan pilih \"Trust/Percaya\" kalau muncul prompt.".into());
    }
    let ads: Vec<&str> = out
        .lines()
        .filter_map(|l| l.strip_prefix("ADAPTER="))
        .map(|v| v.trim())
        .filter(|v| *v != "None")
        .collect();
    let tether_ip = out
        .lines()
        .find_map(|l| l.strip_prefix("TETHERIP="))
        .map(|v| v.trim().to_string());
    if !ads.is_empty() {
        for a in &ads {
            lines.push(format!("Adapter jaringan USB Apple: {} — jalur kabel aktif.", a));
        }
        if let Some(ip) = tether_ip {
            lines.push(format!(
                "IP PC di jalur kabel: {} (iPhone menjangkau receiver lewat alamat ini).",
                ip
            ));
        }
    } else {
        lines.push("Adapter jaringan USB Apple: belum muncul — sambil kabel tercolok, aktifkan Personal Hotspot di iPhone (Pengaturan > Personal Hotspot > Izinkan Orang Lain Bergabung).".into());
    }
    lines.push(
        if amds_ok && device_ok {
            "Kesimpulan: PC siap buat Mode USB. Tinggal Personal Hotspot ON + Wi-Fi iPhone OFF, lalu Mulai Receiver."
        } else {
            "Kesimpulan: perbaiki dulu yang kurang di atas, lalu cek lagi."
        }
        .into(),
    );
    lines
}
