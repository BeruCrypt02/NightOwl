# NightOwl changes

## 0.1.3

- Discover official stable GitHub releases in the background at startup. Review the version, download size and release notes in a terminal popup before choosing Install & restart; Later is selected first.
- Download only after confirmation, verify GitHub's SHA-256 and the release manifest, preserve the previous executable and restart after closing the console and tray companion. Interrupted settings recovery blocks updates.
- Retry failed or offline checks from Updates. Read the bundled What's new without a connection and see it when opening a new version for the first time.
- Browse automatic backup history directly in Backups. Select a saved state, review exact values, then confirm restoration.
- Upgrade recognized older installations with the v0.1.3 one-command bootstrap while keeping preferences, settings backups and recovery data.
- Include the Windows owl/startup, consecutive-batch recovery, truthful Not attempted status and classic-console fixes from 0.1.2. All 110 settings remain available.
- Keep the published v0.1.0, v0.1.1 and v0.1.2 downloads unchanged.

## 0.1.2

- Fix the Windows startup crash caused by CRLF in bundled owl animation metadata; validate all 64 frames of both layouts in Windows CI.
- Allow successive verified batches while preserving earlier originals as authenticated backups; interrupted recovery still blocks new changes.
- Show untouched settings as Not attempted after failure, with direct access to Undo last.
- Add first-use guidance and ASCII controls for the classic Windows console.

- One-command PowerShell/CMD bootstrap and a persistent per-user `nightowl` command.
- English-only interface; removed the language switch and Arabic rendering dependencies. Existing preferences remain readable.
- Hardware recommendations with factual reasons, editable selections and the existing review/apply checks.
- The v0.1.2 assets are refreshed for these additions; v0.1.0 and v0.1.1 remain unchanged.

- Help topics respond to the mouse wheel; articles have independent scrolling and clickable scroll controls.
- Hardware cards use internal headings, wrapped summaries, selection cues and full-detail links, with responsive columns and visible scroll ranges.
- Small volume capacities and free-space values use readable units instead of rounding to zero.
- The ASCII owl uses a cached flight cycle rendered from the source photograph, with rotating wings, subtle body movement and articulated feet. The Home composition sits higher.
- Installer and launcher downloads are pinned to v0.1.2; existing v0.1.0 and v0.1.1 releases are unchanged.

- Expanded the catalog with opt-in Windows preferences, policies, service controls
  and AC power choices to 110 settings; the displayed total follows the current catalog.
- Added Windows edition/build checks for the additional policies and retained
  original-value backup and undo for every setting.
- Rounded terminal buttons with consistent padding and responsive navigation.
- Centered navigation and action groups on every page, including wrapped button rows.
- Clean Home with the photographed owl; hardware details live on Hardware.
- Current-state `.nightowl` backups with save/open pickers, review, confirmation and verified restore.
- Separate Undo last for the previous operation, with protected recovery preserved.
- Quick setups and a separate Details page for narrow terminals.
- Plain text controls, single-line setting lists and fewer visible keyboard commands.
- Native owl icon assets for the tray and FPS card, replacing decorative text symbols.
- Sharper shared owl mark, a reversible wing cycle and occasional blink.
- Clear selections from Quick setups without changing Windows settings.
- Restore `[ ]` / `[✓]` selection feedback and add a selected-only view across categories.
- Category selection counts, direct selection from Details and a counted review summary.
- Keep FPS errors and watched games readable at 56x20; category scrolling works in short wide terminals.
- Report terminated backup workers and release the busy state after they finish.
- Compact 190 × 70 DPI-aware FPS card with measured history and subtle drag feedback.
- Expanded local hardware inventory with partial results and collection limits.
- One scrollable Hardware grid with rounded cards, responsive columns and no hardware paging buttons.
- Cached hardware details and fixed-size owl frames with connected wings, subtle body sway and articulated legs and feet.
- Remove app motion controls and the saved animation preference; older preference files remain readable.
- Frame deadlines avoid duplicate animation redraws; ignored mouse movement does not trigger rendering.
- CMD installer respects the configured PowerShell execution policy.
- Topic-based Help with a sidebar on wide terminals, compact topic controls at 56x20,
  styled articles and a keyboard reference.
- One Home navigation entry and a Stay/Exit confirmation that preserves the current page.
- Operation feedback follows actual write, readback and recovery stages; verified completion
  is green, work in progress yellow and failed operations red even after rollback.
- Version, launcher and installer pin aligned to 0.1.2; preview title follows Cargo.

## Published 0.1.1

NightOwl opens directly in the terminal, with the photographed ASCII owl and
saved originals for reversible settings.

- Adaptive layout from 56x20, global search, three selection presets and scrollable exact-value reviews.
- A detached tray companion that survives terminal closure, reopens the console and offers optional launch at sign-in.
- Optional automatic FPS capture for foreground Steam/Epic games and added executable names.
- A draggable ASCII FPS overlay with owl movement animation and a reduced-motion option.
- Official PresentMon 2.6.1 download with a pinned SHA-256, explicit first-use consent and no game injection.
- Twelve additional documented preferences, bringing the catalogue to 60 entries.
- Real CPU, GPU/driver, RAM and disk discovery with clear partial results.
- A verified one-command PowerShell/CMD launcher, matching-binary reuse and recovery-preserving installation.

Open **F** for background, startup, FPS and animation controls. Automatic FPS
and launch at sign-in begin disabled. Presets select settings; review and apply
remain explicit. Exit the companion from its tray menu.

The overlay measures **Present FPS**. Use borderless/windowed games; exclusive
fullscreen and game overlay restrictions need testing on your PC. ETW access may
require administrator privileges. A game that replaces its selected swapchain
needs capture restarted. No FPS improvement is claimed without paired measurements.

Download commands and recovery/update instructions are in the [README](README.md).
[Previous release: 0.1.0](https://github.com/BeruCrypt02/NightOwl/releases/tag/v0.1.0).
