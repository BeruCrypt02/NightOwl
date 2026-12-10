#![cfg_attr(windows, windows_subsystem = "windows")]

use anyhow::{bail, Context, Result};
#[cfg(windows)]
use nightowl::engine::Engine;
#[cfg(not(windows))]
use nightowl::model::{Backend, Snapshot, Tweak};
use nightowl::{catalog, system, ui};

fn number(args: &[String], key: &str, default: u16) -> Result<u16> {
    if let Some(position) = args.iter().position(|arg| arg == key) {
        return args
            .get(position + 1)
            .with_context(|| format!("{key} requires a number"))?
            .parse()
            .with_context(|| format!("Invalid number after {key}"));
    }
    Ok(default)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(windows)]
    let graphical = args
        .iter()
        .all(|arg| matches!(arg.as_str(), "--demo" | "--no-animation"));
    #[cfg(windows)]
    prepare_console(&args, graphical);
    if let Err(error) = run(&args) {
        eprintln!("NightOwl: {error:#}");
        #[cfg(windows)]
        if graphical || !has_error_output() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
            let text: Vec<u16> = format!("NightOwl could not complete the operation:\n\n{error:#}")
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let title: Vec<u16> = "NightOwl".encode_utf16().chain(Some(0)).collect();
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    text.as_ptr(),
                    title.as_ptr(),
                    MB_OK | MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn prepare_console(args: &[String], graphical: bool) {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        AllocConsole, AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS,
        STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };
    let terminal = args.iter().any(|arg| arg == "--terminal");
    if !graphical {
        unsafe {
            let handles = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
                .map(|id| (id, GetStdHandle(id)));
            if handles
                .iter()
                .any(|(_, handle)| handle.is_null() || *handle == INVALID_HANDLE_VALUE)
            {
                if AttachConsole(ATTACH_PARENT_PROCESS) == 0 && terminal {
                    AllocConsole();
                }
                for (id, handle) in handles {
                    if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                        SetStdHandle(id, handle);
                    }
                }
            }
        }
    }
}

#[cfg(windows)]
fn has_error_output() -> bool {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        System::Console::{GetStdHandle, STD_ERROR_HANDLE},
    };
    let handle = unsafe { GetStdHandle(STD_ERROR_HANDLE) };
    !handle.is_null() && handle != INVALID_HANDLE_VALUE
}

fn run(args: &[String]) -> Result<()> {
    for arg in args {
        if arg.starts_with('-')
            && ![
                "--help",
                "-h",
                "--preview",
                "--demo",
                "--no-animation",
                "--list",
                "--scan",
                "--width",
                "--height",
                "--frame",
                "--version",
                "--terminal",
                "--owl-preview",
            ]
            .contains(&arg.as_str())
        {
            bail!("Unknown option: {arg}. Use --help");
        }
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("NightOwl {}\n\nnightowl                 Open the Windows tuning window\nnightowl --no-animation  Open with a static owl\nnightowl --demo          Explore without Windows changes\nnightowl --terminal      Open the optional ASCII terminal interface\nnightowl --list          Print tweak IDs, effects and sources\nnightowl --scan          Print detected hardware as JSON\nnightowl --owl-preview owl.ppm  Save a pixel owl image (--frame 0)\nnightowl --preview       Print a deterministic ASCII frame\n  --width 132 --height 48 --frame 0\n\nThe window provides selection, review, apply, restore and animation pause.\nChanges only apply after reviewing your selection. Some choices require\nRun as administrator in the same Windows account.", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--version") {
        println!("NightOwl {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if let Some(position) = args.iter().position(|arg| arg == "--owl-preview") {
        let path = args
            .get(position + 1)
            .filter(|value| !value.starts_with('-'))
            .context("--owl-preview requires an output .ppm path")?;
        let tick = number(args, "--frame", 0)?;
        nightowl::owl::write_ppm(std::path::Path::new(path), f64::from(tick) / 10.0)?;
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--preview") {
        let width = number(args, "--width", 132)?.clamp(20, 240);
        let height = number(args, "--height", 48)?.clamp(8, 100);
        let tick = u64::from(number(args, "--frame", 0)?);
        print!("{}", ui::preview(width, height, tick)?);
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--list") {
        for tweak in catalog::all() {
            println!(
                "{} / {} / {}\n  {}\n  {}\n  {}\n",
                tweak.id,
                tweak.category.label(),
                tweak.name,
                tweak.description,
                tweak.caution,
                tweak.source
            );
        }
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--scan") {
        if !cfg!(windows) {
            bail!("Hardware discovery requires Windows; --demo and --preview work here");
        }
        println!("{}", serde_json::to_string_pretty(&system::collect())?);
        return Ok(());
    }
    let animation = !args.iter().any(|arg| arg == "--no-animation");
    let demo = args.iter().any(|arg| arg == "--demo");
    #[cfg(windows)]
    {
        use nightowl::windows::NativeBackend;
        let engine = if demo {
            None
        } else {
            Some(Engine::new(
                NativeBackend::new()?,
                catalog::all(),
                system::data_directory()?,
            ))
        };
        if args.iter().any(|arg| arg == "--terminal") {
            ui::run(engine, catalog::all(), animation)
        } else {
            nightowl::gui::run(engine, catalog::all(), animation)
        }
    }
    #[cfg(not(windows))]
    {
        if !demo {
            bail!("The Windows release applies tweaks. Use --demo or --preview to see the interface on this OS");
        }
        ui::run::<NoBackend>(None, catalog::all(), animation)
    }
}

#[cfg(not(windows))]
struct NoBackend;

#[cfg(not(windows))]
impl Backend for NoBackend {
    fn read(&self, _: &Tweak) -> Result<Snapshot> {
        bail!("Windows is required")
    }
    fn write(&self, _: &Tweak, _: &Snapshot) -> Result<()> {
        bail!("Windows is required")
    }
    fn identity(&self) -> Result<String> {
        bail!("Windows is required")
    }
    fn protect(&self, _: &[u8]) -> Result<Vec<u8>> {
        bail!("Windows is required")
    }
    fn unprotect(&self, _: &[u8]) -> Result<Vec<u8>> {
        bail!("Windows is required")
    }
    fn is_admin(&self) -> bool {
        false
    }
}
