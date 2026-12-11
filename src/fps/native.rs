use super::{
    check_cancelled,
    lifecycle::{recover_session, CaptureLease, StateOwner},
    metrics::{format_fps, validate_target, Meter},
};
use anyhow::{bail, ensure, Context, Result};
use std::{
    cell::RefCell,
    collections::VecDeque,
    ffi::c_void,
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read},
    mem::{size_of, zeroed},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, POINT, RECT, WPARAM,
    },
    Graphics::Gdi::*,
    System::{
        Diagnostics::{Etw::*, ToolHelp::*},
        JobObjects::*,
        LibraryLoader::GetModuleHandleW,
        Threading::{
            GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const BACKGROUND: u32 = 16 | (17 << 8) | (16 << 16);
const IVORY: u32 = 225 | (222 << 8) | (212 << 16);
const AMBER: u32 = 209 | (169 << 8) | (88 << 16);
const MUTED: u32 = 137 | (141 << 8) | (135 << 16);
const BORDER: u32 = 61 | (64 << 8) | (58 << 16);
const DRAG_FADE: Duration = Duration::from_millis(180);
pub fn prepare() -> Result<()> {
    ensure!(
        cfg!(target_arch = "x86_64"),
        "PresentMon requires Windows x64"
    );
    installed_presentmon(true)?;
    Ok(())
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
}

pub struct Overlay {
    stop: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
    hwnd: Arc<AtomicUsize>,
    worker: Option<JoinHandle<Result<()>>>,
}

impl Overlay {
    pub fn stop(&mut self) -> Result<()> {
        self.stop.store(true, Ordering::Release);
        let hwnd = self.hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            unsafe {
                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
            }
        }
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("FPS overlay thread panicked during cleanup"))??;
        }
        Ok(())
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
            && self
                .worker
                .as_ref()
                .is_some_and(|worker| !worker.is_finished())
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

pub fn start(process_name: &str) -> Result<Overlay> {
    validate_target(process_name)?;
    let pid = target_pid(process_name)?;
    start_for_pid(process_name, pid)
}

pub fn start_for_pid(process_name: &str, pid: u32) -> Result<Overlay> {
    start_for_pid_cancellable(process_name, pid, Arc::new(AtomicBool::new(false)))
}

pub fn start_for_pid_cancellable(
    process_name: &str,
    pid: u32,
    stop: Arc<AtomicBool>,
) -> Result<Overlay> {
    check_cancelled(&stop)?;
    validate_target(process_name)?;
    ensure!(
        pid != 0 && cfg!(target_arch = "x86_64"),
        "PresentMon capture requires Windows x64 and a valid process ID"
    );
    check_cancelled(&stop)?;
    let verified = installed_presentmon(false);
    check_cancelled(&stop)?;
    let (executable, verified_file) = verified?;
    let name = process_name.to_string();
    let running = Arc::new(AtomicBool::new(false));
    let hwnd = Arc::new(AtomicUsize::new(0));
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    let mut overlay = Overlay {
        stop: stop.clone(),
        running: running.clone(),
        hwnd: hwnd.clone(),
        worker: None,
    };
    overlay.worker = Some(
        thread::Builder::new()
            .name("nightowl-fps".into())
            .spawn(move || {
                let result = window_thread(
                    (&name, pid),
                    &executable,
                    verified_file,
                    stop,
                    &running,
                    &hwnd,
                    &ready_tx,
                );
                hwnd.store(0, Ordering::Release);
                running.store(false, Ordering::Release);
                if let Err(error) = &result {
                    let _ = ready_tx.try_send(Err(format!("{error:#}")));
                }
                result
            })
            .context("Starting the FPS overlay thread")?,
    );
    match ready_rx.recv_timeout(Duration::from_secs(12)) {
        Ok(Ok(())) => {
            if let Err(error) = check_cancelled(&overlay.stop) {
                let _ = overlay.stop();
                return Err(error);
            }
            Ok(overlay)
        }
        Ok(Err(error)) => {
            let _ = overlay.stop();
            bail!("{error}")
        }
        Err(error) => {
            let _ = overlay.stop();
            bail!("FPS overlay did not become ready: {error}")
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn target_pid(name: &str) -> Result<u32> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        ensure!(
            snapshot != INVALID_HANDLE_VALUE,
            "Cannot enumerate running games: {}",
            std::io::Error::last_os_error()
        );
        let snapshot = Handle(snapshot);
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut matches = Vec::new();
        let mut next = Process32FirstW(snapshot.0, &mut entry);
        while next != 0 {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase()
                == name.to_lowercase()
            {
                matches.push(entry.th32ProcessID);
            }
            next = Process32NextW(snapshot.0, &mut entry);
        }
        ensure!(
            !matches.is_empty(),
            "{name} is not running. Start the game, then enable the FPS overlay again"
        );
        if matches.len() == 1 {
            return Ok(matches[0]);
        }
        let mut foreground = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut foreground);
        ensure!(matches.contains(&foreground), "Multiple {name} processes are running (PIDs {matches:?}). Keep one game instance open, then enable the overlay again");
        Ok(foreground)
    }
}

fn powershell() -> Result<PathBuf> {
    let mut buffer = [0u16; 32768];
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    ensure!(
        len > 0 && len < buffer.len(),
        "Cannot find the Windows system directory"
    );
    Ok(PathBuf::from(String::from_utf16_lossy(&buffer[..len]))
        .join("WindowsPowerShell/v1.0/powershell.exe"))
}

fn install(directory: &Path, verify_only: bool) -> Result<()> {
    let script = include_str!("../../scripts/Install-PresentMon.ps1");
    let job = cleanup_job()?;
    let mut child = Command::new(powershell()?)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            "& {{\n{script}\n}} -InstallDirectory $env:NIGHTOWL_PRESENTMON_DIR {}",
            if verify_only { "-VerifyOnly" } else { "" }
        ))
        .env("NIGHTOWL_PRESENTMON_DIR", directory)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("Starting the official PresentMon download/verifier using Windows PowerShell")?;
    if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) } == 0 {
        let error = std::io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        bail!("Cannot attach the dependency verifier to its cleanup job: {error}");
    }
    let stderr = child
        .stderr
        .take()
        .context("PresentMon verifier did not provide stderr")?;
    let errors = thread::spawn(move || bounded_tail(stderr));
    let deadline = Instant::now() + Duration::from_secs(40);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            Ok(None) => break Err(anyhow::anyhow!("PresentMon download/verification exceeded 40 seconds; enable it again when the connection is available")),
            Err(error) => break Err(error.into()),
        }
    };
    if status.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let errors = errors.join().unwrap_or_default();
    ensure!(
        status?.success(),
        "PresentMon download/verification failed: {}",
        String::from_utf8_lossy(&errors)
    );
    Ok(())
}

fn installed_presentmon(allow_download: bool) -> Result<(PathBuf, File)> {
    let directory = data_directory()?.join("tools/PresentMon/2.6.1");
    let executable = directory.join("PresentMon-2.6.1-x64.exe");
    if !executable.exists() {
        ensure!(allow_download, "PresentMon is not prepared. Enable FPS capture to download and verify it before starting a game overlay");
        install(&directory, false)?;
    }
    let verified_file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&executable)
        .context("Locking PresentMon against replacement while verifying and capturing")?;
    install(&directory, true)?;
    Ok((executable, verified_file))
}

fn data_directory() -> Result<PathBuf> {
    let root =
        std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is unavailable for this account")?;
    Ok(PathBuf::from(root).join("NightOwl"))
}

fn bounded_tail(mut reader: impl Read) -> Vec<u8> {
    let mut tail = Vec::new();
    let mut buffer = [0; 2048];
    while let Ok(count) = reader.read(&mut buffer) {
        if count == 0 {
            break;
        }
        tail.extend_from_slice(&buffer[..count]);
        if tail.len() > 8192 {
            tail.drain(..tail.len() - 8192);
        }
    }
    tail
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn cleanup_job() -> Result<Handle> {
    unsafe {
        let job = CreateJobObjectW(null(), null());
        ensure!(
            !job.is_null(),
            "Cannot create the PresentMon cleanup job: {}",
            std::io::Error::last_os_error()
        );
        let job = Handle(job);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        ensure!(
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32
            ) != 0,
            "Cannot configure PresentMon cleanup: {}",
            std::io::Error::last_os_error()
        );
        Ok(job)
    }
}

fn open_target(name: &str, pid: u32) -> Result<Handle> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        ensure!(!handle.is_null(), "Cannot access game PID {pid}. It may have exited; if access is denied, run NightOwl as administrator using the same account");
        let handle = Handle(handle);
        let mut path = [0u16; 32768];
        let mut len = path.len() as u32;
        ensure!(
            QueryFullProcessImageNameW(handle.0, 0, path.as_mut_ptr(), &mut len) != 0,
            "Cannot verify executable name for PID {pid}"
        );
        let path = String::from_utf16_lossy(&path[..len as usize]);
        ensure!(
            path.rsplit(['\\', '/'])
                .next()
                .is_some_and(|exe| exe.to_lowercase() == name.to_lowercase()),
            "PID {pid} no longer belongs to {name}"
        );
        let mut code = 0;
        ensure!(
            GetExitCodeProcess(handle.0, &mut code) != 0 && code == 259,
            "Game PID {pid} has exited"
        );
        Ok(handle)
    }
}

struct Feed {
    meter: Meter,
    error: Option<String>,
    eof: bool,
}

struct Capture {
    child: Child,
    job: Handle,
    session: String,
    output: Option<JoinHandle<()>>,
    errors: Option<JoinHandle<Vec<u8>>>,
    feed: Arc<Mutex<Feed>>,
    _verified_file: File,
    target: Handle,
    stopped: bool,
    _lease: CaptureLease,
}

fn trace_control(session: &str, operation: u32) -> u32 {
    unsafe {
        let mut storage = vec![0u64; (size_of::<EVENT_TRACE_PROPERTIES>() + 4096).div_ceil(8)];
        let properties = storage.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES;
        (*properties).Wnode.BufferSize = (storage.len() * 8) as u32;
        (*properties).LoggerNameOffset = size_of::<EVENT_TRACE_PROPERTIES>() as u32;
        (*properties).LogFileNameOffset = (size_of::<EVENT_TRACE_PROPERTIES>() + 2048) as u32;
        ControlTraceW(
            CONTROLTRACE_HANDLE { Value: 0 },
            wide(session).as_ptr(),
            properties,
            operation,
        )
    }
}

impl Capture {
    fn start(
        name: &str,
        pid: u32,
        executable: &Path,
        verified_file: File,
        stop: &AtomicBool,
    ) -> Result<Self> {
        check_cancelled(stop)?;
        let target = open_target(name, pid)?;
        let lease = CaptureLease::acquire(&data_directory()?)?;
        let session = lease.session.clone();
        recover_session(&session, trace_control)?;
        check_cancelled(stop)?;
        let job = cleanup_job()?;
        let child = Command::new(executable)
            .args([
                "--process_id",
                &pid.to_string(),
                "--output_stdout",
                "--v1_metrics",
                "--no_console_stats",
                "--no_track_gpu",
                "--no_track_input",
                "--no_track_display",
                "--session_name",
                &session,
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Starting the verified Intel PresentMon capture")?;
        let feed = Arc::new(Mutex::new(Feed {
            meter: Meter::new(name, pid, Instant::now()),
            error: None,
            eof: false,
        }));
        let mut capture = Self {
            child,
            job,
            session,
            output: None,
            errors: None,
            feed: feed.clone(),
            _verified_file: verified_file,
            target,
            stopped: false,
            _lease: lease,
        };
        ensure!(
            unsafe {
                AssignProcessToJobObject(capture.job.0, capture.child.as_raw_handle() as HANDLE)
            } != 0,
            "Cannot attach PresentMon to its cleanup job: {}",
            std::io::Error::last_os_error()
        );
        let stdout = capture
            .child
            .stdout
            .take()
            .context("PresentMon stdout unavailable")?;
        let stderr = capture
            .child
            .stderr
            .take()
            .context("PresentMon stderr unavailable")?;
        capture.errors = Some(thread::spawn(move || bounded_tail(stderr)));
        capture.output = Some(thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            let mut row = Vec::new();
            loop {
                row.clear();
                match (&mut reader).take(8194).read_until(b'\n', &mut row) {
                    Ok(0) => break,
                    Ok(_) if row.len() > 8192 => {
                        if let Ok(mut feed) = feed.lock() {
                            feed.error = Some("PresentMon emitted an oversized CSV row".into());
                        }
                        break;
                    }
                    Ok(_) => {
                        let Ok(mut feed) = feed.lock() else { break };
                        if let Err(error) = feed
                            .meter
                            .line(&String::from_utf8_lossy(&row), Instant::now())
                        {
                            feed.error = Some(error.to_string());
                            break;
                        }
                    }
                    Err(error) => {
                        if let Ok(mut feed) = feed.lock() {
                            feed.error = Some(format!("Reading PresentMon: {error}"));
                        }
                        break;
                    }
                }
            }
            if let Ok(mut feed) = feed.lock() {
                feed.eof = true;
            }
        }));
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            check_cancelled(stop)?;
            if let Some(status) = capture.child.try_wait()? {
                capture.stop()?;
                let errors = capture
                    .errors
                    .take()
                    .and_then(|t| t.join().ok())
                    .unwrap_or_default();
                bail!("PresentMon exited ({status}): {}. If ETW access is denied, run NightOwl as administrator using the same Windows account", String::from_utf8_lossy(&errors));
            }
            if trace_control(&capture.session, EVENT_TRACE_CONTROL_QUERY) == 0 {
                break;
            }
            ensure!(Instant::now() < deadline, "PresentMon could not initialize its ETW session. Run NightOwl as administrator using the same Windows account and enable the overlay again");
            thread::sleep(Duration::from_millis(50));
        }
        Ok(capture)
    }

    fn stop(&mut self) -> Result<()> {
        if self.stopped {
            return Ok(());
        }
        self.stopped = true;
        trace_control(&self.session, EVENT_TRACE_CONTROL_STOP);
        let deadline = Instant::now() + Duration::from_millis(750);
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(25));
        }
        if self.child.try_wait()?.is_none() {
            self.child.kill().context("Stopping PresentMon")?;
        }
        self.child
            .wait()
            .context("Waiting for PresentMon cleanup")?;
        let trace_result = trace_control(&self.session, EVENT_TRACE_CONTROL_STOP);
        if let Some(output) = self.output.take() {
            let _ = output.join();
        }
        ensure!(
            trace_result == 0 || trace_result == 4201,
            "PresentMon stopped but ETW cleanup failed with Windows error {trace_result}"
        );
        Ok(())
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.stop();
        unsafe {
            TerminateJobObject(self.job.0, 1);
        }
        let _ = self.child.wait();
        trace_control(&self.session, EVENT_TRACE_CONTROL_STOP);
        if let Some(output) = self.output.take() {
            let _ = output.join();
        }
        if let Some(errors) = self.errors.take() {
            let _ = errors.join();
        }
    }
}

struct WindowState {
    capture: Capture,
    stop: Arc<AtomicBool>,
    hwnd: Arc<AtomicUsize>,
    name: String,
    display: Option<f64>,
    history: VecDeque<f64>,
    failure: Option<String>,
    font: HFONT,
    number_font: HFONT,
    brush: HBRUSH,
    icon: HICON,
    dpi: u32,
    dragging: bool,
    released: Option<Instant>,
    system_motion: bool,
}

impl WindowState {
    unsafe fn font(&mut self, hwnd: HWND) -> Result<()> {
        self.dpi = GetDpiForWindow(hwnd).max(96);
        let create = |height, weight| {
            CreateFontW(
                -self.px(height),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                DEFAULT_PITCH as u32,
                wide("Segoe UI").as_ptr(),
            )
        };
        let font = create(11, 400);
        ensure!(!font.is_null(), "Cannot create the FPS overlay font");
        let dc = GetDC(hwnd);
        if dc.is_null() {
            DeleteObject(font);
            bail!("Cannot measure the FPS number font");
        }
        let mut number_font = null_mut();
        for height in (12..=28).rev() {
            let candidate = create(height, 600);
            if candidate.is_null() {
                break;
            }
            let previous = SelectObject(dc, candidate);
            let mut bounds = zeroed();
            let measured = GetTextExtentPoint32W(dc, wide("8888+").as_ptr(), 5, &mut bounds);
            SelectObject(dc, previous);
            if measured != 0 && bounds.cx <= self.px(89) && bounds.cy <= self.px(33) {
                number_font = candidate;
                break;
            }
            DeleteObject(candidate);
            if measured == 0 {
                break;
            }
        }
        ReleaseDC(hwnd, dc);
        if number_font.is_null() {
            DeleteObject(font);
            bail!("Cannot fit the FPS number font in the overlay");
        }
        if !self.font.is_null() {
            DeleteObject(self.font);
        }
        if !self.number_font.is_null() {
            DeleteObject(self.number_font);
        }
        self.font = font;
        self.number_font = number_font;
        Ok(())
    }

    fn px(&self, logical: i32) -> i32 {
        (logical * self.dpi as i32 + 48) / 96
    }

    fn size(&self) -> (i32, i32) {
        (self.px(190), self.px(70))
    }

    unsafe fn round_edges(&self, hwnd: HWND) -> Result<()> {
        let (width, height) = self.size();
        let radius = self.px(18);
        let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        ensure!(!region.is_null(), "Cannot round the FPS overlay edge");
        if SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
            bail!("Cannot apply the FPS overlay edge");
        }
        Ok(())
    }

    fn motion(&self) -> bool {
        self.system_motion
    }

    unsafe fn paint(&self, hwnd: HWND, dc: HDC) {
        let mut rect: RECT = zeroed();
        GetClientRect(hwnd, &mut rect);
        let buffer = CreateCompatibleDC(dc);
        if buffer.is_null() {
            self.draw(dc, &rect);
            return;
        }
        let bitmap = CreateCompatibleBitmap(dc, rect.right, rect.bottom);
        if bitmap.is_null() {
            DeleteDC(buffer);
            self.draw(dc, &rect);
            return;
        }
        let old = SelectObject(buffer, bitmap);
        self.draw(buffer, &rect);
        BitBlt(dc, 0, 0, rect.right, rect.bottom, buffer, 0, 0, SRCCOPY);
        SelectObject(buffer, old);
        DeleteObject(bitmap);
        DeleteDC(buffer);
    }

    unsafe fn draw(&self, dc: HDC, rect: &RECT) {
        FillRect(dc, rect, self.brush);
        let pen = SelectObject(dc, GetStockObject(DC_PEN));
        let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
        SetDCPenColor(
            dc,
            drag_border(
                self.dragging,
                self.released.map(|t| t.elapsed()),
                self.motion(),
            ),
        );
        SetDCBrushColor(dc, BACKGROUND);
        RoundRect(dc, 0, 0, rect.right, rect.bottom, self.px(18), self.px(18));
        DrawIconEx(
            dc,
            self.px(10),
            self.px(5),
            self.icon,
            self.px(14),
            self.px(14),
            0,
            null_mut(),
            DI_NORMAL,
        );
        let font = SelectObject(dc, self.font);
        SetBkMode(dc, TRANSPARENT as i32);
        self.text(dc, [29, 5, 180, 19], &self.name, MUTED);
        SelectObject(dc, self.number_font);
        self.text(dc, [10, 19, 99, 52], &format_fps(self.display), IVORY);
        SelectObject(dc, self.font);
        self.text(dc, [100, 34, 125, 48], "FPS", MUTED);
        let live = self.display.is_some();
        SetDCPenColor(dc, if live { AMBER } else { MUTED });
        SetDCBrushColor(dc, if live { AMBER } else { BACKGROUND });
        Ellipse(dc, self.px(11), self.px(57), self.px(17), self.px(63));
        self.text(
            dc,
            [24, 53, 180, 66],
            if live { "Live" } else { "Waiting for frames" },
            MUTED,
        );
        if self.history.len() >= 2 {
            SetDCPenColor(dc, BORDER);
            MoveToEx(dc, self.px(130), self.px(47), null_mut());
            LineTo(dc, self.px(180), self.px(47));
            let peak = self.history.iter().copied().fold(1.0, f64::max);
            let points: Vec<_> = self
                .history
                .iter()
                .enumerate()
                .map(|(i, fps)| POINT {
                    x: self.px(130) + i as i32 * self.px(50) / (self.history.len() - 1) as i32,
                    y: self.px(45) - (fps / peak * self.px(18) as f64).round() as i32,
                })
                .collect();
            SetDCPenColor(dc, AMBER);
            Polyline(dc, points.as_ptr(), points.len() as i32);
        }
        SelectObject(dc, font);
        SelectObject(dc, brush);
        SelectObject(dc, pen);
    }

    unsafe fn text(&self, dc: HDC, bounds: [i32; 4], text: &str, color: u32) {
        SetTextColor(dc, color);
        let text = wide(text);
        let mut rect = RECT {
            left: self.px(bounds[0]),
            top: self.px(bounds[1]),
            right: self.px(bounds[2]),
            bottom: self.px(bounds[3]),
        };
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as i32 - 1,
            &mut rect,
            DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
    }
}

impl Drop for WindowState {
    fn drop(&mut self) {
        unsafe {
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.number_font.is_null() {
                DeleteObject(self.number_font);
            }
            if !self.brush.is_null() {
                DeleteObject(self.brush);
            }
            if !self.icon.is_null() {
                DestroyIcon(self.icon);
            }
        }
    }
}

fn drag_border(dragging: bool, released: Option<Duration>, motion: bool) -> u32 {
    let remaining = if dragging {
        DRAG_FADE
    } else if motion {
        released.map_or(Duration::ZERO, |elapsed| DRAG_FADE.saturating_sub(elapsed))
    } else {
        Duration::ZERO
    };
    let weight = remaining.as_millis() as u32;
    let duration = DRAG_FADE.as_millis() as u32;
    [0, 8, 16].into_iter().fold(0, |color, shift| {
        let base = (BORDER >> shift) & 255;
        let accent = (AMBER >> shift) & 255;
        color | (((base * (duration - weight) + accent * weight) / duration) << shift)
    })
}

fn clamped_position(rect: &RECT, work: &RECT) -> (i32, i32) {
    (
        rect.left.clamp(
            work.left,
            (work.right - (rect.right - rect.left)).max(work.left),
        ),
        rect.top.clamp(
            work.top,
            (work.bottom - (rect.bottom - rect.top)).max(work.top),
        ),
    )
}

unsafe fn clamp_to_monitor(rect: &mut RECT) {
    let monitor = MonitorFromRect(rect, MONITOR_DEFAULTTONEAREST);
    let mut info: MONITORINFO = zeroed();
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) != 0 {
        let (x, y) = clamped_position(rect, &info.rcWork);
        rect.right += x - rect.left;
        rect.bottom += y - rect.top;
        rect.left = x;
        rect.top = y;
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_NCCREATE {
        let create = &*(l as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
        return 1;
    }
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<WindowState>;
    if pointer.is_null() {
        return DefWindowProcW(hwnd, message, w, l);
    }
    let cell = &*pointer;
    match message {
        WM_NCHITTEST => HTCAPTION as LRESULT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        WM_MOVING => {
            clamp_to_monitor(&mut *(l as *mut RECT));
            1
        }
        WM_ERASEBKGND => 1,
        WM_KEYDOWN if w == 27 => {
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if !dc.is_null() {
                if let Ok(state) = cell.try_borrow() {
                    state.paint(hwnd, dc);
                }
                EndPaint(hwnd, &paint);
            }
            0
        }
        WM_TIMER => {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return 0;
            };
            if w == 2 {
                if !state.motion() || state.released.is_none_or(|t| t.elapsed() >= DRAG_FADE) {
                    state.released = None;
                    KillTimer(hwnd, 2);
                }
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            let mut close = state.stop.load(Ordering::Acquire);
            let feed = state.capture.feed.clone();
            match feed.lock() {
                Ok(mut feed) => {
                    state.display = feed.meter.reading(Instant::now()).map(|(_, fps)| fps);
                    state.history.clone_from(feed.meter.history());
                    if let Some(error) = &feed.error {
                        state.failure = Some(error.clone());
                        close = true;
                    }
                    if feed.eof {
                        state.failure.get_or_insert_with(|| {
                            "PresentMon CSV output closed unexpectedly".into()
                        });
                        close = true;
                    }
                }
                Err(_) => {
                    state.failure = Some("FPS reader failed".into());
                    close = true;
                }
            }
            match state.capture.child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        state.failure = Some(format!("PresentMon exited: {status}. If access is denied, run NightOwl as administrator using the same account"));
                    }
                    close = true;
                }
                Err(error) => {
                    state.failure = Some(error.to_string());
                    close = true;
                }
                _ => {}
            }
            let mut game_status = 0;
            if GetExitCodeProcess(state.capture.target.0, &mut game_status) == 0
                || game_status != 259
            {
                close = true;
            }
            if close {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            } else {
                InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_ENTERSIZEMOVE => {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return 0;
            };
            state.dragging = true;
            state.released = None;
            KillTimer(hwnd, 2);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_EXITSIZEMOVE => {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return 0;
            };
            state.dragging = false;
            state.released = None;
            if state.motion() && SetTimer(hwnd, 2, 16, None) != 0 {
                state.released = Some(Instant::now());
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_SETTINGCHANGE => {
            if let Ok(mut state) = cell.try_borrow_mut() {
                state.system_motion = system_motion();
                if !state.motion() {
                    state.released = None;
                    KillTimer(hwnd, 2);
                }
            }
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_DPICHANGED => {
            let Ok(mut state) = cell.try_borrow_mut() else {
                return 0;
            };
            if let Err(error) = state.font(hwnd) {
                state.failure = Some(error.to_string());
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
                return 0;
            }
            let suggested = &*(l as *const RECT);
            let (width, height) = state.size();
            let mut rect = RECT {
                left: suggested.left,
                top: suggested.top,
                right: suggested.left + width,
                bottom: suggested.top + height,
            };
            clamp_to_monitor(&mut rect);
            drop(state);
            let positioned = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                rect.left,
                rect.top,
                width,
                height,
                SWP_NOACTIVATE,
            );
            if let Ok(mut state) = cell.try_borrow_mut() {
                if let Err(error) = (|| {
                    ensure!(positioned != 0, "Cannot resize the FPS overlay");
                    state.round_edges(hwnd)
                })() {
                    state.failure = Some(error.to_string());
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, 1);
            KillTimer(hwnd, 2);
            PostQuitMessage(0);
            0
        }
        WM_NCDESTROY => {
            if let Ok(state) = cell.try_borrow() {
                state.hwnd.store(0, Ordering::Release);
            }
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DefWindowProcW(hwnd, message, w, l)
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}

struct Window(HWND);
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.0) != 0 {
                DestroyWindow(self.0);
            }
        }
    }
}

struct WindowClass {
    name: Vec<u16>,
    module: HANDLE,
}
impl Drop for WindowClass {
    fn drop(&mut self) {
        unsafe {
            UnregisterClassW(self.name.as_ptr(), self.module);
        }
    }
}

unsafe extern "system" fn find_target_window(hwnd: HWND, parameter: LPARAM) -> i32 {
    let target = &mut *(parameter as *mut (u32, HWND));
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == target.0 && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
        target.1 = hwnd;
        return 0;
    }
    1
}

fn window_thread(
    target: (&str, u32),
    executable: &Path,
    verified_file: File,
    stop: Arc<AtomicBool>,
    running: &AtomicBool,
    hwnd_slot: &Arc<AtomicUsize>,
    ready: &mpsc::SyncSender<std::result::Result<(), String>>,
) -> Result<()> {
    let (name, pid) = target;
    check_cancelled(&stop)?;
    let capture = Capture::start(name, pid, executable, verified_file, &stop)?;
    check_cancelled(&stop)?;
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(null());
        let class = wide(&format!(
            "NightOwlFps-{}-{}",
            std::process::id(),
            capture.child.id()
        ));
        let mut definition: WNDCLASSW = zeroed();
        definition.lpfnWndProc = Some(window_proc);
        definition.hInstance = module;
        definition.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        definition.lpszClassName = class.as_ptr();
        ensure!(
            RegisterClassW(&definition) != 0,
            "Cannot register the FPS overlay window: {}",
            std::io::Error::last_os_error()
        );
        let _class = WindowClass {
            name: class.clone(),
            module,
        };
        let icon = crate::resident::owl_icon()?;
        let state = StateOwner::new(WindowState {
            capture,
            stop: stop.clone(),
            hwnd: hwnd_slot.clone(),
            name: name.into(),
            display: None,
            history: VecDeque::new(),
            failure: None,
            font: null_mut(),
            number_font: null_mut(),
            brush: CreateSolidBrush(BACKGROUND),
            icon,
            dpi: 96,
            dragging: false,
            released: None,
            system_motion: system_motion(),
        });
        ensure!(
            !state.cell().borrow().brush.is_null(),
            "Cannot create the FPS overlay background"
        );
        let mut target = (pid, null_mut());
        EnumWindows(Some(find_target_window), &mut target as *mut _ as LPARAM);
        let monitor = MonitorFromWindow(target.1, MONITOR_DEFAULTTOPRIMARY);
        let mut monitor_info: MONITORINFO = zeroed();
        monitor_info.cbSize = size_of::<MONITORINFO>() as u32;
        ensure!(
            GetMonitorInfoW(monitor, &mut monitor_info) != 0,
            "Cannot locate the game monitor"
        );
        let work = monitor_info.rcWork;
        check_cancelled(&stop)?;
        let handle = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
            class.as_ptr(),
            wide("NightOwl FPS").as_ptr(),
            WS_POPUP,
            work.left,
            work.top,
            190,
            70,
            null_mut(),
            null_mut(),
            module,
            state.pointer() as *const c_void,
        );
        ensure!(
            !handle.is_null(),
            "Cannot create the FPS overlay: {}",
            std::io::Error::last_os_error()
        );
        let window = Window(handle);
        hwnd_slot.store(handle as usize, Ordering::Release);
        ensure!(
            SetLayeredWindowAttributes(handle, 0, 248, LWA_ALPHA) != 0,
            "Cannot set the FPS overlay opacity"
        );
        let (width, height, margin) = {
            let mut state = state.cell().borrow_mut();
            state.font(handle)?;
            let (width, height) = state.size();
            (width, height, (16 * state.dpi / 96) as i32)
        };
        let mut position = RECT {
            left: work.right - width - margin,
            top: work.top + margin,
            right: work.right - margin,
            bottom: work.top + margin + height,
        };
        clamp_to_monitor(&mut position);
        ensure!(
            SetWindowPos(
                handle,
                HWND_TOPMOST,
                position.left,
                position.top,
                width,
                height,
                SWP_NOACTIVATE
            ) != 0,
            "Cannot position the FPS overlay"
        );
        state.cell().borrow().round_edges(handle)?;
        ensure!(
            SetTimer(handle, 1, 250, None) != 0,
            "Cannot start the FPS overlay refresh timer"
        );
        check_cancelled(&stop)?;
        ShowWindow(handle, SW_SHOWNOACTIVATE);
        check_cancelled(&stop)?;
        UpdateWindow(handle);
        running.store(true, Ordering::Release);
        ready
            .send(Ok(()))
            .context("FPS overlay caller disconnected during startup")?;
        let mut message: MSG = zeroed();
        loop {
            let result = GetMessageW(&mut message, null_mut(), 0, 0);
            ensure!(
                result != -1,
                "FPS overlay message loop failed: {}",
                std::io::Error::last_os_error()
            );
            if result == 0 {
                break;
            }
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        drop(window);
        let mut state = state.cell().borrow_mut();
        let failure = state.failure.take();
        state.capture.stop().with_context(|| {
            failure
                .as_deref()
                .unwrap_or("FPS capture cleanup failed")
                .to_string()
        })?;
        if let Some(error) = failure {
            let errors = state
                .capture
                .errors
                .take()
                .and_then(|reader| reader.join().ok())
                .unwrap_or_default();
            bail!(
                "{error}. PresentMon stderr: {}",
                String::from_utf8_lossy(&errors).trim()
            );
        }
    }
    Ok(())
}

unsafe fn system_motion() -> bool {
    let mut enabled: i32 = 0;
    SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        &mut enabled as *mut _ as *mut c_void,
        0,
    ) != 0
        && enabled != 0
}
