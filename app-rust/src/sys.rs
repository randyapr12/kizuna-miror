// Platform helpers: install-folder layout, PowerShell runner, process control.
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn first_existing(candidates: &[PathBuf], fallback: PathBuf) -> PathBuf {
    for c in candidates {
        if c.exists() {
            return c.clone();
        }
    }
    fallback
}

/// Folder holding the bundled engines. Installed layout:
///   KizunaMirror.exe
///   resources/engine, resources/android-engine, resources/scripts, resources/obs-plugin
/// Dev fallbacks let `cargo run` work from the repo checkout.
pub fn engine_dir() -> PathBuf {
    let exe = exe_dir();
    first_existing(
        &[
            exe.join("resources").join("engine"),
            exe.join("engine"),
            exe.join("..").join("engine"),
            exe.join("..").join("..").join("engine"),
            exe.join("..").join("..").join("..").join("engine"),
        ],
        exe.join("resources").join("engine"),
    )
}

pub fn android_engine_dir() -> PathBuf {
    let exe = exe_dir();
    first_existing(
        &[
            exe.join("resources").join("android-engine"),
            exe.join("android-engine"),
            exe.join("..").join("scrcpy"),
            exe.join("..").join("..").join("scrcpy"),
            exe.join("..").join("..").join("..").join("scrcpy"),
        ],
        exe.join("resources").join("android-engine"),
    )
}

pub fn scripts_dir() -> PathBuf {
    let exe = exe_dir();
    first_existing(
        &[
            exe.join("resources").join("scripts"),
            exe.join("scripts"),
            exe.join("..").join("scripts"),
            exe.join("..").join("..").join("scripts"),
        ],
        exe.join("resources").join("scripts"),
    )
}

pub fn obs_plugin_dll() -> PathBuf {
    let exe = exe_dir();
    first_existing(
        &[
            exe.join("resources").join("obs-plugin").join("obs-gstreamer.dll"),
            exe.join("obs-plugin").join("obs-gstreamer.dll"),
            exe.join("..").join("..").join("obs-plugin").join("obs-gstreamer.dll"),
        ],
        exe.join("resources").join("obs-plugin").join("obs-gstreamer.dll"),
    )
}

/// Command that does not flash a console window on Windows.
pub fn quiet_command(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Run a PowerShell command (blocking), returning combined stdout+stderr.
/// Mirrors the Electron app's runPowerShell helper.
pub fn run_powershell(command: &str) -> String {
    match quiet_command("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", command])
        .output()
    {
        Ok(out) => {
            let mut s = String::from_utf8_lossy(&out.stdout).into_owned();
            s.push_str(&String::from_utf8_lossy(&out.stderr));
            s
        }
        Err(e) => format!("\n{}", e),
    }
}

/// Launch a PowerShell script elevated (UAC prompt), like the Electron app.
pub fn run_elevated_ps1(script: &PathBuf, extra_args: &str) {
    let cmd = format!(
        "Start-Process powershell -Verb RunAs -ArgumentList '-NoProfile -ExecutionPolicy Bypass -File \"{}\"{}'",
        script.display(),
        extra_args
    );
    let _ = quiet_command("powershell.exe")
        .args(["-NoProfile", "-Command", &cmd])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// Kill a process and its whole tree (engine spawns GStreamer children).
pub fn kill_tree(child: &mut Child) {
    let pid = child.id();
    if cfg!(windows) {
        let _ = quiet_command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    } else {
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Mode Lancar, part 2: raise the engine's process priority so Windows
/// doesn't starve the decode/render loop when other apps get busy.
pub fn set_priority_high(pid: u32) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let cmd = format!(
        "try {{ $p = Get-Process -Id {} -ErrorAction Stop; $p.PriorityClass = \"High\"; Write-Output \"ok\" }} catch {{ Write-Output \"gagal\" }}",
        pid
    );
    run_powershell(&cmd).contains("ok")
}

pub fn open_folder(path: &PathBuf) {
    if cfg!(windows) {
        let _ = Command::new("explorer.exe").arg(path).spawn();
    } else {
        let _ = Command::new("xdg-open").arg(path).spawn();
    }
}

pub fn timestamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}
