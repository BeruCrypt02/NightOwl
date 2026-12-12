use super::*;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn secure_path(path: &Path) -> Result<()> {
    ensure!(path.is_absolute(), "Update path must be absolute");
    let mut current = PathBuf::new();
    for component in path.components() {
        ensure!(
            !matches!(component, std::path::Component::ParentDir),
            "Update paths cannot traverse parents"
        );
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                ensure!(
                    !metadata.file_type().is_symlink(),
                    "Update path contains a link"
                );
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    ensure!(
                        metadata.file_attributes() & 0x400 == 0,
                        "Update path contains a reparse point"
                    );
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

pub(super) fn publish_pointer(directory: &Path) -> Result<PathBuf> {
    let root = directory.parent().context("Missing update directory")?;
    let pointer = root.join("pending.json");
    secure_path(&pointer)?;
    let name = directory
        .file_name()
        .context("Missing stage name")?
        .to_str()
        .context("Stage name is not Unicode")?;
    let temporary = directory.join("pending.tmp");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    file.write_all(&serde_json::to_vec(name)?)?;
    file.sync_all()?;
    drop(file);
    fs::hard_link(&temporary, &pointer)
        .context("Cannot publish update receipt; an earlier update may need attention. Reopen NightOwl before retrying")?;
    Ok(pointer)
}

fn read_json(path: &Path, maximum: u64) -> Result<serde_json::Value> {
    secure_path(path)?;
    let file = fs::File::open(path)?;
    ensure!(
        file.metadata()?.len() <= maximum,
        "Update receipt is too large"
    );
    serde_json::from_reader(file.take(maximum + 1))
        .context("Update receipt is incomplete or invalid")
}

pub(super) fn take_notice(root: &Path) -> Result<Option<String>> {
    let pointer = root.join("pending.json");
    secure_path(&pointer)?;
    if !pointer.try_exists()? {
        return Ok(None);
    }
    let notice = (|| -> Result<String> {
        let value = read_json(&pointer, 256)?;
        let name = value.as_str().context("Invalid update receipt directory")?;
        ensure!(
            name.starts_with("stage-")
                && name
                    .bytes()
                    .all(|c| c.is_ascii_digit() || c == b'-' || b"stage".contains(&c)),
            "Invalid update receipt directory"
        );
        let path = root.join(name).join("result.json");
        secure_path(&path)?;
        if !path.try_exists()? {
            return Ok(format!("The previous update did not report completion. Current version: {}. Your recovery files are retained. Check the executable and saved update files at {}.", env!("CARGO_PKG_VERSION"), path.parent().unwrap().display()));
        }
        let result = read_json(&path, 65536)
            .with_context(|| format!("Previous update result at {}", path.display()))?;
        let success = result
            .get("success")
            .and_then(|v| v.as_bool())
            .context("Update receipt is missing its completion status")?;
        Ok(format!(
            "Previous update: {}\n{}\nDetails: {}",
            if success {
                "completed"
            } else {
                "needs attention"
            },
            safe_notes(&result.to_string()),
            path.display()
        ))
    })();
    match notice {
        Ok(notice) => {
            fs::remove_file(pointer)?;
            Ok(Some(notice))
        }
        Err(error) => {
            let retained = root.join(format!(
                "pending-invalid-{}.json",
                SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
            ));
            fs::rename(&pointer, &retained)
                .context("Cannot retain the damaged update receipt for inspection")?;
            Ok(Some(format!("Previous update needs attention: {error:#}. Current version: {}. The damaged receipt was retained at {}. Updates can be retried; your recovery files are retained.", env!("CARGO_PKG_VERSION"), retained.display())))
        }
    }
}
