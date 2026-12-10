use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, VecDeque};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use anyhow::{anyhow, bail, ensure, Context, Result};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, SetScrollInfo, EM_SETLIMITTEXT, EM_SETSEL, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetFocus, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::engine::Engine;
use crate::model::{Backend, Category, Operation, PlanRow, PlanStatus, Risk, Tweak};
use crate::system::{self, SystemInfo};
use crate::windows::NativeBackend;

const TITLE: u16 = 100;
const CAPTION: u16 = 101;
const MACHINE: u16 = 102;
const CATEGORY_LABEL: u16 = 103;
const CATEGORY: u16 = 104;
const LIST_LABEL: u16 = 105;
const LIST: u16 = 106;
const SELECT: u16 = 107;
const REVIEW: u16 = 108;
const APPLY: u16 = 109;
const DETAIL_LABEL: u16 = 110;
const DETAIL: u16 = 111;
const RESTORE: u16 = 112;
const HARDWARE: u16 = 113;
const TOOLS_LABEL: u16 = 114;
const TOOLS: u16 = 115;
const OPEN_TOOL: u16 = 116;
const PAUSE: u16 = 117;
const EXIT: u16 = 118;
const STATUS: u16 = 119;
const TIMER: usize = 1;
const BACKGROUND: u32 = 0x00101110;
const IVORY: u32 = 0x00d4dee1;
const AMBER: u32 = 0x0058a9d1;

struct ContentLayout {
    width: f64,
    height: f64,
    left: f64,
    controls: [(u16, f64, f64, f64, f64); 20],
}

fn content_layout(width: f64, height: f64) -> ContentLayout {
    let width = width.max(900.0);
    let height = height.max(660.0);
    let left = (width * 0.38).clamp(200.0, 440.0);
    let x = left + 40.0;
    let right = (width - x - 24.0).max(120.0);
    let list_height = (height * 0.24).clamp(96.0, 200.0);
    let row = 126.0 + list_height;
    let detail_top = row + 68.0;
    let detail_height = (height - 166.0 - detail_top).max(32.0);
    let button = (right - 20.0) / 3.0;
    ContentLayout {
        width,
        height,
        left,
        controls: [
            (TITLE, 28.0, 24.0, left - 32.0, 52.0),
            (CAPTION, 28.0, 84.0, left - 32.0, 52.0),
            (MACHINE, 28.0, height - 144.0, left - 32.0, 76.0),
            (PAUSE, 28.0, height - 54.0, 132.0, 34.0),
            (EXIT, 172.0, height - 54.0, 88.0, 34.0),
            (CATEGORY_LABEL, x, 24.0, right, 24.0),
            (CATEGORY, x, 50.0, right, 32.0),
            (LIST_LABEL, x, 88.0, right, 24.0),
            (LIST, x, 116.0, right, list_height),
            (SELECT, x, row, button, 36.0),
            (REVIEW, x + button + 10.0, row, button, 36.0),
            (APPLY, x + 2.0 * (button + 10.0), row, button, 36.0),
            (DETAIL_LABEL, x, row + 44.0, right, 24.0),
            (DETAIL, x, detail_top, right, detail_height),
            (RESTORE, x, height - 150.0, (right - 12.0) * 0.64, 36.0),
            (
                HARDWARE,
                x + (right - 12.0) * 0.64 + 12.0,
                height - 150.0,
                (right - 12.0) * 0.36,
                36.0,
            ),
            (TOOLS_LABEL, x, height - 104.0, right, 24.0),
            (TOOLS, x, height - 78.0, right - 112.0, 32.0),
            (OPEN_TOOL, x + right - 100.0, height - 80.0, 100.0, 34.0),
            (STATUS, x, height - 32.0, right, 24.0),
        ],
    }
}

fn reveal_offset(current: i32, start: f64, length: f64, page: f64) -> i32 {
    if length >= page {
        start.max(0.0).floor() as i32
    } else {
        (current as f64)
            .min(start)
            .max(start + length - page)
            .max(0.0)
            .ceil() as i32
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn same_target(left: &Operation, right: &Operation) -> bool {
    match (left, right) {
        (
            Operation::Registry {
                hive: a,
                key: b,
                name: c,
                ..
            },
            Operation::Registry {
                hive: x,
                key: y,
                name: z,
                ..
            },
        ) => a == x && b.eq_ignore_ascii_case(y) && c.eq_ignore_ascii_case(z),
        (Operation::PowerPlan { .. }, Operation::PowerPlan { .. }) => true,
        (
            Operation::PowerValue {
                subgroup: a,
                setting: b,
                ..
            },
            Operation::PowerValue {
                subgroup: x,
                setting: y,
                ..
            },
        ) => a.eq_ignore_ascii_case(x) && b.eq_ignore_ascii_case(y),
        (Operation::Service { name: a, .. }, Operation::Service { name: b, .. }) => {
            a.eq_ignore_ascii_case(b)
        }
        _ => false,
    }
}

fn toggle_selection(selected: &mut BTreeSet<&'static str>, catalog: &[Tweak], item: &Tweak) {
    if selected.remove(item.id) {
        return;
    }
    for previous in catalog {
        let power_mix = matches!(item.operation, Operation::PowerPlan { .. })
            && matches!(previous.operation, Operation::PowerValue { .. })
            || matches!(item.operation, Operation::PowerValue { .. })
                && matches!(previous.operation, Operation::PowerPlan { .. });
        if power_mix || same_target(&item.operation, &previous.operation) {
            selected.remove(previous.id);
        }
    }
    selected.insert(item.id);
}

enum Job {
    Review(Vec<&'static str>),
    Apply(Vec<PlanRow>),
    Restore,
    OpenTool(usize),
    Stop,
}

enum Reply {
    Review(std::result::Result<Vec<PlanRow>, String>),
    Apply(std::result::Result<usize, String>),
    Restore(std::result::Result<usize, String>),
    OpenTool(std::result::Result<(), String>),
    Panic,
}

struct Worker {
    jobs: Sender<Job>,
    replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn new(engine: Engine<NativeBackend>) -> Result<Self> {
        let (jobs, incoming) = mpsc::channel();
        let (outgoing, replies) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("nightowl-settings".into())
            .spawn(move || {
                while let Ok(job) = incoming.recv() {
                    if matches!(job, Job::Stop) {
                        break;
                    }
                    let reply = catch_unwind(AssertUnwindSafe(|| match job {
                        Job::Review(ids) => {
                            Reply::Review(engine.plan(&ids).map_err(|e| format!("{e:#}")))
                        }
                        Job::Apply(rows) => {
                            Reply::Apply(engine.apply(&rows).map_err(|e| format!("{e:#}")))
                        }
                        Job::Restore => {
                            Reply::Restore(engine.restore().map_err(|e| format!("{e:#}")))
                        }
                        Job::OpenTool(index) => {
                            Reply::OpenTool(system::open_guide(index).map_err(|e| format!("{e:#}")))
                        }
                        Job::Stop => unreachable!(),
                    }));
                    match reply {
                        Ok(reply) => {
                            if outgoing.send(reply).is_err() {
                                break;
                            }
                        }
                        Err(_) => {
                            let _ = outgoing.send(Reply::Panic);
                            break;
                        }
                    }
                }
            })
            .context("Starting the settings worker")?;
        Ok(Self {
            jobs,
            replies,
            thread: Some(thread),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.jobs.send(Job::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

enum Event {
    Command(u16, u16),
    Resize,
    Scroll(i32, i32, i32),
    Wheel(i32, i32),
    Dpi(u32, RECT),
    Tick,
    Close,
}

struct Paint {
    pixels: Vec<u32>,
    bounds: RECT,
}

struct WindowState {
    events: RefCell<VecDeque<Event>>,
    paint: RefCell<Paint>,
    brush: HBRUSH,
    high_contrast: Cell<bool>,
    fatal: Cell<bool>,
    dpi: Cell<u32>,
    scroll: [Cell<i32>; 2],
    wheel: [Cell<i32>; 2],
    focus: Cell<HWND>,
    work: RECT,
}

struct Window {
    hwnd: HWND,
    class: Vec<u16>,
    instance: *mut c_void,
    font: HFONT,
    title_font: HFONT,
    state: Box<WindowState>,
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if !self.hwnd.is_null() && IsWindow(self.hwnd) != 0 {
                KillTimer(self.hwnd, TIMER);
                DestroyWindow(self.hwnd);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.title_font.is_null() {
                DeleteObject(self.title_font);
            }
            UnregisterClassW(self.class.as_ptr(), self.instance);
            DeleteObject(self.state.brush);
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let result = catch_unwind(AssertUnwindSafe(|| dispatch(hwnd, message, w, l)));
    match result {
        Ok(result) => result,
        Err(_) => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
            if !state.is_null() {
                (*state).fatal.set(true);
            }
            if message == WM_NCCREATE || message == WM_CLOSE {
                0
            } else {
                DefWindowProcW(hwnd, message, w, l)
            }
        }
    }
}

unsafe fn paint_frame(dc: HDC, clip: &RECT, state: &WindowState) {
    if dc.is_null() {
        state.fatal.set(true);
        return;
    }
    FillRect(dc, clip, state.brush);
    let frame = state.paint.borrow();
    if frame.pixels.len() != crate::owl::WIDTH * crate::owl::HEIGHT {
        state.fatal.set(true);
        return;
    }
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: crate::owl::WIDTH as i32,
            biHeight: -(crate::owl::HEIGHT as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..zeroed()
        },
        ..zeroed()
    };
    let bounds = frame.bounds;
    if bounds.right <= bounds.left || bounds.bottom <= bounds.top {
        return;
    }
    if bounds.right <= clip.left
        || bounds.left >= clip.right
        || bounds.bottom <= clip.top
        || bounds.top >= clip.bottom
    {
        return;
    }
    let saved = SaveDC(dc);
    if saved == 0 {
        state.fatal.set(true);
        return;
    }
    let clipped = IntersectClipRect(dc, clip.left, clip.top, clip.right, clip.bottom);
    if clipped <= 1 {
        if clipped == 0 {
            state.fatal.set(true);
        }
        if RestoreDC(dc, saved) == 0 {
            state.fatal.set(true);
        }
        return;
    }
    SetStretchBltMode(dc, COLORONCOLOR);
    let drawn = StretchDIBits(
        dc,
        bounds.left,
        bounds.top,
        bounds.right - bounds.left,
        bounds.bottom - bounds.top,
        0,
        0,
        crate::owl::WIDTH as i32,
        crate::owl::HEIGHT as i32,
        frame.pixels.as_ptr().cast(),
        &info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    if drawn <= 0 {
        state.fatal.set(true);
    }
    if RestoreDC(dc, saved) == 0 {
        state.fatal.set(true);
    }
}

unsafe fn dispatch(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_NCCREATE {
        let create = &*(l as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, create.lpCreateParams as isize);
    }
    let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const WindowState;
    if pointer.is_null() {
        return DefWindowProcW(hwnd, message, w, l);
    }
    let state = &*pointer;
    let event = match message {
        WM_COMMAND => Some(Event::Command(
            (w & 0xffff) as u16,
            ((w >> 16) & 0xffff) as u16,
        )),
        WM_SIZE => Some(Event::Resize),
        WM_VSCROLL | WM_HSCROLL if l == 0 => {
            let bar = if message == WM_VSCROLL {
                SB_VERT
            } else {
                SB_HORZ
            };
            let command = (w & 0xffff) as i32;
            let mut info: SCROLLINFO = zeroed();
            info.cbSize = size_of::<SCROLLINFO>() as u32;
            info.fMask = SIF_TRACKPOS;
            if matches!(command, SB_THUMBTRACK | SB_THUMBPOSITION)
                && GetScrollInfo(hwnd, bar, &mut info) == 0
            {
                state.fatal.set(true);
            }
            Some(Event::Scroll(bar, command, info.nTrackPos))
        }
        WM_MOUSEWHEEL => Some(Event::Wheel(SB_VERT, -((w >> 16) as u16 as i16 as i32))),
        WM_MOUSEHWHEEL => Some(Event::Wheel(SB_HORZ, (w >> 16) as u16 as i16 as i32)),
        WM_DPICHANGED => Some(Event::Dpi((w & 0xffff) as u32, *(l as *const RECT))),
        WM_TIMER if w == TIMER => Some(Event::Tick),
        WM_CLOSE => Some(Event::Close),
        WM_SETTINGCHANGE => {
            let mut contrast: HIGHCONTRASTW = zeroed();
            contrast.cbSize = size_of::<HIGHCONTRASTW>() as u32;
            if SystemParametersInfoW(
                SPI_GETHIGHCONTRAST,
                contrast.cbSize,
                (&mut contrast as *mut HIGHCONTRASTW).cast(),
                0,
            ) != 0
            {
                state
                    .high_contrast
                    .set(contrast.dwFlags & HCF_HIGHCONTRASTON != 0);
                InvalidateRect(hwnd, null(), 1);
            }
            return DefWindowProcW(hwnd, message, w, l);
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            let mut paint: PAINTSTRUCT = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            paint_frame(dc, &paint.rcPaint, state);
            EndPaint(hwnd, &paint);
            return 0;
        }
        WM_PRINTCLIENT => {
            let mut client: RECT = zeroed();
            if GetClientRect(hwnd, &mut client) != 0 {
                paint_frame(w as HDC, &client, state);
            } else {
                state.fatal.set(true);
            }
            return 0;
        }
        WM_CTLCOLORSTATIC => {
            let id = GetDlgCtrlID(l as HWND) as u16;
            if id != DETAIL {
                if state.high_contrast.get() {
                    SetTextColor(w as HDC, GetSysColor(COLOR_WINDOWTEXT));
                    SetBkColor(w as HDC, GetSysColor(COLOR_WINDOW));
                    return GetSysColorBrush(COLOR_WINDOW) as LRESULT;
                }
                SetTextColor(
                    w as HDC,
                    if id == TITLE || id == STATUS {
                        AMBER
                    } else {
                        IVORY
                    },
                );
                SetBkColor(w as HDC, BACKGROUND);
                return state.brush as LRESULT;
            }
            return DefWindowProcW(hwnd, message, w, l);
        }
        WM_GETMINMAXINFO => {
            let size = &mut *(l as *mut MINMAXINFO);
            let scale = state.dpi.get() as f64 / 96.0;
            size.ptMinTrackSize.x =
                ((900.0 * scale) as i32).min(state.work.right - state.work.left);
            size.ptMinTrackSize.y =
                ((660.0 * scale) as i32).min(state.work.bottom - state.work.top);
            return 0;
        }
        WM_NCDESTROY => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            return DefWindowProcW(hwnd, message, w, l);
        }
        _ => return DefWindowProcW(hwnd, message, w, l),
    };
    if let Some(event) = event {
        let mut events = state.events.borrow_mut();
        if !matches!(event, Event::Tick) || !events.iter().any(|item| matches!(item, Event::Tick)) {
            events.push_back(event);
        }
    }
    0
}

impl Window {
    fn new() -> Result<Self> {
        unsafe {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let instance = GetModuleHandleW(null());
            ensure!(
                !instance.is_null(),
                "Resolving the application instance: {}",
                std::io::Error::last_os_error()
            );
            let controls = INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_STANDARD_CLASSES,
            };
            ensure!(
                InitCommonControlsEx(&controls) != 0,
                "Initializing native Windows controls"
            );
            let mut work: RECT = zeroed();
            ensure!(
                SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0,
                "Reading the desktop work area: {}",
                std::io::Error::last_os_error()
            );
            let brush = CreateSolidBrush(BACKGROUND);
            ensure!(!brush.is_null(), "Creating the window background");
            let dpi = GetDpiForSystem().max(96);
            let class = wide(&format!("NightOwl.PixelArt.{}", std::process::id()));
            let mut window = Self {
                hwnd: null_mut(),
                class,
                instance,
                font: null_mut(),
                title_font: null_mut(),
                state: Box::new(WindowState {
                    events: RefCell::new(VecDeque::new()),
                    paint: RefCell::new(Paint {
                        pixels: crate::owl::render(0.0),
                        bounds: RECT {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        },
                    }),
                    brush,
                    high_contrast: Cell::new(false),
                    fatal: Cell::new(false),
                    dpi: Cell::new(dpi),
                    scroll: [Cell::new(0), Cell::new(0)],
                    wheel: [Cell::new(0), Cell::new(0)],
                    focus: Cell::new(null_mut()),
                    work,
                }),
            };
            let definition = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                lpszClassName: window.class.as_ptr(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..zeroed()
            };
            ensure!(
                RegisterClassW(&definition) != 0,
                "Registering the window class: {}",
                std::io::Error::last_os_error()
            );
            let scale = dpi as f64 / 96.0;
            let width = ((1180.0 * scale) as i32).min(work.right - work.left);
            let height = ((800.0 * scale) as i32).min(work.bottom - work.top);
            window.hwnd = CreateWindowExW(
                WS_EX_CONTROLPARENT,
                window.class.as_ptr(),
                wide("NightOwl").as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN | WS_VSCROLL | WS_HSCROLL,
                work.left + (work.right - work.left - width) / 2,
                work.top + (work.bottom - work.top - height) / 2,
                width,
                height,
                null_mut(),
                null_mut(),
                instance,
                (&*window.state as *const WindowState).cast(),
            );
            ensure!(
                !window.hwnd.is_null(),
                "Creating the NightOwl window: {}",
                std::io::Error::last_os_error()
            );
            window.state.dpi.set(GetDpiForWindow(window.hwnd).max(96));
            dispatch(window.hwnd, WM_SETTINGCHANGE, 0, 0);
            window.create_controls()?;
            window.set_fonts()?;
            ensure!(
                SetTimer(window.hwnd, TIMER, 100, None) != 0,
                "Starting the interface timer"
            );
            Ok(window)
        }
    }

    unsafe fn control(
        &self,
        class: &str,
        text: &str,
        id: u16,
        style: u32,
        edge: bool,
    ) -> Result<()> {
        let hwnd = CreateWindowExW(
            if edge { WS_EX_CLIENTEDGE } else { 0 },
            wide(class).as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            self.hwnd,
            id as usize as HMENU,
            self.instance,
            null(),
        );
        ensure!(
            !hwnd.is_null(),
            "Creating control {id}: {}",
            std::io::Error::last_os_error()
        );
        Ok(())
    }

    fn create_controls(&self) -> Result<()> {
        unsafe {
            for (id, text) in [
                (TITLE, "NightOwl"),
                (
                    CAPTION,
                    "Windows tuning, on your terms.\r\nReview first. Keep the originals.",
                ),
                (MACHINE, "Reading installed hardware..."),
                (CATEGORY_LABEL, "&Category"),
            ] {
                self.control("STATIC", text, id, 0, false)?;
            }
            self.control(
                "COMBOBOX",
                "",
                CATEGORY,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                false,
            )?;
            self.control(
                "STATIC",
                "Twea&ks - select a row, then choose Select / unselect",
                LIST_LABEL,
                0,
                false,
            )?;
            self.control(
                "LISTBOX",
                "",
                LIST,
                WS_TABSTOP | WS_VSCROLL | WS_HSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
                true,
            )?;
            for (id, text) in [
                (SELECT, "&Select / unselect"),
                (REVIEW, "&Review 0"),
                (APPLY, "&Apply reviewed"),
            ] {
                self.control("BUTTON", text, id, WS_TABSTOP | BS_PUSHBUTTON as u32, false)?;
            }
            self.control(
                "STATIC",
                "&Details and results (select text to copy)",
                DETAIL_LABEL,
                0,
                false,
            )?;
            self.control(
                "EDIT",
                "",
                DETAIL,
                WS_TABSTOP
                    | WS_VSCROLL
                    | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL | ES_NOHIDESEL) as u32,
                true,
            )?;
            for (id, text) in [
                (RESTORE, "Restore saved originals"),
                (HARDWARE, "&Hardware"),
            ] {
                self.control("BUTTON", text, id, WS_TABSTOP | BS_PUSHBUTTON as u32, false)?;
            }
            self.control("STATIC", "&Windows tools", TOOLS_LABEL, 0, false)?;
            self.control(
                "COMBOBOX",
                "",
                TOOLS,
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                false,
            )?;
            for (id, text) in [
                (OPEN_TOOL, "&Open tool"),
                (PAUSE, "&Pause owl"),
                (EXIT, "E&xit"),
            ] {
                self.control("BUTTON", text, id, WS_TABSTOP | BS_PUSHBUTTON as u32, false)?;
            }
            self.control(
                "STATIC",
                "Nothing changes when you open NightOwl.",
                STATUS,
                0,
                false,
            )?;
            SendMessageW(self.child(DETAIL), EM_SETLIMITTEXT, 2 * 1024 * 1024, 0);
            for category in Category::ALL {
                self.add(CATEGORY, CB_ADDSTRING, category.label())?;
            }
            for (name, _) in system::GUIDES {
                self.add(TOOLS, CB_ADDSTRING, name)?;
            }
            self.send(CATEGORY, CB_SETCURSEL, 0, 0);
            self.send(TOOLS, CB_SETCURSEL, 0, 0);
        }
        Ok(())
    }

    fn child(&self, id: u16) -> HWND {
        unsafe { GetDlgItem(self.hwnd, id as i32) }
    }

    fn send(&self, id: u16, message: u32, w: usize, l: isize) -> isize {
        unsafe { SendMessageW(self.child(id), message, w, l) }
    }

    fn text(&self, id: u16, text: &str) -> Result<()> {
        ensure!(
            unsafe { SetWindowTextW(self.child(id), wide(text).as_ptr()) } != 0,
            "Updating control {id}: {}",
            std::io::Error::last_os_error()
        );
        Ok(())
    }

    fn add(&self, id: u16, message: u32, text: &str) -> Result<()> {
        let result = self.send(id, message, 0, wide(text).as_ptr() as isize);
        ensure!(
            result >= 0,
            "The native catalog control could not add an item ({result})"
        );
        Ok(())
    }

    fn enable(&self, id: u16, enabled: bool) {
        unsafe {
            EnableWindow(self.child(id), enabled as i32);
        }
    }

    fn detail(&self, text: &str) -> Result<()> {
        let text = text.replace('\r', "").replace('\n', "\r\n");
        self.text(DETAIL, &text)?;
        self.send(DETAIL, EM_SETSEL, 0, 0);
        Ok(())
    }

    fn set_fonts(&mut self) -> Result<()> {
        unsafe {
            let scale = self.state.dpi.get() as f64 / 96.0;
            let make = |height, weight| {
                CreateFontW(
                    -((height as f64 * scale).round() as i32),
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_DEFAULT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    CLEARTYPE_QUALITY as u32,
                    DEFAULT_PITCH as u32,
                    wide("Segoe UI").as_ptr(),
                )
            };
            let font = make(16, FW_NORMAL as i32);
            let title = make(38, FW_SEMIBOLD as i32);
            if font.is_null() || title.is_null() {
                if !font.is_null() {
                    DeleteObject(font);
                }
                if !title.is_null() {
                    DeleteObject(title);
                }
                bail!(
                    "Creating readable interface fonts: {}",
                    std::io::Error::last_os_error()
                );
            }
            for id in TITLE..=STATUS {
                self.send(
                    id,
                    WM_SETFONT,
                    if id == TITLE { title } else { font } as usize,
                    1,
                );
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            if !self.title_font.is_null() {
                DeleteObject(self.title_font);
            }
            self.font = font;
            self.title_font = title;
        }
        Ok(())
    }

    fn layout(&self) -> Result<()> {
        unsafe {
            let mut rect: RECT = zeroed();
            ensure!(
                GetClientRect(self.hwnd, &mut rect) != 0,
                "Reading the window size"
            );
            if rect.right == 0 || rect.bottom == 0 {
                return Ok(());
            }
            let s = self.state.dpi.get() as f64 / 96.0;
            let width = (rect.right as f64 / s).floor().max(1.0);
            let height = (rect.bottom as f64 / s).floor().max(1.0);
            let layout = content_layout(width, height);
            for (bar, extent, page) in [
                (SB_HORZ, layout.width, width),
                (SB_VERT, layout.height, height),
            ] {
                let info = SCROLLINFO {
                    cbSize: size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
                    nMin: 0,
                    nMax: extent.ceil() as i32 - 1,
                    nPage: page as u32,
                    nPos: self.state.scroll[bar as usize].get(),
                    nTrackPos: 0,
                };
                self.state.scroll[bar as usize].set(SetScrollInfo(self.hwnd, bar, &info, 1));
            }
            let offset_x = self.state.scroll[SB_HORZ as usize].get() as f64;
            let offset_y = self.state.scroll[SB_VERT as usize].get() as f64;
            for (id, px, py, w, h) in layout.controls {
                let h = match id {
                    CATEGORY => 260.0,
                    TOOLS => 280.0,
                    _ => h,
                };
                ensure!(
                    MoveWindow(
                        self.child(id),
                        ((px - offset_x) * s).round() as i32,
                        ((py - offset_y) * s).round() as i32,
                        (w * s).round() as i32,
                        (h * s).round() as i32,
                        1
                    ) != 0,
                    "Laying out control {id}"
                );
            }
            self.send(LIST, LB_SETHORIZONTALEXTENT, (900.0 * s) as usize, 0);
            let available_w = (layout.left - 32.0) * s;
            let available_h = (layout.height - 294.0).max(1.0) * s;
            let factor = (available_w / crate::owl::WIDTH as f64)
                .min(available_h / crate::owl::HEIGHT as f64)
                .max(0.01);
            let factor = if factor >= 1.0 {
                factor.floor()
            } else {
                factor
            };
            let owl_w = (crate::owl::WIDTH as f64 * factor) as i32;
            let owl_h = (crate::owl::HEIGHT as f64 * factor) as i32;
            let left_px = ((28.0 - offset_x) * s).round() as i32 + (available_w as i32 - owl_w) / 2;
            let top_px = ((142.0 - offset_y) * s).round() as i32 + (available_h as i32 - owl_h) / 2;
            self.state.paint.borrow_mut().bounds = RECT {
                left: left_px,
                top: top_px,
                right: left_px + owl_w,
                bottom: top_px + owl_h,
            };
            InvalidateRect(self.hwnd, null(), 0);
        }
        Ok(())
    }

    fn scroll(&self, bar: i32, command: i32, track: i32) -> Result<()> {
        let mut info: SCROLLINFO = unsafe { zeroed() };
        info.cbSize = size_of::<SCROLLINFO>() as u32;
        info.fMask = SIF_ALL;
        ensure!(
            unsafe { GetScrollInfo(self.hwnd, bar, &mut info) } != 0,
            "Reading the native window scroll position"
        );
        let position = match command {
            SB_LINEUP => info.nPos - 32,
            SB_LINEDOWN => info.nPos + 32,
            SB_PAGEUP => info.nPos - info.nPage as i32,
            SB_PAGEDOWN => info.nPos + info.nPage as i32,
            SB_THUMBTRACK | SB_THUMBPOSITION => track,
            SB_TOP => info.nMin,
            SB_BOTTOM => info.nMax,
            _ => return Ok(()),
        };
        self.state.scroll[bar as usize].set(position);
        self.layout()
    }

    fn wheel(&self, bar: i32, delta: i32) -> Result<()> {
        let remainder = &self.state.wheel[bar as usize];
        let delta = remainder.get() + delta;
        remainder.set(delta % WHEEL_DELTA as i32);
        let steps = delta / WHEEL_DELTA as i32;
        if steps != 0 {
            let position = &self.state.scroll[bar as usize];
            position.set(position.get() + steps * 48);
            self.layout()?;
        }
        Ok(())
    }

    fn reveal_focus(&self) -> Result<()> {
        unsafe {
            let focus = GetFocus();
            if self.state.focus.replace(focus) == focus || IsChild(self.hwnd, focus) == 0 {
                return Ok(());
            }
            let mut client: RECT = zeroed();
            let mut bounds: RECT = zeroed();
            ensure!(
                GetClientRect(self.hwnd, &mut client) != 0
                    && GetWindowRect(focus, &mut bounds) != 0,
                "Reading the focused control bounds"
            );
            MapWindowPoints(null_mut(), self.hwnd, (&mut bounds as *mut RECT).cast(), 2);
            let scale = self.state.dpi.get() as f64 / 96.0;
            let mut changed = false;
            for (bar, start, end, page) in [
                (SB_HORZ, bounds.left, bounds.right, client.right),
                (SB_VERT, bounds.top, bounds.bottom, client.bottom),
            ] {
                let current = self.state.scroll[bar as usize].get();
                let next = reveal_offset(
                    current,
                    start as f64 / scale + current as f64,
                    (end - start) as f64 / scale,
                    page as f64 / scale,
                );
                if next != current {
                    self.state.scroll[bar as usize].set(next);
                    changed = true;
                }
            }
            if changed {
                self.layout()?;
            }
        }
        Ok(())
    }

    fn confirm(&self, title: &str, message: &str) -> bool {
        unsafe {
            MessageBoxW(
                self.hwnd,
                wide(message).as_ptr(),
                wide(title).as_ptr(),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            ) == IDYES
        }
    }
}

#[derive(PartialEq, Eq)]
enum Page {
    Browse,
    Review,
    Hardware,
    Tool,
    Message,
}

struct App {
    catalog: Vec<Tweak>,
    selected: BTreeSet<&'static str>,
    visible: Vec<usize>,
    plan: Option<Vec<PlanRow>>,
    page: Page,
    info: SystemInfo,
    hardware: Option<Receiver<SystemInfo>>,
    worker: Option<Worker>,
    busy: bool,
    failed: bool,
    demo: bool,
    paused: bool,
    time: f64,
    last: Instant,
    notice: String,
}

impl App {
    fn update_buttons(&self, window: &Window) -> Result<()> {
        let idle = !self.busy && !self.failed;
        for id in [CATEGORY, LIST, SELECT, REVIEW, RESTORE, TOOLS, OPEN_TOOL] {
            window.enable(id, idle);
        }
        window.enable(SELECT, idle && !self.visible.is_empty());
        window.enable(REVIEW, idle && !self.selected.is_empty());
        window.enable(RESTORE, idle && !self.demo);
        window.enable(OPEN_TOOL, idle && !self.demo);
        window.enable(EXIT, !self.busy);
        window.enable(
            APPLY,
            idle && !self.demo
                && self.page == Page::Review
                && self
                    .plan
                    .as_ref()
                    .is_some_and(|rows| rows.iter().any(|r| r.status == PlanStatus::Change)),
        );
        window.text(REVIEW, &format!("&Review {}", self.selected.len()))?;
        window.text(
            PAUSE,
            if self.paused {
                "&Resume owl"
            } else {
                "&Pause owl"
            },
        )?;
        window.text(STATUS, &self.notice)
    }

    fn list(&mut self, window: &Window, keep: usize) -> Result<()> {
        let category = window.send(CATEGORY, CB_GETCURSEL, 0, 0).max(0) as usize;
        let category = Category::ALL
            .get(category)
            .copied()
            .unwrap_or(Category::Gaming);
        self.visible = self
            .catalog
            .iter()
            .enumerate()
            .filter_map(|(i, tweak)| (tweak.category == category).then_some(i))
            .collect();
        window.send(LIST, LB_RESETCONTENT, 0, 0);
        for &index in &self.visible {
            let tweak = &self.catalog[index];
            let mark = if self.selected.contains(tweak.id) {
                "[x]"
            } else {
                "[ ]"
            };
            window.add(
                LIST,
                LB_ADDSTRING,
                &format!(
                    "{mark} {}{}",
                    tweak.name,
                    if tweak.admin { " (admin)" } else { "" }
                ),
            )?;
        }
        if !self.visible.is_empty() {
            window.send(LIST, LB_SETCURSEL, keep.min(self.visible.len() - 1), 0);
        }
        self.browse(window)
    }

    fn browse(&mut self, window: &Window) -> Result<()> {
        self.page = Page::Browse;
        let position = window.send(LIST, LB_GETCURSEL, 0, 0);
        let text = if position >= 0 {
            self.visible.get(position as usize).map(|&i| tweak_details(&self.catalog[i]))
        } else { None }.unwrap_or_else(|| "No reversible settings in this category.\n\nUse Windows tools below for Disk Cleanup and Optimize Drives. Windows identifies SSDs and chooses the appropriate maintenance.\n\nNo generic tweak adds VRAM or guarantees more FPS.".into());
        window.detail(&text)?;
        self.update_buttons(window)
    }

    fn message(&mut self, window: &Window, text: &str) -> Result<()> {
        self.page = Page::Message;
        window.detail(text)?;
        self.update_buttons(window)
    }

    fn start(&mut self, window: &Window, job: Job, notice: &str) -> Result<()> {
        if self.busy || self.failed {
            return Ok(());
        }
        let Some(worker) = &self.worker else {
            return self.message(window, "Interface preview: no Windows settings are read or changed, and no Windows tools are opened.");
        };
        if worker.jobs.send(job).is_err() {
            self.failed = true;
            self.plan = None;
            self.notice =
                "Settings worker unavailable. Reopen NightOwl to recover saved originals.".into();
            return self.message(window, &self.notice.clone());
        }
        self.busy = true;
        self.page = Page::Message;
        self.notice = notice.into();
        window.detail(notice)?;
        self.update_buttons(window)
    }

    fn command(&mut self, window: &Window, id: u16, code: u16) -> Result<bool> {
        if id == PAUSE && code == BN_CLICKED as u16 {
            self.paused = !self.paused;
            self.last = Instant::now();
            self.update_buttons(window)?;
            return Ok(false);
        }
        if id == HARDWARE && code == BN_CLICKED as u16 {
            self.page = Page::Hardware;
            window.detail(&hardware_details(&self.info))?;
            self.update_buttons(window)?;
            return Ok(false);
        }
        if id == EXIT && code == BN_CLICKED as u16 {
            return Ok(!self.busy);
        }
        if self.busy || self.failed {
            return Ok(false);
        }
        match (id, code as u32) {
            (CATEGORY, CBN_SELCHANGE) => self.list(window, 0)?,
            (LIST, LBN_SELCHANGE) => self.browse(window)?,
            (SELECT, BN_CLICKED) => {
                let position = window.send(LIST, LB_GETCURSEL, 0, 0);
                if let Some(&index) = self.visible.get(position as usize) {
                    toggle_selection(&mut self.selected, &self.catalog, &self.catalog[index]);
                    self.plan = None;
                    self.notice = "Selection updated. Review before applying; alternatives replace each other.".into();
                    self.list(window, position as usize)?;
                }
            }
            (REVIEW, BN_CLICKED) if !self.selected.is_empty() => {
                self.plan = None;
                self.start(window, Job::Review(self.selected.iter().copied().collect()), "Reading selected settings for review. No Windows changes are being made...")?;
            }
            (APPLY, BN_CLICKED) if self.page == Page::Review && !self.demo => {
                if let Some(rows) = self.plan.take() {
                    let count = rows.iter().filter(|row| row.status == PlanStatus::Change).count();
                    let advanced = rows.iter().any(|row| row.status == PlanStatus::Change && row.tweak.risk == Risk::Advanced);
                    if count > 0 {
                        let message = format!("Apply {count} reviewed changes?\n\n{}NightOwl saves exact originals before writing and verifies each setting.\n\nRestart requirements and trade-offs are in the review. The window stays open until the operation finishes.",
                            if advanced { "Advanced selections can disable Windows features. Confirm you accept each listed trade-off.\n\n" } else { "" });
                        if window.confirm("Apply reviewed changes", &message) {
                            self.start(window, Job::Apply(rows), "Saving originals, applying and verifying. Please wait; the owl can still be paused.")?;
                        } else {
                            self.plan = Some(rows);
                            self.update_buttons(window)?;
                        }
                    }
                }
            }
            (RESTORE, BN_CLICKED) if !self.demo => {
                if window.confirm("Restore saved originals", "Restore the exact values saved for this Windows user and PC?\n\nOnly attempted changes are restored. External edits are reported as conflicts and left alone. Completed restorations are not repeated.") {
                    self.plan = None;
                    self.start(window, Job::Restore, "Restoring and verifying saved originals. Please wait...")?;
                }
            }
            (TOOLS, CBN_SELCHANGE) => {
                let index = window.send(TOOLS, CB_GETCURSEL, 0, 0) as usize;
                if let Some((name, description)) = system::GUIDES.get(index) {
                    self.page = Page::Tool;
                    window.detail(&format!("{name}\n\n{description}\n\nThis opens a separate Windows tool or support page. Actions taken there are outside NightOwl's recovery journal.\n\nNothing opens until you choose Open tool."))?;
                    self.update_buttons(window)?;
                }
            }
            (OPEN_TOOL, BN_CLICKED) if !self.demo => {
                let index = window.send(TOOLS, CB_GETCURSEL, 0, 0);
                if index >= 0 {
                    self.start(window, Job::OpenTool(index as usize), "Opening the selected Windows tool...")?;
                }
            }
            _ => {}
        }
        Ok(false)
    }

    fn tick(&mut self, window: &Window) -> Result<()> {
        let now = Instant::now();
        if !self.paused && unsafe { IsIconic(window.hwnd) } == 0 {
            self.time += now.duration_since(self.last).as_secs_f64();
            let pixels = crate::owl::render(self.time);
            ensure!(
                pixels.len() == crate::owl::WIDTH * crate::owl::HEIGHT,
                "The owl renderer returned an invalid frame size"
            );
            let bounds = {
                let mut paint = window.state.paint.borrow_mut();
                paint.pixels = pixels;
                paint.bounds
            };
            unsafe {
                InvalidateRect(window.hwnd, &bounds, 0);
            }
        }
        self.last = now;
        if let Some(hardware) = &self.hardware {
            match hardware.try_recv() {
                Ok(info) => {
                    self.info = info;
                    self.hardware = None;
                    window.text(
                        MACHINE,
                        &format!(
                            "{}\r\n{}\r\nHardware shows the full report.",
                            self.info.os, self.info.cpu
                        ),
                    )?;
                    if self.page == Page::Hardware {
                        window.detail(&hardware_details(&self.info))?;
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.hardware = None;
                    self.info.notes.push(
                        "Hardware worker exited without a report. Reopen NightOwl to retry.".into(),
                    );
                    window.text(
                        MACHINE,
                        "Hardware discovery unavailable.\r\nOpen Hardware for details.",
                    )?;
                    if self.page == Page::Hardware {
                        window.detail(&hardware_details(&self.info))?;
                    }
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let reply = self.worker.as_ref().map(|worker| worker.replies.try_recv());
        match reply {
            Some(Ok(reply)) => {
                self.busy = false;
                match reply {
                    Reply::Review(Ok(rows)) => {
                        let text = review_details(&rows);
                        self.plan = Some(rows);
                        self.page = Page::Review;
                        self.notice = "Review ready. Apply reviewed is the only action that writes these changes.".into();
                        window.detail(&text)?;
                        self.update_buttons(window)?;
                        unsafe {
                            SetFocus(window.child(DETAIL));
                        }
                    }
                    Reply::Apply(Ok(count)) => {
                        self.selected.clear();
                        self.plan = None;
                        self.notice = format!("{count} settings applied and verified. Saved originals can be restored.");
                        self.list(window, 0)?;
                        self.message(window, &format!("{count} settings applied and read back.\n\nRestart the affected app, sign out or restart Windows when the reviewed options require it.\n\nTest the affected features and measure the same warmed-up game scene. No setting guarantees an FPS improvement.\n\nRestore saved originals uses the recovery journal from this session."))?;
                    }
                    Reply::Restore(Ok(count)) => {
                        self.plan = None;
                        self.notice = format!("{count} saved settings restored and verified.");
                        self.message(window, &format!("{count} saved settings restored and verified.\n\nCompleted restorations will not be repeated. Restart the affected app or Windows if required."))?;
                    }
                    Reply::OpenTool(Ok(())) => {
                        self.notice = "The selected Windows tool was launched.".into();
                        self.message(window, "Windows accepted the tool launch.\n\nChanges made in that separate tool are outside NightOwl's recovery journal.")?;
                    }
                    Reply::Review(Err(error))
                    | Reply::Apply(Err(error))
                    | Reply::Restore(Err(error))
                    | Reply::OpenTool(Err(error)) => {
                        self.plan = None;
                        self.notice =
                            "Operation did not complete. Read the complete error below.".into();
                        self.message(window, &format!("Operation did not complete:\n\n{error}\n\nA failure is not a successful tweak. If a write was attempted, use Restore saved originals to inspect or retry recovery. Saved originals are retained when recovery needs attention."))?;
                        unsafe {
                            SetFocus(window.child(DETAIL));
                        }
                    }
                    Reply::Panic => self.worker_failed(window)?,
                }
            }
            Some(Err(TryRecvError::Disconnected)) if !self.failed => self.worker_failed(window)?,
            _ => {}
        }
        Ok(())
    }

    fn worker_failed(&mut self, window: &Window) -> Result<()> {
        self.busy = false;
        self.failed = true;
        self.plan = None;
        self.notice =
            "Settings worker stopped. Saved recovery data must be checked after reopening.".into();
        self.message(window, "The settings worker stopped unexpectedly.\n\nA write may have been attempted. Reopen NightOwl using the same Windows account and choose Restore saved originals. Do not delete the recovery data.\n\nNo further changes can be started in this window.")
    }
}

fn tweak_details(tweak: &Tweak) -> String {
    format!("{}\n\nEffect\n{}\n\nCaution / {}\n{}\n\nAdministrator: {}\nRestart / sign out / app restart: {}\n\nSource\n{}\n\nTarget\n{:?}",
        tweak.name, tweak.description, tweak.risk.label(), tweak.caution,
        if tweak.admin { "required" } else { "not required" },
        if tweak.restart { "required; see caution" } else { "not marked as required" },
        tweak.source, tweak.operation)
}

fn review_details(rows: &[PlanRow]) -> String {
    let count = rows
        .iter()
        .filter(|r| r.status == PlanStatus::Change)
        .count();
    let mut text = format!("REVIEW: {count} changes ready\n\nAlready-set and unavailable entries are skipped. Nothing has been applied. Read every effect and caution before choosing Apply reviewed.\n\n");
    for row in rows {
        let status = match &row.status {
            PlanStatus::Change => "Ready to change".into(),
            PlanStatus::AlreadySet => "Already set - skipped".into(),
            PlanStatus::Unavailable(reason) => format!("Unavailable - skipped: {reason}"),
        };
        text.push_str(&format!("{}\n\nStatus: {status}\n\n{}\n\nCurrent value\n{:#?}\n\nIntended value\n{:#?}\n\n----------------------------------------\n\n", row.tweak.id, tweak_details(&row.tweak), row.before, row.after));
    }
    text
}

fn hardware_details(info: &SystemInfo) -> String {
    let mut text = format!(
        "Detected hardware\n\nOS: {}\nCPU: {}\n\nGPU\n{}\n\n",
        info.os,
        info.cpu,
        if info.gpu.is_empty() {
            "Not reported".into()
        } else {
            info.gpu.join("\n")
        }
    );
    text.push_str(&match info.memory_gib {
        Some(ram) => format!("Memory: {ram:.1} GiB\n\n"),
        None => "Memory: not reported\n\n".into(),
    });
    text.push_str(&format!("Disks\n{}\n\nDiscovery notes\n{}\n\nSupport is checked separately for each tweak. Missing or unreported hardware is not a fabricated measurement.",
        if info.disks.is_empty() { "Not reported".into() } else { info.disks.join("\n") },
        if info.notes.is_empty() { "No discovery errors reported.".into() } else { info.notes.join("\n") }));
    text
}

pub fn run(
    engine: Option<Engine<NativeBackend>>,
    catalog: Vec<Tweak>,
    animation: bool,
) -> Result<()> {
    let demo = engine.is_none();
    let admin = engine
        .as_ref()
        .is_some_and(|engine| engine.backend().is_admin());
    let worker = engine.map(Worker::new).transpose()?;
    let mut window = Window::new()?;
    let mut app = App {
        catalog,
        selected: BTreeSet::new(),
        visible: Vec::new(),
        plan: None,
        page: Page::Browse,
        info: if demo {
            SystemInfo::preview()
        } else {
            SystemInfo::pending()
        },
        hardware: None,
        worker,
        busy: false,
        failed: false,
        demo,
        paused: !animation,
        time: 0.0,
        last: Instant::now(),
        notice: if demo {
            "Interface preview - Windows changes and tool launches are disabled.".into()
        } else if admin {
            "Administrator. Nothing applies until you review and confirm.".into()
        } else {
            "Standard user. Machine settings require Run as administrator.".into()
        },
    };
    app.list(&window, 0)?;
    window.layout()?;
    if demo {
        window.text(
            MACHINE,
            "Interface preview\r\nHardware is read on your Windows PC.",
        )?;
    }
    unsafe {
        ShowWindow(window.hwnd, SW_SHOW);
        UpdateWindow(window.hwnd);
        SetFocus(window.child(CATEGORY));
    }
    if !demo {
        let (sender, receiver) = mpsc::channel();
        thread::Builder::new()
            .name("nightowl-hardware".into())
            .spawn(move || {
                let _ = sender.send(system::collect());
            })
            .context("Starting hardware discovery")?;
        app.hardware = Some(receiver);
    }
    let mut error = None;
    let mut quit = false;
    while !quit {
        let mut message: MSG = unsafe { zeroed() };
        let received = unsafe { GetMessageW(&mut message, null_mut(), 0, 0) };
        if received <= 0 {
            if received < 0 {
                error = Some(anyhow!(
                    "Reading Windows messages: {}",
                    std::io::Error::last_os_error()
                ));
            }
            break;
        }
        unsafe {
            if IsDialogMessageW(window.hwnd, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        loop {
            let event = { window.state.events.borrow_mut().pop_front() };
            let Some(event) = event else {
                break;
            };
            let result = match event {
                Event::Command(id, code) => {
                    app.command(&window, id, code).map(|close| quit |= close)
                }
                Event::Resize => window.layout(),
                Event::Scroll(bar, command, track) => window.scroll(bar, command, track),
                Event::Wheel(bar, delta) => window.wheel(bar, delta),
                Event::Dpi(dpi, rect) => {
                    window.state.dpi.set(dpi.max(96));
                    unsafe {
                        SetWindowPos(
                            window.hwnd,
                            null_mut(),
                            rect.left,
                            rect.top,
                            rect.right - rect.left,
                            rect.bottom - rect.top,
                            SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                    window.set_fonts().and_then(|_| window.layout())
                }
                Event::Tick => app.tick(&window),
                Event::Close => {
                    if app.busy {
                        app.message(&window, "An operation is still running. Please wait for its result before closing NightOwl.\n\nThe recovery journal must finish recording and verifying attempted writes. The owl can still be paused.")
                    } else {
                        quit = true;
                        Ok(())
                    }
                }
            };
            if let Err(failure) = result {
                error = Some(failure);
                if !app.busy {
                    quit = true;
                }
            }
        }
        if let Err(failure) = window.reveal_focus() {
            error = Some(failure);
        }
        if window.state.fatal.get() && error.is_none() {
            error = Some(anyhow!(
                "A native window callback or GDI painting operation failed"
            ));
        }
        if error.is_some() && !app.busy {
            quit = true;
        }
    }
    drop(app);
    drop(window);
    if let Some(error) = error {
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
