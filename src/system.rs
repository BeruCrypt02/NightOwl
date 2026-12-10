use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SystemInfo {
    pub os: String,
    pub cpu: String,
    pub gpu: Vec<String>,
    pub memory_gib: Option<f64>,
    pub disks: Vec<String>,
    pub notes: Vec<String>,
}

impl SystemInfo {
    pub fn pending() -> Self {
        Self {
            os: "Reading installed hardware...".into(),
            cpu: String::new(),
            gpu: Vec::new(),
            memory_gib: None,
            disks: Vec::new(),
            notes: Vec::new(),
        }
    }

    pub fn preview() -> Self {
        Self {
            os: "Interface preview".into(),
            cpu: "Hardware is read on your Windows PC".into(),
            gpu: Vec::new(),
            memory_gib: None,
            disks: Vec::new(),
            notes: vec!["Preview mode does not inspect or modify Windows".into()],
        }
    }
}

pub const GUIDES: [(&str, &str); 11] = [
    (
        "Startup apps",
        "Choose which applications start with Windows; a direct way to reduce idle work",
    ),
    (
        "Per-game GPU preference",
        "Assign a game to the available high-performance GPU in Windows Graphics settings",
    ),
    (
        "Capture and overlays",
        "Review Windows recording; review Discord, Steam and AMD overlays in their own apps",
    ),
    (
        "Power plans",
        "Inspect installed power plans and CPU power-management settings",
    ),
    (
        "Network adapters and DNS",
        "Inspect adapter settings and DNS; custom DNS does not guarantee lower game ping",
    ),
    (
        "Disk Cleanup",
        "Open Windows cleanup for your review; deletions are not part of NightOwl recovery",
    ),
    (
        "Optimize Drives / SSD TRIM",
        "Let Windows identify the media and offer the appropriate optimization",
    ),
    (
        "Windows Update options",
        "Review active hours and restart preferences without disabling updates",
    ),
    (
        "Background app permissions",
        "Review the background permissions supported by this Windows version",
    ),
    (
        "AMD driver support",
        "Use the exact GPU support page; R5 240 uses the legacy driver branch",
    ),
    (
        "PresentMon measurement",
        "Capture the same warmed-up game scene before and after changes",
    ),
];

#[cfg(windows)]
pub fn system_directory() -> Result<PathBuf> {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = vec![0_u16; 32768];
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if length == 0 || length >= buffer.len() {
        bail!("Windows system directory could not be resolved");
    }
    Ok(PathBuf::from(String::from_utf16(&buffer[..length])?))
}

#[cfg(windows)]
pub fn collect() -> SystemInfo {
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    let script = r#"
$ErrorActionPreference='Stop'
[Console]::OutputEncoding=New-Object Text.UTF8Encoding($false)
$notes=New-Object 'System.Collections.Generic.List[string]'
function Read-Cim($name) { try { Get-CimInstance -ClassName $name -OperationTimeoutSec 5 -ErrorAction Stop } catch { $notes.Add($name+': '+$_.Exception.Message) } }
$os=@(Read-Cim 'Win32_OperatingSystem')
$cpu=@(Read-Cim 'Win32_Processor')
$gpu=@(Read-Cim 'Win32_VideoController')
$pc=@(Read-Cim 'Win32_ComputerSystem')
$disk=@(Read-Cim 'Win32_DiskDrive')
$osName='Windows - version unavailable'
$cpuName='CPU unavailable'
$ram=$null
if($os.Count -gt 0) { $osName=$os[0].Caption+' / build '+$os[0].BuildNumber }
if($cpu.Count -gt 0) { $cpuName=$cpu[0].Name.Trim() }
if($pc.Count -gt 0) { $ram=[math]::Round($pc[0].TotalPhysicalMemory/1GB,1) }
@{os=$osName;cpu=$cpuName;gpu=@($gpu|ForEach-Object {$_.Name+' / driver '+$_.DriverVersion});memory_gib=$ram;disks=@($disk|ForEach-Object {$_.Model+' / '+[math]::Round($_.Size/1GB,1)+' GiB'});notes=@($notes.ToArray())}|ConvertTo-Json -Depth 5 -Compress
"#;
    let result = (|| -> Result<SystemInfo> {
        let executable = system_directory()?.join(r"WindowsPowerShell\v1.0\powershell.exe");
        let output = Command::new(executable)
            .args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                script,
            ])
            .creation_flags(0x08000000)
            .output()?;
        if !output.status.success() {
            bail!(
                "Hardware discovery failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(serde_json::from_slice(&output.stdout)?)
    })();
    result.unwrap_or_else(|error| SystemInfo { os: "Windows".into(), cpu: "Discovery unavailable".into(), gpu: Vec::new(), memory_gib: None, disks: Vec::new(), notes: vec![error.to_string(), "Tweak support is checked separately; unavailable discovery is not a made-up measurement".into()] })
}

#[cfg(not(windows))]
pub fn collect() -> SystemInfo {
    SystemInfo::preview()
}

pub fn data_directory() -> Result<PathBuf> {
    #[cfg(windows)]
    {
        let path = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| anyhow::anyhow!("LocalApplicationData is unavailable"))?;
        Ok(PathBuf::from(path).join("NightOwl"))
    }
    #[cfg(not(windows))]
    {
        bail!("Windows is required for device changes")
    }
}

pub fn open_guide(index: usize) -> Result<()> {
    if index >= GUIDES.len() {
        bail!("Unknown guide");
    }
    #[cfg(windows)]
    {
        use std::process::Command;
        let directory = system_directory()?;
        let (executable, arguments): (&str, Vec<&str>) = match index {
            0 => ("explorer.exe", vec!["ms-settings:startupapps"]),
            1 => ("explorer.exe", vec!["ms-settings:display-advancedgraphics"]),
            2 => ("explorer.exe", vec!["ms-settings:gaming-gamedvr"]),
            3 => ("control.exe", vec!["/name", "Microsoft.PowerOptions"]),
            4 => ("control.exe", vec!["ncpa.cpl"]),
            5 => ("cleanmgr.exe", vec![]),
            6 => ("dfrgui.exe", vec![]),
            7 => ("explorer.exe", vec!["ms-settings:windowsupdate-options"]),
            8 => ("explorer.exe", vec!["ms-settings:privacy-backgroundapps"]),
            9 => ("explorer.exe", vec!["https://www.amd.com/en/support"]),
            10 => (
                "explorer.exe",
                vec!["https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1"],
            ),
            _ => unreachable!(),
        };
        let executable = if executable == "explorer.exe" {
            directory
                .parent()
                .ok_or_else(|| anyhow::anyhow!("Windows directory could not be resolved"))?
                .join(executable)
        } else {
            directory.join(executable)
        };
        Command::new(executable).args(arguments).spawn()?;
        Ok(())
    }
    #[cfg(not(windows))]
    {
        bail!("Guides open Windows tools on a Windows PC")
    }
}
