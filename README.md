# NightOwl

[![CI](https://github.com/BeruCrypt02/NightOwl/actions/workflows/ci.yml/badge.svg)](https://github.com/BeruCrypt02/NightOwl/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/BeruCrypt02/NightOwl?color=d1a958)](https://github.com/BeruCrypt02/NightOwl/releases)
[![MIT](https://img.shields.io/badge/license-MIT-d1a958)](LICENSE)

**Windows tuning in a terminal. Your originals saved. Your choices explained.**

A free, open-source Rust console with a photographed ASCII owl, reversible Windows
preferences, a tray companion and an optional FPS overlay. No account or paid features.

![NightOwl terminal interface](assets/terminal-preview.svg)

## Run v0.1.1

PowerShell:

```powershell
irm https://raw.githubusercontent.com/BeruCrypt02/NightOwl/release/0.1.1/launch.ps1 | iex
```

CMD:

```bat
powershell -NoProfile -Command "irm https://raw.githubusercontent.com/BeruCrypt02/NightOwl/release/0.1.1/launch.ps1 | iex"
```

The launcher installs the pinned release, verifies SHA-256 and opens it in the
same terminal. Review [launch.ps1](launch.ps1) before executing downloaded code.
It reuses an exact matching executable and refuses to overwrite another one.
It does not elevate, change PATH, or apply tweaks automatically.

Prefer a manual download? Get `nightowl-windows-x86_64.zip` and `SHA256SUMS` from
[Releases](https://github.com/BeruCrypt02/NightOwl/releases/tag/v0.1.1), verify the
archive hash, extract to a new folder and run `nightowl.exe`.

Requires **x64 Windows 10 build 17763+ or Windows 11**. Releases are unsigned.
Some tuning options require an administrator terminal under the same Windows account.

## What you get

- Game Mode, recording, visual effects, CPU/power preferences and browser background settings.
- Search across categories and starter presets that select settings for review.
- An effect, trade-off, applicability check and source for each setting.
- Exact original-state records, verified writes and conflict-aware restoration.
- Actual CPU, GPU/driver, RAM and disk information, collected without freezing the interface.
- A layout that adapts to terminal size; a resize notice below 56 columns by 20 rows.
- A tray owl drawn from a symbol grid. Close the terminal and the companion stays running.
- Optional launch at sign-in, automatic game FPS capture and a movable ASCII overlay.

Nothing applies just because you open NightOwl. A stored preference is not proof
that a policy took effect or that a game became faster. Windows edition, build,
installed components and managed policies affect availability.

## Controls

| Key | Action |
| --- | --- |
| Arrows / Tab | Navigate settings and categories |
| `/` | Search all categories |
| Space | Select or deselect |
| 1 / 2 / 3 | Gaming / quiet desktop / privacy presets; selection only |
| Enter | Review selected settings |
| A / Shift+A | Apply the reviewed selection / confirm advanced trade-offs |
| R | Restore saved originals |
| I / T | Hardware / Windows tools |
| F | FPS and background preferences |
| PgUp / PgDn | Scroll details |
| P / `?` | Pause owl / help |
| Q | Close this terminal |

Click the tray owl to open the console again. Right-click for capture controls
and **Exit NightOwl background**. The companion starts with the normal Windows
interface; **start with Windows** and **automatic FPS** are explicit preferences,
initially off. Turn background mode off in the F page to stop it completely.

## Automatic FPS overlay

Open **F** and enable automatic FPS. First use downloads the official
[PresentMon 2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1)
executable and verifies its pinned SHA-256. This is an external ETW capture;
NightOwl does not inject code into a game or install a driver.

The companion watches the foreground executable. Games under discovered Steam
and Epic libraries are recognized by their install path. Add an executable such
as `Game-Win64-Shipping.exe` for another launcher or a portable game. This is a
path-based heuristic: an unrecognized game needs an explicit entry.

The overlay starts when a recognized game is foreground, shows actual PresentMon
frame intervals, and stops when you switch away. Drag it to move it; the owl has
a small movement animation. Turn animations off in preferences if desired.
With the overlay focused, Esc closes it until you leave and return to the game; disable automatic
FPS to keep it off. No stale FPS value is shown while frames are unavailable.

Use **borderless or windowed** games. Exclusive fullscreen and games with overlay
restrictions may prevent display. ETW permissions can require running NightOwl
as administrator; it reports capture errors and never elevates itself. Capture
has overhead, so disable it when you do not need it.

## Restore, update and uninstall

**R** restores exact originals for this user and PC. Values changed elsewhere
are reported as conflicts and left untouched. Follow each setting's restart
instructions. Keep `%LOCALAPPDATA%\NightOwl\recovery.dpapi` until restoration is verified.

Restore before a new batch, an update or uninstalling. Disable launch at sign-in,
exit the tray companion, close NightOwl, then move the old `bin\nightowl.exe`
aside before installing a different version. The installer refuses to overwrite
it. Startup points at the executable's current path; disable it before moving a
portable installation and enable it again from the new location.

Preferences, companion status and recovery stay in `%LOCALAPPDATA%\NightOwl`.
Changes made through separate Windows tools, including file deletion, are
outside NightOwl's recovery records.

## Measure a change

Tweaks cannot add VRAM or guarantee higher FPS. Capture the same warmed-up game
scene with PresentMon `--v1_metrics` for 90 seconds, alternating at least three
baseline/tuned pairs and restoring before each baseline. Keep resolution,
settings, frame cap and driver fixed; record temperature and clocks. Exit the
tray companion during a benchmark so its overlay is not an extra variable.

```powershell
.\tools\Compare-Captures.ps1 -Before a1.csv,a2.csv,a3.csv -After b1.csv,b2.csv,b3.csv -ProcessName Game.exe -ReportPath comparison.json
```

The report includes average FPS, p99 frame time and 1% low FPS, defined as
`1000 / mean(slowest ceil(1%) frame intervals)`. Each capture must contain one
process and swapchain. Overlapping run ranges stay inconclusive; this is a
screening rule, not a statistical confidence interval. Repeat a restored baseline.

## Commands and development

```text
nightowl.exe                    Open the terminal console
nightowl.exe --demo             Explore with read-only hardware discovery
nightowl.exe --scan             Print detected hardware as JSON
nightowl.exe --list             Print settings and sources
nightowl.exe --background       Run the tray companion
nightowl.exe --resident-status  Print companion status
nightowl.exe --stop-background  Stop companion and capture
nightowl.exe --no-animation     Start with the owl paused
nightowl.exe --help             Show all options
```

Build with stable Rust **1.88+** and the committed lockfile:

```text
cargo build --release --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
```

CI checks formatting, Clippy and builds on Windows and Linux. Linux supports
hardware discovery and the terminal demo; Windows tuning and overlays require
Windows. Game performance and fullscreen compatibility require testing on real hardware.

Found a problem? [Report it](https://github.com/BeruCrypt02/NightOwl/issues/new/choose)
with your Windows build, terminal size and the setting or game involved.
Please omit recovery records and private hardware reports.

[Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) ·
[Artwork and dependency notices](THIRD-PARTY-NOTICES.md) · [MIT license](LICENSE)
