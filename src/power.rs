use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};

// https://github.com/microsoft/win32metadata/blob/main/generation/WinSDK/RecompiledIdlHeaders/um/winnt.h
pub const SUB_PROCESSOR: &str = "54533251-82be-4824-96c1-47b60b740d00";
// https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-maxperformance
pub const PROCTHROTTLEMAX: &str = "bc5038f7-23e0-4960-96da-33abaf5935ec";
// https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-minperformance
pub const PROCTHROTTLEMIN: &str = "893dee8e-2bef-41e0-89c6-b55d0929964c";
// https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/options-for-perf-state-engine-perfboostmode
pub const PERFBOOSTMODE: &str = "be337238-0d82-4146-a960-4f3749d470c7";
// https://learn.microsoft.com/en-us/troubleshoot/microsoftteams/teams-rooms-and-devices/usb-selective-suspend-status-unhealthy
pub const SUB_USB: &str = "2a737441-1930-4402-8d77-b2bebba308a3";
pub const USBSELECTIVE: &str = "48e6b7a6-50f5-4782-a5d4-53bb8f07e226";
// https://learn.microsoft.com/en-us/windows-hardware/customize/power-settings/pci-express-settings-link-state-power-management
pub const SUB_PCIEXPRESS: &str = "501a4d13-42af-4429-9fd1-a8218c268e20";
pub const ASPM: &str = "ee12f906-d277-404b-b6da-e5fa1a576df5";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PowerValue {
    pub scheme: String,
    pub ac: u32,
    pub dc: u32,
}

pub fn read(subgroup: &str, setting: &str) -> Result<PowerValue> {
    let subgroup = Guid::parse(subgroup).context("Invalid power subgroup GUID")?;
    let setting = Guid::parse(setting).context("Invalid power setting GUID")?;
    #[cfg(windows)]
    {
        read_with(&native::Native, &subgroup, &setting)
    }
    #[cfg(not(windows))]
    {
        let _ = (subgroup, setting);
        bail!("Power settings are available only on Windows")
    }
}

pub fn write(subgroup: &str, setting: &str, state: &PowerValue) -> Result<()> {
    let subgroup = Guid::parse(subgroup).context("Invalid power subgroup GUID")?;
    let setting = Guid::parse(setting).context("Invalid power setting GUID")?;
    let scheme = Guid::parse(&state.scheme).context("Invalid snapshot power scheme GUID")?;
    #[cfg(windows)]
    {
        write_with(&native::Native, &subgroup, &setting, &scheme, state)
    }
    #[cfg(not(windows))]
    {
        let _ = (subgroup, setting, scheme);
        bail!("Power settings are available only on Windows")
    }
}

pub fn read_scheme(subgroup: &str, setting: &str, scheme: &str) -> Result<PowerValue> {
    let subgroup = Guid::parse(subgroup).context("Invalid power subgroup GUID")?;
    let setting = Guid::parse(setting).context("Invalid power setting GUID")?;
    let scheme = Guid::parse(scheme).context("Invalid snapshot power scheme GUID")?;
    #[cfg(windows)]
    {
        let (ac, dc) = native::Native.values(&scheme, &subgroup, &setting)?;
        Ok(PowerValue {
            scheme: scheme.to_string(),
            ac,
            dc,
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (subgroup, setting, scheme);
        bail!("Power settings are available only on Windows")
    }
}

pub fn write_scheme(subgroup: &str, setting: &str, state: &PowerValue) -> Result<()> {
    let subgroup = Guid::parse(subgroup).context("Invalid power subgroup GUID")?;
    let setting = Guid::parse(setting).context("Invalid power setting GUID")?;
    let scheme = Guid::parse(&state.scheme).context("Invalid snapshot power scheme GUID")?;
    #[cfg(windows)]
    {
        write_context_with(&native::Native, &subgroup, &setting, &scheme, state, false)
    }
    #[cfg(not(windows))]
    {
        let _ = (subgroup, setting, scheme);
        bail!("Power settings are available only on Windows")
    }
}

pub fn check_applicability(subgroup: &str, setting: &str) -> Result<()> {
    let subgroup = Guid::parse(subgroup).context("Invalid power subgroup GUID")?;
    let setting = Guid::parse(setting).context("Invalid power setting GUID")?;
    #[cfg(windows)]
    {
        native::require_capability(&subgroup, &setting)
    }
    #[cfg(not(windows))]
    {
        let _ = (subgroup, setting);
        bail!("Power settings are available only on Windows")
    }
}

pub fn parse_query(text: &str) -> Result<(u32, u32)> {
    ensure!(
        text.len() <= 1024 * 1024,
        "Power query exceeds the size limit"
    );
    let lines: Vec<&str> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let guid_lines: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            line.as_bytes()
                .windows(36)
                .any(|window| {
                    std::str::from_utf8(window)
                        .ok()
                        .is_some_and(|value| Guid::parse(value).is_ok())
                })
                .then_some(index)
        })
        .collect();
    ensure!(
        guid_lines.len() == 3,
        "Expected one scheme, subgroup and setting in the query"
    );
    let setting_line = guid_lines[2];
    ensure!(
        lines.len() >= setting_line + 3,
        "Power query is missing AC/DC indexes"
    );
    let indent = |line: &str| line.chars().take_while(|ch| ch.is_whitespace()).count();
    let current_indent = indent(lines[setting_line]);
    let pair = &lines[lines.len() - 2..];
    ensure!(
        pair.iter().all(|line| indent(line) == current_indent),
        "Power query is missing trailing AC/DC indexes"
    );
    let parse_index = |line: &str| -> Result<u32> {
        let (label, value) = line
            .rsplit_once(':')
            .context("Power index has no separator")?;
        ensure!(!label.trim().is_empty(), "Power index has no label");
        let value = value.trim();
        let hex = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .context("Power index is not hexadecimal")?;
        ensure!(
            !hex.is_empty() && hex.len() <= 8 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
            "Power index is not a DWORD"
        );
        u32::from_str_radix(hex, 16).context("Invalid power index")
    };
    Ok((parse_index(pair[0])?, parse_index(pair[1])?))
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

impl Guid {
    fn parse(value: &str) -> Result<Self> {
        ensure!(
            value.len() == 36,
            "Expected a full GUID, not a powercfg alias"
        );
        ensure!(
            value.bytes().enumerate().all(|(i, byte)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    byte == b'-'
                } else {
                    byte.is_ascii_hexdigit()
                }
            }),
            "Invalid GUID syntax"
        );
        let mut data4 = [0; 8];
        for (output, position) in data4.iter_mut().zip([19, 21, 24, 26, 28, 30, 32, 34]) {
            *output = u8::from_str_radix(&value[position..position + 2], 16)?;
        }
        Ok(Self {
            data1: u32::from_str_radix(&value[..8], 16)?,
            data2: u16::from_str_radix(&value[9..13], 16)?,
            data3: u16::from_str_radix(&value[14..18], 16)?,
            data4,
        })
    }
}

impl std::fmt::Display for Guid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
            self.data1,
            self.data2,
            self.data3,
            self.data4[0],
            self.data4[1],
            self.data4[2],
            self.data4[3],
            self.data4[4],
            self.data4[5],
            self.data4[6],
            self.data4[7]
        )
    }
}

#[cfg(windows)]
trait Access {
    fn active(&self) -> Result<Guid>;
    fn values(&self, scheme: &Guid, subgroup: &Guid, setting: &Guid) -> Result<(u32, u32)>;
    fn set_ac(&self, scheme: &Guid, subgroup: &Guid, setting: &Guid, value: u32) -> Result<()>;
    fn activate(&self, scheme: &Guid) -> Result<()>;
}

#[cfg(windows)]
fn require_active(api: &impl Access, scheme: &Guid) -> Result<()> {
    ensure!(api.active()? == *scheme, "Active power plan differs from snapshot scheme {scheme}; no other plan will be selected. Select the original plan explicitly and retry");
    Ok(())
}

#[cfg(windows)]
fn read_with(api: &impl Access, subgroup: &Guid, setting: &Guid) -> Result<PowerValue> {
    let scheme = api.active()?;
    let (ac, dc) = api.values(&scheme, subgroup, setting)?;
    require_active(api, &scheme)?;
    Ok(PowerValue {
        scheme: scheme.to_string(),
        ac,
        dc,
    })
}

#[cfg(windows)]
fn write_with(
    api: &impl Access,
    subgroup: &Guid,
    setting: &Guid,
    scheme: &Guid,
    state: &PowerValue,
) -> Result<()> {
    write_context_with(api, subgroup, setting, scheme, state, true)
}

#[cfg(windows)]
fn write_context_with(
    api: &impl Access,
    subgroup: &Guid,
    setting: &Guid,
    scheme: &Guid,
    state: &PowerValue,
    require_current: bool,
) -> Result<()> {
    let active = api.active()?;
    if require_current {
        require_active(api, scheme)?;
    }
    let (old_ac, old_dc) = api.values(scheme, subgroup, setting)?;
    require_active(api, &active)?;
    ensure!(
        state.dc == old_dc,
        "Power DC index changed externally; AC-only writes cannot change the battery setting"
    );
    if old_ac == state.ac {
        return Ok(());
    }
    let result = (|| {
        api.set_ac(scheme, subgroup, setting, state.ac)
            .context("Writing AC power index")?;
        require_active(api, &active)?;
        ensure!(
            api.values(scheme, subgroup, setting)? == (state.ac, old_dc),
            "Power values changed externally after the AC write"
        );
        if active == *scheme {
            api.activate(scheme).context("Applying power indexes")?;
        }
        require_active(api, &active)?;
        ensure!(
            api.values(scheme, subgroup, setting)? == (state.ac, old_dc),
            "Power values changed externally during activation"
        );
        Ok(())
    })();
    if let Err(error) = result {
        let rollback = (|| -> Result<()> {
            let current = api.values(scheme, subgroup, setting)?;
            ensure!(
                current.1 == old_dc && (current.0 == old_ac || current.0 == state.ac),
                "Recovery conflict: power values changed externally; leaving them untouched"
            );
            if current.0 == old_ac {
                return Ok(());
            }
            api.set_ac(scheme, subgroup, setting, old_ac)
                .context("Rolling back AC power index")?;
            ensure!(
                api.values(scheme, subgroup, setting)? == (old_ac, old_dc),
                "Recovery conflict: power values changed externally during rollback"
            );
            if api.active()? == *scheme {
                api.activate(scheme)
                    .context("Applying restored AC power index")?;
                ensure!(
                    api.values(scheme, subgroup, setting)? == (old_ac, old_dc),
                    "Recovery conflict: power values changed externally during rollback activation"
                );
            }
            Ok(())
        })();
        if let Err(rollback) = rollback {
            bail!("Power write failed: {error:#}; rollback incomplete: {rollback:#}");
        }
        return Err(
            error.context("Power write failed; previous stored AC index restored, DC unchanged")
        );
    }
    Ok(())
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::ffi::c_void;
    use std::ptr::null_mut;

    pub(super) fn require_capability(subgroup: &Guid, setting: &Guid) -> Result<()> {
        if *subgroup == Guid::parse(SUB_PROCESSOR)? && *setting == Guid::parse(PERFBOOSTMODE)? {
            ensure!(
                boost_supported(),
                "CPU boost capability could not be confirmed; the boost setting is unavailable"
            );
        }
        Ok(())
    }

    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    #[allow(unused_unsafe)] // __cpuid is unsafe on the Rust 1.88 minimum toolchain.
    fn boost_supported() -> bool {
        #[cfg(target_arch = "x86")]
        use std::arch::x86::__cpuid;
        #[cfg(target_arch = "x86_64")]
        use std::arch::x86_64::__cpuid;
        // SAFETY: CPUID is available on the supported Windows x86/x64 processors.
        let basic = unsafe { __cpuid(0) };
        let mut vendor = [0u8; 12];
        vendor[..4].copy_from_slice(&basic.ebx.to_le_bytes());
        vendor[4..8].copy_from_slice(&basic.edx.to_le_bytes());
        vendor[8..].copy_from_slice(&basic.ecx.to_le_bytes());
        // SAFETY: This query determines whether the extended boost leaf exists before reading it.
        let extended = unsafe { __cpuid(0x8000_0000) };
        // SAFETY: Only advertised basic and extended leaves are queried.
        let thermal = (basic.eax >= 6).then(|| unsafe { __cpuid(6).eax });
        // SAFETY: Only advertised basic and extended leaves are queried.
        let advanced = (extended.eax >= 0x8000_0007).then(|| unsafe { __cpuid(0x8000_0007).edx });
        boost_flag(&vendor, thermal, advanced)
    }

    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64")))]
    fn boost_supported() -> bool {
        false
    }

    // https://learn.microsoft.com/en-us/windows/win32/power/power-management-functions
    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn PowerGetActiveScheme(root: *mut c_void, scheme: *mut *mut Guid) -> u32;
        fn PowerReadACValueIndex(
            root: *mut c_void,
            scheme: *const Guid,
            subgroup: *const Guid,
            setting: *const Guid,
            value: *mut u32,
        ) -> u32;
        fn PowerReadDCValueIndex(
            root: *mut c_void,
            scheme: *const Guid,
            subgroup: *const Guid,
            setting: *const Guid,
            value: *mut u32,
        ) -> u32;
        fn PowerWriteACValueIndex(
            root: *mut c_void,
            scheme: *const Guid,
            subgroup: *const Guid,
            setting: *const Guid,
            value: u32,
        ) -> u32;
        fn PowerSetActiveScheme(root: *mut c_void, scheme: *const Guid) -> u32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    fn status(code: u32, function: &str) -> Result<()> {
        if code != 0 {
            return Err(std::io::Error::from_raw_os_error(code as i32)).with_context(|| {
                format!(
                    "{function} failed (Win32 {code}); power setting may be unavailable or denied"
                )
            });
        }
        Ok(())
    }

    pub(super) struct Native;

    impl Access for Native {
        fn active(&self) -> Result<Guid> {
            let mut scheme = null_mut();
            // SAFETY: The reserved root is NULL and scheme is a valid output pointer.
            status(
                unsafe { PowerGetActiveScheme(null_mut(), &mut scheme) },
                "PowerGetActiveScheme",
            )?;
            ensure!(!scheme.is_null(), "PowerGetActiveScheme returned no GUID");
            // SAFETY: Success returns an allocated GUID; copy it before freeing with LocalFree.
            let value = unsafe { *scheme };
            // SAFETY: This allocation is owned by this call and documented to require LocalFree.
            let remaining = unsafe { LocalFree(scheme.cast()) };
            ensure!(
                remaining.is_null(),
                "Freeing active power-scheme GUID failed"
            );
            Ok(value)
        }

        fn values(&self, scheme: &Guid, subgroup: &Guid, setting: &Guid) -> Result<(u32, u32)> {
            let (mut ac, mut dc) = (0, 0);
            // SAFETY: GUID references and DWORD output stay valid throughout each call; root is NULL.
            status(
                unsafe { PowerReadACValueIndex(null_mut(), scheme, subgroup, setting, &mut ac) },
                "PowerReadACValueIndex",
            )?;
            // SAFETY: GUID references and DWORD output stay valid throughout each call; root is NULL.
            status(
                unsafe { PowerReadDCValueIndex(null_mut(), scheme, subgroup, setting, &mut dc) },
                "PowerReadDCValueIndex",
            )?;
            Ok((ac, dc))
        }

        fn set_ac(&self, scheme: &Guid, subgroup: &Guid, setting: &Guid, value: u32) -> Result<()> {
            // SAFETY: All GUID references are valid and point to the explicitly bound scheme.
            status(
                unsafe { PowerWriteACValueIndex(null_mut(), scheme, subgroup, setting, value) },
                "PowerWriteACValueIndex",
            )
        }

        fn activate(&self, scheme: &Guid) -> Result<()> {
            require_active(self, scheme)?;
            // SAFETY: The scheme GUID reference remains valid and the reserved root is NULL.
            status(
                unsafe { PowerSetActiveScheme(null_mut(), scheme) },
                "PowerSetActiveScheme",
            )
        }
    }
}

#[cfg(all(windows, any(target_arch = "x86", target_arch = "x86_64")))]
fn boost_flag(vendor: &[u8; 12], thermal_eax: Option<u32>, advanced_edx: Option<u32>) -> bool {
    match vendor {
        b"GenuineIntel" => thermal_eax.is_some_and(|value| value & (1 << 1) != 0),
        b"AuthenticAMD" => advanced_edx.is_some_and(|value| value & (1 << 9) != 0),
        _ => false,
    }
}
