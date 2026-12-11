use std::ffi::{c_void, OsStr};
use std::io::{self, Read};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context, Result};
use windows_sys::Win32::Foundation::{
    CloseHandle, LocalFree, ERROR_INSUFFICIENT_BUFFER, ERROR_SERVICE_ALREADY_RUNNING,
    ERROR_SERVICE_NOT_ACTIVE, HANDLE,
};
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};
use windows_sys::Win32::Security::{
    GetLengthSid, GetTokenInformation, SetFileSecurityW, TokenElevation, TokenUser,
    DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION, TOKEN_ELEVATION, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
};
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use winreg::enums::*;
use winreg::{RegKey, RegValue};

use crate::engine::valid_guid;
use crate::model::{Backend, Hive, Operation, RegistryValue, Snapshot, Tweak};

const MAX_NATIVE_BUFFER: usize = 8 * 1024 * 1024;
const DPAPI_ENTROPY: &[u8] = b"NightOwl authenticated recovery journal v1";

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn MoveFileExW(existing: *const u16, destination: *const u16, flags: u32) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        text: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}

#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(path: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(path: *const u16, handle: u32, size: u32, data: *mut c_void) -> i32;
    fn VerQueryValueW(
        data: *const c_void,
        subblock: *const u16,
        value: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}

#[derive(Clone)]
pub struct NativeBackend {
    identity: String,
    powercfg: PathBuf,
    catalog: Vec<Tweak>,
    build: u32,
    edition: String,
}

impl NativeBackend {
    pub fn new() -> Result<Self> {
        let version = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(
            "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            KEY_QUERY_VALUE | KEY_WOW64_64KEY,
        )?;
        let build: u32 = version
            .get_value::<String, _>("CurrentBuildNumber")?
            .parse()
            .context("Reading Windows build number")?;
        ensure!(
            build >= 17763,
            "NightOwl requires Windows 10 build 17763 or newer"
        );
        let machine = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(
                "SOFTWARE\\Microsoft\\Cryptography",
                KEY_QUERY_VALUE | KEY_WOW64_64KEY,
            )
            .context("Opening native machine identity")?
            .get_value::<String, _>("MachineGuid")
            .context("Reading native machine identity")?;
        ensure!(valid_guid(&machine), "Machine identity is not a valid GUID");
        Ok(Self {
            identity: format!("{}@{}", current_sid()?, machine.to_ascii_lowercase()),
            powercfg: system_directory()?.join("powercfg.exe"),
            catalog: crate::catalog::all(),
            build,
            edition: version.get_value("EditionID").unwrap_or_default(),
        })
    }

    fn authorize(&self, tweak: &Tweak) -> Result<()> {
        let known = self
            .catalog
            .iter()
            .find(|known| known.id == tweak.id)
            .context("Native target is not in the compiled catalog")?;
        let matches = match (&known.operation, &tweak.operation) {
            (
                Operation::Registry {
                    hive: a,
                    key: b,
                    name: c,
                    value: d,
                },
                Operation::Registry {
                    hive: w,
                    key: x,
                    name: y,
                    value: z,
                },
            ) => (a, b, c, d) == (w, x, y, z),
            (Operation::PowerPlan { guid: a }, Operation::PowerPlan { guid: b }) => a == b,
            (
                Operation::PowerValue {
                    subgroup: a,
                    setting: b,
                    ac: c,
                },
                Operation::PowerValue {
                    subgroup: x,
                    setting: y,
                    ac: z,
                },
            ) => (a, b, c) == (x, y, z),
            (
                Operation::Service {
                    name: a,
                    startup: b,
                    stop: c,
                },
                Operation::Service {
                    name: x,
                    startup: y,
                    stop: z,
                },
            ) => (a, b, c) == (x, y, z),
            _ => false,
        };
        ensure!(matches, "Native target differs from the compiled catalog");
        Ok(())
    }

    fn powercfg(&self, args: &[&str]) -> Result<Vec<u8>> {
        let mut child = Command::new(&self.powercfg)
            .args(args)
            .creation_flags(0x0800_0000)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Starting installed Windows powercfg")?;
        let stdout = child
            .stdout
            .take()
            .context("Powercfg stdout was not captured")?;
        let stderr = child
            .stderr
            .take()
            .context("Powercfg stderr was not captured")?;
        let output = thread::spawn(move || bounded_output(stdout));
        let errors = thread::spawn(move || bounded_output(stderr));
        let deadline = Instant::now() + Duration::from_secs(15);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(error) => {
                    child.kill().context(format!(
                        "Stopping powercfg after process query failed: {error}"
                    ))?;
                    child
                        .wait()
                        .context("Reaping powercfg after process query failure")?;
                    return Err(error).context("Querying powercfg process completion");
                }
            }
            if Instant::now() >= deadline {
                let killed = child.kill();
                let reaped = child.wait();
                killed.context("Stopping timed-out powercfg")?;
                reaped.context("Reaping timed-out powercfg")?;
                bail!("Windows powercfg timed out after 15 seconds");
            }
            thread::sleep(Duration::from_millis(25));
        };
        let output = output
            .join()
            .map_err(|_| anyhow::anyhow!("Powercfg stdout reader failed"))??;
        let errors = errors
            .join()
            .map_err(|_| anyhow::anyhow!("Powercfg stderr reader failed"))??;
        ensure!(
            status.success(),
            "Powercfg failed ({status}): {}",
            String::from_utf8_lossy(&errors)
        );
        Ok(output)
    }

    fn active_power_plan(&self) -> Result<String> {
        let guids = parse_guids(&self.powercfg(&["/getactivescheme"])?);
        ensure!(
            guids.len() == 1,
            "Powercfg did not return exactly one active power-plan GUID"
        );
        Ok(guids[0].clone())
    }

    fn require_power_plan(&self, guid: &str) -> Result<()> {
        ensure!(valid_guid(guid), "Invalid power-plan GUID");
        ensure!(
            parse_guids(&self.powercfg(&["/list"])?)
                .iter()
                .any(|found| found.eq_ignore_ascii_case(guid)),
            "Requested power scheme is not installed: {guid}"
        );
        Ok(())
    }
}

impl Backend for NativeBackend {
    fn check_applicability(&self, tweak: &Tweak) -> Result<()> {
        self.authorize(tweak)?;
        let minimum = crate::catalog::minimum_windows_build(tweak.id);
        ensure!(
            self.build >= minimum,
            "{} requires Windows build {minimum} or newer",
            tweak.name
        );
        let mut browser_major = None;
        if let Operation::Registry { key, .. } = &tweak.operation {
            if let Some((name, executable, menu)) = required_browser(key) {
                let path = browser_executable(executable, menu).with_context(|| format!("{name} is not installed or its installed executable could not be verified; policy is unavailable"))?;
                if crate::catalog::minimum_browser_major(tweak.id).is_some() {
                    browser_major = Some(
                        file_version_major(&path)
                            .with_context(|| format!("Reading installed {name} version"))?,
                    );
                }
            }
        }
        crate::catalog::check_policy_support(tweak.id, &self.edition, browser_major)?;
        if let Operation::PowerValue {
            subgroup, setting, ..
        } = &tweak.operation
        {
            crate::power::check_applicability(subgroup, setting)?;
        }
        Ok(())
    }
    fn read(&self, tweak: &Tweak) -> Result<Snapshot> {
        self.authorize(tweak)?;
        match &tweak.operation {
            Operation::Registry {
                hive, key, name, ..
            } => read_registry(*hive, key, name),
            Operation::PowerPlan { guid } => {
                self.require_power_plan(guid)?;
                Ok(Snapshot::PowerPlan {
                    guid: self.active_power_plan()?,
                })
            }
            Operation::PowerValue {
                subgroup, setting, ..
            } => Ok(Snapshot::PowerValue {
                value: crate::power::read(subgroup, setting)?,
            }),
            Operation::Service { name, .. } => {
                Service::open(name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)?.snapshot()
            }
        }
    }

    fn write(&self, tweak: &Tweak, value: &Snapshot) -> Result<()> {
        self.authorize(tweak)?;
        match (&tweak.operation, value) {
            (
                Operation::Registry {
                    hive, key, name, ..
                },
                Snapshot::Registry { value },
            ) => write_registry(*hive, key, name, value),
            (Operation::PowerPlan { .. }, Snapshot::PowerPlan { guid }) => {
                self.require_power_plan(guid)?;
                self.powercfg(&["/setactive", guid])?;
                ensure!(
                    self.active_power_plan()?.eq_ignore_ascii_case(guid),
                    "Power-plan readback differs from requested GUID"
                );
                Ok(())
            }
            (
                Operation::PowerValue {
                    subgroup, setting, ..
                },
                Snapshot::PowerValue { value },
            ) => {
                let current = crate::power::read(subgroup, setting)?;
                ensure!(current.scheme == value.scheme && current.dc == value.dc, "Power scheme or battery index changed externally; review or restore the original context before retrying");
                crate::power::write(subgroup, setting, value)
            }
            (Operation::Service { name, .. }, Snapshot::Service { startup, running }) => {
                write_service(name, *startup, *running)
            }
            _ => bail!("Snapshot does not match the native target"),
        }
    }

    fn identity(&self) -> Result<String> {
        Ok(self.identity.clone())
    }
    fn read_snapshot(&self, tweak: &Tweak, context: Option<&Snapshot>) -> Result<Snapshot> {
        self.authorize(tweak)?;
        match (&tweak.operation, context) {
            (Operation::PowerPlan { .. }, context) => {
                if let Some(Snapshot::PowerPlan { guid }) = context {
                    self.require_power_plan(guid)?;
                }
                Ok(Snapshot::PowerPlan {
                    guid: self.active_power_plan()?,
                })
            }
            (
                Operation::PowerValue {
                    subgroup, setting, ..
                },
                Some(Snapshot::PowerValue { value }),
            ) => Ok(Snapshot::PowerValue {
                value: crate::power::read_scheme(subgroup, setting, &value.scheme)?,
            }),
            _ => self.read(tweak),
        }
    }
    fn write_snapshot(&self, tweak: &Tweak, value: &Snapshot) -> Result<()> {
        self.authorize(tweak)?;
        match (&tweak.operation, value) {
            (
                Operation::PowerValue {
                    subgroup, setting, ..
                },
                Snapshot::PowerValue { value },
            ) => crate::power::write_scheme(subgroup, setting, value),
            _ => self.write(tweak, value),
        }
    }
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>> {
        dpapi(plain, true)
    }
    fn unprotect(&self, protected: &[u8]) -> Result<Vec<u8>> {
        dpapi(protected, false)
    }

    fn is_admin(&self) -> bool {
        (|| -> Result<bool> {
            let token = process_token()?;
            // SAFETY: TOKEN_ELEVATION is a plain Win32 output structure.
            let mut elevation: TOKEN_ELEVATION = unsafe { zeroed() };
            let mut size = 0;
            // SAFETY: token is live and the output pointer and size describe elevation.
            ensure!(
                unsafe {
                    GetTokenInformation(
                        token.0,
                        TokenElevation,
                        (&mut elevation as *mut TOKEN_ELEVATION).cast(),
                        size_of::<TOKEN_ELEVATION>() as u32,
                        &mut size,
                    )
                } != 0,
                "Querying token elevation: {}",
                io::Error::last_os_error()
            );
            Ok(elevation.TokenIsElevated != 0)
        })()
        .unwrap_or(false)
    }
}

fn read_registry(hive: Hive, key: &str, name: &str) -> Result<Snapshot> {
    let root = RegKey::predef(match hive {
        Hive::User => HKEY_CURRENT_USER,
        Hive::Machine => HKEY_LOCAL_MACHINE,
    });
    let key = match root.open_subkey_with_flags(key, KEY_QUERY_VALUE | KEY_WOW64_64KEY) {
        Ok(key) => key,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Snapshot::Registry { value: None })
        }
        Err(error) => return Err(error).context("Opening registry value for preview"),
    };
    let value = match key.get_raw_value(name) {
        Ok(value) => {
            ensure!(
                value.bytes.len() <= 1024 * 1024,
                "Registry value exceeds the supported size limit"
            );
            Some(RegistryValue {
                kind: value.vtype as u32,
                bytes: value.bytes,
            })
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).context("Reading raw registry value"),
    };
    Ok(Snapshot::Registry { value })
}

fn write_registry(hive: Hive, key: &str, name: &str, value: &Option<RegistryValue>) -> Result<()> {
    let root = RegKey::predef(match hive {
        Hive::User => HKEY_CURRENT_USER,
        Hive::Machine => HKEY_LOCAL_MACHINE,
    });
    if let Some(value) = value {
        ensure!(
            value.bytes.len() <= 1024 * 1024,
            "Registry value exceeds the supported size limit"
        );
        let vtype = match value.kind {
            0 => REG_NONE,
            1 => REG_SZ,
            2 => REG_EXPAND_SZ,
            3 => REG_BINARY,
            4 => REG_DWORD,
            5 => REG_DWORD_BIG_ENDIAN,
            6 => REG_LINK,
            7 => REG_MULTI_SZ,
            8 => REG_RESOURCE_LIST,
            9 => REG_FULL_RESOURCE_DESCRIPTOR,
            10 => REG_RESOURCE_REQUIREMENTS_LIST,
            11 => REG_QWORD,
            _ => bail!("Unsupported raw registry type: {}", value.kind),
        };
        let (key, _) = root
            .create_subkey_with_flags(key, KEY_SET_VALUE | KEY_WOW64_64KEY)
            .context("Opening known registry target for writing")?;
        key.set_raw_value(
            name,
            &RegValue {
                bytes: value.bytes.clone(),
                vtype,
            },
        )
        .context("Writing raw registry value")?;
    } else {
        let key = match root.open_subkey_with_flags(key, KEY_SET_VALUE | KEY_WOW64_64KEY) {
            Ok(key) => key,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error).context("Opening registry target for restoration"),
        };
        match key.delete_value(name) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error).context("Deleting originally absent registry value"),
        }
    }
    Ok(())
}

struct Token(HANDLE);

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: Token exclusively owns a successful OpenProcessToken handle.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn process_token() -> Result<Token> {
    let mut handle = null_mut();
    // SAFETY: GetCurrentProcess is a valid pseudo-handle and handle is writable.
    ensure!(
        unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) } != 0,
        "Opening current process token: {}",
        io::Error::last_os_error()
    );
    Ok(Token(handle))
}

fn current_sid() -> Result<String> {
    let token = process_token()?;
    let mut required = 0;
    // SAFETY: this size probe passes no output buffer and a valid length pointer.
    let result = unsafe { GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut required) };
    ensure!(
        result == 0
            && io::Error::last_os_error().raw_os_error() == Some(ERROR_INSUFFICIENT_BUFFER as i32),
        "Sizing current user SID failed"
    );
    ensure!(
        required as usize >= size_of::<TOKEN_USER>() && required <= 65536,
        "Invalid token-user size"
    );
    let mut buffer = vec![0usize; (required as usize).div_ceil(size_of::<usize>())];
    // SAFETY: buffer is aligned for TOKEN_USER and has at least required bytes.
    ensure!(
        unsafe {
            GetTokenInformation(
                token.0,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                required,
                &mut required,
            )
        } != 0,
        "Reading current user SID: {}",
        io::Error::last_os_error()
    );
    // SAFETY: successful TokenUser query initializes TOKEN_USER and its SID in buffer.
    let sid = unsafe { (*(buffer.as_ptr().cast::<TOKEN_USER>())).User.Sid };
    // SAFETY: sid remains owned by the live TokenUser buffer.
    let length = unsafe { GetLengthSid(sid) } as usize;
    ensure!((8..=68).contains(&length), "Invalid native SID length");
    // SAFETY: GetLengthSid supplied the extent of this valid SID.
    let bytes = unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), length) };
    ensure!(
        bytes[0] == 1 && length == 8 + 4 * bytes[1] as usize,
        "Invalid native SID"
    );
    let authority = bytes[2..8]
        .iter()
        .fold(0u64, |acc, byte| (acc << 8) | *byte as u64);
    let mut text = format!("S-1-{authority}");
    for part in bytes[8..].as_chunks::<4>().0 {
        text.push_str(&format!(
            "-{}",
            u32::from_le_bytes([part[0], part[1], part[2], part[3]])
        ));
    }
    Ok(text)
}

struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: this pointer comes only from LocalAlloc-backed Windows APIs.
        unsafe {
            LocalFree(self.0);
        }
    }
}

fn dpapi(input: &[u8], encrypt: bool) -> Result<Vec<u8>> {
    ensure!(
        input.len() <= MAX_NATIVE_BUFFER,
        "DPAPI input exceeds the size limit"
    );
    let data = CRYPT_INTEGER_BLOB {
        cbData: input.len() as u32,
        pbData: input.as_ptr().cast_mut(),
    };
    let entropy = CRYPT_INTEGER_BLOB {
        cbData: DPAPI_ENTROPY.len() as u32,
        pbData: DPAPI_ENTROPY.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // SAFETY: inputs outlive the call; output is writable; UI is forbidden and scope is CurrentUser.
    let success = unsafe {
        if encrypt {
            CryptProtectData(
                &data,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    ensure!(
        success != 0,
        "Windows DPAPI {} failed: {}",
        if encrypt {
            "protection"
        } else {
            "authentication"
        },
        io::Error::last_os_error()
    );
    let _allocation = LocalAllocation(output.pbData.cast());
    ensure!(
        output.cbData as usize <= MAX_NATIVE_BUFFER && !output.pbData.is_null(),
        "Invalid DPAPI output"
    );
    // SAFETY: successful DPAPI owns output.cbData initialized bytes until allocation drops.
    Ok(unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec())
}

fn wide(value: impl AsRef<OsStr>) -> Result<Vec<u16>> {
    let mut encoded: Vec<u16> = value.as_ref().encode_wide().collect();
    ensure!(
        !encoded.contains(&0),
        "Windows path or name contains an embedded NUL"
    );
    encoded.push(0);
    Ok(encoded)
}

fn system_directory() -> Result<PathBuf> {
    let mut buffer = vec![0u16; 32768];
    // SAFETY: buffer points to buffer.len() writable UTF-16 units.
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    ensure!(
        length > 0 && length < buffer.len(),
        "Reading Windows System directory: {}",
        io::Error::last_os_error()
    );
    Ok(PathBuf::from(
        String::from_utf16(&buffer[..length]).context("Invalid System directory encoding")?,
    ))
}

pub(crate) fn replace_journal(from: &Path, to: &Path) -> Result<()> {
    let from = wide(from)?;
    let to = wide(to)?;
    // SAFETY: both paths are terminated; replacement is on one directory/volume with write-through.
    ensure!(
        unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0x1 | 0x8) } != 0,
        "Atomically replacing recovery journal: {}",
        io::Error::last_os_error()
    );
    Ok(())
}

pub(crate) fn secure_recovery_directory(path: &Path) -> Result<()> {
    let sid = current_sid()?;
    let sddl = wide(format!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{sid})"))?;
    let mut descriptor = null_mut();
    // SAFETY: SDDL is terminated, contains only a native numeric SID, and output is writable.
    ensure!(
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                null_mut(),
            )
        } != 0,
        "Building private recovery ACL: {}",
        io::Error::last_os_error()
    );
    let _allocation = LocalAllocation(descriptor);
    for target in std::iter::once(path.to_path_buf())
        .chain(["recovery.lock", "recovery.dpapi", "recovery.next"].map(|name| path.join(name)))
    {
        let metadata = match std::fs::symlink_metadata(&target) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        ensure!(
            metadata.file_attributes() & 0x400 == 0,
            "Recovery ACL target is a reparse point"
        );
        if metadata.is_file() {
            validate_recovery_file(&target)?;
        }
        let target = wide(&target)?;
        // SAFETY: descriptor is a live Windows security descriptor; path is terminated.
        ensure!(
            unsafe {
                SetFileSecurityW(
                    target.as_ptr(),
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    descriptor,
                )
            } != 0,
            "Restricting recovery ACL to current user and SYSTEM: {}",
            io::Error::last_os_error()
        );
    }
    Ok(())
}

pub(crate) fn validate_recovery_file(path: &Path) -> Result<()> {
    let file = std::fs::File::open(path)?;
    // SAFETY: BY_HANDLE_FILE_INFORMATION is a plain Win32 output structure.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { zeroed() };
    // SAFETY: File owns the handle and info is writable for the API's output size.
    ensure!(
        unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut info) } != 0,
        "Checking recovery file links: {}",
        io::Error::last_os_error()
    );
    ensure!(
        info.nNumberOfLinks == 1 && info.dwFileAttributes & 0x400 == 0,
        "Hard-linked or reparse-point recovery file rejected"
    );
    Ok(())
}

fn bounded_output(stream: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    stream.take(65537).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() <= 65536,
        "Powercfg output exceeded the size limit"
    );
    Ok(bytes)
}

fn parse_guids(bytes: &[u8]) -> Vec<String> {
    let utf16;
    let text = if bytes
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|byte| **byte == 0)
        .count()
        > bytes.len() / 8
    {
        utf16 = String::from_utf16_lossy(
            &bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect::<Vec<_>>(),
        );
        utf16.as_bytes()
    } else {
        bytes
    };
    let mut guids = Vec::new();
    for (start, candidate) in text.windows(36).enumerate() {
        if (start > 0 && text[start - 1].is_ascii_hexdigit())
            || (start + 36 < text.len() && text[start + 36].is_ascii_hexdigit())
        {
            continue;
        }
        if let Ok(guid) = std::str::from_utf8(candidate) {
            if valid_guid(guid) {
                let guid = guid.to_ascii_lowercase();
                if !guids.contains(&guid) {
                    guids.push(guid);
                }
            }
        }
    }
    guids
}

struct Service(SC_HANDLE);

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: Service owns a live SCM or service handle from a successful open.
        unsafe {
            CloseServiceHandle(self.0);
        }
    }
}

impl Service {
    fn open(name: &str, access: u32) -> Result<Self> {
        let encoded = wide(name)?;
        // SAFETY: null selects the local SCM and only connection rights are requested.
        let manager = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT) };
        ensure!(
            !manager.is_null(),
            "Opening local Service Control Manager: {}",
            io::Error::last_os_error()
        );
        let manager = Self(manager);
        // SAFETY: SCM handle is live and service name is terminated.
        let handle = unsafe { OpenServiceW(manager.0, encoded.as_ptr(), access) };
        ensure!(
            !handle.is_null(),
            "Service '{name}' is unavailable: {}",
            io::Error::last_os_error()
        );
        Ok(Self(handle))
    }

    fn state(&self) -> Result<SERVICE_STATUS_PROCESS> {
        // SAFETY: SERVICE_STATUS_PROCESS is a plain output structure.
        let mut status: SERVICE_STATUS_PROCESS = unsafe { zeroed() };
        let mut required = 0;
        // SAFETY: the live service handle and output allocation have the advertised size.
        ensure!(
            unsafe {
                QueryServiceStatusEx(
                    self.0,
                    SC_STATUS_PROCESS_INFO,
                    (&mut status as *mut SERVICE_STATUS_PROCESS).cast(),
                    size_of::<SERVICE_STATUS_PROCESS>() as u32,
                    &mut required,
                )
            } != 0,
            "Querying service state: {}",
            io::Error::last_os_error()
        );
        Ok(status)
    }

    fn snapshot(&self) -> Result<Snapshot> {
        let mut required = 0;
        // SAFETY: null buffer is the documented size query for QueryServiceConfigW.
        let success = unsafe { QueryServiceConfigW(self.0, null_mut(), 0, &mut required) };
        ensure!(
            success == 0
                && io::Error::last_os_error().raw_os_error()
                    == Some(ERROR_INSUFFICIENT_BUFFER as i32),
            "Sizing service configuration failed"
        );
        ensure!(
            required as usize >= size_of::<QUERY_SERVICE_CONFIGW>() && required <= 65536,
            "Unsupported service configuration size"
        );
        let mut buffer = vec![0usize; (required as usize).div_ceil(size_of::<usize>())];
        // SAFETY: buffer is aligned and holds at least required writable bytes.
        ensure!(
            unsafe {
                QueryServiceConfigW(self.0, buffer.as_mut_ptr().cast(), required, &mut required)
            } != 0,
            "Reading service startup configuration: {}",
            io::Error::last_os_error()
        );
        // SAFETY: successful query initialized QUERY_SERVICE_CONFIGW at this aligned address.
        let config = unsafe { &*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>() };
        ensure!(
            config.dwServiceType & SERVICE_WIN32 != 0 && (2..=4).contains(&config.dwStartType),
            "Only ordinary Win32 services with automatic/manual/disabled startup are supported"
        );
        ensure!(
            config.dwErrorControl != SERVICE_ERROR_CRITICAL,
            "Critical service configuration is unsupported"
        );
        // SAFETY: SERVICE_DELAYED_AUTO_START_INFO is a plain output structure.
        let mut delayed: SERVICE_DELAYED_AUTO_START_INFO = unsafe { zeroed() };
        // SAFETY: the live service handle and delayed-start output have the advertised size.
        ensure!(
            unsafe {
                QueryServiceConfig2W(
                    self.0,
                    SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                    (&mut delayed as *mut SERVICE_DELAYED_AUTO_START_INFO).cast(),
                    size_of::<SERVICE_DELAYED_AUTO_START_INFO>() as u32,
                    &mut required,
                )
            } != 0,
            "Reading service delayed-auto state: {}",
            io::Error::last_os_error()
        );
        ensure!(delayed.fDelayedAutostart == 0, "Delayed automatic-start service is unsupported: recovery snapshots do not capture delayed-auto configuration");
        let state = self.state()?.dwCurrentState;
        ensure!(
            matches!(state, SERVICE_RUNNING | SERVICE_STOPPED),
            "Service is paused or changing state; retry after it settles"
        );
        ensure!(
            !(config.dwStartType == SERVICE_DISABLED && state == SERVICE_RUNNING),
            "Disabled but running services cannot be restored safely; leave this service unchanged"
        );
        Ok(Snapshot::Service {
            startup: config.dwStartType,
            running: state == SERVICE_RUNNING,
        })
    }

    fn set_startup(&self, startup: u32) -> Result<()> {
        // SAFETY: only start type changes; null pointers preserve every unrelated configuration field.
        ensure!(
            unsafe {
                ChangeServiceConfigW(
                    self.0,
                    SERVICE_NO_CHANGE,
                    startup,
                    SERVICE_NO_CHANGE,
                    null(),
                    null(),
                    null_mut(),
                    null(),
                    null(),
                    null(),
                    null(),
                )
            } != 0,
            "Changing service startup: {}",
            io::Error::last_os_error()
        );
        Ok(())
    }

    fn wait(&self, desired: u32) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let status = self.state()?;
            if status.dwCurrentState == desired {
                return Ok(());
            }
            ensure!(
                Instant::now() < deadline,
                "Service did not reach the requested state within 30 seconds"
            );
            if desired == SERVICE_RUNNING && status.dwCurrentState == SERVICE_STOPPED {
                bail!(
                    "Service stopped during startup (Win32 {}, service {})",
                    status.dwWin32ExitCode,
                    status.dwServiceSpecificExitCode
                );
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn set_running(&self, running: bool) -> Result<()> {
        if running {
            // SAFETY: live service handle, zero arguments, and null argument-vector are valid.
            if unsafe { StartServiceW(self.0, 0, null()) } == 0 {
                let error = io::Error::last_os_error();
                ensure!(
                    error.raw_os_error() == Some(ERROR_SERVICE_ALREADY_RUNNING as i32),
                    "Starting service: {error}"
                );
            }
            self.wait(SERVICE_RUNNING)
        } else {
            // SAFETY: SERVICE_STATUS is a plain output structure.
            let mut status: SERVICE_STATUS = unsafe { zeroed() };
            // SAFETY: only this known service receives STOP; dependencies are not traversed.
            if unsafe { ControlService(self.0, SERVICE_CONTROL_STOP, &mut status) } == 0 {
                let error = io::Error::last_os_error();
                ensure!(
                    error.raw_os_error() == Some(ERROR_SERVICE_NOT_ACTIVE as i32),
                    "Stopping service: {error}"
                );
            }
            self.wait(SERVICE_STOPPED)
        }
    }
}

fn required_browser(key: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let key = key.to_ascii_lowercase();
    for (prefix, name, exe, menu) in [
        (
            "software\\policies\\microsoft\\edge",
            "Microsoft Edge",
            "msedge.exe",
            "Microsoft Edge",
        ),
        (
            "software\\policies\\google\\chrome",
            "Google Chrome",
            "chrome.exe",
            "Google Chrome",
        ),
    ] {
        if key == prefix
            || key
                .strip_prefix(prefix)
                .is_some_and(|suffix| suffix.starts_with('\\'))
        {
            return Some((name, exe, menu));
        }
    }
    None
}

fn browser_executable(executable: &str, menu: &str) -> Option<PathBuf> {
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
            let root = RegKey::predef(hive);
            for key in [
                format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{executable}"),
                format!("SOFTWARE\\Clients\\StartMenuInternet\\{menu}\\shell\\open\\command"),
            ] {
                let Ok(key) = root.open_subkey_with_flags(key, KEY_QUERY_VALUE | view) else {
                    continue;
                };
                let Ok(command) = key.get_value::<String, _>("") else {
                    continue;
                };
                let command = command.trim();
                let path = if let Some(quoted) = command.strip_prefix('"') {
                    quoted.split('"').next().unwrap_or("")
                } else if Path::new(command).is_file() {
                    command
                } else {
                    command.split_whitespace().next().unwrap_or("")
                };
                let path = Path::new(path);
                if path.is_absolute()
                    && path.is_file()
                    && path
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case(executable))
                {
                    return Some(path.to_path_buf());
                }
            }
        }
    }
    None
}

fn file_version_major(path: &Path) -> Result<u32> {
    let path = wide(path)?;
    let size = unsafe { GetFileVersionInfoSizeW(path.as_ptr(), null_mut()) };
    ensure!(
        size > 0 && size as usize <= MAX_NATIVE_BUFFER,
        "Executable version resource is missing or too large: {}",
        io::Error::last_os_error()
    );
    let mut data = vec![0u32; (size as usize).div_ceil(size_of::<u32>())];
    ensure!(
        unsafe { GetFileVersionInfoW(path.as_ptr(), 0, size, data.as_mut_ptr().cast()) } != 0,
        "Reading executable version resource: {}",
        io::Error::last_os_error()
    );
    let mut block = null_mut();
    let mut length = 0;
    ensure!(
        unsafe {
            VerQueryValueW(
                data.as_ptr().cast(),
                wide("\\")?.as_ptr(),
                &mut block,
                &mut length,
            )
        } != 0,
        "Executable has no fixed file version"
    );
    let offset = (block as usize).checked_sub(data.as_ptr() as usize);
    ensure!(
        !block.is_null()
            && length as usize >= size_of::<[u32; 13]>()
            && offset
                .and_then(|offset| offset.checked_add(size_of::<[u32; 13]>()))
                .is_some_and(|end| end <= size as usize),
        "Executable fixed file version is outside its resource"
    );
    let info = unsafe { std::ptr::read_unaligned(block.cast::<[u32; 13]>()) };
    ensure!(
        info[0] == 0xfeef04bd,
        "Invalid executable version signature"
    );
    let major = info[2] >> 16;
    ensure!(major > 0, "Executable major version is unknown");
    Ok(major)
}

fn write_service(name: &str, startup: u32, running: bool) -> Result<()> {
    ensure!(
        (2..=4).contains(&startup),
        "Unsupported requested service startup type"
    );
    ensure!(
        !(startup == SERVICE_DISABLED && running),
        "Disabled but running services cannot be restored safely"
    );
    let reader = Service::open(name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)?;
    let Snapshot::Service {
        startup: previous,
        running: was_running,
    } = reader.snapshot()?
    else {
        unreachable!()
    };
    let mut access = SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS;
    if previous != startup {
        access |= SERVICE_CHANGE_CONFIG;
    }
    if running != was_running {
        access |= if running { SERVICE_START } else { SERVICE_STOP };
    }
    let service = Service::open(name, access)?;
    if !running && was_running {
        service.set_running(false)?;
    }
    if previous != startup {
        service.set_startup(startup)?;
    }
    if running && !was_running {
        service.set_running(true)?;
    }
    ensure!(
        service.snapshot()? == Snapshot::Service { startup, running },
        "Service readback differs from the requested startup/running state"
    );
    Ok(())
}
