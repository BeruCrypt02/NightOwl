use anyhow::{ensure, Context, Result};
use serde::Deserialize;

pub const WHATS_NEW: &str = "NightOwl 0.1.3\n\nUpdates, explained\nDiscover official stable GitHub releases when NightOwl opens. Review the version, download size and release notes before installing. Choose Later to keep working. Failed or offline checks can be retried from Updates.\n\nA safer upgrade\nDownloads are checked against GitHub's SHA-256 digest and the release checksum manifest. Updating closes the console and tray companion, keeps the old executable for rollback, and restarts NightOwl. Preferences and recovery backups stay in place.\n\nYour backup history\nFind automatic backups from earlier completed batches in Backups. Select one to review the saved settings before confirming a restore.\n\nWindows fixes included\nThe owl animation handles Windows line endings, completed batches preserve their originals, and failed operations identify settings that were not attempted. All 110 settings remain available.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u64; 3]);

impl Version {
    pub fn parse(tag: &str) -> Result<Self> {
        let parts: Vec<_> = tag
            .strip_prefix('v')
            .context("Release tag must start with v")?
            .split('.')
            .collect();
        ensure!(
            parts.len() == 3,
            "Release tag must contain three version numbers"
        );
        let mut numbers = [0; 3];
        for (number, part) in numbers.iter_mut().zip(parts) {
            ensure!(
                !part.is_empty()
                    && part.bytes().all(|c| c.is_ascii_digit())
                    && (part.len() == 1 || !part.starts_with('0')),
                "Release tag is not a canonical stable version"
            );
            *number = part
                .parse()
                .context("Release version number is too large")?;
        }
        Ok(Self(numbers))
    }
}

#[derive(Clone, Debug)]
pub struct Release {
    pub tag: String,
    pub notes: String,
    pub published: String,
    pub digest: String,
    pub size: u64,
}

#[derive(Deserialize)]
struct Metadata {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    html_url: String,
    body: Option<String>,
    published_at: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

impl Release {
    pub fn parse(json: &str) -> Result<Self> {
        ensure!(json.len() <= 1024 * 1024, "Release metadata exceeds 1 MiB");
        let metadata: Metadata =
            serde_json::from_str(json).context("Invalid GitHub release metadata")?;
        Version::parse(&metadata.tag_name)?;
        ensure!(
            !metadata.draft && !metadata.prerelease,
            "Only published stable releases are supported"
        );
        ensure!(
            metadata.html_url
                == format!(
                    "https://github.com/BeruCrypt02/NightOwl/releases/tag/{}",
                    metadata.tag_name
                ),
            "Release is outside the official NightOwl repository"
        );
        let mut assets = metadata
            .assets
            .iter()
            .filter(|asset| asset.name == "nightowl-windows-x86_64.zip");
        let asset = assets
            .next()
            .context("The Windows x64 release asset is not available yet; retry later")?;
        ensure!(assets.next().is_none(), "Ambiguous Windows release asset");
        ensure!(asset.browser_download_url == format!("https://github.com/BeruCrypt02/NightOwl/releases/download/{}/nightowl-windows-x86_64.zip", metadata.tag_name), "Release asset URL differs from the reviewed official release");
        ensure!(
            (1..=128 * 1024 * 1024).contains(&asset.size),
            "Release ZIP size is unsupported"
        );
        let digest = asset
            .digest
            .as_deref()
            .and_then(|value| value.strip_prefix("sha256:"))
            .context("GitHub has not supplied a SHA-256 digest; retry later")?;
        ensure!(
            digest.len() == 64 && digest.bytes().all(|c| c.is_ascii_hexdigit()),
            "Invalid release SHA-256 digest"
        );
        Ok(Self {
            tag: metadata.tag_name,
            notes: safe_notes(
                metadata
                    .body
                    .as_deref()
                    .unwrap_or("Release notes are not available."),
            ),
            published: safe_notes(&metadata.published_at)
                .chars()
                .take(40)
                .collect(),
            digest: digest.to_ascii_lowercase(),
            size: asset.size,
        })
    }

    pub fn newer_than(&self, installed: &str) -> Result<bool> {
        Ok(Version::parse(&self.tag)? > Version::parse(&format!("v{installed}"))?)
    }
}

fn safe_notes(text: &str) -> String {
    let mut clean = String::new();
    for c in text.chars().filter(|c| (*c == '\n' || !c.is_control()) && !matches!(*c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        if clean.len() + c.len_utf8() > 16_000 {
            clean.push_str("\n[Release notes truncated]");
            break;
        }
        clean.push(c);
    }
    clean
}

#[cfg(windows)]
mod native;
#[cfg(windows)]
mod receipt;
#[cfg(windows)]
pub use native::{check, stage, start_install, take_notice, Staged};

#[cfg(not(windows))]
pub struct Staged;
#[cfg(not(windows))]
pub fn check() -> Result<Release> {
    anyhow::bail!("Updates require Windows. What's new is available offline.")
}
#[cfg(not(windows))]
pub fn stage(_: &Release) -> Result<Staged> {
    anyhow::bail!("Updating requires Windows")
}
#[cfg(not(windows))]
pub fn start_install(_: &Staged) -> Result<()> {
    anyhow::bail!("Updating requires Windows")
}
#[cfg(not(windows))]
pub fn take_notice() -> Result<Option<String>> {
    Ok(None)
}

pub fn first_open() -> Result<bool> {
    use std::io::Write;
    let root = crate::system::data_directory()?;
    std::fs::create_dir_all(&root)?;
    let path = root.join(format!("seen-{}.json", env!("CARGO_PKG_VERSION")));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            file.write_all(b"true\n")?;
            file.sync_all()?;
            Ok(true)
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.into()),
    }
}
