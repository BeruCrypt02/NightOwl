# Security

## Report privately

Use [GitHub private vulnerability reporting](https://github.com/BeruCrypt02/NightOwl/security/advisories/new)
when enabled. If unavailable, open a minimal issue asking the maintainer to enable
a private reporting channel, without exploit details or personal data. There is no
promised response SLA or paid bounty. Include the tag/commit, Windows build,
reproduction using disposable data, expected behavior and impact.

Do not attach DPAPI recovery journals, machine GUIDs, account SIDs, access tokens or
unredacted hardware/log dumps to a public issue. A decryption failure or restore
conflict needs investigation; do not delete the journal or disable its checks.

## Boundaries

NightOwl is an early `0.1.x` project. Native Windows checks run in
[CI](https://github.com/BeruCrypt02/NightOwl/actions/workflows/ci.yml).
Performance and compatibility depend on the PC and installed components.

The installer trusts HTTPS GitHub release assets from `BeruCrypt02/NightOwl`, pins
a stable version, and verifies the archive against the matching `SHA256SUMS` entry.
ZIP entries are allowlisted; only root `nightowl.exe` is extracted with create-new
semantics. Existing executables are not overwritten. Temporary downloads and any
partially created executable are cleaned up on handled failures. Installation
adds its verified bin directory to the current user's PATH, preserving existing
entries and raw expandable registry values. The bootstrap explicitly launches
the terminal interface; the installer alone launches only with `-Launch`.
Installation does not change tuning, elevation, machine PATH or recovery data.

A same-release checksum is integrity metadata, not independent publisher
authentication. Neither the downloaded bootstrap script nor the executable is
claimed to carry an Authenticode signature. A compromised publisher/release or a
local process running as your user is outside that checksum boundary. Review the
source and release workflow. Install only into a normal user-owned directory.

The application limits writes to its compiled catalogue, previews before apply,
records exact originals, locks recovery operations and authenticates journal data
using current-user Windows DPAPI. It refuses altered targets, unknown identities
and conflicting external state. This protects the recovery workflow; it does not
make an administrator-level process safe against another malicious administrator,
or replace a file backup, disk image or tested Windows recovery plan.

Keep Windows security and thermal protections enabled. Firmware changes, arbitrary
downloaded scripts, vulnerable-driver helpers and generic storage-driver migration
are outside NightOwl's automatic tuning scope. Missing components on modified
Windows should be reported as unavailable, not repaired by guessing or by disabling
protections.
