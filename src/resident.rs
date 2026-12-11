use anyhow::{ensure, Context, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};

#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(crate) use native::owl_icon;
#[cfg(windows)]
pub use native::{ensure_running, run, status, stop, terminal_session};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    #[serde(
        rename = "language",
        skip_serializing,
        deserialize_with = "legacy_language"
    )]
    pub(crate) legacy_language: Option<()>,
    pub background: bool,
    pub autostart: bool,
    pub automatic_fps: bool,
    #[serde(
        rename = "animation",
        skip_serializing,
        deserialize_with = "legacy_animation"
    )]
    pub(crate) legacy_animation: Option<()>,
    pub games: Vec<String>,
    pub startup_command: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            legacy_language: None,
            background: true,
            autostart: false,
            automatic_fps: false,
            legacy_animation: None,
            games: Vec::new(),
            startup_command: None,
        }
    }
}

fn legacy_language<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<()>, D::Error> {
    String::deserialize(deserializer).map(|_| None)
}

fn legacy_animation<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<()>, D::Error> {
    bool::deserialize(deserializer).map(|_| None)
}

impl Preferences {
    pub fn load() -> Result<Self> {
        Self::read(&crate::system::data_directory()?.join("preferences.json"))
    }

    fn read(path: &Path) -> Result<Self> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default())
            }
            Err(error) => return Err(error).context("Cannot read NightOwl preferences"),
        };
        ensure!(file.metadata()?.len() <= 65536, "Preferences exceed 64 KiB");
        let preferences: Self = serde_json::from_reader(file.take(65537)).context("Invalid preferences; retain the file and correct it before enabling background features")?;
        preferences.validate()?;
        Ok(preferences)
    }

    fn validate(&self) -> Result<()> {
        ensure!(
            self.games.len() <= 128 && self.games.iter().all(|game| valid_game(game)),
            "Use at most 128 executable names, without paths"
        );
        ensure!(
            !self.automatic_fps || self.background,
            "Automatic FPS requires background mode"
        );
        ensure!(
            !self.autostart || self.background,
            "Launch at sign-in requires background mode"
        );
        Ok(())
    }

    pub fn save(&self) -> Result<()> {
        self.validate()?;
        let directory = crate::system::data_directory()?;
        fs::create_dir_all(&directory)?;
        let _lock = lock(&directory.join("preferences.lock"))?;
        write_json(&directory.join("preferences.json"), self)
    }

    pub fn update(change: impl FnOnce(&mut Self) -> Result<()>) -> Result<Self> {
        let directory = crate::system::data_directory()?;
        fs::create_dir_all(&directory)?;
        let _lock = lock(&directory.join("preferences.lock"))?;
        let mut preferences = Self::load()?;
        change(&mut preferences)?;
        preferences.validate()?;
        write_json(&directory.join("preferences.json"), &preferences)?;
        Ok(preferences)
    }
}

pub fn valid_game(name: &str) -> bool {
    name.len() > 4
        && name.encode_utf16().count() <= 200
        && name.to_ascii_lowercase().ends_with(".exe")
        && !name.starts_with(['-', ' '])
        && name.trim() == name
        && !name
            .chars()
            .any(|c| c.is_control() || "\\/:*?\"<>|,".contains(c))
}

fn lock(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)?;
    file.try_lock_exclusive()
        .context("Another NightOwl operation is using this file")?;
    Ok(file)
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temporary)
        .context(
            "Cannot create preferences transaction; preserve any existing .tmp file for inspection",
        )?;
    let result = (|| -> Result<()> {
        file.write_all(&serde_json::to_vec_pretty(value)?)?;
        file.sync_all()?;
        drop(file);
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStrExt;
            use windows_sys::Win32::Storage::FileSystem::{
                MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
            };
            let from: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
            let to: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            ensure!(
                unsafe {
                    MoveFileExW(
                        from.as_ptr(),
                        to.as_ptr(),
                        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                    )
                } != 0,
                "Cannot commit preferences: {}",
                std::io::Error::last_os_error()
            );
        }
        #[cfg(not(windows))]
        fs::rename(&temporary, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> Result<()> {
    native::set_autostart(enabled)
}

#[cfg(windows)]
pub fn set_background(enabled: bool) -> Result<()> {
    let startup_error = if !enabled && Preferences::load()?.autostart {
        set_autostart(false).err()
    } else {
        None
    };
    Preferences::update(|preferences| {
        preferences.background = enabled;
        if !enabled {
            preferences.automatic_fps = false;
            preferences.autostart = false;
            preferences.startup_command = None;
        }
        Ok(())
    })?;
    if enabled {
        ensure_running()
    } else {
        stop()?;
        if let Some(error) = startup_error {
            anyhow::bail!("Background and FPS stopped. Startup registration needs attention and was retained: {error:#}");
        }
        Ok(())
    }
}

#[cfg(windows)]
fn owns_startup(before: Option<&str>, command: &str, recorded: Option<&str>) -> bool {
    before.is_none_or(|value| value == command || recorded == Some(value))
}

#[cfg(windows)]
pub fn set_automatic_fps(enabled: bool) -> Result<()> {
    if enabled {
        crate::fps::prepare()?;
    }
    Preferences::update(|preferences| {
        preferences.automatic_fps = enabled;
        if enabled {
            preferences.background = true;
        }
        Ok(())
    })?;
    if enabled {
        ensure_running()?;
    }
    Ok(())
}

#[cfg(windows)]
fn normalized(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

#[cfg(windows)]
fn is_game(path: &str, preferences: &Preferences, roots: &[String]) -> bool {
    let path = normalized(path);
    let name = path.rsplit('/').next().unwrap_or("");
    if [
        "nightowl.exe",
        "steam.exe",
        "steamwebhelper.exe",
        "epicgameslauncher.exe",
        "epicwebhelper.exe",
        "chrome.exe",
        "msedge.exe",
        "firefox.exe",
        "brave.exe",
        "opera.exe",
        "discord.exe",
        "crashreporter.exe",
    ]
    .contains(&name)
    {
        return false;
    }
    preferences
        .games
        .iter()
        .any(|game| game.eq_ignore_ascii_case(name))
        || roots
            .iter()
            .any(|root| path.starts_with(&(normalized(root) + "/")))
}

#[cfg(windows)]
fn steam_paths(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut token = String::new();
        while let Some(c) = chars.next() {
            match c {
                '"' => break,
                '\\' if chars.peek().is_some_and(|c| *c == '\\' || *c == '"') => {
                    token.push(chars.next().unwrap())
                }
                _ => token.push(c),
            }
        }
        tokens.push(token);
    }
    tokens
        .windows(2)
        .filter(|pair| pair[0].eq_ignore_ascii_case("path"))
        .map(|pair| format!("{}/steamapps/common", pair[1].trim_end_matches(['/', '\\'])))
        .collect()
}

#[cfg(not(windows))]
pub fn ensure_running() -> Result<()> {
    anyhow::bail!("The tray companion requires Windows")
}
#[cfg(not(windows))]
pub fn run() -> Result<()> {
    ensure_running()
}
#[cfg(not(windows))]
pub fn stop() -> Result<()> {
    ensure_running()
}
#[cfg(not(windows))]
pub fn status() -> String {
    "Tray and FPS capture require Windows.".into()
}
#[cfg(not(windows))]
pub fn set_autostart(_: bool) -> Result<()> {
    ensure_running()
}
#[cfg(not(windows))]
pub fn set_background(_: bool) -> Result<()> {
    ensure_running()
}
#[cfg(not(windows))]
pub fn set_automatic_fps(_: bool) -> Result<()> {
    ensure_running()
}
