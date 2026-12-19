// Android (scrcpy) logic, ported 1:1 from the Electron v1.3 app.
use crate::settings::AndroidSettings;
use crate::sys;
use std::path::PathBuf;
use std::process::Stdio;

pub struct AndroidPreset {
    pub max_size: Option<&'static str>,
    pub fps: &'static str,
    pub br: &'static str,
}

pub fn preset(name: &str) -> AndroidPreset {
    match name {
        "a720p60" => AndroidPreset { max_size: Some("1280"), fps: "60", br: "8M" },
        "1080p120" => AndroidPreset { max_size: Some("1920"), fps: "120", br: "24M" },
        "native" => AndroidPreset { max_size: None, fps: "120", br: "32M" },
        _ => AndroidPreset { max_size: Some("1920"), fps: "60", br: "16M" },
    }
}

pub fn scrcpy_exe() -> PathBuf {
    sys::android_engine_dir().join("scrcpy.exe")
}

pub fn adb_exe() -> PathBuf {
    sys::android_engine_dir().join("adb.exe")
}

pub fn run_adb(args: &[&str]) -> String {
    match sys::quiet_command(&adb_exe().to_string_lossy())
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(out) => {
            let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
            s.push_str(&String::from_utf8_lossy(&out.stderr));
            s.trim().to_string()
        }
        Err(e) => e.to_string(),
    }
}

pub struct Device {
    pub serial: String,
    pub state: String,
}

pub fn parse_devices(out: &str) -> Vec<Device> {
    let mut devices = Vec::new();
    for line in out.lines() {
        let mut parts = line.split_whitespace();
        if let (Some(serial), Some(state)) = (parts.next(), parts.next()) {
            if ["device", "unauthorized", "offline"].contains(&state) {
                devices.push(Device {
                    serial: serial.to_string(),
                    state: state.to_string(),
                });
            }
        }
    }
    devices
}

fn usable_devices() -> Vec<Device> {
    parse_devices(&run_adb(&["devices"]))
        .into_iter()
        .filter(|d| d.state == "device")
        .collect()
}

/// Resolve which device to mirror. `log` receives progress lines.
/// Returns Ok(serial) or Err(user-facing message).
pub fn resolve_serial(a: &AndroidSettings, log: &dyn Fn(String)) -> Result<String, String> {
    let mut devices = usable_devices();
    if a.conn == "wifi" {
        let ip = a.wifi_ip.trim();
        if !ip.is_empty() {
            let target = if ip.contains(':') {
                ip.to_string()
            } else {
                format!("{}:5555", ip)
            };
            if !devices.iter().any(|d| d.serial == target) {
                log(format!("Menghubungi {}...", target));
                let res = run_adb(&["connect", &target]);
                log(res);
                devices = usable_devices();
            }
            if let Some(found) = devices.iter().find(|d| d.serial == target) {
                return Ok(found.serial.clone());
            }
            return Err(format!(
                "HP tidak menjawab di {}. Pastikan Wi-Fi sama, Wireless debugging / mode TCP-IP aktif, dan IP benar. Cara termudah: colok USB dulu, klik \"Aktifkan Wi-Fi via USB\".",
                target
            ));
        }
        if let Some(net) = devices.iter().find(|d| d.serial.contains(':')) {
            return Ok(net.serial.clone());
        }
        return Err("Belum ada perangkat Wi-Fi yang terhubung. Isi IP HP lalu Mulai, atau colok USB dan klik \"Aktifkan Wi-Fi via USB\" dulu.".into());
    }
    if let Some(usb) = devices.iter().find(|d| !d.serial.contains(':')) {
        return Ok(usb.serial.clone());
    }
    let all = run_adb(&["devices"]);
    if all.contains("unauthorized") {
        return Err("HP terdeteksi tapi \"unauthorized\" — lihat layar HP, terima prompt \"Izinkan USB debugging\" (centang \"Selalu izinkan\"), lalu coba lagi.".into());
    }
    Err("HP Android tidak terdeteksi via USB. Cek: kabel data (bukan kabel cas saja), USB Debugging aktif di Opsi Pengembang, dan mode USB \"Transfer file\".".into())
}

pub fn build_args(a: &AndroidSettings, serial: &str, record_path: Option<&PathBuf>) -> Vec<String> {
    let p = preset(&a.preset);
    let mut args: Vec<String> = vec![
        "--window-title".into(),
        "Kizuna Mirror - Android".into(),
        "-s".into(),
        serial.into(),
    ];
    if let Some(ms) = p.max_size {
        args.push("--max-size".into());
        args.push(ms.into());
    }
    args.push("--max-fps".into());
    args.push(p.fps.into());
    args.push("--video-bit-rate".into());
    args.push(p.br.into());
    args.push("--video-codec".into());
    args.push(if a.codec == "h265" { "h265".into() } else { "h264".into() });
    if !a.audio {
        args.push("--no-audio".into());
    }
    if !a.control {
        args.push("--no-control".into());
    }
    if a.fullscreen {
        args.push("--fullscreen".into());
    }
    if a.screen_off {
        args.push("--turn-screen-off".into());
    }
    if a.stay_awake {
        args.push("--stay-awake".into());
    }
    if a.record {
        if let Some(rp) = record_path {
            args.push("--record".into());
            args.push(rp.to_string_lossy().into_owned());
        }
    }
    args
}

pub fn record_path() -> PathBuf {
    let base = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Videos").join("KizunaMirror");
    let _ = std::fs::create_dir_all(&dir);
    let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S");
    dir.join(format!("android-{}.mp4", stamp))
}

/// "Aktifkan Wi-Fi via USB": adb tcpip 5555 + read phone IP + connect.
/// Returns Ok(ip) or Err(user-facing message). `log` receives progress lines.
pub fn wifi_enable(log: &dyn Fn(String)) -> Result<String, String> {
    let devices = usable_devices();
    let usb = match devices.iter().find(|d| !d.serial.contains(':')) {
        Some(d) => d,
        None => {
            return Err("Tidak ada HP via USB. Colok HP dengan kabel + USB Debugging aktif dulu, baru klik tombol ini.".into())
        }
    };
    log(format!("Mengaktifkan mode TCP/IP di {}...", usb.serial));
    let out = run_adb(&["-s", &usb.serial, "tcpip", "5555"]);
    log(if out.is_empty() { "tcpip 5555 OK".into() } else { out });
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let mut ip = String::new();
    let addr = run_adb(&["-s", &usb.serial, "shell", "ip -f inet addr show wlan0"]);
    if let Some(cap) = find_ipv4_after(&addr, "inet ") {
        ip = cap;
    }
    if ip.is_empty() {
        let route = run_adb(&["-s", &usb.serial, "shell", "ip route"]);
        if let Some(cap) = find_ipv4_after(&route, "src ") {
            ip = cap;
        }
    }
    if ip.is_empty() {
        return Err("Mode TCP/IP aktif, tapi IP Wi-Fi HP tidak terbaca. Cek IP di Pengaturan > Tentang ponsel / status Wi-Fi, isi manual di kolom IP.".into());
    }
    let conn = run_adb(&["connect", &format!("{}:5555", ip)]);
    log(conn);
    Ok(ip)
}

fn find_ipv4_after(text: &str, marker: &str) -> Option<String> {
    let start = text.find(marker)? + marker.len();
    let rest = &text[start..];
    let mut ip = String::new();
    for ch in rest.chars() {
        if ch.is_ascii_digit() || ch == '.' {
            ip.push(ch);
        } else {
            break;
        }
    }
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.parse::<u8>().is_ok()) {
        Some(ip)
    } else {
        None
    }
}
