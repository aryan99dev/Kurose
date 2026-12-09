//! Kurose installer: a single self-contained `KuroseSetup.exe`.
//!
//! It embeds the application binary and icon, installs them to
//! `%LOCALAPPDATA%\Kurose`, creates Start Menu and Desktop shortcuts, and
//! launches the app. No registry or admin rights are required.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::ffi::OsStr;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Embedded application payload (built separately with `cargo build -p kurose`).
const APP_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../kurose.exe"));
const ICON_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/kurose.ico"));

const APP_EXE: &str = "kurose.exe";
const APP_ICON: &str = "kurose.ico";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn main() {
    if let Err(error) = install() {
        message_box(&format!("Kurose setup failed.\n\n{error}"), "Kurose Setup");
        std::process::exit(1);
    }
}

fn install() -> Result<(), Box<dyn std::error::Error>> {
    let install_dir = install_dir()?;
    std::fs::create_dir_all(&install_dir)?;

    let exe_path = install_dir.join(APP_EXE);
    let ico_path = install_dir.join(APP_ICON);

    // Avoid overwriting a running instance's image, which fails on Windows.
    if let Err(error) = std::fs::write(&exe_path, APP_BYTES) {
        return Err(format!(
            "could not write {}: {error}\nClose Kurose if it is running and try again.",
            exe_path.display()
        )
        .into());
    }
    std::fs::write(&ico_path, ICON_BYTES)?;

    create_shortcuts(&exe_path, &install_dir, &ico_path);

    message_box(
        "Kurose has been installed.\n\nLaunching Kurose now.",
        "Kurose Setup",
    );

    Command::new(&exe_path)
        .spawn()
        .map_err(|error| format!("installed, but could not launch Kurose: {error}"))?;

    Ok(())
}

fn install_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or("LOCALAPPDATA is not set")?;
    Ok(base.join("Kurose"))
}

/// Create Start Menu and Desktop shortcuts via the Windows Script Host shell.
fn create_shortcuts(exe: &Path, dir: &Path, ico: &Path) {
    let script = r#"
$ErrorActionPreference = 'Stop'
$exe = $env:KuroseExe
$dir = $env:KuroseDir
$ico = $env:KuroseIco
$ws = New-Object -ComObject WScript.Shell
$desktop = [Environment]::GetFolderPath('Desktop')
$programs = [Environment]::GetFolderPath('Programs')
function New-KuroseShortcut($path) {
    $s = $ws.CreateShortcut($path)
    $s.TargetPath = $exe
    $s.WorkingDirectory = $dir
    $s.IconLocation = $ico
    $s.Description = 'Kurose'
    $s.Save()
}
if ($programs) { New-KuroseShortcut (Join-Path $programs 'Kurose.lnk') }
if ($desktop)  { New-KuroseShortcut (Join-Path $desktop  'Kurose.lnk') }
"#;

    let result = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .env("KuroseExe", exe)
        .env("KuroseDir", dir)
        .env("KuroseIco", ico)
        .creation_flags(CREATE_NO_WINDOW)
        .status();

    // Shortcuts are a convenience; installation already succeeded without them.
    let _ = result;
}

/// Minimal Win32 message box so the GUI-subsystem installer can report status.
fn message_box(text: &str, caption: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, flags: u32) -> i32;
    }

    fn wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    use std::os::windows::ffi::OsStrExt;

    let text: Vec<u16> = wide(text);
    let caption: Vec<u16> = wide(caption);
    // MB_OK (0x0) | MB_ICONINFORMATION (0x40)
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), caption.as_ptr(), 0x40);
    }
}
