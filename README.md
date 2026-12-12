# NightOwl

[![CI](https://github.com/BeruCrypt02/NightOwl/actions/workflows/ci.yml/badge.svg)](https://github.com/BeruCrypt02/NightOwl/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/BeruCrypt02/NightOwl?color=d1a958)](https://github.com/BeruCrypt02/NightOwl/releases)
[![MIT](https://img.shields.io/badge/license-MIT-d1a958)](LICENSE)

**Windows tuning in a terminal. Your originals saved. Your choices explained.**

A free, open-source Rust console with a photographed ASCII owl, reversible Windows
preferences, a tray companion and an optional FPS overlay. No account or paid features.

![NightOwl terminal interface](assets/terminal-preview.svg)

## NightOwl 0.1.3

Review new GitHub releases in a terminal popup, install verified updates and
browse earlier automatic backups. All 110 settings, editable recommendations,
mouse-controlled Help, hardware cards and the animated owl remain available.
Published `v0.1.0`, `v0.1.1` and `v0.1.2` downloads keep their original contents.

## Install and open with one command

In PowerShell:

```powershell
irm https://raw.githubusercontent.com/BeruCrypt02/NightOwl/v0.1.3/launch.ps1 | iex
```

In CMD:

```bat
powershell -NoProfile -Command "irm https://raw.githubusercontent.com/BeruCrypt02/NightOwl/v0.1.3/launch.ps1 | iex"
```

The bootstrap verifies the installer and release archive, installs under
`%LOCALAPPDATA%\NightOwl\bin`, adds that directory to your user PATH, and opens
the terminal interface. It does not apply tuning automatically. Afterwards run:

```text
nightowl
```

PowerShell opened through the direct `irm` command can use `nightowl` in the same
session. After installing from CMD, open a new CMD window for the saved PATH.
The installer preserves other PATH entries and recovery files. Close NightOwl
and its tray companion before upgrading an existing installation.

## Updates and What's new

Starting with 0.1.3, NightOwl checks the latest stable release from
`BeruCrypt02/NightOwl` on GitHub in the background. A new release opens a terminal
popup with its version, size and release notes. **Later** is selected first.
Choose **Install & restart** to download, verify and install it. The updater
checks GitHub's SHA-256 digest and the release checksum manifest, waits for the
console to close, stops the tray companion and keeps the previous executable
beside the installed one before restarting. Preferences and recovery files stay
in place. Finish an interrupted recovery before updating.

Open **Updates** or press U to retry a failed/offline check. **What's new** is
bundled and works offline; a new version shows it on first opening. GitHub sees
the release check and download requests. Release notes are displayed as text.

An older executable cannot show the new updater retroactively. Run the 0.1.3
command above once to migrate a recognized official installation. Unknown or
modified executables are refused; preserve them and install in a fresh folder.

## Recommendations

The interface uses English. Older saved language preferences are ignored;
other preferences and recovery data are retained.

Choose **Recommended** to read the available hardware facts and a conservative
checklist. Every suggestion explains why it was offered and what it changes.
Uncheck anything you do not want, open **Details** for the effect and trade-off,
then choose **Review**. Existing manual selections are retained. Recommendations
do not write settings, invent benchmark scores or promise FPS gains. Missing
hardware data remains unknown; Review checks applicability before Apply.

## Run this checkout

Build on x64 Windows with stable Rust **1.88+**, then run the local executable.

PowerShell:

```powershell
cargo build --release --locked
.\target\release\nightowl.exe
```

CMD:

```bat
cargo build --release --locked
target\release\nightowl.exe
```

To install the pinned release, review the local
[install.ps1](install.ps1) and run:

```powershell
.\install.ps1 -Version v0.1.3 -Upgrade -Launch
```

[launch.ps1](launch.ps1) also pins downloads to `v0.1.3`. Both download from
GitHub Releases. The installer
verifies SHA-256, reuses an exact matching executable and permits an explicit
upgrade of recognized official builds. It registers the user command and opens in the same terminal when
launched. It does not elevate or apply tweaks automatically.

Prefer a manual download? Get `nightowl-windows-x86_64.zip` and `SHA256SUMS` from
[the pinned v0.1.3 release](https://github.com/BeruCrypt02/NightOwl/releases/tag/v0.1.3),
verify the archive hash, extract to a new folder and run `nightowl.exe`. The
`v0.1.3` assets include the updater, backup browser and recommendations;
older published versions retain their original contents.

Requires **x64 Windows 10 build 17763+ or Windows 11**. Releases are unsigned.
Some tuning options require an administrator terminal under the same Windows account.

## What you get

- Game Mode, recording, visual effects, CPU/power preferences and browser background settings.
- Mouse acceleration, font and Explorer preferences, diagnostic and update policies,
  optional service controls, core parking and plugged-in sleep/disk settings.
- Clickable `[ ]` / `[✓]` selections, global search, selected-only view and quick setups.
- An effect, trade-off, applicability check and source for each setting.
- Exact original-state records, verified writes and conflict-aware restoration.
- Save current supported settings to a `.nightowl` file and preview a restore.
- Browse authenticated automatic backup history; review saved values before restoring.
- Review GitHub release notes before installing an update, with manual retry and offline What's new.
- Topic-based Help, an exit confirmation and progress based on actual operation events.
- Twelve hardware sections: Windows version, CPU, graphics, memory, firmware,
  disks, volumes, network, displays, audio, battery and present devices.
- A layout that adapts to terminal size; a resize notice below 56 columns by 20 rows.
- A native owl icon in the tray. Close the terminal and the companion stays running.
- Optional launch at sign-in, automatic game FPS capture and a compact movable overlay.

Nothing applies just because you open NightOwl. A stored preference is not proof
that a policy took effect or that a game became faster. Windows edition, build,
installed components and managed policies affect availability.
The Home total comes from the current catalog. Feature references provide context;
observed raw user preferences can differ across Windows builds. Optional services
remain unavailable when their original state cannot be captured for recovery.

## Use NightOwl

1. Choose **Tweaks** in the navigation bar. Click a setting to select it, or choose
   a quick setup under **Setups**. Read its effect, trade-off and current value in
   Details; narrow terminals open Details as its own page.
2. Choose **Review** to compare originals and proposed values.
3. Choose **Apply reviewed changes**. Advanced settings need a separate confirmation.

Open **Backups** for saved snapshots and **Undo last**. Mouse-wheel
scrolling works in long details and hardware reports. Keyboard controls remain
available in **Help**: arrows move, Space selects and Enter reviews.
On narrow terminals, **Previous section** and **Next section** reach every page.
**Selected** or V gathers your choices across all categories. **Clear** removes
the selection without changing Windows. Category counts show where you picked
settings. In Details, Space selects and Esc returns to the same setting.
Review shows how many changes are ready, already set or unavailable.

Help separates getting started, selection, progress, backups, hardware, FPS,
keyboard controls and limitations. Wide terminals show a clickable topic sidebar;
narrow terminals show Prev and Next. Left/Right or Tab/Shift+Tab switch topics;
PgUp/PgDn and the mouse wheel scroll the article.

During Apply, backup restore or Undo, yellow **Working** reports actual engine
stages. Green **Verified** follows completed readback checks and saved recovery
state. Red **Failed** stays failed even if rollback succeeds. Read the recovery
details before another operation; preview mode cannot verify Windows writes.

Q outside text fields or Ctrl+Q requests exit. **Stay** is selected first;
Stay or Esc returns to the same page. Choose **Exit** to close the terminal
interface. A write or recovery must finish first. The tray companion may stay running.

The terminal uses its host's font. Cascadia Mono in Windows Terminal or IBM Plex
Mono on Linux keeps the text and borders evenly spaced; no font
is downloaded or installed by NightOwl. The native FPS overlay uses Segoe UI.
The photographed owl moves its wings, body and feet in a continuous cached cycle.
Rounded terminal outlines use `╭ ╮ ╰ ╯`; their
appearance follows the terminal font rather than a native window corner radius.

Click the tray owl to open the console again. Right-click for capture controls
and **Exit NightOwl background**. The companion starts with the normal Windows
interface; **start with Windows** and **automatic FPS** are explicit preferences,
initially off. Turn background mode off on the **FPS** page to stop it completely.

## Automatic FPS overlay

Open **FPS** and click **Auto FPS**. First use asks before downloading the official
[PresentMon 2.6.1](https://github.com/GameTechDev/PresentMon/releases/tag/v2.6.1)
executable and verifies its pinned SHA-256. This is an external ETW capture;
NightOwl does not inject code into a game or install a driver.

The companion watches the foreground executable. Games under discovered Steam
and Epic libraries are recognized by their install path. Add an executable such
as `Game-Win64-Shipping.exe` for another launcher or a portable game. This is a
path-based heuristic: an unrecognized game needs an explicit entry.

The overlay starts when a recognized game is foreground, shows actual PresentMon
frame intervals, and stops when you switch away. Its card is 190 × 70 logical
pixels, scaled for display DPI, with readable digits and a history of measured
values. Drag to move it; its border settles with a short fade that respects Windows
animation preferences. The overlay does not take focus from the game. Right-click
hides it until you leave and return to the game; disable Automatic FPS to keep it
off. Missing frames show a waiting state, never a stale reading.

Use **borderless or windowed** games. Exclusive fullscreen and games with overlay
restrictions may prevent display. ETW permissions can require running NightOwl
as administrator; it reports capture errors and never elevates itself. Capture
has overhead, so disable it when you do not need it.

## Backup and restore

Open **Backups**, choose **Save backup**, and pick a filename ending in
`.nightowl` in the Windows file picker. NightOwl reads the current supported
Windows settings, saves an authenticated snapshot, and reports entries it could
not read. Existing files are not silently replaced.

Choose **Open backup** to review the current and saved values. Choose **Restore
backup**, read the confirmation, then choose **Restore now**. Opening a file
does not apply it. The current values are saved for **Undo last** before writes;
each write is read back and failures retain recovery information.

Backups are protected for the same Windows account and PC. They are settings
snapshots, not disk images or personal-file backups; they do not export games,
drivers, applications or arbitrary registry paths. Keep the snapshot separately
from the installation folder. The extension identifies the file type; validation
and authentication decide whether NightOwl can restore it.

Restoring power preferences may select the saved power plan and restores its
supported AC settings; present battery/DC values stay unchanged. Captured
administrator settings require an administrator console to restore. Recover any
interrupted operation with **Undo last** before another changing operation. This version can read the old
recovery journal; avoid switching builds while an operation still needs recovery.
If an interrupted operation leaves a write unconfirmed, automatic Undo reports a
conflict and retains its originals for manual review rather than guessing who
changed the setting. Do not delete recovery data to bypass that conflict.

## Undo, update and uninstall

**Backups / Undo last** restores exact originals for this user and PC. Values changed elsewhere
are reported as conflicts and left untouched. Follow each setting's restart
instructions. Keep `%LOCALAPPDATA%\NightOwl\recovery.dpapi` until restoration is verified.

You can apply another batch after a verified success. Before replacing its
recovery record, NightOwl saves and verifies the previous originals in
`%LOCALAPPDATA%\NightOwl\backups\before-*.nightowl`. **Undo last** covers the
latest operation; the history list shows earlier saved batches and **Open backup**
can load another file. Review and confirm before restoring. If saving a backup fails, the new
batch is blocked and the previous recovery record stays intact.

Updating keeps your tuning choices and recovery data. Restore changes you want to
undo before uninstalling. Disable launch at sign-in, exit the tray companion and
close NightOwl before removing the executable. Startup points at the executable's current path; disable it before moving a
portable installation and enable it again from the new location.

Preferences, companion status and recovery stay in `%LOCALAPPDATA%\NightOwl`.
Changes made through separate Windows tools, including file deletion, are
outside NightOwl's recovery records.
After removing the installation, remove only `%LOCALAPPDATA%\NightOwl\bin` from
your user PATH in Windows Environment Variables. Keep recovery data until all
outstanding restorations are verified.

## Hardware and trust

Hardware uses one ordered grid of rounded cards: two columns in wide terminals,
one in narrow terminals. All cards stay in the same view; scroll when they do not
fit, without hardware paging buttons. Select a card for its full details and use
Esc to return to it. Refresh replaces the inventory and its cached details.

Hardware collection is local and read-only. The report preserves partial results
and names missing providers, permissions or sensors. Windows collection has a
30-second budget and a 4 MiB output limit. Firmware may omit DIMM details, battery
capacity or adapter memory; those fields are identified as unavailable or reported
by the provider. A hardware inventory cannot inspect every physical component or sensor.

NightOwl does not add antivirus exclusions, disable Defender, bypass UAC, inject
into games or install a driver. The CMD installer respects PowerShell's execution
policy. If organizational policy blocks it, use the verified ZIP or contact your
administrator; there is no need to turn protection off. Background operation has a
visible tray icon, and startup is an explicit preference. Downloading PresentMon
requires consent and verifies a pinned checksum.

Releases are currently unsigned. SmartScreen or antivirus products can flag an
unsigned tuning utility; clean source and checksum verification do not guarantee
acceptance. Review a warning, verify the exact release, and report a suspected
false positive to the vendor. Authenticode signing requires a signing identity;
NightOwl does not claim one it does not have.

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
