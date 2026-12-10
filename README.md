# NightOwl

[![CI](https://github.com/BeruCrypt02/NightOwl/actions/workflows/ci.yml/badge.svg)](https://github.com/BeruCrypt02/NightOwl/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-d1a958)](LICENSE)

A free Windows tuning app with an animated pixel owl. Pick a setting, read its
effect and trade-off, review the selection, then apply it. NightOwl saves the
original values so you can restore them later.

![NightOwl's animated owl](assets/owl-pixel-preview.gif)

## Features

- Game Mode, Windows recording and desktop effects.
- CPU power preferences, installed power plans, USB and PCIe power settings.
- Browser background activity, sleeping tabs, privacy and update peer sharing.
- Optional service controls with explicit warnings about affected features.
- Hardware information and shortcuts to Windows maintenance tools.
- Verified readback, encrypted recovery records and conflict-aware restoration.
- Native Windows controls, keyboard navigation, DPI scaling and pauseable animation.

Everything is free. No account or subscription. Nothing applies when you open
the app. Settings depend on your Windows build and installed components. A stored
registry value does not prove a policy took effect or a game became faster.

## Download

Requires **x64 Windows 10 build 17763 or newer**, or Windows 11. The application
uses Rust and Windows APIs; no Python runtime or graphics API is required.

Download `nightowl-windows-x86_64.zip` and `SHA256SUMS` from
[Releases](https://github.com/BeruCrypt02/NightOwl/releases), verify the archive's
SHA-256, and extract it into a new folder. Run `nightowl.exe`.

For the pinned **v0.1.0** installer, use PowerShell:

```powershell
$installer = Join-Path $env:TEMP 'nightowl-install.ps1'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
Invoke-WebRequest 'https://github.com/BeruCrypt02/NightOwl/releases/download/v0.1.0/install.ps1' -OutFile $installer -UseBasicParsing
Get-Content -LiteralPath $installer
powershell.exe -NoProfile -ExecutionPolicy Bypass -File $installer
```

Or download both installer files into an empty folder from CMD:

```bat
curl.exe -fL --proto =https --proto-redir =https "https://github.com/BeruCrypt02/NightOwl/releases/download/v0.1.0/install.ps1" -o install.ps1 && curl.exe -fL --proto =https --proto-redir =https "https://github.com/BeruCrypt02/NightOwl/releases/download/v0.1.0/install.cmd" -o install.cmd
type install.ps1
call install.cmd
```

The installer verifies the release archive and installs only the executable into
`%LOCALAPPDATA%\NightOwl\bin`. It does not launch NightOwl, elevate, change PATH or
apply settings. Launch it explicitly:

```bat
"%LOCALAPPDATA%\NightOwl\bin\nightowl.exe"
```

Some settings require **Run as administrator** under the same Windows account.
The archive checksum detects corruption; releases are currently unsigned.

## Restore and update

Choose **Restore saved originals** to recover the values NightOwl recorded.
Recovery belongs to the originating user and PC. External changes are reported
as conflicts and left untouched. Follow each setting's restart instructions.

Keep `%LOCALAPPDATA%\NightOwl\recovery.dpapi` intact until restoration is verified.
Restore before another batch or an update. The installer refuses to overwrite an
existing executable: restore, close the app, move the old `bin\nightowl.exe` aside,
then install the chosen version. Restore before uninstalling as well.

Changes made in separate Windows tools, including file deletion, are outside
NightOwl's recovery records.

## Measure the difference

Use [PresentMon](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1)
with `--v1_metrics` to capture the same warmed-up game scene for 90 seconds.
Keep the game, resolution, settings, frame cap and driver unchanged. Alternate
at least three baseline/tuned pairs, restoring before each baseline. Close
NightOwl during capture and record temperatures and clock speeds.

Compare the files with the included PowerShell tool:

```powershell
.\tools\Compare-Captures.ps1 -Before a1.csv,a2.csv,a3.csv -After b1.csv,b2.csv,b3.csv -ProcessName Game.exe -ReportPath comparison.json
```

The report includes average FPS, p99 frame time and 1% low FPS, defined as
`1000 / mean(slowest ceil(1%) frame intervals)`. Each capture must contain one
process and swapchain. Results whose run ranges overlap stay inconclusive;
this is a screening rule, not a statistical confidence test. Restore and repeat
the baseline to check that a difference survives normal run variation.

Tweaks cannot add VRAM or guarantee higher FPS. Prefer changes that help your
workload without breaking features you use.

## Commands

```text
nightowl.exe                  Open the graphical window
nightowl.exe --demo           Explore without reading or changing Windows settings
nightowl.exe --no-animation   Start with the owl paused
nightowl.exe --terminal       Use the optional ASCII terminal interface
nightowl.exe --scan           Print detected hardware as JSON
nightowl.exe --list           Print available settings, effects and sources
nightowl.exe --help           Show all options
```

## Build

Use stable Rust **1.88+** and the committed lockfile:

```text
cargo build --release --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

Windows CI checks native APIs, PowerShell 5.1/7, CLI output and the graphical demo.
Linux supports tests, the terminal demo and image previews. Power and service
write tests use test doubles; game performance must be measured on your PC.

See [Contributing](CONTRIBUTING.md), [Security](SECURITY.md) and
[third-party notices](THIRD-PARTY-NOTICES.md). Licensed under [MIT](LICENSE).
