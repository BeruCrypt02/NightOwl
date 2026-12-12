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
    if let Err(error) = run(&args) {
        eprintln!("NightOwl: {error:#}");
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<()> {
    for arg in args {
        if arg.starts_with('-')
            && ![
                "--help",
                "-h",
                "--preview",
                "--demo",
                "--list",
                "--scan",
                "--width",
                "--height",
                "--frame",
                "--version",
                "--terminal",
                "--background",
                "--stop-background",
                "--resident-status",
                "--update-preflight",
            ]
            .contains(&arg.as_str())
        {
            bail!("Unknown option: {arg}. Use --help");
        }
    }
    if args.iter().any(|arg| arg == "--update-preflight") {
        if args.len() != 1 {
            bail!("Update preflight cannot be combined with other options");
        }
        #[cfg(windows)]
        {
            let engine = Engine::new(
                nightowl::windows::NativeBackend::new()?,
                catalog::all(),
                system::data_directory()?,
            );
            let _recovery = engine.prepare_update()?;
            println!("NightOwl update preflight passed");
            return Ok(());
        }
        #[cfg(not(windows))]
        bail!("Update preflight requires Windows");
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!(
            "NightOwl {}\n\nnightowl                    Open the console\nnightowl --demo             Explore with read-only hardware discovery\nnightowl --scan             Print the observed hardware inventory as JSON\nnightowl --list             Print settings, trade-offs and sources\nnightowl --background       Run the visible tray companion\nnightowl --stop-background  Stop the companion and FPS capture\nnightowl --resident-status  Print companion status\nnightowl --preview          Print a deterministic Unicode frame\n  --width 132 --height 48 --frame 0\nnightowl --terminal         Alias for the default console\n\nClick the navigation and buttons, or use the optional keyboard controls\nin Help. Choose settings, review the exact values, then choose Apply.\nWindows is required to change Windows settings or capture game FPS.\nSome settings require an administrator console in the same account.\nClosing the console leaves an enabled tray companion running; exit it\nfrom its tray menu.",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--version") {
        println!("NightOwl {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let companion_modes = ["--background", "--stop-background", "--resident-status"];
    if args
        .iter()
        .any(|arg| companion_modes.contains(&arg.as_str()))
        && args.len() != 1
    {
        bail!("Companion commands cannot be combined with other options; --demo never changes background preferences");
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
        println!("{}", serde_json::to_string_pretty(&system::collect())?);
        return Ok(());
    }
    let demo = args.iter().any(|arg| arg == "--demo");
    if args.iter().any(|arg| arg == "--background") {
        return nightowl::resident::run();
    }
    if args.iter().any(|arg| arg == "--stop-background") {
        return nightowl::resident::stop();
    }
    if args.iter().any(|arg| arg == "--resident-status") {
        println!("{}", nightowl::resident::status());
        return Ok(());
    }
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
        let _terminal_session = if !demo && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            let Some(session) = nightowl::resident::terminal_session()? else {
                return Ok(());
            };
            Some(session)
        } else {
            None
        };
        if !demo && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
            nightowl::resident::ensure_running()?;
        }
        ui::run(engine, catalog::all())
    }
    #[cfg(not(windows))]
    {
        if !demo {
            bail!("The Windows release applies tweaks. Use --demo or --preview to see the interface on this OS");
        }
        ui::run::<NoBackend>(None, catalog::all())
    }
}

#[cfg(not(windows))]
#[derive(Clone)]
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
