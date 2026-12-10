use super::*;
use crate::fps::Overlay;
use anyhow::bail;
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM},
    System::{
        Console::{FreeConsole, GetConsoleWindow, SetConsoleTitleW},
        LibraryLoader::GetModuleHandleW,
        Threading::{
            OpenProcess, QueryFullProcessImageNameW, CREATE_NEW_CONSOLE, CREATE_NEW_PROCESS_GROUP,
            DETACHED_PROCESS, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{
        Shell::{
            Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
        },
        WindowsAndMessaging::*,
    },
};
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE},
    RegKey,
};

const CALLBACK: u32 = WM_APP + 9;
const OPEN: usize = 101;
const PAUSE: usize = 102;
const EXIT: usize = 103;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}
fn class_name() -> Result<Vec<u16>> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    crate::system::data_directory()?.hash(&mut hasher);
    Ok(wide(&format!("NightOwlResident{:x}", hasher.finish())))
}

fn window() -> Result<HWND> {
    Ok(unsafe { FindWindowW(class_name()?.as_ptr(), null()) })
}

pub fn ensure_running() -> Result<()> {
    if !Preferences::load()?.background || !window()?.is_null() {
        return Ok(());
    }
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--background")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .context("Cannot start the tray companion")?;
    let deadline = Instant::now() + Duration::from_secs(4);
    loop {
        if !window()?.is_null() {
            return Ok(());
        }
        if let Some(exit) = child.try_wait()? {
            bail!("Tray companion exited ({exit}): {}", status())
        }
        ensure!(
            Instant::now() < deadline,
            "Tray companion is still starting; check --resident-status"
        );
        std::thread::sleep(Duration::from_millis(40));
    }
}

pub fn stop() -> Result<()> {
    let hwnd = window()?;
    if !hwnd.is_null() {
        ensure!(
            unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) } != 0,
            "Cannot stop the tray companion: {}",
            std::io::Error::last_os_error()
        );
    }
    Ok(())
}

pub fn status() -> String {
    let result = (|| -> Result<String> {
        let running = !window()?.is_null();
        let path = crate::system::data_directory()?.join("resident-status.txt");
        let metadata = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if !running && error.kind() == std::io::ErrorKind::NotFound => {
                return Ok("Tray companion is stopped.".into())
            }
            Err(error) => return Err(error.into()),
        };
        ensure!(metadata.len() <= 8192, "Invalid companion status size");
        let text = fs::read_to_string(path)?;
        Ok(if running || text.starts_with("Tray failed:") {
            text
        } else {
            "Tray companion is stopped.".into()
        })
    })();
    result.unwrap_or_else(|error| format!("Companion status unavailable: {error:#}"))
}

#[derive(Serialize, Deserialize)]
struct ConsoleWindow {
    hwnd: usize,
    owner: u32,
}

pub struct TerminalSession {
    _lock: File,
    path: std::path::PathBuf,
}
impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn focus_console() -> Result<bool> {
    let directory = crate::system::data_directory()?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join("console.lock"))?;
    match lock.try_lock_exclusive() {
        Ok(()) => return Ok(false),
        Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {}
        Err(error) => return Err(error.into()),
    }
    let path = directory.join("console-window.json");
    let record: ConsoleWindow = match File::open(path) {
        Ok(file) => serde_json::from_reader(file.take(1024))?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let hwnd = record.hwnd as HWND;
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut owner);
    }
    ensure!(
        owner == record.owner
            && unsafe { IsWindow(hwnd) } != 0
            && unsafe { IsWindowVisible(hwnd) } != 0,
        "NightOwl is open, but its terminal host window is unavailable. Switch to its terminal tab"
    );
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        if GetForegroundWindow() != hwnd {
            ensure!(
                SetForegroundWindow(hwnd) != 0,
                "Windows declined to focus NightOwl. Switch to its terminal tab"
            );
        }
    }
    Ok(true)
}

pub fn terminal_session() -> Result<Option<TerminalSession>> {
    let directory = crate::system::data_directory()?;
    fs::create_dir_all(&directory)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join("console.lock"))?;
    if file.try_lock_exclusive().is_err() {
        ensure!(
            focus_console()?,
            "A NightOwl console is already open; switch to its terminal window"
        );
        return Ok(None);
    }
    unsafe {
        SetConsoleTitleW(wide("NightOwl").as_ptr());
    }
    let mut hwnd = unsafe { GetConsoleWindow() };
    if hwnd.is_null() || unsafe { IsWindowVisible(hwnd) } == 0 {
        let foreground = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(foreground, &mut pid);
        }
        if process_path(pid).is_some_and(|path| {
            ["windowsterminal.exe", "openconsole.exe", "conhost.exe"]
                .iter()
                .any(|name| normalized(&path).ends_with(name))
        }) {
            hwnd = foreground;
        } else {
            let mut terminal: HWND = std::ptr::null_mut();
            unsafe {
                EnumWindows(Some(find_terminal), &mut terminal as *mut HWND as LPARAM);
            }
            if !terminal.is_null() {
                hwnd = terminal;
            }
        }
    }
    let mut owner = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut owner);
    }
    let path = directory.join("console-window.json");
    write_json(
        &path,
        &ConsoleWindow {
            hwnd: hwnd as usize,
            owner,
        },
    )?;
    Ok(Some(TerminalSession { _lock: file, path }))
}

unsafe extern "system" fn find_terminal(hwnd: HWND, parameter: LPARAM) -> i32 {
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    let mut title = [0_u16; 512];
    let length = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
    if length <= 0 || !String::from_utf16_lossy(&title[..length as usize]).contains("NightOwl") {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if process_path(pid).is_some_and(|path| {
        ["windowsterminal.exe", "openconsole.exe", "conhost.exe"]
            .iter()
            .any(|name| normalized(&path).ends_with(name))
    }) {
        *(parameter as *mut HWND) = hwnd;
        return 0;
    }
    1
}

fn startup_command() -> Result<String> {
    let exe = std::env::current_exe()?;
    let path = exe
        .to_str()
        .context("Startup requires a Unicode executable path")?;
    ensure!(
        !path.contains(['"', '\r', '\n']),
        "Invalid startup executable path"
    );
    Ok(format!("\"{path}\" --background"))
}

pub fn set_autostart(enabled: bool) -> Result<()> {
    let directory = crate::system::data_directory()?;
    fs::create_dir_all(&directory)?;
    let _lock = lock(&directory.join("preferences.lock"))?;
    let mut preferences = Preferences::load()?;
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = root.create_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        KEY_READ | KEY_WRITE,
    )?;
    let before = match key.get_value::<String, _>("NightOwl") {
        Ok(value) => Some(value),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => {
            return Err(error).context("Cannot inspect the existing NightOwl startup value")
        }
    };
    let command = startup_command()?;
    ensure!(
        owns_startup(
            before.as_deref(),
            &command,
            preferences.startup_command.as_deref()
        ),
        "The NightOwl startup value was created or changed elsewhere; it was left untouched"
    );
    let desired = enabled.then_some(command);
    let result = (|| -> Result<()> {
        if let Some(command) = &desired {
            key.set_value("NightOwl", command)?;
        } else if before.is_some() {
            key.delete_value("NightOwl")?;
        }
        let after: Option<String> = match key.get_value("NightOwl") {
            Ok(value) => Some(value),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error).context("Startup verification failed"),
        };
        ensure!(
            after == desired,
            "Startup registration did not read back correctly"
        );
        preferences.autostart = enabled;
        preferences.startup_command = desired.clone();
        if enabled {
            preferences.background = true;
        }
        write_json(&directory.join("preferences.json"), &preferences)
    })();
    if let Err(error) = result {
        let current: Option<String> = match key.get_value("NightOwl") {
            Ok(value) => Some(value),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(read) => {
                bail!("Startup change failed: {error:#}; cannot inspect rollback state: {read}")
            }
        };
        ensure!(current == desired || current == before, "Startup change failed: {error:#}; another program changed startup, so that value was retained");
        let rollback = match before {
            Some(value) => key.set_value("NightOwl", &value),
            None => key.delete_value("NightOwl").or_else(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            }),
        };
        if let Err(rollback) = rollback {
            bail!("Preferences save failed: {error:#}; startup rollback also failed: {rollback}")
        }
        return Err(error);
    }
    drop(_lock);
    if enabled {
        ensure_running()?;
    }
    Ok(())
}

fn process_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buffer = vec![0_u16; 32768];
    let mut length = buffer.len() as u32;
    let success =
        unsafe { QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length) };
    unsafe {
        CloseHandle(handle);
    }
    (success != 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
}

fn bounded_text(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    ensure!(
        file.metadata()?.len() <= 4 * 1024 * 1024,
        "Game manifest exceeds 4 MiB"
    );
    let mut text = String::new();
    file.take(4 * 1024 * 1024 + 1).read_to_string(&mut text)?;
    Ok(text)
}

fn game_roots() -> (Vec<String>, Vec<String>) {
    let mut roots = Vec::new();
    let mut notes = Vec::new();
    for (hive, key, value) in [
        (HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath"),
        (
            HKEY_LOCAL_MACHINE,
            r"Software\WOW6432Node\Valve\Steam",
            "InstallPath",
        ),
    ] {
        match RegKey::predef(hive)
            .open_subkey(key)
            .and_then(|key| key.get_value::<String, _>(value))
        {
            Ok(path) => {
                roots.push(format!("{path}/steamapps/common"));
                let manifest = std::path::PathBuf::from(&path).join("steamapps/libraryfolders.vdf");
                match bounded_text(&manifest) {
                    Ok(text) => roots.extend(steam_paths(&text)),
                    Err(error) => notes.push(format!("Steam libraries unavailable: {error}")),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => notes.push(format!("Steam detection unavailable: {error}")),
        }
    }
    if let Some(program_data) = std::env::var_os("PROGRAMDATA") {
        let path =
            std::path::PathBuf::from(program_data).join("Epic/EpicGamesLauncher/Data/Manifests");
        match fs::read_dir(path) {
            Ok(entries) => {
                for entry in entries.take(512) {
                    let result = (|| -> Result<()> {
                        let path = entry?.path();
                        if path.extension().is_none_or(|ext| ext != "item") {
                            return Ok(());
                        }
                        let value: serde_json::Value = serde_json::from_str(&bounded_text(&path)?)?;
                        if let Some(path) = value.get("InstallLocation").and_then(|v| v.as_str()) {
                            roots.push(path.into());
                        }
                        Ok(())
                    })();
                    if let Err(error) = result {
                        notes.push(format!("Epic manifest unavailable: {error:#}"));
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => notes.push(format!("Epic detection unavailable: {error}")),
        }
    }
    roots.sort_by_key(|path| normalized(path));
    roots.dedup_by(|a, b| normalized(a) == normalized(b));
    (roots, notes)
}

struct State {
    icon: HICON,
    taskbar_created: u32,
    roots: Vec<String>,
    notes: Vec<String>,
    refresh: Instant,
    overlay: Option<(u32, Overlay)>,
    pending: Option<Pending>,
    suppressed: Option<u32>,
    error: Option<String>,
    shutdown_error: Option<String>,
    console: Option<Child>,
    last_status: String,
    heartbeat: Instant,
}

struct Pending {
    pid: u32,
    receiver: Receiver<std::result::Result<Overlay, String>>,
    worker: JoinHandle<()>,
    cancelled: Arc<AtomicBool>,
}

impl State {
    fn stop_capture(&mut self) {
        if let Some(pending) = &self.pending {
            pending.cancelled.store(true, Ordering::Release);
        }
        if let Some((_, mut overlay)) = self.overlay.take() {
            if let Err(error) = overlay.stop() {
                let message = format!("Capture shutdown needs attention: {error:#}");
                self.error = Some(message.clone());
                self.shutdown_error = Some(message);
            }
        }
    }

    fn receive_capture(&mut self, wanted: Option<u32>) {
        let Some(pending) = &self.pending else {
            return;
        };
        let pid = pending.pid;
        let wanted = wanted.filter(|_| !pending.cancelled.load(Ordering::Acquire));
        let completed = match pending.receiver.try_recv() {
            Ok(Ok(mut overlay)) => {
                if wanted == Some(pid) {
                    self.overlay = Some((pid, overlay));
                    self.error = None;
                } else if let Err(error) = overlay.stop() {
                    let message = format!("Cancelled capture cleanup failed: {error:#}");
                    self.error = Some(message.clone());
                    self.shutdown_error = Some(message);
                }
                true
            }
            Ok(Err(error)) => {
                if wanted == Some(pid) {
                    self.error = Some(error);
                    self.suppressed = Some(pid);
                }
                true
            }
            Err(TryRecvError::Disconnected) => {
                if wanted == Some(pid) {
                    self.error = Some("Capture startup worker stopped unexpectedly".into());
                    self.suppressed = Some(pid);
                }
                true
            }
            Err(TryRecvError::Empty) => false,
        };
        if completed {
            if let Some(pending) = self.pending.take() {
                if pending.worker.join().is_err() {
                    let message = "Capture startup worker panicked during cleanup".to_owned();
                    self.error = Some(message.clone());
                    self.shutdown_error = Some(message);
                }
            }
        }
    }

    fn report(&mut self, text: String) {
        if text == self.last_status && self.heartbeat.elapsed() < Duration::from_secs(5) {
            return;
        }
        if let Ok(directory) = crate::system::data_directory() {
            if let Err(error) = fs::write(directory.join("resident-status.txt"), &text) {
                self.error = Some(format!("Cannot save companion status: {error}"));
                return;
            }
        }
        self.last_status = text;
        self.heartbeat = Instant::now();
    }

    fn tick(&mut self, hwnd: HWND) {
        let preferences = match Preferences::load() {
            Ok(preferences) => preferences,
            Err(error) => {
                self.stop_capture();
                self.receive_capture(None);
                self.report(format!("Companion paused: {error:#}"));
                return;
            }
        };
        crate::fps::set_reduced_motion(!preferences.animation);
        if !preferences.background {
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            return;
        }
        if !preferences.automatic_fps {
            self.stop_capture();
            self.receive_capture(None);
            self.suppressed = None;
            self.error = None;
            self.report(
                "Tray running. Automatic FPS is off. Open F in the terminal to enable it.".into(),
            );
            return;
        }
        if self.refresh.elapsed() >= Duration::from_secs(30) {
            (self.roots, self.notes) = game_roots();
            self.refresh = Instant::now();
        }
        let foreground = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(foreground, &mut pid);
        }
        let path = process_path(pid);
        if pid == std::process::id() {
            return;
        }
        if self.suppressed.is_some_and(|suppressed| suppressed != pid) {
            self.suppressed = None;
            self.error = None;
        }
        if let Some(pending) = &self.pending {
            if pending.pid != pid {
                pending.cancelled.store(true, Ordering::Release);
            }
        }
        let target = path
            .as_ref()
            .filter(|path| is_game(path, &preferences, &self.roots));
        if target.is_none() {
            self.stop_capture();
            self.receive_capture(None);
            self.suppressed = None;
            self.error = None;
            self.report(format!("Automatic FPS ready. Waiting for a foreground Steam/Epic game or an added executable.{}", if self.notes.is_empty() { String::new() } else { format!("\n{}", self.notes.join("\n")) }));
            return;
        }
        if let Some((current, overlay)) = &self.overlay {
            if *current != pid {
                self.stop_capture();
            } else if !overlay.is_running() {
                if let Some((_, mut overlay)) = self.overlay.take() {
                    self.error = Some(match overlay.stop() {
                        Ok(()) => "Overlay closed. Switch away and return to retry, or use F3 to turn capture off.".into(),
                        Err(error) => format!("FPS capture ended: {error:#}. Switch away and return to retry."),
                    });
                }
                self.suppressed = Some(pid);
            }
        }
        self.receive_capture(Some(pid));
        let path = target.unwrap();
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
        if self.overlay.is_none() && self.pending.is_none() && self.suppressed != Some(pid) {
            let (sender, receiver) = mpsc::channel();
            let name = name.clone();
            let cancelled = Arc::new(AtomicBool::new(false));
            let signal = cancelled.clone();
            let worker = std::thread::spawn(move || {
                let result = crate::fps::start_for_pid_cancellable(&name, pid, signal.clone())
                    .and_then(|mut overlay| {
                        if signal.load(Ordering::Acquire) {
                            overlay.stop()?;
                            bail!("Capture request cancelled")
                        }
                        Ok(overlay)
                    })
                    .map_err(|error| format!("FPS capture failed: {error:#}"));
                let _ = sender.send(result);
            });
            self.pending = Some(Pending {
                pid,
                receiver,
                worker,
                cancelled,
            });
        }
        let text = if let Some(error) = &self.error {
            error.clone()
        } else if self.overlay.is_some() {
            format!("FPS overlay active: {name} / PID {pid}. Drag to move; Esc closes it. F3 turns automatic capture off.")
        } else {
            format!("Starting capture: {name} / PID {pid}...")
        };
        self.report(text);
    }

    fn open(&mut self) -> Result<()> {
        if focus_console()? {
            return Ok(());
        }
        if let Some(child) = &mut self.console {
            if child.try_wait()?.is_none() {
                bail!("The console is already opening; switch to its terminal window")
            }
        }
        self.console = Some(
            Command::new(std::env::current_exe()?)
                .arg("--terminal")
                .creation_flags(CREATE_NEW_CONSOLE)
                .spawn()
                .context("Cannot open the terminal")?,
        );
        Ok(())
    }
}

fn icon_data(hwnd: HWND, icon: HICON) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = 1;
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = CALLBACK;
    data.hIcon = icon;
    for (slot, c) in data
        .szTip
        .iter_mut()
        .zip("NightOwl | click to open | right-click for controls".encode_utf16())
    {
        *slot = c;
    }
    data
}

fn owl_icon() -> Result<HICON> {
    const OWL: [&str; 16] = [
        "                ",
        " ##          ## ",
        " ###        ### ",
        " #### #### #### ",
        "  ############  ",
        "  ##  ####  ##  ",
        "  ## S####S ##  ",
        "  ############  ",
        "   ####SS####   ",
        "   ####SS####   ",
        "    ########    ",
        "     ######     ",
        "      ####      ",
        "    SSS  SSS    ",
        "     S    S     ",
        "                ",
    ];
    let mut mask = [0xff_u8; 32];
    let mut pixels = [0_u8; 16 * 16 * 4];
    for (y, line) in OWL.iter().enumerate() {
        for (x, glyph) in line.bytes().enumerate() {
            if glyph == b' ' {
                continue;
            }
            mask[y * 2 + x / 8] &= !(0x80 >> (x % 8));
            let offset = (y * 16 + x) * 4;
            pixels[offset..offset + 4].copy_from_slice(if glyph == b'S' {
                &[88, 169, 209, 255]
            } else {
                &[212, 222, 225, 255]
            });
        }
    }
    let icon = unsafe {
        CreateIcon(
            GetModuleHandleW(null()),
            16,
            16,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr(),
        )
    };
    ensure!(!icon.is_null(), "Cannot create the tray owl icon");
    Ok(icon)
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if message == WM_NCDESTROY {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<State>;
    if message == WM_NCCREATE {
        let create = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        return 1;
    }
    if pointer.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let Ok(mut state) = (*pointer).try_borrow_mut() else {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    };
    if message == state.taskbar_created {
        if Shell_NotifyIconW(NIM_ADD, &icon_data(hwnd, state.icon)) == 0 {
            state.error =
                Some("Explorer restarted, but the tray icon could not be restored".into());
        }
        return 0;
    }
    match message {
        WM_TIMER => state.tick(hwnd),
        CALLBACK if lparam as u32 == WM_LBUTTONUP || lparam as u32 == WM_LBUTTONDBLCLK => {
            if let Err(error) = state.open() {
                state.report(format!("Open terminal failed: {error:#}"));
            }
        }
        CALLBACK if lparam as u32 == WM_RBUTTONUP => {
            let menu = CreatePopupMenu();
            if !menu.is_null() {
                AppendMenuW(menu, MF_STRING, OPEN, wide("Open NightOwl").as_ptr());
                AppendMenuW(
                    menu,
                    MF_STRING,
                    PAUSE,
                    wide("Turn off automatic FPS").as_ptr(),
                );
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                AppendMenuW(
                    menu,
                    MF_STRING,
                    EXIT,
                    wide("Exit NightOwl background").as_ptr(),
                );
                let mut position = zeroed();
                GetCursorPos(&mut position);
                SetForegroundWindow(hwnd);
                let selected = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_RIGHTBUTTON,
                    position.x,
                    position.y,
                    0,
                    hwnd,
                    null(),
                ) as usize;
                DestroyMenu(menu);
                PostMessageW(hwnd, WM_NULL, 0, 0);
                match selected {
                    OPEN => {
                        if let Err(error) = state.open() {
                            state.report(format!("Open terminal failed: {error:#}"));
                        }
                    }
                    PAUSE => {
                        state.stop_capture();
                        if let Err(error) = super::set_automatic_fps(false) {
                            state.report(format!("Could not disable automatic capture: {error:#}"));
                        }
                    }
                    EXIT => {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    _ => {}
                }
            }
        }
        WM_CLOSE => {
            KillTimer(hwnd, 1);
            state.stop_capture();
            Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd, state.icon));
            DestroyWindow(hwnd);
        }
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    0
}

pub fn run() -> Result<()> {
    unsafe {
        FreeConsole();
    }
    let directory = crate::system::data_directory()?;
    fs::create_dir_all(&directory)?;
    let _lock = match lock(&directory.join("resident.lock")) {
        Ok(lock) => lock,
        Err(error) => {
            if !window()?.is_null() {
                return Ok(());
            }
            return Err(error);
        }
    };
    if !Preferences::load()?.background {
        return Ok(());
    }
    let class_name = class_name()?;
    let instance = unsafe { GetModuleHandleW(null()) };
    let class = WNDCLASSW {
        lpfnWndProc: Some(procedure),
        hInstance: instance,
        lpszClassName: class_name.as_ptr(),
        ..unsafe { zeroed() }
    };
    ensure!(
        unsafe { RegisterClassW(&class) } != 0,
        "Cannot register the tray companion window"
    );
    let icon = owl_icon()?;
    let (roots, notes) = game_roots();
    let state = Box::new(RefCell::new(State {
        icon,
        taskbar_created: unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) },
        roots,
        notes,
        refresh: Instant::now(),
        overlay: None,
        pending: None,
        suppressed: None,
        error: None,
        shutdown_error: None,
        console: None,
        last_status: String::new(),
        heartbeat: Instant::now(),
    }));
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            wide("NightOwl companion").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            &*state as *const RefCell<State> as _,
        )
    };
    let mut result = (|| -> Result<()> {
        ensure!(!hwnd.is_null(), "Cannot create the tray companion window");
        ensure!(
            unsafe { Shell_NotifyIconW(NIM_ADD, &icon_data(hwnd, icon)) } != 0,
            "Cannot add the owl to the Windows tray"
        );
        ensure!(
            unsafe { SetTimer(hwnd, 1, 1000, None) } != 0,
            "Cannot start the game watcher"
        );
        state
            .borrow_mut()
            .report("Tray running. Checking background preferences...".into());
        let mut message = unsafe { zeroed() };
        loop {
            let result = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
            if result == 0 {
                break;
            }
            ensure!(
                result != -1,
                "Tray message loop failed: {}",
                std::io::Error::last_os_error()
            );
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        Ok(())
    })();
    state.borrow_mut().stop_capture();
    let pending = state.borrow_mut().pending.take();
    if let Some(pending) = pending {
        pending.cancelled.store(true, Ordering::Release);
        if pending.worker.join().is_err() {
            state.borrow_mut().shutdown_error =
                Some("Capture startup worker panicked during exit".into());
        }
        if let Ok(Ok(mut overlay)) = pending.receiver.try_recv() {
            if let Err(error) = overlay.stop() {
                state.borrow_mut().shutdown_error =
                    Some(format!("Capture shutdown failed: {error:#}"));
            }
        }
    }
    if let Some(error) = state.borrow_mut().shutdown_error.take() {
        result = Err(anyhow::anyhow!("{error}"));
    }
    unsafe {
        if !hwnd.is_null() && IsWindow(hwnd) != 0 {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            KillTimer(hwnd, 1);
            Shell_NotifyIconW(NIM_DELETE, &icon_data(hwnd, icon));
            DestroyWindow(hwnd);
        }
        DestroyIcon(icon);
        UnregisterClassW(class_name.as_ptr(), instance);
    }
    if let Err(error) = &result {
        let _ = fs::write(
            directory.join("resident-status.txt"),
            format!("Tray failed: {error:#}"),
        );
    }
    result
}
