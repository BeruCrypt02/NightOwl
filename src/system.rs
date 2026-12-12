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
    #[serde(default)]
    pub sections: Vec<HardwareSection>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HardwareSection {
    pub name: String,
    pub entries: Vec<String>,
}

const HARDWARE_SECTIONS: [&str; 12] = [
    "Operating system",
    "CPU",
    "Graphics",
    "Memory",
    "Motherboard and firmware",
    "Disks",
    "Volumes",
    "Network adapters",
    "Displays",
    "Audio",
    "Battery",
    "Present devices",
];

const MAX_HARDWARE_ENTRIES: usize = 256;
const MAX_HARDWARE_TEXT: usize = 1024;

fn inventory_text(value: &str) -> String {
    let clean: String = value
        .chars()
        .map(|character| {
            if character.is_control()
                || matches!(character, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
            {
                ' '
            } else {
                character
            }
        })
        .collect();
    if clean.chars().count() > MAX_HARDWARE_TEXT {
        let suffix = " [text truncated]";
        clean
            .chars()
            .take(MAX_HARDWARE_TEXT - suffix.len())
            .collect::<String>()
            + suffix
    } else {
        clean.trim().into()
    }
}

fn inventory_entries(entries: &mut Vec<String>) {
    *entries = entries
        .iter()
        .map(|entry| inventory_text(entry))
        .filter(|entry| !entry.is_empty())
        .collect();
    if entries.len() > MAX_HARDWARE_ENTRIES {
        let omitted = entries.len() - (MAX_HARDWARE_ENTRIES - 1);
        entries.truncate(MAX_HARDWARE_ENTRIES - 1);
        entries.push(format!("[Inventory truncated: {omitted} entries omitted; limit {MAX_HARDWARE_ENTRIES} per list]"));
    }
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
            sections: Vec::new(),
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
            sections: Vec::new(),
        }
    }

    fn section(&mut self, name: &str, mut entries: Vec<String>) {
        entries.retain(|entry| !entry.trim().is_empty());
        if entries.is_empty() {
            entries.push("No readable data or no devices reported by this source".into());
        }
        if let Some(section) = self
            .sections
            .iter_mut()
            .find(|section| section.name == name)
        {
            section.entries = entries;
        } else {
            self.sections.push(HardwareSection {
                name: name.into(),
                entries,
            });
        }
    }

    fn complete_sections(&mut self, reason: &str) {
        for name in HARDWARE_SECTIONS {
            if !self.sections.iter().any(|section| section.name == name) {
                self.section(name, vec![reason.into()]);
            }
        }
        self.sections.sort_by_key(|section| {
            HARDWARE_SECTIONS
                .iter()
                .position(|name| *name == section.name)
                .unwrap_or(usize::MAX)
        });
    }

    fn sanitize(&mut self) {
        self.os = inventory_text(&self.os);
        self.cpu = inventory_text(&self.cpu);
        inventory_entries(&mut self.gpu);
        inventory_entries(&mut self.disks);
        inventory_entries(&mut self.notes);
        for section in &mut self.sections {
            section.name = inventory_text(&section.name);
            inventory_entries(&mut section.entries);
            if section.entries.is_empty() {
                section
                    .entries
                    .push("No readable data or no devices reported by this source".into());
            }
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
    let mut info = windows_inventory();
    let result = (|| -> Result<_> {
        let executable = system_directory()?.join(r"WindowsPowerShell\v1.0\powershell.exe");
        run_inventory_command(
            Command::new(executable)
                .args([
                    "-NoLogo",
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    include_str!("../scripts/Get-Hardware.ps1"),
                ])
                .creation_flags(0x08000000),
            std::time::Duration::from_secs(30),
            4 * 1024 * 1024,
        )
    })();
    match result {
        Ok((stdout, notes)) => {
            apply_windows_inventory(&mut info, &stdout);
            info.notes.extend(notes);
        }
        Err(error) => info.notes.push(format!("Hardware discovery: {error}")),
    }
    info.complete_sections("Source did not complete within the collection limits");
    info.sanitize();
    info
}

#[cfg(windows)]
fn windows_inventory() -> SystemInfo {
    SystemInfo {
        os: "Windows".into(),
        cpu: "Discovery unavailable".into(),
        gpu: Vec::new(),
        memory_gib: None,
        disks: Vec::new(),
        notes: vec![
            "Read-only inventory; unavailable sources do not affect tweak support".into(),
            "Serial numbers and network addresses are omitted from the inventory".into(),
        ],
        sections: Vec::new(),
    }
}

#[cfg(windows)]
fn apply_windows_inventory(info: &mut SystemInfo, stdout: &[u8]) {
    #[derive(Deserialize)]
    struct Update {
        #[serde(flatten)]
        section: HardwareSection,
        os: Option<String>,
        cpu: Option<String>,
        gpu: Option<Vec<String>>,
        memory_gib: Option<f64>,
        disks: Option<Vec<String>>,
    }
    for line in stdout
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let update = match serde_json::from_slice::<Update>(line) {
            Ok(update) if HARDWARE_SECTIONS.contains(&update.section.name.as_str()) => update,
            _ => {
                info.notes
                    .push("Hardware source returned malformed or incomplete JSON".into());
                continue;
            }
        };
        if let Some(os) = update.os.filter(|value| !value.trim().is_empty()) {
            info.os = os;
        }
        if let Some(cpu) = update.cpu.filter(|value| !value.trim().is_empty()) {
            info.cpu = cpu;
        }
        if let Some(gpu) = update.gpu {
            info.gpu = gpu
                .into_iter()
                .filter(|value| !value.trim().is_empty())
                .collect();
        }
        if let Some(memory) = update
            .memory_gib
            .filter(|value| value.is_finite() && *value > 0.0)
        {
            info.memory_gib = Some(memory);
        }
        if let Some(disks) = update.disks {
            info.disks = disks
                .into_iter()
                .filter(|value| !value.trim().is_empty())
                .collect();
        }
        info.section(&update.section.name, update.section.entries);
    }
    info.notes.sort();
    info.notes.dedup();
}

#[cfg(windows)]
pub(crate) fn run_inventory_command(
    command: &mut std::process::Command,
    timeout: std::time::Duration,
    max_bytes: usize,
) -> Result<(Vec<u8>, Vec<String>)> {
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    let started = Instant::now();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (tx, rx) = mpsc::sync_channel(16);
    let streams: Vec<Box<dyn Read + Send>> = vec![
        Box::new(
            child
                .stdout
                .take()
                .ok_or_else(|| anyhow::anyhow!("Missing stdout"))?,
        ),
        Box::new(
            child
                .stderr
                .take()
                .ok_or_else(|| anyhow::anyhow!("Missing stderr"))?,
        ),
    ];
    for (index, mut stream) in streams.into_iter().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut buffer = [0_u8; 8192];
            loop {
                match stream.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if tx.send((index, Ok(buffer[..count].to_vec()))).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = tx.send((index, Err(error)));
                        break;
                    }
                }
            }
        });
    }
    drop(tx);
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut notes = Vec::new();
    let mut total = 0;
    loop {
        if started.elapsed() >= timeout {
            notes.push(format!(
                "Hardware collection stopped at its {} ms deadline; partial results retained",
                timeout.as_millis()
            ));
            break;
        }
        match rx
            .recv_timeout(Duration::from_millis(10).min(timeout.saturating_sub(started.elapsed())))
        {
            Ok((index, Ok(bytes))) => {
                let remaining = max_bytes.saturating_sub(total);
                let count = bytes.len().min(remaining);
                if index == 0 {
                    stdout.extend_from_slice(&bytes[..count]);
                } else {
                    stderr.extend_from_slice(&bytes[..count]);
                }
                total += count;
                if total >= max_bytes {
                    notes.push(format!("Hardware collection reached its {max_bytes}-byte output limit; partial results retained"));
                    break;
                }
            }
            Ok((_, Err(error))) => {
                notes.push(format!("Hardware output: {error}"));
                break;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    drop(rx);
    match child.try_wait() {
        Ok(Some(status)) => {
            if !status.success() {
                notes.push(format!("Hardware collector exited with {status}"));
            }
        }
        _ => match child.kill() {
            Ok(()) => {
                #[cfg(not(windows))]
                let _ = child.wait();
            }
            Err(error) => notes.push(format!("Hardware collector termination: {error}")),
        },
    }
    if !stderr.is_empty() {
        let message = String::from_utf8_lossy(&stderr);
        notes.push(format!(
            "Hardware collector stderr: {}",
            message.chars().take(2048).collect::<String>()
        ));
    }
    Ok((stdout, notes))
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
        sections: Vec::new(),
    };
    let read = |name: &str| linux_read_text(&root.join(name), 1024 * 1024);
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
    let text_at = linux_text;
    let pci_ids = linux_pci_ids(root);
    match fs::read_dir(root.join("sys/bus/pci/devices")) {
        Ok(entries) => {
            for entry in entries.take(1024) {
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
                let model = linux_pci_model(&path, &pci_ids)
                    .unwrap_or_else(|| "GPU model unavailable".into());
                let mut gpu = format!(
                    "{model} (PCI {}:{} at {})",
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
            for entry in entries.take(1024) {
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
    linux_sections(root, &mut info, &pci_ids);
    info.complete_sections("No readable data or no devices reported by this source");
    info.sanitize();
    info
}

#[cfg(target_os = "linux")]
fn linux_read_text(path: &std::path::Path, limit: usize) -> std::io::Result<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "source exceeds read limit",
        ));
    }
    String::from_utf8(bytes)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

#[cfg(target_os = "linux")]
fn linux_text(path: &std::path::Path) -> Option<String> {
    linux_read_text(path, 1024 * 1024)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
}

#[cfg(target_os = "linux")]
fn linux_paths(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut paths: Vec<_> = std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .take(1024)
        .collect();
    paths.sort();
    paths
}

#[cfg(target_os = "linux")]
fn linux_pci_ids(root: &std::path::Path) -> String {
    [
        "usr/share/hwdata/pci.ids",
        "usr/share/misc/pci.ids",
        "usr/share/pci.ids",
    ]
    .iter()
    .find_map(|path| linux_read_text(&root.join(path), 8 * 1024 * 1024).ok())
    .unwrap_or_default()
}

#[cfg(target_os = "linux")]
fn linux_pci_model(path: &std::path::Path, database: &str) -> Option<String> {
    let vendor = u16::from_str_radix(
        linux_text(&path.join("vendor"))?.trim_start_matches("0x"),
        16,
    )
    .ok()?;
    let device = u16::from_str_radix(
        linux_text(&path.join("device"))?.trim_start_matches("0x"),
        16,
    )
    .ok()?;
    let mut vendor_name = None;
    for line in database.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if !line.starts_with(char::is_whitespace) {
            if vendor_name.is_some() {
                break;
            }
            if let Some((id, name)) = line.split_once(char::is_whitespace) {
                if u16::from_str_radix(id, 16).ok() == Some(vendor) {
                    vendor_name = Some(name.trim());
                }
            }
        } else if vendor_name.is_some() && line.starts_with('\t') && !line.starts_with("\t\t") {
            if let Some((id, name)) = line[1..].split_once(char::is_whitespace) {
                if u16::from_str_radix(id, 16).ok() == Some(device) {
                    return Some(format!("{} {}", vendor_name?, name.trim()));
                }
            }
        }
    }
    vendor_name.map(|name| format!("{name} / device {device:04x} (model name unavailable)"))
}

#[cfg(target_os = "linux")]
fn linux_fields(path: &std::path::Path, fields: &[(&str, &str)]) -> Vec<String> {
    fields
        .iter()
        .filter_map(|(file, label)| {
            linux_text(&path.join(file)).map(|text| format!("{label}: {text}"))
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn linux_driver(path: &std::path::Path) -> Option<String> {
    std::fs::read_link(path.join("driver"))
        .ok()?
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

#[cfg(target_os = "linux")]
fn linux_edid(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = [0_u8; 128];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut bytes)
        .ok()?;
    if bytes[..8] != [0, 255, 255, 255, 255, 255, 255, 0]
        || bytes
            .iter()
            .fold(0_u8, |sum, value| sum.wrapping_add(*value))
            != 0
    {
        return None;
    }
    let vendor = u16::from_be_bytes([bytes[8], bytes[9]]);
    let mut name = String::new();
    for shift in [10, 5, 0] {
        let letter = ((vendor >> shift) & 31) as u8;
        if !(1..=26).contains(&letter) {
            return None;
        }
        name.push(char::from(b'A' + letter - 1));
    }
    let product = u16::from_le_bytes([bytes[10], bytes[11]]);
    let model = bytes[54..126].as_chunks::<18>().0.iter().find_map(|block| {
        if block[..5] != [0, 0, 0, 252, 0] {
            return None;
        }
        let text = std::str::from_utf8(&block[5..])
            .ok()?
            .trim_matches(['\0', '\n', '\r', ' ']);
        (!text.is_empty() && text.chars().all(|character| !character.is_control())).then_some(text)
    });
    Some(format!(
        "EDID: {name} / product {product:04x} / {} / reported size {} x {} cm",
        model.unwrap_or("model name unavailable"),
        bytes[21],
        bytes[22]
    ))
}

#[cfg(target_os = "linux")]
fn linux_sections(root: &std::path::Path, info: &mut SystemInfo, pci_ids: &str) {
    use std::collections::BTreeSet;
    let mut os = vec![info.os.clone()];
    if let Some(release) = linux_text(&root.join("etc/os-release"))
        .or_else(|| linux_text(&root.join("usr/lib/os-release")))
    {
        for line in release.lines() {
            if let Some((key, value)) = line.split_once('=') {
                if ["ID", "VERSION_ID", "BUILD_ID", "VARIANT", "VARIANT_ID"].contains(&key) {
                    os.push(format!("{key}: {}", value.trim_matches(['\'', '"'])));
                }
            }
        }
    }
    os.extend(linux_fields(
        &root.join("proc/sys/kernel"),
        &[
            ("ostype", "Kernel"),
            ("osrelease", "Kernel release"),
            ("version", "Kernel build"),
        ],
    ));
    let architecture = (|| {
        use std::io::Read;
        let mut header = [0_u8; 20];
        std::fs::File::open(root.join("proc/self/exe"))
            .ok()?
            .read_exact(&mut header)
            .ok()?;
        if header[..4] != *b"\x7fELF" || ![1, 2].contains(&header[4]) {
            return None;
        }
        let machine = match header[5] {
            1 => u16::from_le_bytes([header[18], header[19]]),
            2 => u16::from_be_bytes([header[18], header[19]]),
            _ => return None,
        };
        let name = match machine {
            3 => "x86",
            40 => "ARM",
            62 => "x86-64",
            183 => "AArch64",
            243 => "RISC-V",
            _ => "unmapped ELF architecture",
        };
        Some(format!(
            "Running process architecture: {name} / {}-bit / ELF machine {machine}",
            if header[4] == 2 { 64 } else { 32 }
        ))
    })();
    os.push(
        architecture.unwrap_or_else(|| {
            "Running process architecture unavailable from proc/self/exe".into()
        }),
    );
    info.section("Operating system", os);

    let mut cpu = vec![info.cpu.clone()];
    if let Some(text) = linux_text(&root.join("proc/cpuinfo")) {
        let details: BTreeSet<_> = text
            .lines()
            .filter_map(|line| {
                let (key, value) = line.split_once(':')?;
                [
                    "vendor_id",
                    "cpu family",
                    "model",
                    "stepping",
                    "microcode",
                    "cpu MHz",
                    "cache size",
                    "CPU implementer",
                    "CPU architecture",
                    "CPU part",
                ]
                .contains(&key.trim())
                .then(|| format!("{}: {}", key.trim(), value.trim()))
            })
            .collect();
        cpu.extend(details);
    }
    let cpu_root = root.join("sys/devices/system/cpu");
    cpu.extend(linux_fields(
        &cpu_root,
        &[("online", "Online CPU IDs"), ("present", "Present CPU IDs")],
    ));
    let mut caches = BTreeSet::new();
    let mut topology = BTreeSet::new();
    for path in linux_paths(&cpu_root)
        .into_iter()
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .strip_prefix("cpu")
                    .is_some_and(|id| id.parse::<u32>().is_ok())
            })
        })
        .take(256)
    {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let fields = linux_fields(
            &path.join("topology"),
            &[
                ("physical_package_id", "Socket ID"),
                ("core_id", "Core ID"),
                ("thread_siblings_list", "Thread siblings"),
            ],
        );
        if !fields.is_empty() {
            topology.insert(format!("{name}: {}", fields.join(" / ")));
        }
        for cache in linux_paths(&path.join("cache")).into_iter().take(32) {
            let fields = linux_fields(
                &cache,
                &[
                    ("level", "Level"),
                    ("type", "Type"),
                    ("size", "Size"),
                    ("shared_cpu_list", "Shared CPU IDs"),
                    ("coherency_line_size", "Line bytes"),
                    ("ways_of_associativity", "Ways"),
                ],
            );
            if !fields.is_empty() {
                caches.insert(format!("Cache: {}", fields.join(" / ")));
            }
        }
    }
    cpu.extend(topology.into_iter().take(256));
    if caches.is_empty() {
        cpu.push("Per-cache topology unavailable from sysfs".into());
    }
    cpu.extend(caches.into_iter().take(256));
    for policy in linux_paths(&cpu_root.join("cpufreq")).into_iter().take(256) {
        let fields = linux_fields(
            &policy,
            &[
                ("affected_cpus", "CPU IDs"),
                ("cpuinfo_min_freq", "Minimum kHz"),
                ("cpuinfo_max_freq", "Maximum kHz"),
                ("scaling_cur_freq", "Reported current kHz"),
                ("scaling_driver", "Driver"),
            ],
        );
        if !fields.is_empty() {
            cpu.push(format!("Frequency policy: {}", fields.join(" / ")));
        }
    }
    cpu.push("Clock values are snapshots/provider reports; this inventory does not measure every hardware sensor".into());
    info.section("CPU", cpu);

    let mut graphics = info.gpu.clone();
    for path in linux_paths(&root.join("sys/bus/pci/devices"))
        .into_iter()
        .take(256)
    {
        let class = linux_text(&path.join("class"))
            .and_then(|text| u32::from_str_radix(text.trim_start_matches("0x"), 16).ok());
        if !class.is_some_and(|class| class >> 16 == 3) {
            continue;
        }
        let name =
            linux_pci_model(&path, pci_ids).unwrap_or_else(|| "PCI display controller".into());
        if let Some(version) = linux_text(&path.join("driver/module/version")) {
            graphics.push(format!("{name}: driver module version {version}"));
        }
        match linux_text(&path.join("mem_info_vram_total")).and_then(|text| text.parse::<u64>().ok()).filter(|value| *value > 0) {
            Some(bytes) => graphics.push(format!("{name}: driver-reported dedicated VRAM {:.2} GiB", bytes as f64 / 1_073_741_824.0)),
            None => graphics.push(format!("{name}: dedicated VRAM unavailable from readable sysfs; PCI BAR sizes and shared RAM are not VRAM")),
        }
    }
    if pci_ids.is_empty() {
        graphics.push("Local PCI names database unavailable; raw IDs are retained".into());
    }
    info.section("Graphics", graphics);

    let mut memory = vec![match info.memory_gib {
        Some(value) => format!(
            "OS-usable memory: {value:.2} GiB (MemTotal, not total installed DIMM capacity)"
        ),
        None => "OS-usable memory unavailable from proc/meminfo".into(),
    }];
    for controller in linux_paths(&root.join("sys/devices/system/edac/mc"))
        .into_iter()
        .take(64)
    {
        for dimm in linux_paths(&controller)
            .into_iter()
            .filter(|path| {
                path.file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("dimm"))
            })
            .take(256)
        {
            let fields = linux_fields(
                &dimm,
                &[
                    ("dimm_label", "Slot label"),
                    ("dimm_location", "Location"),
                    ("dimm_mem_type", "Memory type"),
                    ("dimm_dev_type", "Device width"),
                    ("size", "Size MiB"),
                ],
            );
            if !fields.is_empty() {
                memory.push(format!("EDAC DIMM: {}", fields.join(" / ")));
            }
        }
    }
    memory.push("DIMM manufacturer, part, rated speed and total slot count unavailable unless exposed by readable firmware data; no privileged dmidecode invoked".into());
    info.section("Memory", memory);

    let mut firmware = Vec::new();
    for (label, fields) in [
        (
            "System",
            &[
                ("sys_vendor", "Manufacturer"),
                ("product_name", "Model"),
                ("product_version", "Version"),
            ][..],
        ),
        (
            "Baseboard",
            &[
                ("board_vendor", "Manufacturer"),
                ("board_name", "Model"),
                ("board_version", "Version"),
            ][..],
        ),
        (
            "BIOS",
            &[
                ("bios_vendor", "Manufacturer"),
                ("bios_version", "Version"),
                ("bios_date", "Date"),
            ][..],
        ),
    ] {
        let values = linux_fields(&root.join("sys/class/dmi/id"), fields);
        firmware.push(format!(
            "{label}: {}",
            if values.is_empty() {
                "unavailable".into()
            } else {
                values.join(" / ")
            }
        ));
    }
    firmware.push(if root.join("sys/firmware/efi").is_dir() {
        "UEFI firmware interface present".into()
    } else {
        "UEFI interface not exposed; boot mode unverified".into()
    });
    info.section("Motherboard and firmware", firmware);
    let mut disks = info.disks.clone();
    for path in linux_paths(&root.join("sys/class/block"))
        .into_iter()
        .take(256)
    {
        if path.join("partition").exists() || !path.join("device").exists() {
            continue;
        }
        let fields = linux_fields(
            &path,
            &[
                ("device/vendor", "Vendor"),
                ("device/rev", "Firmware revision"),
                ("device/firmware_rev", "Firmware revision"),
                ("queue/logical_block_size", "Logical sector bytes"),
                ("queue/physical_block_size", "Physical sector bytes"),
                ("queue/discard_max_bytes", "Maximum discard bytes"),
                ("removable", "Removable"),
            ],
        );
        if !fields.is_empty() {
            disks.push(format!(
                "{}: {}",
                path.file_name().unwrap_or_default().to_string_lossy(),
                fields.join(" / ")
            ));
        }
    }
    info.section("Disks", disks);

    let mut volumes = Vec::new();
    for path in linux_paths(&root.join("sys/class/block"))
        .into_iter()
        .take(256)
    {
        if !path.join("partition").exists() {
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let size = linux_text(&path.join("size"))
            .and_then(|value| value.parse::<u64>().ok())
            .and_then(|value| value.checked_mul(512))
            .filter(|value| *value > 0);
        volumes.push(format!(
            "{name}: {}",
            size.map(|bytes| {
                let (unit, scale) = if bytes >= 1_073_741_824 {
                    ("GiB", 1_073_741_824.0)
                } else if bytes >= 1_048_576 {
                    ("MiB", 1_048_576.0)
                } else if bytes >= 1024 {
                    ("KiB", 1024.0)
                } else {
                    return format!("{bytes} bytes");
                };
                format!("{:.2} {unit}", bytes as f64 / scale)
            })
            .unwrap_or_else(|| "capacity unavailable".into())
        ));
    }
    match linux_read_text(&root.join("proc/self/mountinfo"), 1024 * 1024) {
        Ok(text) => {
            let mut mounted = BTreeSet::new();
            for line in text.lines().take(4096) {
                let Some((mount, filesystem)) = line.split_once(" - ") else {
                    continue;
                };
                let mount: Vec<_> = mount.split_whitespace().collect();
                let filesystem: Vec<_> = filesystem.split_whitespace().collect();
                if mount.len() >= 6 && filesystem.len() >= 2 && filesystem[1].starts_with("/dev/") {
                    mounted.insert(format!(
                        "Mounted block device {} / filesystem {} / {}",
                        mount[2],
                        filesystem[0],
                        if mount[5].split(',').any(|value| value == "ro") {
                            "read-only"
                        } else {
                            "read-write"
                        }
                    ));
                }
            }
            volumes.extend(mounted);
        }
        Err(error) => volumes.push(format!("proc/self/mountinfo: {error}")),
    }
    volumes.push("Volume labels, UUIDs and mount paths omitted; filesystem free space is not queried in the Linux demo".into());
    info.section("Volumes", volumes);

    let mut network = Vec::new();
    for (index, path) in linux_paths(&root.join("sys/class/net"))
        .into_iter()
        .take(256)
        .enumerate()
    {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if name == "lo" || linux_text(&path.join("type")).as_deref() == Some("772") {
            continue;
        }
        let mut fields = linux_fields(
            &path,
            &[
                ("operstate", "State"),
                ("mtu", "MTU"),
                ("speed", "Reported Mb/s"),
                ("duplex", "Duplex"),
            ],
        );
        if let Some(model) = linux_pci_model(&path.join("device"), pci_ids) {
            fields.insert(0, model);
        }
        if let Some(driver) = linux_driver(&path.join("device")) {
            fields.push(format!("Driver: {driver}"));
        }
        if path.join("wireless").is_dir() {
            fields.push("Wireless interface".into());
        }
        network.push(format!(
            "Network adapter {}: {}",
            index + 1,
            if fields.is_empty() {
                "details unavailable".into()
            } else {
                fields.join(" / ")
            }
        ));
    }
    if network.is_empty() {
        network.push("No non-loopback interfaces reported or sys/class/net unavailable".into());
    }
    network.push(
        "No MAC/IP addresses or SSIDs read; link speed is not measured Internet throughput".into(),
    );
    info.section("Network adapters", network);

    let mut displays = Vec::new();
    for path in linux_paths(&root.join("sys/class/drm"))
        .into_iter()
        .take(256)
    {
        if !path.join("status").exists() {
            continue;
        }
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        displays.push(format!(
            "{name}: {}",
            linux_fields(&path, &[("status", "Connector"), ("enabled", "Enabled")]).join(" / ")
        ));
        if linux_text(&path.join("status")).as_deref() == Some("connected") {
            displays.push(linux_edid(&path.join("edid")).unwrap_or_else(|| {
                "Monitor model unavailable (missing, unreadable or invalid EDID)".into()
            }));
            if let Some(modes) = linux_text(&path.join("modes")) {
                displays.push(format!(
                    "Supported modes (not current mode/refresh): {}",
                    modes.lines().take(16).collect::<Vec<_>>().join(", ")
                ));
            }
        }
    }
    info.section("Displays", displays);

    let mut audio = Vec::new();
    if let Some(cards) = linux_text(&root.join("proc/asound/cards")) {
        audio.extend(
            cards
                .lines()
                .filter(|line| {
                    line.trim_start()
                        .chars()
                        .next()
                        .is_some_and(|value| value.is_ascii_digit())
                        && line.contains('[')
                })
                .map(|line| line.trim().to_owned())
                .take(256),
        );
    }
    for path in linux_paths(&root.join("sys/class/sound"))
        .into_iter()
        .filter(|path| {
            path.file_name().is_some_and(|name| {
                name.to_string_lossy()
                    .strip_prefix("card")
                    .is_some_and(|id| id.parse::<u32>().is_ok())
            })
        })
        .take(256)
    {
        let fields = linux_fields(&path, &[("id", "Card ID")]);
        if !fields.is_empty() {
            audio.push(fields.join(" / "));
        }
    }
    info.section("Audio", audio);

    let mut battery = Vec::new();
    for path in linux_paths(&root.join("sys/class/power_supply"))
        .into_iter()
        .take(64)
    {
        if linux_text(&path.join("type")).as_deref() != Some("Battery") {
            continue;
        }
        let fields = linux_fields(
            &path,
            &[
                ("manufacturer", "Manufacturer"),
                ("model_name", "Model"),
                ("technology", "Technology"),
                ("status", "Status"),
                ("capacity", "Reported charge percent"),
                ("energy_full_design", "Design energy uWh"),
                ("energy_full", "Full energy uWh"),
                ("charge_full_design", "Design charge uAh"),
                ("charge_full", "Full charge uAh"),
                ("cycle_count", "Cycles"),
            ],
        );
        battery.push(format!(
            "Battery: {}",
            if fields.is_empty() {
                "details unavailable".into()
            } else {
                fields.join(" / ")
            }
        ));
    }
    info.section("Battery", battery);

    let mut devices = Vec::new();
    for path in linux_paths(&root.join("sys/bus/pci/devices"))
        .into_iter()
        .take(256)
    {
        let fields = linux_fields(
            &path,
            &[
                ("class", "Class"),
                ("vendor", "Vendor ID"),
                ("device", "Device ID"),
            ],
        );
        if fields.is_empty() {
            continue;
        }
        let model = linux_pci_model(&path, pci_ids)
            .unwrap_or_else(|| "PCI device model unavailable".into());
        let driver = linux_driver(&path).unwrap_or_else(|| "unavailable".into());
        devices.push(format!(
            "{model} / {} / driver {driver}",
            fields.join(" / ")
        ));
    }
    for path in linux_paths(&root.join("sys/bus/usb/devices"))
        .into_iter()
        .take(256)
    {
        if !path.join("idVendor").exists() {
            continue;
        }
        let fields = linux_fields(
            &path,
            &[
                ("manufacturer", "Manufacturer"),
                ("product", "Model"),
                ("idVendor", "Vendor ID"),
                ("idProduct", "Product ID"),
                ("speed", "Reported Mb/s"),
            ],
        );
        devices.push(format!("USB: {}", fields.join(" / ")));
    }
    let mut inputs = BTreeSet::new();
    for path in linux_paths(&root.join("sys/class/input"))
        .into_iter()
        .take(256)
    {
        if let Some(name) =
            linux_text(&path.join("device/name")).or_else(|| linux_text(&path.join("name")))
        {
            inputs.insert(format!("Input: {name}"));
        }
    }
    devices.extend(inputs);
    info.section("Present devices", devices);
    for (section, source) in [
        ("Operating system", "os-release"),
        ("CPU", "cpuinfo"),
        ("Memory", "meminfo"),
        ("Graphics", "pci/devices"),
        ("Disks", "class/block"),
    ] {
        let errors: Vec<_> = info
            .notes
            .iter()
            .filter(|note| note.contains(source))
            .cloned()
            .collect();
        if let Some(target) = info
            .sections
            .iter_mut()
            .find(|target| target.name == section)
        {
            target.entries.splice(0..0, errors);
        }
    }
    for (section, source) in [
        ("Operating system", "proc/sys/kernel"),
        ("CPU", "sys/devices/system/cpu"),
        ("CPU", "sys/devices/system/cpu/cpufreq"),
        ("Memory", "sys/devices/system/edac/mc"),
        ("Motherboard and firmware", "sys/class/dmi/id"),
        ("Disks", "sys/class/block"),
        ("Volumes", "sys/class/block"),
        ("Network adapters", "sys/class/net"),
        ("Displays", "sys/class/drm"),
        ("Audio", "sys/class/sound"),
        ("Battery", "sys/class/power_supply"),
        ("Present devices", "sys/bus/pci/devices"),
        ("Present devices", "sys/bus/usb/devices"),
        ("Present devices", "sys/class/input"),
    ] {
        let issue = match std::fs::read_dir(root.join(source)) {
            Err(error) => Some(format!("{source}: unavailable ({error})")),
            Ok(entries) => (entries.take(257).count() > 256).then(|| format!("{source}: directory exceeds the 256-entry scan budget; additional devices/details may be omitted")),
        };
        if let (Some(target), Some(issue)) = (
            info.sections
                .iter_mut()
                .find(|target| target.name == section),
            issue,
        ) {
            target.entries.insert(0, issue);
        }
    }
    if let Err(error) = linux_read_text(&root.join("proc/asound/cards"), 1024 * 1024) {
        if let Some(target) = info
            .sections
            .iter_mut()
            .find(|target| target.name == "Audio")
        {
            target
                .entries
                .insert(0, format!("proc/asound/cards: unavailable ({error})"));
        }
    }
    if pci_ids.is_empty() {
        info.notes.push("Local PCI names dependency unavailable: known database locations are missing, unreadable or exceed 8 MiB; no download attempted".into());
    }
    info.notes.push("Linux read-only demo: bounded proc/sysfs/local PCI database reads; no helper tools, serial numbers or network addresses requested".into());
    info.notes.push("Directory scans are capped at 1024 entries, with 256 devices per extended category; unreadable sysfs fields remain unavailable".into());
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
        sections: Vec::new(),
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
