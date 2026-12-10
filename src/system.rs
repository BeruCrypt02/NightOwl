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
            os: "Interface preview / synthetic data".into(),
            cpu: "CPU unavailable in synthetic preview".into(),
            gpu: Vec::new(),
            memory_gib: None,
            disks: Vec::new(),
            notes: vec!["Synthetic preview does not inspect hardware or change settings".into()],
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
        "GPU driver support",
        "Open Microsoft's driver guidance, then match the detected GPU model and Windows version on its manufacturer's support page; check whether it requires a legacy driver",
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
$bios=@(Read-Cim 'Win32_BIOS')
$board=@(Read-Cim 'Win32_BaseBoard')
$osName='Windows - version unavailable'
$cpuName='CPU unavailable'
$ram=$null
if($os.Count -gt 0 -and $os[0].Caption) { $osName=$os[0].Caption; if($os[0].BuildNumber) { $osName+=' / build '+$os[0].BuildNumber } } else { $notes.Add('Windows version unavailable') }
$cpuNames=@($cpu|ForEach-Object { ([string]$_.Name).Trim() }|Where-Object { $_ }|Select-Object -Unique)
if($cpuNames.Count -gt 0) { $cpuName=$cpuNames -join ' + ' } else { $notes.Add('CPU name unavailable') }
if($cpu.Count -gt 0 -and @($cpu|Where-Object { $_.NumberOfCores -gt 0 }).Count -eq $cpu.Count) { $cpuName+=' / '+($cpu|Measure-Object NumberOfCores -Sum).Sum+' cores' }
if($cpu.Count -gt 0 -and @($cpu|Where-Object { $_.NumberOfLogicalProcessors -gt 0 }).Count -eq $cpu.Count) { $cpuName+=' / '+($cpu|Measure-Object NumberOfLogicalProcessors -Sum).Sum+' logical threads' }
if($pc.Count -gt 0 -and $pc[0].TotalPhysicalMemory -gt 0) { $ram=$pc[0].TotalPhysicalMemory/1GB } else { $notes.Add('Physical memory unavailable') }
$gpuInfo=@($gpu|ForEach-Object { $name=([string]$_.Name).Trim(); if(!$name) { $name='GPU name unavailable' }; if($_.DriverVersion) { $name+=' / driver '+$_.DriverVersion } else { $name+=' / driver unavailable' }; $name })
$diskInfo=@($disk|ForEach-Object { $name=([string]$_.Model).Trim(); if(!$name) { $name='Disk model unavailable' }; if($_.Size -gt 0) { $name+=' / '+[math]::Round($_.Size/1GB,1)+' GiB' } else { $name+=' / capacity unavailable' }; $name })
if($gpu.Count -eq 0) { $notes.Add('GPU discovery returned no devices') }
if($disk.Count -eq 0) { $notes.Add('Disk discovery returned no devices') }
foreach($item in $bios) { $parts=@($item.Manufacturer,$item.SMBIOSBIOSVersion,$item.ReleaseDate|Where-Object { $_ }|ForEach-Object { [string]$_ }); if($parts.Count -gt 0) { $notes.Add('BIOS: '+($parts -join ' / ')) } }
foreach($item in $board) { $parts=@($item.Manufacturer,$item.Product|Where-Object { $_ }|ForEach-Object { [string]$_ }); if($parts.Count -gt 0) { $notes.Add('Baseboard: '+($parts -join ' / ')) } }
@{os=$osName;cpu=$cpuName;gpu=$gpuInfo;memory_gib=$ram;disks=$diskInfo;notes=@($notes.ToArray())}|ConvertTo-Json -Depth 5 -Compress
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
    result.unwrap_or_else(|error| SystemInfo {
        os: "Windows".into(),
        cpu: "Discovery unavailable".into(),
        gpu: Vec::new(),
        memory_gib: None,
        disks: Vec::new(),
        notes: vec![
            error.to_string(),
            "Tweak support is checked separately from hardware discovery".into(),
        ],
    })
}

#[cfg(target_os = "linux")]
pub fn collect() -> SystemInfo {
    collect_linux_from(std::path::Path::new("/"))
}

#[cfg(target_os = "linux")]
fn collect_linux_from(root: &std::path::Path) -> SystemInfo {
    use std::collections::BTreeSet;
    use std::fs;

    let mut info = SystemInfo {
        os: "Linux / version unavailable".into(),
        cpu: "CPU unavailable".into(),
        gpu: Vec::new(),
        memory_gib: None,
        disks: Vec::new(),
        notes: Vec::new(),
    };
    let read = |name: &str| fs::read_to_string(root.join(name));
    let os_release = read("etc/os-release").or_else(|_| read("usr/lib/os-release"));
    match os_release {
        Ok(text) => {
            if let Some(name) = text.lines().find_map(|line| {
                let (key, value) = line.split_once('=')?;
                if key.trim() != "PRETTY_NAME" {
                    return None;
                }
                let value = value.trim();
                let value = if value.starts_with('"') {
                    value.strip_prefix('"')?.strip_suffix('"')?
                } else if value.starts_with('\'') {
                    value.strip_prefix('\'')?.strip_suffix('\'')?
                } else {
                    value
                };
                (!value.is_empty()).then(|| value.to_owned())
            }) {
                info.os = name;
            } else {
                info.notes
                    .push("os-release: PRETTY_NAME unavailable".into());
            }
        }
        Err(error) => info.notes.push(format!("os-release: {error}")),
    }
    match read("proc/cpuinfo") {
        Ok(text) => {
            let records: Vec<Vec<(&str, &str)>> = text
                .split("\n\n")
                .map(|record| {
                    record
                        .lines()
                        .filter_map(|line| {
                            let (key, value) = line.split_once(':')?;
                            Some((key.trim(), value.trim()))
                        })
                        .collect()
                })
                .collect();
            let mut names = BTreeSet::new();
            let mut threads = BTreeSet::new();
            let mut cores = BTreeSet::new();
            let mut topology_complete = true;
            for record in &records {
                let field = |key: &str| {
                    record
                        .iter()
                        .find(|(name, value)| *name == key && !value.is_empty())
                        .map(|(_, value)| *value)
                };
                if let Some(name) = field("model name")
                    .or_else(|| field("Processor"))
                    .or_else(|| field("Hardware"))
                {
                    names.insert(name);
                }
                if let Some(thread) = field("processor").and_then(|value| value.parse::<u32>().ok())
                {
                    threads.insert(thread);
                    match (field("physical id"), field("core id")) {
                        (Some(socket), Some(core))
                            if socket.parse::<u32>().is_ok() && core.parse::<u32>().is_ok() =>
                        {
                            cores.insert((socket, core));
                        }
                        _ => topology_complete = false,
                    }
                }
            }
            if !names.is_empty() {
                info.cpu = names.into_iter().collect::<Vec<_>>().join(" + ");
            } else {
                info.notes.push("proc/cpuinfo: CPU name unavailable".into());
            }
            if topology_complete && !cores.is_empty() {
                info.cpu.push_str(&format!(" / {} cores", cores.len()));
            }
            if !threads.is_empty() {
                info.cpu
                    .push_str(&format!(" / {} logical threads", threads.len()));
            }
        }
        Err(error) => info.notes.push(format!("proc/cpuinfo: {error}")),
    }
    match read("proc/meminfo") {
        Ok(text) => {
            info.memory_gib = text.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                if key != "MemTotal" {
                    return None;
                }
                let mut fields = value.split_whitespace();
                let kib = fields.next()?.parse::<u64>().ok()?;
                (kib > 0 && fields.next() == Some("kB") && fields.next().is_none())
                    .then_some(kib as f64 / 1_048_576.0)
            });
            if info.memory_gib.is_some() {
                info.notes
                    .push("RAM: Linux MemTotal reports usable physical memory".into());
            } else {
                info.notes
                    .push("proc/meminfo: valid MemTotal unavailable".into());
            }
        }
        Err(error) => info.notes.push(format!("proc/meminfo: {error}")),
    }
    let text_at = |path: &std::path::Path| {
        fs::read_to_string(path)
            .ok()
            .map(|text| text.trim().to_owned())
            .filter(|text| !text.is_empty())
    };
    match fs::read_dir(root.join("sys/bus/pci/devices")) {
        Ok(entries) => {
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        info.notes.push(format!("sys/bus/pci/devices: {error}"));
                        continue;
                    }
                };
                let path = entry.path();
                let hex_at = |name: &str| {
                    text_at(&path.join(name)).and_then(|text| {
                        u32::from_str_radix(text.trim_start_matches("0x"), 16).ok()
                    })
                };
                if !hex_at("class").is_some_and(|class| class >> 16 == 3) {
                    continue;
                }
                let id = |name: &str| {
                    hex_at(name)
                        .filter(|value| *value <= u16::MAX.into())
                        .map(|value| format!("{value:04x}"))
                        .unwrap_or_else(|| format!("{name} unavailable"))
                };
                let mut gpu = format!(
                    "GPU model unavailable (PCI {}:{} at {})",
                    id("vendor"),
                    id("device"),
                    entry.file_name().to_string_lossy()
                );
                if let Some(driver) = fs::read_link(path.join("driver")).ok().and_then(|path| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                }) {
                    gpu.push_str(&format!(" / driver {driver}"));
                }
                info.gpu.push(gpu);
            }
            info.gpu.sort();
            if info.gpu.is_empty() {
                info.notes
                    .push("sys/bus/pci/devices: no PCI display controllers detected".into());
            }
        }
        Err(error) => info.notes.push(format!("sys/bus/pci/devices: {error}")),
    }
    match fs::read_dir(root.join("sys/class/block")) {
        Ok(entries) => {
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        info.notes.push(format!("sys/class/block: {error}"));
                        continue;
                    }
                };
                let path = entry.path();
                if path.join("partition").exists() || !path.join("device").exists() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let model = text_at(&path.join("device/model"))
                    .unwrap_or_else(|| "model unavailable".into());
                let bytes = text_at(&path.join("size"))
                    .and_then(|text| text.parse::<u64>().ok())
                    .and_then(|sectors| sectors.checked_mul(512))
                    .filter(|bytes| *bytes > 0);
                let capacity = match bytes {
                    Some(bytes) => format!("{:.1} GiB", bytes as f64 / 1_073_741_824.0),
                    None => {
                        info.notes
                            .push(format!("sys/class/block/{name}/size: capacity unavailable"));
                        "capacity unavailable".into()
                    }
                };
                let media = match text_at(&path.join("queue/rotational")).as_deref() {
                    Some("0") => " / non-rotational",
                    Some("1") => " / rotational",
                    _ => "",
                };
                info.disks
                    .push(format!("{name}: {model} / {capacity}{media}"));
            }
            info.disks.sort();
            if info.disks.is_empty() {
                info.notes
                    .push("sys/class/block: no physical block devices detected".into());
            }
        }
        Err(error) => info.notes.push(format!("sys/class/block: {error}")),
    }
    for (label, fields) in [
        ("Baseboard", &["board_vendor", "board_name"][..]),
        ("BIOS", &["bios_vendor", "bios_version", "bios_date"][..]),
    ] {
        let values: Vec<_> = fields
            .iter()
            .filter_map(|field| text_at(&root.join("sys/class/dmi/id").join(field)))
            .collect();
        if !values.is_empty() {
            info.notes.push(format!("{label}: {}", values.join(" / ")));
        }
    }
    info
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn collect() -> SystemInfo {
    SystemInfo {
        os: std::env::consts::OS.into(),
        cpu: "Discovery unavailable".into(),
        gpu: Vec::new(),
        memory_gib: None,
        disks: Vec::new(),
        notes: vec!["Hardware discovery is available on Windows and Linux".into()],
    }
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
            9 => (
                "explorer.exe",
                vec!["https://support.microsoft.com/en-us/windows/update-drivers-through-device-manager-in-windows-ec62f46c-ff14-c91d-eead-d7126dc1f7b6"],
            ),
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
